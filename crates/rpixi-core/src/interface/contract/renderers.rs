use std::time::Duration;

use super::Stage;
use super::views::{Part, Puppet};
use crate::interface::testing::{FrameBuilder, RecordingRenderer, Step, Upload};
use crate::interface::{
    AlphaMode, BlendMode, CacheOptions, CaptureOptions, ElementDesc, ElementKey, GeometryRef,
    RenderError, RenderGroups, RenderOptions, RenderTarget, Renderer, SectionKind, Texture,
    TextureDescriptor, TextureFrame, TextureId, TextureLibrary, TextureRegion,
};
use crate::math::Matrix;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const REGION: TextureRegion = TextureRegion {
    mip_level: 0,
    layer: 0,
    x: 1,
    y: 0,
    width: 1,
    height: 2,
};

fn draw(stage: &mut Stage, renderer: &mut RecordingRenderer) -> Result<(), RenderError> {
    let mut frame = stage.scene.render_frame().unwrap();
    renderer.render(&mut frame, &RenderOptions::default())
}

fn textured_stage() -> (Stage, crate::interface::NodeId, TextureId) {
    let mut stage = Stage::new();
    let descriptor = TextureDescriptor::new(2, 2);
    let texture = stage
        .scene
        .textures
        .create(descriptor, vec![0; 16])
        .unwrap();
    let mut part = Part::new(0, 0.0);
    part.texture = Some(texture);
    let node = stage.add(Puppet::new("a", &Default::default(), &[part]));
    (stage, node, texture)
}

#[test]
fn several_renderers_can_draw_the_same_scene() {
    let (mut stage, node, texture) = textured_stage();
    let mut second = RecordingRenderer::new();
    stage.frame();
    draw(&mut stage, &mut second).unwrap();

    stage.scene.view_mut::<Puppet>(node).unwrap().parts[0].x = 1.0;
    let data = [7; 8];
    stage.scene.textures.write(texture, REGION, &data).unwrap();
    stage.frame();
    draw(&mut stage, &mut second).unwrap();
    for renderer in [&stage.renderer, &second] {
        assert_eq!(renderer.recording().changed_elements, 1);
        assert_eq!(
            renderer.recording().uploads,
            [Upload::Region(texture, REGION)]
        );
    }

    // One that misses a frame reads everything.
    for x in [2.0, 3.0] {
        stage.scene.view_mut::<Puppet>(node).unwrap().parts[0].x = x;
        stage.frame();
    }
    draw(&mut stage, &mut second).unwrap();
    assert_eq!(second.recording().full_reads.len(), 1);
}

#[test]
fn textures_inside_of_groups_can_be_uploaded_ahead() {
    let (mut stage, node, texture) = textured_stage();
    let hidden = stage.container();
    stage.scene.set_visible(hidden, false).unwrap();
    stage.scene.add_child(hidden, node).unwrap();
    stage.scene.set_render_group(node, true).unwrap();
    let preload = stage.scene.preload(hidden).unwrap();
    let mut frame = preload.frame(&mut stage.scene.textures);
    stage.renderer.upload(&mut frame).unwrap();
    let uploads = &stage.renderer.recording().uploads;
    assert_eq!(uploads[..], [Upload::Texture(texture)]);
}

#[test]
fn another_alpha_mode_uploads_the_texture_again() {
    let (mut stage, _, texture) = textured_stage();
    stage.frame();
    for (mode, uploads) in [
        (AlphaMode::Premultiplied, &[Upload::Texture(texture)][..]),
        (AlphaMode::Premultiplied, &[]),
        (AlphaMode::Straight, &[Upload::Texture(texture)]),
    ] {
        stage.scene.textures.set_alpha_mode(texture, mode).unwrap();
        stage.frame();
        assert_eq!(stage.renderer.recording().uploads, uploads);
    }
}

#[test]
fn a_new_renderer_continues_after_the_device_was_lost() {
    let (mut stage, _, texture) = textured_stage();
    stage.frame();
    stage
        .scene
        .textures
        .write(texture, REGION, &[7; 8])
        .unwrap();
    stage.renderer.lose("unplugged");
    stage.update();
    let mut old = std::mem::take(&mut stage.renderer);
    assert_eq!(
        draw(&mut stage, &mut old),
        Err(RenderError::Lost("unplugged".into()))
    );

    let mut new = RecordingRenderer::new();
    draw(&mut stage, &mut new).unwrap();
    assert_eq!(new.recording().uploads, [Upload::Texture(texture)]);
    assert_eq!(new.recording().elements().count(), 1);
}

