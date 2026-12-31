//! Text with a font library and a glyph atlas that are shared resources.

use std::collections::{HashMap, HashSet};

use crate::bounds::Bounds;
use crate::interface::contract::Stage;
use crate::interface::testing::{Step, Upload};
use crate::interface::{
    BlendMode, ElementColor, ElementDesc, ElementKey, EmitContext, GeometryRef, MaintainContext,
    NodeId, PrepareContext, RemoveContext, Renderer, SectionKind, SharedResource, Structure,
    TextureDescriptor, TextureId, TextureRegion, UpdateContext, ValidateContext, View,
};
use crate::scene::Scene;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Stands for the font library. Layout and rasterization need it mutably.
#[derive(Default)]
struct Fonts {
    version: u64,
    advance: f32,
    layouts: u32,
}

impl Fonts {
    /// Text that was laid out with a fallback has to run again.
    fn load(&mut self, advance: f32) {
        self.advance = advance;
        self.version += 1;
    }
}

impl SharedResource for Fonts {
    fn version(&self) -> u64 {
        self.version
    }
}

const SLOT: u32 = 4;
const SLOTS: u32 = 8;

/// One page with room for 8 glyphs, 4 pixels each.
struct Atlas {
    page: Option<TextureId>,
    glyphs: HashMap<char, u32>,
    used_by: HashMap<NodeId, HashSet<char>>,
    /// Slots change only when this does.
    version: u64,
}

impl Atlas {
    fn new() -> Self {
        Self {
            page: None,
            glyphs: HashMap::new(),
            used_by: HashMap::new(),
            version: 0,
        }
    }
}

impl SharedResource for Atlas {
    fn version(&self) -> u64 {
        self.version
    }

    /// Glyphs move here and nowhere else.
    fn maintain(&mut self, ctx: &mut MaintainContext<'_>) {
        self.used_by.retain(|node, _| ctx.node_exists(*node));
        if self.glyphs.len() < SLOTS as usize {
            return;
        }
        let used: HashSet<char> = self.used_by.values().flatten().copied().collect();
        if used.len() < self.glyphs.len() {
            self.glyphs.clear();
            self.version += 1;
        }
    }
}

#[derive(Default)]
struct Text {
    text: String,
    stroke: bool,
    /// Character and position.
    layout: Vec<(char, f32)>,
    quads: Vec<(Rectangle, [[f32; 2]; 4])>,
    page: Option<TextureId>,
    isolated: bool,
    validated: Option<(usize, bool)>,
}

impl Text {
    fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    fn elements(&self) -> impl Iterator<Item = ElementDesc<'_>> {
        (0..)
            .zip(&self.quads)
            .map(|(key, (rect, uvs))| ElementDesc {
                texture: self.page,
                color: ElementColor::Uniform([0.0, 0.0, 0.0, 1.0]),
                ..ElementDesc::new(
                    ElementKey(key),
                    GeometryRef::Quad {
                        rect: *rect,
                        uvs: *uvs,
                    },
                )
            })
    }

    fn fill_atlas(
        &mut self,
        ctx: &mut ValidateContext<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // All three are borrowed mutably at the same time.
        let mut atlas = ctx.resources().get_mut::<Atlas>()?;
        let _fonts = ctx.resources().get_mut::<Fonts>()?;
        let node = ctx.node();
        let page = match atlas.page {
            Some(page) => page,
            None => {
                let descriptor = TextureDescriptor::new(SLOT * SLOTS, SLOT);
                let pixels = vec![0; (SLOT * SLOTS * SLOT * 4) as usize];
                let page = ctx.textures().create(descriptor, pixels)?;
                *atlas.page.insert(page)
            }
        };
        self.page = Some(page);
        self.quads.clear();
        let characters = self.layout.iter().map(|(character, _)| *character);
        atlas.used_by.insert(node, characters.collect());
        for &(character, x) in &self.layout {
            let slot = match atlas.glyphs.get(&character) {
                Some(slot) => *slot,
                None => {
                    let slot = atlas.glyphs.len() as u32;
                    if slot >= SLOTS {
                        return Err("the atlas is full".into());
                    }
                    let region = TextureRegion {
                        x: slot * SLOT,
                        width: SLOT,
                        height: SLOT,
                        ..TextureRegion::default()
                    };
                    let image = [character as u8; (SLOT * SLOT * 4) as usize];
                    ctx.textures().write(page, region, &image)?;
                    ctx.counters().glyph_rasterizations += 1;
                    atlas.glyphs.insert(character, slot);
                    slot
                }
            };
            let (left, right) = (slot as f32 / 8.0, (slot + 1) as f32 / 8.0);
            self.quads.push((
                Rectangle::new(x, 0.0, SLOT as f32, SLOT as f32),
                [[left, 0.0], [right, 0.0], [right, 1.0], [left, 1.0]],
            ));
        }
        Ok(())
    }
}

