//! The acceptance test of M1: scene and renderer only do again what has to be done again, on each backend.

use rpixi::app::App;
use rpixi_core::interface::{
    BlendMode, CaptureOptions, NodeId, NodeKind, RenderGroupId, RenderOptions, RenderTarget,
    Texture, TextureDescriptor, TextureFrame, TextureId,
};
use rpixi_core::scene::{RenderLayer, Scene, Sprite};
use rpixi_core::shapes::Rectangle;
use rpixi_render::wgpu::Backends;

use crate::drawing::{TIMEOUT, on_all_backends, options};

const SIZE: u32 = 48;
/// More than one batch can use.
const TEXTURES: u8 = 20;

struct World {
    app: App,
    target: TextureId,
    textures: Vec<TextureId>,
    /// In the render group of the stage, each with a texture of its own. One is in a layer, and one adds its colors.
    sprites: Vec<NodeId>,
    /// A render group with sprites of its own.
    group: NodeId,
}

/// What a frame did.
#[derive(Debug, PartialEq, Eq)]
struct Work {
    rebuilt_groups: Vec<RenderGroupId>,
    updated_views: Vec<NodeId>,
    texture_uploads: u32,
    buffer_uploads: u32,
}

const NOTHING: Work = Work {
    rebuilt_groups: Vec::new(),
    updated_views: Vec::new(),
    texture_uploads: 0,
    buffer_uploads: 0,
};

/// Two by two pixels.
fn pixels(index: u8) -> Vec<u8> {
    let color = |shift: u8| [index * 12, 255 - index * 12, shift * 60, 255];
    (0..4).flat_map(color).collect()
}

fn place(scene: &mut Scene, node: NodeId, index: usize) {
    let (x, y) = ((index % 10) as f32, (index / 10) as f32);
    let position = (1.0 + x * 4.5, 1.0 + y * 4.0);
    scene.set_position(node, position).unwrap();
}

impl World {
    async fn new(backends: Backends) -> Self {
        let mut app = App::open(options(backends)).await.unwrap();
        let cx = app.context();
        let (scene, stage) = (cx.scene, cx.app.stage());
        let descriptor = TextureDescriptor::new(SIZE, SIZE);
        let target = scene.textures.create_target(descriptor).unwrap();
        let descriptor = TextureDescriptor::new(2, 2);
        let textures: Vec<_> = (0..TEXTURES)
            .map(|index| scene.textures.create(descriptor.clone(), pixels(index)))
            .map(Result::unwrap)
            .collect();
        let mut add = |parent, index: usize| {
            let sprite = scene.create(Sprite::new(textures[index % textures.len()]));
            scene.add_child(parent, sprite).unwrap();
            place(scene, sprite, index);
            sprite
        };
        let sprites: Vec<_> = (0..40).map(|index| add(stage, index)).collect();
        let group = scene.create(NodeKind::Container);
        scene.add_child(stage, group).unwrap();
        scene.set_render_group(group, true).unwrap();
        scene.set_position(group, (0.0, 24.0)).unwrap();
        let mut world = Self {
            app,
            target,
            textures,
            sprites,
            group,
        };
        for index in 0..10 {
            world.add_to_group(index);
        }
        let (in_layer, glowing) = (world.sprites[3], world.sprites[30]);
        let scene = world.scene();
        let layer = scene.create(RenderLayer::new());
        scene.add_child(stage, layer).unwrap();
        scene.attach_to_layer(layer, in_layer).unwrap();
        world.scene().set_blend(glowing, BlendMode::Add).unwrap();
        world
    }

    fn scene(&mut self) -> &mut Scene {
        self.app.context().scene
    }

    fn add_to_group(&mut self, index: usize) {
        let (group, texture) = (self.group, self.textures[index]);
        let scene = self.scene();
        let sprite = scene.create(Sprite::new(texture));
        scene.add_child(group, sprite).unwrap();
        place(scene, sprite, index);
    }

    fn sprite(&mut self, index: usize) -> &mut Sprite {
        let sprite = self.sprites[index];
        self.scene().view_mut(sprite).unwrap()
    }

    fn group_id(&mut self) -> RenderGroupId {
        let group = self.group;
        self.scene().render_group(group).unwrap()
    }

    fn draw_calls(&mut self) -> u32 {
        self.app.context().app.wgpu().unwrap().stats().draw_calls
    }