#[test]
fn unloading_and_destroying_textures_frees_them() {
    let (mut stage, _, texture) = textured_stage();
    stage.frame();
    assert_eq!(stage.renderer.live_textures(), 1);

    stage.scene.textures.unload(texture).unwrap();
    stage.frame();
    let recording = stage.renderer.recording();
    assert_eq!(recording.released, [texture]);
    assert_eq!(recording.uploads, [Upload::Texture(texture)]);
    assert_eq!(stage.renderer.live_textures(), 1);

    assert!(stage.scene.textures.destroy(texture));
    stage.frame();
    assert_eq!(stage.renderer.live_textures(), 0);
    assert_eq!(stage.renderer.recording().skipped_elements, 1);
}

#[test]
fn capturing_reports_what_went_wrong() {
    let mut builder = FrameBuilder::new();
    let node = builder.node();
    let geometry = GeometryRef::Quad {
        rect: Rectangle::new(0.0, 0.0, 1.0, 1.0),
        uvs: super::views::UVS,
    };
    let errors = builder.write(builder.root(), |writer| {
        writer.begin_node(node);
        writer.element(&ElementDesc::new(ElementKey(0), geometry))
    });
    assert_eq!(errors, []);

    let mut renderer = RecordingRenderer::new();
    let mut options = CaptureOptions {
        width: 2,
        height: 1,
        clear: [1.0, 0.0, 0.0, 0.5],
        transform: None,
        antialias: false,
        timeout: Duration::from_secs(1),
    };
    let mut capture = |renderer: &mut RecordingRenderer, options: &CaptureOptions| {
        let future = renderer.capture(&mut builder.frame(), options);
        super::paper::block_on(future)
    };
    let image = capture(&mut renderer, &options).unwrap();
    assert_eq!(image.pixels, [255, 0, 0, 128, 255, 0, 0, 128]);
    options.clear = [1.0, 0.0, 0.0, 0.0];
    let image = capture(&mut renderer, &options).unwrap();
    assert_eq!(image.pixels, [0; 8]);

    options.width = 1 << 20;
    assert!(matches!(
        capture(&mut renderer, &options),
        Err(RenderError::Size { .. })
    ));
    options.width = 2;
    options.timeout = Duration::ZERO;
    assert_eq!(
        capture(&mut renderer, &options),
        Err(RenderError::Timeout(Duration::ZERO))
    );
    renderer.destroy();
    renderer.destroy();
    assert_eq!(
        capture(&mut renderer, &options),
        Err(RenderError::Destroyed)
    );
}

#[test]
fn a_capture_does_not_hold_up_the_renderer() {
    let (mut stage, node, _) = textured_stage();
    stage.frame();
    let options = CaptureOptions {
        width: 1,
        height: 1,
        clear: [0.0; 4],
        transform: None,
        antialias: false,
        timeout: Duration::from_secs(1),
    };
    let start = |stage: &mut Stage| {
        let mut frame = stage.scene.render_frame().unwrap();
        stage.renderer.capture(&mut frame, &options)
    };

    let first = start(&mut stage);
    stage.scene.view_mut::<Puppet>(node).unwrap().parts[0].x = 1.0;
    stage.frame();
    assert_eq!(stage.renderer.recording().changed_elements, 1);
    let second = start(&mut stage);
    for image in [second, first] {
        assert_eq!(super::paper::block_on(image).unwrap().pixels, [0; 4]);
    }

    let waiting = start(&mut stage);
    stage.renderer.lose("unplugged");
    assert_eq!(
        super::paper::block_on(waiting),
        Err(RenderError::Lost("unplugged".into()))
    );

    stage.renderer = RecordingRenderer::new();
    let waiting = start(&mut stage);
    stage.renderer.destroy();
    let dropped = {
        stage.renderer = RecordingRenderer::new();
        start(&mut stage)
    };
    stage.renderer = RecordingRenderer::new();
    for image in [waiting, dropped] {
        assert_eq!(super::paper::block_on(image), Err(RenderError::Destroyed));
    }
}

#[test]
fn rendering_an_attachment_set_checks_its_current_sources() {
    use crate::interface::{AttachmentSet, ColorAttachment, DepthStencilAttachment, TextureFormat};
    let (mut stage, _, pixels) = textured_stage();
    let library = &mut stage.scene.textures;
    let depth = library
        .create_target(TextureDescriptor {
            format: TextureFormat::Depth24PlusStencil8,
            ..TextureDescriptor::new(4, 4)
        })
        .unwrap();
    let id = library.create_attachment_set(AttachmentSet::default());
    let options = RenderOptions {
        target: RenderTarget::attachments(id),
        ..RenderOptions::default()
    };
    stage.update();
    let mut frame = stage.scene.render_frame().unwrap();
    let wrong = RenderOptions {
        target: RenderTarget::texture(depth),
        ..RenderOptions::default()
    };
    assert_eq!(
        stage.renderer.render(&mut frame, &wrong),
        Err(RenderError::Target(depth))
    );
    let render = |stage: &mut Stage| {
        let mut frame = stage.scene.render_frame().unwrap();
        stage.renderer.render(&mut frame, &options)
    };
    assert!(matches!(
        render(&mut stage),
        Err(RenderError::Attachment(_))
    ));
    stage
        .scene
        .textures
        .attachment_set_mut(id)
        .unwrap()
        .depth_stencil = Some(DepthStencilAttachment::new(depth));
    render(&mut stage).unwrap();
    stage
        .scene
        .textures
        .attachment_set_mut(id)
        .unwrap()
        .colors
        .push(ColorAttachment::new(pixels));
    assert!(matches!(
        render(&mut stage),
        Err(RenderError::Attachment(_))
    ));
    stage
        .scene
        .textures
        .attachment_set_mut(id)
        .unwrap()
        .colors
        .clear();
    stage.scene.textures.destroy(depth);
    assert!(matches!(
        render(&mut stage),
        Err(RenderError::Attachment(_))
    ));
}

