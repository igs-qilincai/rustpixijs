// Ported from PixiJS v8.24.0 src/scene/graphics/shared/Graphics.ts and src/scene/graphics-smooth/shared/SmoothGraphics.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::ops::Deref;
use std::rc::Rc;

use super::build::{GraphicsGeometry, Run, Source};
use super::{GradientTextures, GraphicsContext};
use crate::bounds::Bounds;
use crate::interface::{
    ChangeNotifier, ElementColor, ElementDesc, ElementKey, EmitContext, GeometryRef, MaterialId,
    PrepareContext, RemoveContext, Structure, Texture, TextureId, UpdateContext, ValidateContext,
    View,
};
use crate::math::Point;

/// Draws the shapes of a [`GraphicsContext`].
///
/// All methods of the context can be called directly:
///
/// ```
/// use rpixi_core::graphics::Graphics;
/// use rpixi_core::scene::Scene;
///
/// let graphics = Graphics::new();
/// graphics.circle(100.0, 100.0, 50.0).fill("red");
/// let mut scene = Scene::new();
/// let node = scene.create_view(graphics);
/// assert_eq!(scene.local_bounds(node).unwrap().width(), 100.0);
/// ```
#[derive(Debug, Default)]
pub struct Graphics(Drawing);

/// Like [`Graphics`], but with edges that a shader smooths, without multisampling.
///
/// Its elements need the materials [`Self::MATERIAL`] and [`Self::TEXTURED_MATERIAL`], or the one that was set with
/// [`GraphicsContext::set_material`]. Their vertices have the positions of the points where edges start, and these
/// extra numbers (`f32`):
///
/// | Number | Content |
/// |---|---|
/// | 0, 1 | Position before |
/// | 2, 3 | Position where the edge ends |
/// | 4, 5 | Position after that, or a direction that is not transformed like a position if the joint is 24 or more |
/// | 6 | Distance from the start of the line |
/// | 7 | 16 × joint + index of the vertex |
/// | 8 | Width of the line |
/// | 9 | 1 if the width scales with the node, plus the alignment from 0 to 0.999 |
/// | 10 to 15 | With a texture: `a`, `c`, `tx`, `b`, `d`, `ty` of the matrix from positions to texture coordinates |
#[derive(Debug)]
pub struct SmoothGraphics(Drawing);

#[derive(Debug, Default)]
struct Drawing {
    context: GraphicsContext,
    is_smooth: bool,
    /// The context that reports changes to this view.
    observed: Option<(GraphicsContext, ChangeNotifier)>,
    observed_textures: Vec<Texture>,
    shown: Option<Rc<GraphicsGeometry>>,
    /// One for each run.
    textures: Vec<Option<TextureId>>,
    material: Option<MaterialId>,
}