impl View for Text {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        let mut fonts = match ctx.resources().get_mut::<Fonts>() {
            Ok(fonts) => fonts,
            Err(error) => return ctx.report(error),
        };
        fonts.layouts += 1;
        let advance = fonts.advance;
        let positions = (0..).map(|index| index as f32 * advance);
        self.layout = self.text.chars().zip(positions).collect();
    }

    fn bounds(&self) -> Bounds {
        let right = self.layout.last().map_or(0.0, |(_, x)| x + SLOT as f32);
        Bounds::new(0.0, 0.0, right, SLOT as f32)
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        if let Err(error) = self.fill_atlas(ctx) {
            ctx.report(error);
        }
        // Reading them only when they matter saves work for all other texts.
        self.isolated = self.stroke && (ctx.alpha() < 1.0 || ctx.blend() != BlendMode::Normal);
        let structure = Some((self.quads.len(), self.isolated));
        if std::mem::replace(&mut self.validated, structure) == structure {
            Structure::Unchanged
        } else {
            Structure::Changed
        }
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        if self.isolated {
            ctx.begin_isolated(BlendMode::Inherit);
        }
        for element in self.elements() {
            ctx.element(&element);
        }
        if self.isolated {
            ctx.end_section();
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        for element in self.elements() {
            ctx.element(&element);
        }
    }

    fn removed(&mut self, ctx: &mut RemoveContext<'_>) {
        // Only gives the glyphs free. `maintain` decides when they go.
        if let Ok(mut atlas) = ctx.resources.get_mut::<Atlas>() {
            atlas.used_by.remove(&ctx.node());
        }
    }
}

fn stage_with_fonts() -> Stage {
    let mut stage = Stage::new();
    stage.scene.resources.insert(Fonts {
        advance: 5.0,
        ..Fonts::default()
    });
    stage.scene.resources.insert(Atlas::new());
    stage
}

fn layouts(scene: &Scene) -> u32 {
    scene.resources.get::<Fonts>().unwrap().layouts
}

#[test]
fn glyphs_are_uploaded_in_parts_and_rasterized_once() {
    let mut stage = stage_with_fonts();
    stage.add(Text::new("ab"));
    assert_eq!(stage.update().counters.glyph_rasterizations, 2);
    stage.draw();
    let node = stage.add(Text::new("bc"));
    assert_eq!(stage.update().counters.glyph_rasterizations, 1);
    let uploads = stage.draw().uploads.clone();
    assert!(matches!(
        uploads[..],
        [Upload::Region(_, TextureRegion { x: 8, .. })]
    ));

    // Same length, so the elements are only updated.
    stage.scene.view_mut::<Text>(node).unwrap().text = "ca".into();
    assert!(!stage.frame());
    assert_eq!(stage.element(node, 0).uvs[0], [0.25, 0.0]);
    assert_eq!(layouts(&stage.scene), 3);
}

#[test]
fn a_new_font_runs_the_layout_again() {
    let mut stage = stage_with_fonts();
    let node = stage.add(Text::new("ab"));
    stage.frame();
    stage.scene.resources.get_mut::<Fonts>().unwrap().load(7.0);
    let bounds = stage.scene.local_bounds(node).unwrap();
    assert_eq!(bounds.width(), 11.0);
    assert!(!stage.frame());
    assert_eq!(stage.element(node, 1).positions[0], [7.0, 0.0]);
    assert_eq!(layouts(&stage.scene), 2);
}

#[test]
fn moved_glyphs_are_found_in_the_same_frame_without_a_new_layout() {
    let mut stage = stage_with_fonts();
    let unused = stage.add(Text::new("stuvwx"));
    let node = stage.add(Text::new("ab"));
    stage.frame();
    assert_eq!(stage.element(node, 0).uvs[0], [0.75, 0.0]);
    let before = layouts(&stage.scene);

    stage.scene.destroy(unused).unwrap();
    stage.frame();
    assert_eq!(stage.element(node, 0).uvs[0], [0.0, 0.0]);
    assert_eq!(layouts(&stage.scene), before);
    let atlas = stage.scene.resources.get::<Atlas>().unwrap();
    assert_eq!((atlas.version, atlas.glyphs.len()), (1, 2));
}

