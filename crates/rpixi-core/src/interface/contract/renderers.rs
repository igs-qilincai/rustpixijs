use std::time::Duration;

use super::Stage;
use super::views::{Part, Puppet};
use crate::interface::testing::{FrameBuilder, RecordingRenderer, Upload};
use crate::interface::{
    CaptureOptions, ElementDesc, ElementKey, GeometryRef, RenderError, RenderOptions, RenderTarget,
    Renderer, TextureDescriptor, TextureId, TextureRegion,
};
use crate::math::Matrix;
use crate::shapes::Rectangle;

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
        transform: Matrix::IDENTITY,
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
fn only_targets_can_be_drawn_into() {
    let (mut stage, node, texture) = textured_stage();
    let descriptor = TextureDescriptor::new(4, 4);
    let target = stage.scene.textures.create_target(descriptor).unwrap();
    stage.update();
    let mut render = |id| {
        let options = RenderOptions {
            target: RenderTarget::Texture {
                id,
                mip_level: 0,
                layer: 0,
            },
            clear: None,
            transform: Matrix::new(2.0, 0.0, 0.0, 2.0, 0.0, 0.0),
        };
        let mut frame = stage.scene.render_frame().unwrap();
        stage.renderer.render(&mut frame, &options)
    };
    assert_eq!(render(target), Ok(()));
    assert_eq!(render(texture), Err(RenderError::Target(texture)));
    assert_eq!(render(target), Ok(()));
    assert_eq!(stage.element(node, 0).positions[2], [20.0, 20.0]);
}
