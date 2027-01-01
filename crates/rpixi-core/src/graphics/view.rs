// Ported from PixiJS v8.24.0 src/scene/graphics/shared/Graphics.ts and src/scene/graphics-smooth/shared/SmoothGraphics.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::ops::Deref;
use std::rc::Rc;

use super::build::{GraphicsGeometry, Source};
use super::{BatchMode, DashLineShader, GradientTextures, GraphicsContext, GraphicsDrawing};
use crate::bounds::Bounds;
use crate::interface::{
    BlendMode, ChangeNotifier, ElementKey, EmitContext, MaterialId, PrepareContext, RemoveContext,
    Structure, Texture, TextureId, UpdateContext, ValidateContext, View,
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

/// Drawings with fewer coordinates are batched, as in PixiJS.
const LARGE: usize = 400;

#[derive(Debug, Default)]
struct Drawing {
    context: GraphicsContext,
    is_smooth: bool,
    /// The context that reports changes to this view.
    observed: Option<(GraphicsContext, ChangeNotifier)>,
    observed_textures: Vec<Texture>,
    shown: Option<Rc<GraphicsDrawing>>,
    /// Whether the batcher draws it and not its own pipe.
    is_batched: bool,
    material: Option<MaterialId>,
    /// Kept to not allocate it every time.
    textures: Vec<Option<TextureId>>,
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

        let shown = self.shown.as_ref();
        let is_old = shown.is_some_and(|shown| Rc::ptr_eq(&shown.geometry, &geometry));
        if !is_old {
            self.observe_textures(&geometry);
        }
        self.find_textures(&geometry, ctx);

        let material = self.context.material();
        let dash_line = self.context.dash_line().filter(|_| self.is_smooth);
        let is_batched = self.is_batched(&geometry, material, dash_line.as_ref());
        let is_same = self.shown.as_ref().is_some_and(|shown| {
            self.is_batched == is_batched
                && (!is_batched
                    || self.material == material && shown.geometry.structure == geometry.structure)
        });
        self.is_batched = is_batched;
        self.material = material;
        self.show(geometry, dash_line);
        if is_same {
            Structure::Unchanged
        } else {
            Structure::Changed
        }
    }

    fn is_batched(
        &self,
        geometry: &GraphicsGeometry,
        material: Option<MaterialId>,
        dash_line: Option<&DashLineShader>,
    ) -> bool {
        if geometry.runs().is_empty() || material.is_some() {
            return true;
        }
        let size = geometry.vertex_count() * if self.is_smooth { 1 } else { 2 };
        match self.context.batch_mode() {
            _ if dash_line.is_some() => false,
            BatchMode::Auto => size < LARGE,
            BatchMode::Batch => true,
            BatchMode::NoBatch => false,
        }
    }

    /// Takes `textures`. What the pipe has got already stays as it is.
    fn show(&mut self, geometry: Rc<GraphicsGeometry>, dash_line: Option<DashLineShader>) {
        if let Some(shown) = &mut self.shown {
            let is_same_line = match (&shown.dash_line, &dash_line) {
                (Some(old), Some(new)) => old.same_as(new),
                (None, None) => true,
                _ => false,
            };
            if Rc::ptr_eq(&shown.geometry, &geometry)
                && shown.textures == self.textures
                && is_same_line
            {
                return;
            }
            if let Some(shown) = Rc::get_mut(shown) {
                shown.geometry = geometry;
                shown.dash_line = dash_line;
                std::mem::swap(&mut shown.textures, &mut self.textures);
                return;
            }
        }
        self.shown = Some(Rc::new(GraphicsDrawing {
            context: self.context.downgrade(),
            is_smooth: self.is_smooth,
            geometry,
            textures: self.textures.clone(),
            dash_line,
        }));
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

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        match &self.shown {
            Some(shown) if self.is_batched => {
                shown.elements_with(self.material, |element| ctx.element(element));
            }
            Some(shown) => {
                let payload = Rc::clone(shown).into();
                ctx.custom(
                    ElementKey(0),
                    GraphicsDrawing::PIPE,
                    BlendMode::Inherit,
                    payload,
                );
            }
            None => {}
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        match &self.shown {
            Some(shown) if self.is_batched => {
                shown.elements_with(self.material, |element| ctx.element(element));
            }
            Some(shown) => ctx.custom(ElementKey(0), Rc::clone(shown).into()),
            None => {}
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
                self.0.emit(ctx);
            }

            fn update(&self, ctx: &mut UpdateContext<'_>) {
                self.0.update(ctx);
            }

            fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {
                self.0.stop_observing();
            }

            fn default_label(&self) -> Option<&'static str> {
                Some(stringify!($name))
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
