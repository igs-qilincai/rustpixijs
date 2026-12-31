//! One renderer for several texture libraries and tables of groups, whose ids say nothing about where they belong.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::testing::FrameBuilder;
use rpixi_core::interface::{
    CacheOptions, RenderFrame, RenderGroup, RenderGroupId, RenderGroups, Renderer,
    TextureDescriptor, TextureId,
};
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;

struct Scene {
    builder: FrameBuilder,
    group: RenderGroupId,
    image: TextureId,
    target: TextureId,
}

/// A group that is kept as a texture and shows `color`, an image of that color, and a target that is still empty.
fn scene(color: [u8; 4]) -> Scene {
    let mut builder = FrameBuilder::new();
    let image = texture(&mut builder.textures, 1, &[color]);
    let descriptor = TextureDescriptor {
        style: NEAREST,
        ..TextureDescriptor::new(1, 1)
    };
    let target = builder.textures.create_target(descriptor).unwrap();
    let group = builder.groups.insert(RenderGroup {
        cache: Some(CacheOptions::default()),
        bounds: Bounds::new(0.0, 0.0, 1.0, 1.0),
        ..RenderGroup::default()
    });
    let nodes = [(); 2].map(|()| builder.node());
    let solid = colored(
        0,
        [0.0, 0.0, 1.0, 1.0],
        color.map(|channel| f32::from(channel) / 255.0),
    );
    let errors = builder.write(group, |writer| draw(writer, nodes[0], &[solid]));
    assert_eq!(errors, []);
    let root = builder.root();
    let errors = builder.write(root, |writer| {
        writer.begin_node(nodes[1]);
        writer.group(group);
        writer.element(&sprite(0, [1.0, 0.0, 1.0, 1.0], image))?;
        writer.element(&sprite(1, [2.0, 0.0, 1.0, 1.0], target))
    });
    assert_eq!(errors, []);
    Scene {
        builder,
        group,
        image,
        target,
    }
}

async fn show(stage: &mut Stage, scene: &mut Scene, expected: &str) {
    std::mem::swap(&mut stage.builder, &mut scene.builder);
    let shown = rows(&stage.capture(3, 1).await);
    std::mem::swap(&mut stage.builder, &mut scene.builder);
    assert_eq!(shown, [expected]);
}

/// Draws only the group into the target.
fn draw_target(stage: &mut Stage, scene: &mut Scene) {
    let mut frame = RenderFrame {
        root: scene.group,
        ..scene.builder.frame()
    };
    let options = rpixi_core::interface::RenderOptions {
        target: target(scene.target),
        ..Default::default()
    };
    stage.renderer.render(&mut frame, &options).unwrap();
}

async fn scenes_can_take_turns(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let (mut red, mut green) = (scene(RED), scene(GREEN));
    assert_eq!((red.group, red.target), (green.group, green.target));
    show(&mut stage, &mut red, "RR.").await;
    show(&mut stage, &mut green, "GG.").await;
    draw_target(&mut stage, &mut red);
    show(&mut stage, &mut green, "GG.").await;
    show(&mut stage, &mut red, "RRR").await;
    draw_target(&mut stage, &mut green);
    // The content of a target cannot come back once it is lost.
    show(&mut stage, &mut red, "RRR").await;
    show(&mut stage, &mut green, "GGG").await;

    let live = stage.renderer.stats().live_textures;
    let buffers = stage.renderer.stats().live_buffers;
    for _ in 0..3 {
        for (scene, expected) in [(&mut red, "RRR"), (&mut green, "GGG")] {
            show(&mut stage, scene, expected).await;
            let stats = stage.renderer.stats();
            assert_eq!((stats.texture_uploads, stats.uploaded_bytes), (0, 0));
            assert_eq!(stats.passes, 1, "the group is drawn again");
            assert_eq!(stats.live_textures, live);
        }
    }

    // Destroying a texture of one has nothing to do with the other.
    let image = red.image;
    assert!(red.builder.textures.destroy(image));
    show(&mut stage, &mut red, "R.R").await;
    show(&mut stage, &mut green, "GGG").await;
    assert_eq!(stage.renderer.stats().texture_uploads, 0);
    // At least the target and the group go with the scene.
    drop(red);
    show(&mut stage, &mut green, "GGG").await;
    let stats = stage.renderer.stats();
    assert!(stats.live_textures <= live - 3, "{live}: {stats:?}");
    assert!(stats.live_buffers < buffers);
    assert_eq!((stats.texture_uploads, stats.uploaded_bytes), (0, 0));
}

/// Mixing the groups of one with the textures of another is unusual, but works.
async fn libraries_and_groups_are_independent(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let (mut red, mut green) = (scene(RED), scene(GREEN));
    for _ in 0..2 {
        show(&mut stage, &mut red, "RR.").await;
        show(&mut stage, &mut green, "GG.").await;
        std::mem::swap(&mut red.builder.textures, &mut green.builder.textures);
        show(&mut stage, &mut red, "RG.").await;
        show(&mut stage, &mut green, "GR.").await;
        std::mem::swap(&mut red.builder.textures, &mut green.builder.textures);
    }
    assert_eq!(stage.renderer.stats().texture_uploads, 0);
}

/// Preparing something makes a table of groups that only exists for that long.
async fn uploads_leave_the_scene_alone(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let mut red = scene(RED);
    // Only the first one draws the group.
    show(&mut stage, &mut red, "RR.").await;
    show(&mut stage, &mut red, "RR.").await;
    let mut groups = RenderGroups::default();
    let root = groups.insert(RenderGroup::default());
    let mut frame = RenderFrame {
        root,
        groups: &groups,
        ..red.builder.frame()
    };
    stage.renderer.upload(&mut frame).unwrap();
    drop(groups);
    show(&mut stage, &mut red, "RR.").await;
    let stats = stage.renderer.stats();
    assert_eq!((stats.passes, stats.uploaded_bytes), (1, 0));
}

async fn textures_from_elsewhere_belong_to_one_library(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let (mut red, mut green) = (scene(RED), scene(GREEN));
    let external = |stage: &Stage, color: [u8; 4]| {
        let gpu = stage.renderer.gpu();
        let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let layout = wgpu::TexelCopyBufferLayout {
            bytes_per_row: Some(4),
            ..Default::default()
        };
        let size = wgpu::Extent3d::default();
        gpu.queue()
            .write_texture(texture.as_image_copy(), &color, layout, size);
        texture
    };
    for (scene, color) in [(&red, BLUE), (&green, WHITE)] {
        let texture = external(&stage, color);
        let library = &scene.builder.textures;
        stage.renderer.bind_texture(library, scene.target, texture);
    }
    show(&mut stage, &mut red, "RRB").await;
    show(&mut stage, &mut green, "GGW").await;
    let library = &red.builder.textures;
    let removed = stage.renderer.unbind_texture(library, red.target);
    assert!(removed.is_some());
    show(&mut stage, &mut green, "GGW").await;
    show(&mut stage, &mut red, "RR.").await;
}

on_all_backends!(
    scenes_can_take_turns,
    libraries_and_groups_are_independent,
    uploads_leave_the_scene_alone,
    textures_from_elsewhere_belong_to_one_library,
);
