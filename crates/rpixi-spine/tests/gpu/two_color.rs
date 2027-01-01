//! The material for two-color tinting.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, ElementColor, ElementDesc, ElementKey, EmitContext, GeometryRef, MaterialId, NodeId,
    Structure, TextureId, UpdateContext, ValidateContext, View,
};
use rpixi_core::shapes::Rectangle;
use rpixi_render::wgpu::Backends;
use rpixi_spine::{Spine, SpineData};

use crate::common::{SKELETON, atlas};
use crate::{Stage, on_all_backends};

/// A texture in its own size.
struct Image {
    texture: TextureId,
    size: [f32; 2],
    light: [f32; 4],
    dark: Option<[u8; 3]>,
}

impl View for Image {
    fn bounds(&self) -> Bounds {
        Bounds::new(0.0, 0.0, self.size[0], self.size[1])
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Changed
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        let [width, height] = self.size;
        let geometry = GeometryRef::Quad {
            rect: Rectangle::new(0.0, 0.0, width, height),
            uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        };
        let [red, green, blue] = self.dark.unwrap_or_default();
        let extras = [red, green, blue, 255].repeat(4);
        ctx.element(&ElementDesc {
            texture: Some(self.texture),
            color: ElementColor::Uniform(self.light),
            blend: BlendMode::Normal,
            material: match self.dark {
                Some(_) => MaterialId::TWO_COLOR,
                None => MaterialId::DEFAULT,
            },
            extras: if self.dark.is_some() { &extras } else { &[] },
            ..ElementDesc::new(ElementKey(0), geometry)
        });
    }

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}
}

const TEXELS: [[u8; 4]; 6] = [
    [255, 255, 255, 255],
    [0, 0, 0, 255],
    [128, 64, 192, 255],
    [255, 128, 0, 128],
    [0, 0, 0, 64],
    [255, 255, 255, 0],
];

fn add(stage: &mut Stage, light: [f32; 4], dark: Option<[u8; 3]>) -> NodeId {
    let texture = stage.texture(6, 1, &TEXELS);
    let size = [6.0, 1.0];
    let image = Image {
        texture,
        size,
        light,
        dark,
    };
    let node = stage.scene.create_view(image);
    stage
        .scene
        .add_child(stage.root, node)
        .expect("a container");
    node
}

/// What the formula of Spine gives for a texel, all premultiplied, from 0 to 255.
fn tinted(texel: [u8; 4], light: [f32; 4], dark: [u8; 3]) -> [f32; 4] {
    let [red, green, blue, alpha] = texel.map(|channel| f32::from(channel) / 255.0);
    let channel = |texel: f32, light: f32, dark: u8| {
        let dark = f32::from(dark) / 255.0;
        ((1.0 - texel) * dark + texel * light) * alpha * 255.0
    };
    [
        channel(red, light[0], dark[0]) * light[3],
        channel(green, light[1], dark[1]) * light[3],
        channel(blue, light[2], dark[2]) * light[3],
        alpha * light[3] * 255.0,
    ]
}

#[track_caller]
fn assert_near(actual: &[[f32; 4]], expected: &[[f32; 4]], tolerance: f32) {
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        let mut channels = actual.iter().zip(expected);
        assert!(
            channels.all(|(a, b)| (a - b).abs() <= tolerance),
            "pixel {index} is {actual:?} instead of {expected:?}"
        );
    }
}

async fn dark_texels_take_the_second_color(backend: Backends) {
    let lights = [
        [1.0, 1.0, 1.0, 1.0],
        [0.2, 0.6, 1.0, 1.0],
        [1.0, 0.4, 0.0, 0.5],
    ];
    for light in lights {
        for dark in [[0, 0, 0], [255, 0, 0], [32, 200, 96]] {
            let mut stage = Stage::new(backend).await;
            add(&mut stage, light, Some(dark));
            let expected = TEXELS.map(|texel| tinted(texel, light, dark));
            assert_near(&stage.capture(6, 1).await, &expected, 2.0);
        }
    }
}

async fn tint_and_alpha_of_the_node_apply(backend: Backends) {
    for is_group in [false, true] {
        let mut stage = Stage::new(backend).await;
        let node = add(&mut stage, [1.0; 4], Some([200, 100, 50]));
        let scene = &mut stage.scene;
        scene.set_tint(node, [51, 102, 255]).expect("a node");
        scene.set_alpha(node, 0.5).expect("a node");
        scene.set_render_group(node, is_group).expect("a node");
        // The tint leaves the second color alone, the alpha does not.
        let light = [0.2, 0.4, 1.0, 0.5];
        let expected = TEXELS.map(|texel| tinted(texel, light, [200, 100, 50]));
        assert_near(&stage.capture(6, 1).await, &expected, 2.0);
    }
}

/// Slots without a second color have black in its place.
async fn black_changes_nothing(backend: Backends) {
    let mut pictures = Vec::new();
    for dark in [None, Some([0; 3])] {
        let mut stage = Stage::new(backend).await;
        add(&mut stage, [0.3, 0.7, 0.9, 0.8], dark);
        pictures.push(stage.capture(6, 1).await);
    }
    assert_near(&pictures[0], &pictures[1], 0.0);
}

/// The one of the tests without a GPU, with its two colors, additive blending and clipping.
async fn a_skeleton_is_drawn(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let pages = vec![
        stage.texture(64, 64, &[[255; 4]; 64 * 64]),
        stage.texture(32, 32, &[[0, 0, 0, 255]; 32 * 32]),
    ];
    let atlas = atlas().with_textures(pages).expect("two pages");
    let data = SpineData::from_json(SKELETON, &atlas).expect("valid skeleton");
    let spine = stage.scene.create_view(Spine::new(&data));
    stage
        .scene
        .add_child(stage.root, spine)
        .expect("a container");
    stage
        .scene
        .set_position(spine, (8.0, 32.0))
        .expect("a node");
    let pixels = stage.capture(32, 40).await;
    let at = |x: usize, y: usize| [pixels[y * 32 + x]];
    // The arm, from 14, 0 to 22, 16.
    let half = 128.0 * 128.0 / 255.0;
    let arm = [half, half, 0.0, 128.0];
    assert_near(&at(14, 1), &[arm], 2.0);
    assert_near(&at(21, 15), &[arm], 2.0);
    assert_near(&at(13, 8), &[[0.0; 4]], 0.0);
    // The dark color of the clipped slot, from 4, 28 to 12, 36.
    for (x, y) in [(4, 28), (11, 35), (8, 32)] {
        assert_near(&at(x, y), &[[32.0, 64.0, 96.0, 255.0]], 2.0);
    }
    for (x, y) in [(3, 32), (12, 32), (8, 27), (8, 36)] {
        assert_near(&at(x, y), &[[0.0; 4]], 0.0);
    }
}

on_all_backends!(
    dark_texels_take_the_second_color,
    tint_and_alpha_of_the_node_apply,
    black_changes_nothing,
    a_skeleton_is_drawn,
);