#[test]
fn stroked_text_is_isolated_while_it_is_transparent() {
    let mut stage = stage_with_fonts();
    let parent = stage.container();
    let plain = stage.add_to(parent, Text::new("a"));
    let stroked = stage.add_to(
        parent,
        Text {
            stroke: true,
            ..Text::new("ab")
        },
    );
    stage.frame();
    let sections = |stage: &Stage| {
        let steps = stage.renderer.recording().steps.iter();
        let alphas = steps.filter_map(|step| match step {
            Step::EndSection { alpha } => Some(*alpha),
            _ => None,
        });
        alphas.collect::<Vec<_>>()
    };
    assert!(sections(&stage).is_empty());

    stage.scene.set_alpha(parent, 0.5).unwrap();
    assert!(stage.frame());
    assert_eq!(sections(&stage), [0.5]);
    assert_eq!(stage.element(plain, 0).colors[0][3], 0.5);
    assert_eq!(stage.element(stroked, 0).colors[0][3], 1.0);
    let isolated = |stage: &Stage| {
        let mut steps = stage.renderer.recording().steps.iter();
        steps.find_map(|step| match step {
            Step::BeginSection {
                kind: SectionKind::Isolated { .. },
                bounds,
                ..
            } => Some([bounds.left(), bounds.right()]),
            _ => None,
        })
    };
    assert_eq!(isolated(&stage), Some([0.0, 9.0]));
    stage.move_to(stroked, 5.0, 0.0);
    assert!(!stage.frame());
    assert_eq!(isolated(&stage), Some([5.0, 14.0]));

    // Fading on neither rebuilds nor updates the elements.
    stage.scene.set_alpha(parent, 0.25).unwrap();
    assert!(!stage.frame());
    assert_eq!(sections(&stage), [0.25]);

    stage.scene.set_alpha(parent, 1.0).unwrap();
    assert!(stage.frame());
    assert!(sections(&stage).is_empty());
    stage.scene.set_blend(stroked, BlendMode::Add).unwrap();
    assert!(stage.frame());
    assert_eq!(sections(&stage), [1.0]);
    assert_eq!(stage.element(stroked, 0).blend, BlendMode::Normal);
}

#[test]
fn preloading_fills_the_atlas_and_keeps_the_new_structure() {
    let mut stage = stage_with_fonts();
    let node = stage.add(Text::new("ab"));
    stage.frame();
    stage.scene.view_mut::<Text>(node).unwrap().text = "abc".into();
    let preload = stage.scene.preload(node).unwrap();
    assert_eq!(preload.report.counters.glyph_rasterizations, 1);
    let mut frame = preload.frame(&mut stage.scene.textures);
    stage.renderer.upload(&mut frame).unwrap();
    assert_eq!(stage.renderer.recording().uploads.len(), 1);
    // The renderer can still draw the old instructions, and has nothing left to upload.
    let recording = stage.draw();
    assert_eq!(recording.elements().count(), 2);
    assert!(recording.uploads.is_empty() && recording.full_reads.is_empty());

    let report = stage.update();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.counters.glyph_rasterizations, 0);
    assert_eq!(report.rebuilt_groups.len(), 1);
    assert_eq!(stage.draw().elements().count(), 3);

    // Also works for something that is not in the scene yet.
    let new = stage.scene.create_view(Text::new("de"));
    let preload = stage.scene.preload(new).unwrap();
    assert_eq!(preload.report.counters.glyph_rasterizations, 2);
    stage.scene.add_child(stage.root, new).unwrap();
    assert_eq!(stage.update().counters.glyph_rasterizations, 0);
    assert_eq!(stage.draw().elements().count(), 5);
}

#[test]
fn a_preloaded_node_that_is_shown_later_uses_the_glyphs_where_they_are_then() {
    let mut stage = stage_with_fonts();
    let other = stage.add(Text::new("stuvwx"));
    let hidden = stage.add(Text::new("ab"));
    stage.scene.set_visible(hidden, false).unwrap();
    stage.frame();
    stage.scene.preload(hidden).unwrap();
    stage.scene.destroy(other).unwrap();
    // The atlas is compacted while the node is hidden.
    stage.frame();
    stage.scene.set_visible(hidden, true).unwrap();
    stage.frame();
    assert_eq!(stage.element(hidden, 0).uvs[0], [0.0, 0.0]);
}
