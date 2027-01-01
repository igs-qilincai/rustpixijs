//! A skeleton with clipping, two-color tinting, nodes in its slots and physics.

use crate::bounds::Bounds;
use crate::interface::contract::Stage;
use crate::interface::contract::views::{Part, Puppet};
use crate::interface::testing::Step;
use crate::interface::{
    AlphaMode, BlendMode, ElementColor, ElementDesc, ElementKey, EmitContext, GeometryRef,
    MaterialId, NodeId, OnRenderContext, Placement, PrepareContext, SamplerStyle, ScaleMode,
    SectionKind, Structure, TextureDescriptor, TextureId, UpdateContext, ValidateContext, View,
    WrapMode,
};
use crate::math::{Matrix, Point};
use crate::scene::Scene;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

struct Slot {
    /// Moves with the time.
    x: f32,
    page: TextureId,
    blend: BlendMode,
    /// Dark color, if the slot has two.
    dark: Option<[u8; 4]>,
    alpha: f32,
    /// Hides the following slots outside of a triangle, until the slot after `clip_end`.
    clip_end: Option<usize>,
    child: Option<NodeId>,
}

#[derive(Default)]
struct Mesh {
    positions: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    extras: Vec<u8>,
}

const UVS: [[f32; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
const CLIP_KEYS: u64 = 1000;

#[derive(Default)]
struct Spine {
    slots: Vec<Slot>,
    /// Changed by animations.
    draw_order: Vec<usize>,
    time: f32,
    physics: bool,
    /// Follows the movement of the node.
    sway: f32,
    // Reused in every frame.
    meshes: Vec<Mesh>,
    bounds: Bounds,
    structure: Vec<SlotStructure>,
}

/// Position in the slots, blend mode, whether it has two colors, clipping and child.
type SlotStructure = (usize, BlendMode, bool, Option<usize>, Option<NodeId>);

impl Spine {
    fn advance(&mut self, seconds: f32) {
        self.time += seconds;
    }

    fn page(&self, slot: usize) -> Option<TextureId> {
        self.slots.get(slot).map(|slot| slot.page)
    }

    fn element(&self, slot: usize) -> Option<ElementDesc<'_>> {
        let mesh = self.meshes.get(slot)?;
        let geometry = GeometryRef::Mesh {
            positions: &mesh.positions,
            uvs: &UVS,
            indices: &[0, 1, 2],
        };
        let state = &self.slots[slot];
        Some(ElementDesc {
            texture: self.page(slot),
            color: ElementColor::PerVertex(&mesh.colors),
            blend: state.blend,
            material: match state.dark {
                Some(_) => MaterialId::TWO_COLOR,
                None => MaterialId::DEFAULT,
            },
            extras: &mesh.extras,
            ..ElementDesc::new(ElementKey(slot as u64), geometry)
        })
    }

    fn clip(&self, slot: usize) -> [Point; 3] {
        let x = self.slots[slot].x + self.time;
        [(x, 0.0), (x + 20.0, 0.0), (x, 20.0)].map(|(x, y)| Point::new(x, y))
    }
}

impl View for Spine {
    /// Computes the pose. The time only advances in `onRender`.
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        if self.physics {
            self.sway = ctx.world_transform().tx;
        }
        self.meshes.resize_with(self.slots.len(), Mesh::default);
        self.bounds = Bounds::default();
        for (slot, mesh) in self.slots.iter().zip(&mut self.meshes) {
            let x = slot.x + self.time + self.sway;
            mesh.positions.clear();
            mesh.positions
                .extend([[x, 0.0], [x + 10.0, 0.0], [x, 10.0]]);
            self.bounds.add_frame(x, 0.0, x + 10.0, 10.0, None);
            if let Some(child) = slot.child {
                let placement = Placement {
                    transform: Matrix::new(1.0, 0.0, 0.0, 1.0, x, 0.0),
                    alpha: slot.alpha,
                    visible: slot.alpha > 0.0,
                    ..Placement::default()
                };
                if let Err(error) = ctx.place_child(child, placement) {
                    ctx.report(error);
                }
            }
        }
    }

    fn bounds(&self) -> Bounds {
        self.bounds.clone()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        let mut structure = Vec::new();
        for &index in &self.draw_order {
            let slot = &self.slots[index];
            let mesh = &mut self.meshes[index];
            mesh.colors.clear();
            mesh.colors.resize(3, [1.0, 1.0, 1.0, slot.alpha]);
            mesh.extras.clear();
            for _ in 0..3 {
                mesh.extras.extend(slot.dark.into_iter().flatten());
            }
            let dark = slot.dark.is_some();
            structure.push((index, slot.blend, dark, slot.clip_end, slot.child));
        }
        if self.structure == structure {
            return Structure::Unchanged;
        }
        self.structure = structure;
        Structure::Changed
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        let mut clip_end = None;
        for &slot in &self.draw_order {
            if let Some(end) = self.slots[slot].clip_end {
                ctx.begin_polygon_mask(ElementKey(CLIP_KEYS + slot as u64), &self.clip(slot));
                clip_end = Some(end);
            } else if let Some(element) = self.element(slot) {
                ctx.element(&element);
            }
            if let Some(child) = self.slots[slot].child {
                ctx.child(child);
            }
            if clip_end == Some(slot) {
                ctx.end_section();
                clip_end = None;
            }
        }
        if clip_end.is_some() {
            ctx.end_section();
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        for &slot in &self.draw_order {
            if self.slots[slot].clip_end.is_some() {
                ctx.polygon_mask(ElementKey(CLIP_KEYS + slot as u64), &self.clip(slot));
            } else if let Some(element) = self.element(slot) {
                ctx.element(&element);
            }
        }
    }

    fn accepts_children(&self) -> bool {
        true
    }
}

/// Pages know about premultiplied alpha, filters and wrapping.
fn page(scene: &mut Scene) -> TextureId {
    let descriptor = TextureDescriptor {
        alpha_mode: AlphaMode::Premultiplied,
        style: SamplerStyle {
            min_filter: ScaleMode::Linear,
            mag_filter: ScaleMode::Nearest,
            mipmap_filter: ScaleMode::Nearest,
            wrap: [
                WrapMode::Repeat,
                WrapMode::ClampToEdge,
                WrapMode::ClampToEdge,
            ],
            ..SamplerStyle::default()
        },
        ..TextureDescriptor::new(1, 1)
    };
    scene.textures.create(descriptor, vec![255; 4]).unwrap()
}

const fn slot(x: f32, page: TextureId) -> Slot {
    Slot {
        x,
        page,
        blend: BlendMode::Inherit,
        dark: None,
        alpha: 1.0,
        clip_end: None,
        child: None,
    }
}

fn skeleton(stage: &mut Stage) -> NodeId {
    let page = page(&mut stage.scene);
    let mut slots = [0.0, 20.0, 40.0, 60.0].map(|x| slot(x, page));
    slots[1].clip_end = Some(2);
    slots[3].dark = Some([10, 20, 30, 0]);
    stage.add(Spine {
        slots: slots.into(),
        draw_order: vec![0, 1, 2, 3],
        ..Spine::default()
    })
}

#[test]
fn animating_updates_in_place_and_clips_slots_with_their_children() {
    let mut stage = Stage::new();
    let node = skeleton(&mut stage);
    let log = Default::default();
    let child = stage.add_to(node, Puppet::new("child", &log, &[Part::new(0, 0.0)]));
    let hidden = stage.add_to(node, Puppet::new("hidden", &log, &[Part::new(0, 0.0)]));
    stage.move_to(child, 1.0, 0.0);
    let spine = stage.scene.view_mut::<Spine>(node).unwrap();
    spine.slots[2].child = Some(child);
    spine.slots[2].alpha = 0.5;
    spine.slots[3].child = Some(hidden);
    let run = |scene: &mut Scene, ctx: &OnRenderContext| {
        let spine = scene.view_mut::<Spine>(ctx.node).unwrap();
        spine.advance(ctx.delta_ms / 16.0);
    };
    stage
        .scene
        .set_on_render(node, Some(Box::new(run)))
        .unwrap();

    assert!(stage.frame());
    assert!(!stage.frame());
    let steps = &stage.renderer.recording().steps;
    let drawn: Vec<_> = steps
        .iter()
        .map(|step| match step {
            Step::Element(element) if element.node == node => format!("slot {}", element.key.0),
            Step::Element(element) if element.node == child => "child".into(),
            Step::Element(_) => "hidden child".into(),
            Step::BeginSection {
                kind: SectionKind::PolygonMask { points, .. },
                ..
            } => format!("clip from {}", points[0].x),
            Step::EndSection { .. } => "end".into(),
            _ => String::new(),
        })
        .collect();
    assert_eq!(
        drawn[1..drawn.len() - 1],
        [
            "slot 0",
            "clip from 22",
            "slot 2",
            "child",
            "end",
            "slot 3",
            "hidden child"
        ]
    );
    // Placed at the slot by the skeleton, moved by its own transform and faded by the slot.
    let element = stage.element(child, 0);
    assert_eq!(element.positions[0], [43.0, 0.0]);
    assert_eq!(element.colors[0][3], 0.5);

    // The second color is extra data for another material.
    let tinted = stage.element(node, 3);
    assert_eq!(tinted.material, MaterialId::TWO_COLOR);
    assert_eq!(tinted.extras, [10, 20, 30, 0].repeat(3));

    // A slot that fades out hides its child.
    stage.scene.view_mut::<Spine>(node).unwrap().slots[3].alpha = 0.0;
    assert!(stage.frame());
    let elements = stage.renderer.recording().elements();
    assert_eq!(elements.filter(|element| element.node == hidden).count(), 0);
}

#[test]
fn only_the_draw_order_and_blend_modes_are_structure() {
    let mut stage = Stage::new();
    let node = skeleton(&mut stage);
    let other_page = page(&mut stage.scene);
    stage.frame();
    stage.scene.view_mut::<Spine>(node).unwrap().slots[0].page = other_page;
    assert!(!stage.frame());
    assert_eq!(stage.element(node, 0).texture, Some(other_page));

    let spine = stage.scene.view_mut::<Spine>(node).unwrap();
    spine.draw_order = vec![3, 0, 1, 2];
    assert!(stage.frame());
    assert_eq!(stage.renderer.recording().order()[0], (node, 3));
    stage.scene.view_mut::<Spine>(node).unwrap().slots[0].blend = BlendMode::Multiply;
    assert!(stage.frame());
    assert_eq!(stage.element(node, 0).blend, BlendMode::Multiply);
}

#[test]
fn physics_see_the_position_of_the_same_frame() {
    let mut stage = Stage::new();
    let parent = stage.container();
    let page = page(&mut stage.scene);
    let node = stage.add_to(
        parent,
        Spine {
            slots: vec![slot(0.0, page)],
            draw_order: vec![0],
            physics: true,
            ..Spine::default()
        },
    );
    stage.frame();
    stage.move_to(parent, 5.0, 0.0);
    assert!(!stage.frame());
    // 5 from the node and 5 from the pose.
    assert_eq!(stage.element(node, 0).positions[0], [10.0, 0.0]);

    // Bounds and hits read what was computed last.
    let bounds = stage.scene.local_bounds(node).unwrap();
    assert_eq!(bounds.left(), 5.0);
    let hit = stage.scene.view_contains(node, Point::new(6.0, 1.0));
    assert!(hit.unwrap());
}