#[test]
fn only_targets_can_be_drawn_into() {
    let (mut stage, node, texture) = textured_stage();
    let descriptor = TextureDescriptor::new(4, 4);
    let target = stage.scene.textures.create_target(descriptor).unwrap();
    stage.update();
    let mut render = |id| {
        let options = RenderOptions {
            target: RenderTarget::texture(id),
            clear: None,
            transform: Some(Matrix::new(2.0, 0.0, 0.0, 2.0, 0.0, 0.0)),
        };
        let mut frame = stage.scene.render_frame().unwrap();
        stage.renderer.render(&mut frame, &options)
    };
    assert_eq!(render(target), Ok(()));
    assert_eq!(render(texture), Err(RenderError::Target(texture)));
    assert_eq!(render(target), Ok(()));
    assert_eq!(stage.element(node, 0).positions[2], [20.0, 20.0]);
}

#[test]
fn a_transform_for_drawing_replaces_that_of_the_root() {
    let mut stage = Stage::new();
    let part = [Part::new(0, 0.0)];
    let puppet = || Puppet::new("", &Default::default(), &part);
    let direct = stage.add(puppet());
    let group = stage.container();
    stage.scene.set_render_group(group, true).unwrap();
    let grouped = stage.add_to(group, puppet());
    let cached = stage.add_to(group, puppet());
    let options = Some(CacheOptions::default());
    stage.scene.set_cache(cached, options).unwrap();
    let inside = stage.add_to(cached, puppet());
    stage.scene.set_render_group(inside, true).unwrap();
    stage.move_to(group, 10.0, 0.0);
    stage.move_to(cached, 5.0, 0.0);
    stage.move_to(inside, 1.0, 0.0);

    let mut draw = |root: Matrix, transform| {
        stage.scene.set_transform(stage.root, root).unwrap();
        assert!(stage.update().errors.is_empty());
        let mut frame = stage.scene.render_frame().unwrap();
        // A new renderer draws the cached texture again.
        let mut renderer = RecordingRenderer::new();
        let options = RenderOptions {
            transform,
            ..RenderOptions::default()
        };
        renderer.render(&mut frame, &options).unwrap();
        let recording = renderer.recording();
        let left = |node| {
            let mut elements = recording.elements();
            elements
                .find(|element| element.node == node)
                .unwrap()
                .positions[0][0]
        };
        let texture = recording.steps.iter().find_map(|step| match step {
            Step::Cache { transform, .. } => Some(transform.tx),
            _ => None,
        });
        let nodes = [direct, grouped, cached, inside].map(left);
        (nodes, texture.unwrap())
    };
    let to_x = |x| Matrix::new(1.0, 0.0, 0.0, 1.0, x, 0.0);
    let moved = to_x(100.0);
    assert_eq!(draw(moved, None), ([100.0, 110.0, 0.0, 1.0], 115.0));
    let replaced = ([-3.0, 7.0, 0.0, 1.0], 12.0);
    assert_eq!(draw(moved, Some(to_x(-3.0))), replaced);
    // Even if the root alone would show nothing.
    let nothing = Matrix::new(0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    assert_eq!(draw(nothing, Some(to_x(-3.0))), replaced);
}

#[test]
fn isolated_sections_only_replace_the_alpha_of_their_own_node() {
    let mut builder = FrameBuilder::new();
    let mut node = |alpha| crate::interface::NodeState {
        alpha,
        ..builder.node()
    };
    let (own, inner) = (node(0.5), node(0.25));
    let rect = Rectangle::new(0.0, 0.0, 1.0, 1.0);
    let geometry = GeometryRef::Quad {
        rect,
        uvs: [[0.0; 2]; 4],
    };
    let desc = |key| ElementDesc::new(ElementKey(key), geometry);
    let errors = builder.write(builder.root(), |writer| {
        writer.begin_node(own);
        writer.element(&desc(0))?;
        writer.begin_section(SectionKind::Isolated {
            blend: BlendMode::Normal,
        })?;
        writer.element(&desc(1))?;
        writer.begin_node(inner);
        writer.element(&desc(2))?;
        writer.end_node();
        writer.end_section()?;
        writer.element(&desc(3))
    });
    assert_eq!(errors, []);

    // The alpha of a cached group applies to its texture instead.
    for (cache, expected, composited) in [
        (None, [0.25, 1.0, 0.125, 0.25], 0.25),
        (Some(CacheOptions::default()), [0.5, 1.0, 0.25, 0.5], 0.5),
    ] {
        let root = builder.root();
        let root = builder.groups.get_mut(root).unwrap();
        root.alpha = 0.5;
        root.cache = cache;
        let mut renderer = RecordingRenderer::new();
        let mut frame = builder.frame();
        renderer
            .render(&mut frame, &RenderOptions::default())
            .unwrap();
        let recording = renderer.recording();
        let alphas: Vec<f32> = recording
            .elements()
            .map(|element| element.colors[0][3])
            .collect();
        assert_eq!(alphas, expected);
        let ends = recording.steps.iter().filter_map(|step| match step {
            Step::EndSection { alpha } => Some(*alpha),
            _ => None,
        });
        assert_eq!(ends.collect::<Vec<_>>(), [composited]);
    }
}

#[test]
fn a_texture_is_a_target_with_its_frame() {
    let mut library = TextureLibrary::default();
    let id = library
        .create_target(TextureDescriptor::new(64, 64))
        .unwrap();
    let texture = Texture::from(id);
    assert_eq!(RenderTarget::from(&texture), RenderTarget::texture(id));
    let part = Rectangle::new(0.0, 0.0, 20.0, 10.0);
    texture.set_frame(TextureFrame {
        frame: Some(part),
        ..TextureFrame::default()
    });
    let target = RenderTarget::from(&texture);
    assert!(matches!(target, RenderTarget::Texture { frame, .. } if frame == Some(part)));
    // What a target was made of can change later.
    texture.set_frame(TextureFrame::default());
    assert!(matches!(target, RenderTarget::Texture { frame, .. } if frame == Some(part)));
}

#[test]
fn every_owner_of_ids_has_its_own_number() {
    let mut library = TextureLibrary::default();
    let (id, watch) = (library.id(), library.watch());
    library.create_target(TextureDescriptor::new(1, 1)).unwrap();
    assert_eq!(library.id(), id);
    assert_ne!(TextureLibrary::default().id(), id);
    // What replaces it is another one, and the number moves with the textures.
    let moved = std::mem::take(&mut library);
    assert_eq!((moved.id(), moved.len()), (id, 1));
    assert_ne!(library.id(), id);
    assert_eq!(watch.upgrade().as_deref(), Some(&id));
    drop(moved);
    assert_eq!(watch.upgrade(), None);

    let mut groups = RenderGroups::default();
    let (id, watch) = (groups.id(), groups.watch());
    assert_ne!(RenderGroups::default().id(), id);
    let moved = std::mem::take(&mut groups);
    assert_eq!(moved.id(), id);
    assert_ne!(groups.id(), id);
    assert!(watch.upgrade().is_some());
    drop(moved);
    assert!(watch.upgrade().is_none());
}

#[test]
fn one_renderer_can_draw_several_scenes_in_turn() {
    let (mut first, node, texture) = textured_stage();
    let (mut second, other_node, other_texture) = textured_stage();
    // The ids say nothing about which scene they belong to.
    assert_eq!((node, texture), (other_node, other_texture));
    for stage in [&mut first, &mut second] {
        let options = Some(CacheOptions::default());
        stage.scene.set_cache(stage.root, options).unwrap();
        stage.update();
    }

    let mut renderer = RecordingRenderer::new();
    for turn in 0..3 {
        for stage in [&mut first, &mut second] {
            draw(stage, &mut renderer).unwrap();
            let recording = renderer.recording();
            let news = usize::from(turn == 0);
            assert_eq!(recording.uploads.len(), news);
            assert_eq!(recording.full_reads.len(), news);
            assert_eq!(recording.elements().count(), news);
            assert_eq!(recording.released, []);
        }
    }
    assert_eq!(renderer.live_textures(), 2);

    // Changes and losses of one leave the other alone.
    assert!(first.scene.textures.destroy(texture));
    first.update();
    draw(&mut first, &mut renderer).unwrap();
    assert_eq!(renderer.recording().released, [texture]);
    draw(&mut second, &mut renderer).unwrap();
    assert_eq!(renderer.recording().uploads, []);
    assert_eq!(renderer.live_textures(), 1);
    drop(second);
    draw(&mut first, &mut renderer).unwrap();
    assert_eq!(renderer.live_textures(), 0);
}