    fn draw(&mut self) -> Work {
        let options = RenderOptions {
            target: RenderTarget::texture(self.target),
            ..RenderOptions::default()
        };
        let mut cx = self.app.context();
        cx.render(cx.app.stage(), &options).unwrap();
        let report = cx.app.take_report();
        assert!(report.errors.is_empty(), "{report:?}");
        let renderer = cx.app.wgpu().unwrap();
        assert_eq!(renderer.gpu().take_errors(), [""; 0]);
        let stats = renderer.stats();
        assert!(stats.uploaded_bytes < 1024 || !report.rebuilt_groups.is_empty());
        Work {
            rebuilt_groups: report.rebuilt_groups,
            updated_views: report.updated_views,
            texture_uploads: stats.texture_uploads,
            buffer_uploads: stats.buffer_uploads,
        }
    }

    async fn picture(&mut self) -> Vec<u8> {
        let options = CaptureOptions {
            width: SIZE,
            height: SIZE,
            clear: [0.0, 0.0, 0.0, 1.0],
            transform: None,
            antialias: false,
            timeout: TIMEOUT,
        };
        let mut cx = self.app.context();
        let image = cx.capture(cx.app.stage(), 1.0, &options);
        image.await.unwrap().pixels
    }
}

type Change = (&'static str, fn(&mut World), fn(&mut World) -> Work);

const CHANGES: [Change; 9] = [
    ("nothing", |_| {}, |_| NOTHING),
    (
        "a sprite moves",
        |world| {
            let sprite = world.sprites[7];
            world.scene().set_position(sprite, (30.0, 40.0)).unwrap();
        },
        |_| Work {
            buffer_uploads: 1,
            ..NOTHING
        },
    ),
    (
        "a sprite in a layer gets another color",
        |world| {
            let sprite = world.sprites[3];
            world.scene().set_tint(sprite, [255, 0, 128]).unwrap();
            world.scene().set_alpha(sprite, 0.5).unwrap();
        },
        |_| Work {
            buffer_uploads: 1,
            ..NOTHING
        },
    ),
    (
        "a render group moves",
        |world| {
            let group = world.group;
            world.scene().set_position(group, (2.0, 25.0)).unwrap();
        },
        |_| Work {
            buffer_uploads: 1,
            ..NOTHING
        },
    ),
    (
        "a sprite shows another part of its texture",
        |world| {
            let frame = TextureFrame {
                frame: Some(Rectangle::new(1.0, 0.0, 1.0, 2.0)),
                ..TextureFrame::default()
            };
            let texture = Texture::new(world.textures[8], frame);
            world.sprite(8).set_texture(texture);
        },
        |world| Work {
            updated_views: vec![world.sprites[8]],
            buffer_uploads: 1,
            ..NOTHING
        },
    ),
    (
        "a texture gets new pixels",
        |world| {
            let texture = world.textures[2];
            let textures = &mut world.scene().textures;
            textures.replace(texture, 2, 2, pixels(18)).unwrap();
        },
        |_| Work {
            texture_uploads: 1,
            ..NOTHING
        },
    ),
    (
        "a render group gets a child",
        |world| world.add_to_group(15),
        |world| Work {
            rebuilt_groups: vec![world.group_id()],
            buffer_uploads: 2,
            ..NOTHING
        },
    ),
    (
        "a child of a render group is hidden",
        |world| {
            let group = world.group;
            let child = world.scene().child_at(group, 4).unwrap();
            world.scene().set_visible(child, false).unwrap();
        },
        |world| Work {
            rebuilt_groups: vec![world.group_id()],
            buffer_uploads: 2,
            ..NOTHING
        },
    ),
    ("nothing again", |_| {}, |_| NOTHING),
];

async fn only_changes_cost_anything(backends: Backends) {
    let mut world = World::new(backends).await;
    let first = world.draw();
    assert_eq!(first.rebuilt_groups.len(), 2);
    assert_eq!(first.texture_uploads, u32::from(TEXTURES));
    let draw_calls = world.draw_calls();
    let mut pictures = vec![world.picture().await];

    for (count, (name, change, expected)) in CHANGES.iter().enumerate() {
        change(&mut world);
        assert_eq!(world.draw(), expected(&mut world), "{name}");
        assert_eq!(world.draw_calls(), draw_calls, "{name}");

        // What was not done again would be missing now.
        let picture = world.picture().await;
        let mut fresh = World::new(backends).await;
        for (_, change, _) in &CHANGES[..=count] {
            change(&mut fresh);
        }
        assert!(picture == fresh.picture().await, "{name}");
        let is_new = !pictures.contains(&picture);
        assert_eq!(is_new, !name.starts_with("nothing"), "{name}");
        pictures.push(picture);
    }
}

on_all_backends!(only_changes_cost_anything);