impl Drawing {
    fn new(context: GraphicsContext, is_smooth: bool) -> Self {
        Self {
            context,
            is_smooth,
            ..Self::default()
        }
    }

    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        let is_observed = |(observed, _): &(GraphicsContext, _)| observed.same_as(&self.context);
        if !self.observed.as_ref().is_some_and(is_observed) {
            self.stop_observing();
            let notifier = ctx.notifier();
            self.context.observers().subscribe(&notifier);
            self.observed = Some((self.context.clone(), notifier));
            // The numbers of structures belong to the context.
            self.shown = None;
        }
        self.context.update_sizes(ctx.textures());
    }

    fn stop_observing(&mut self) {
        if let Some((context, notifier)) = self.observed.take() {
            context.observers().unsubscribe(&notifier);
            for texture in self.observed_textures.drain(..) {
                texture.stop_observing(&notifier);
            }
        }
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        let services = &mut **ctx;
        let mut counters = *services.counters();
        let geometry = self
            .context
            .geometry(self.is_smooth, services.textures(), &mut counters);
        *services.counters() = counters;

        if !self
            .shown
            .as_ref()
            .is_some_and(|shown| Rc::ptr_eq(shown, &geometry))
        {
            self.observe_textures(&geometry);
        }
        self.find_textures(&geometry, ctx);

        let material = self.context.material();
        let is_same = self.material == material
            && self
                .shown
                .as_ref()
                .is_some_and(|shown| shown.structure == geometry.structure);
        self.material = material;
        self.shown = Some(geometry);
        if is_same {
            Structure::Unchanged
        } else {
            Structure::Changed
        }
    }

    fn observe_textures(&mut self, geometry: &GraphicsGeometry) {
        let Some((_, notifier)) = &self.observed else {
            return;
        };
        let is_used = |old: &Texture| geometry.textures().any(|new| new.same_as(old));
        self.observed_textures.retain(|texture| {
            let is_used = is_used(texture);
            if !is_used {
                texture.stop_observing(notifier);
            }
            is_used
        });
        for texture in geometry.textures() {
            if !self
                .observed_textures
                .iter()
                .any(|old| old.same_as(texture))
            {
                texture.observe(notifier);
                self.observed_textures.push(texture.clone());
            }
        }
    }

    fn find_textures(&mut self, geometry: &GraphicsGeometry, ctx: &mut ValidateContext<'_>) {
        self.textures.clear();
        for run in geometry.runs() {
            let texture = match &run.source {
                Source::Solid => None,
                Source::Texture(texture) => Some(*texture),
                Source::Gradient(gradient) => {
                    let textures = ctx.resources().get_mut::<GradientTextures>();
                    let texture = textures.map(|mut textures| {
                        let library = ctx.textures();
                        textures.texture(gradient, library)
                    });
                    match texture {
                        Ok(Ok(texture)) => Some(texture),
                        Ok(Err(error)) => {
                            ctx.report(error);
                            None
                        }
                        Err(error) => {
                            ctx.report(error);
                            None
                        }
                    }
                }
            };
            self.textures.push(texture);
        }
    }

    fn material(&self, run: &Run) -> MaterialId {
        self.material
            .unwrap_or(match (self.is_smooth, &run.source) {
                (false, _) => MaterialId::DEFAULT,
                (true, Source::Solid) => SmoothGraphics::MATERIAL,
                (true, _) => SmoothGraphics::TEXTURED_MATERIAL,
            })
    }

    fn elements(&self, mut add: impl FnMut(&ElementDesc<'_>)) {
        let Some(geometry) = &self.shown else {
            return;
        };
        for (index, (run, texture)) in geometry.runs().iter().zip(&self.textures).enumerate() {
            let mesh = GeometryRef::Mesh {
                positions: geometry.positions(&run.vertices),
                uvs: geometry.uvs(&run.vertices),
                indices: geometry.indices(&run.indices),
            };
            add(&ElementDesc {
                texture: *texture,
                color: match geometry.colors(run) {
                    Ok(color) => ElementColor::Uniform(color),
                    Err(colors) => ElementColor::PerVertex(colors),
                },
                material: self.material(run),
                extras: bytemuck::cast_slice(geometry.extras(run)),
                topology: run.topology,
                ..ElementDesc::new(ElementKey(index as u64), mesh)
            });
        }
    }
}

macro_rules! impl_view {
    ($name:ident, $is_smooth:literal) => {
        impl $name {
            pub fn new() -> Self {
                Self::from_context(GraphicsContext::new())
            }

            /// Shows a context that others can show as well.
            pub fn from_context(context: GraphicsContext) -> Self {
                Self(Drawing::new(context, $is_smooth))
            }

            pub const fn context(&self) -> &GraphicsContext {
                &self.0.context
            }

            pub fn set_context(&mut self, context: GraphicsContext) {
                self.0.context = context;
            }
        }

        impl From<GraphicsContext> for $name {
            fn from(context: GraphicsContext) -> Self {
                Self::from_context(context)
            }
        }

        impl Deref for $name {
            type Target = GraphicsContext;

            fn deref(&self) -> &GraphicsContext {
                &self.0.context
            }
        }

        impl View for $name {
            fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
                self.0.prepare(ctx);
            }

            fn bounds(&self) -> Bounds {
                self.0.context.bounds()
            }

            fn contains_point(&self, point: Point) -> bool {
                self.0.context.contains_point(point)
            }

            fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
                self.0.validate(ctx)
            }

            fn emit(&self, ctx: &mut EmitContext<'_>) {
                self.0.elements(|element| ctx.element(element));
            }

            fn update(&self, ctx: &mut UpdateContext<'_>) {
                self.0.elements(|element| ctx.element(element));
            }

            fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {
                self.0.stop_observing();
            }
        }
    };
}

impl_view!(Graphics, false);
impl_view!(SmoothGraphics, true);

impl Default for SmoothGraphics {
    fn default() -> Self {
        Self::new()
    }
}

impl SmoothGraphics {
    /// For shapes with a plain color, with 10 extra numbers.
    pub const MATERIAL: MaterialId = MaterialId("smooth");
    /// For shapes with a texture, with 16 extra numbers.
    pub const TEXTURED_MATERIAL: MaterialId = MaterialId("smooth-textured");
}
