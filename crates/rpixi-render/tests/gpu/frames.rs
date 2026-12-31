//! Parts of textures as render targets.
//!
//! Ported from PixiJS v8.24.0 src/rendering/renderers/__tests__/RenderTargetSystem.test.ts. What is private there is
//! observed through pixels.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, CacheOptions, ElementKey, Filter, FilterProgram, Payload, RenderGroup,
    RenderOptions, RenderTarget, Renderer, ScaleMode, SectionKind, Texture, TextureDescriptor,
    TextureFrame, TextureId, TextureRegion,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::meshes::*;
use crate::shaders::Show;

const OPAQUE_BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

fn part_of(id: TextureId, frame: [f32; 4]) -> Texture {
    let [x, y, width, height] = frame;
    Texture::new(
        id,
        TextureFrame {
            frame: Some(Rectangle::new(x, y, width, height)),
            ..TextureFrame::default()
        },
    )
}

fn target_of(stage: &mut Stage, descriptor: TextureDescriptor) -> TextureId {
    stage.builder.textures.create_target(descriptor).unwrap()
}

fn render(stage: &mut Stage, target: RenderTarget, clear: Option<[f32; 4]>) {
    let options = RenderOptions {
        target,
        clear,
        transform: None,
    };
    let mut frame = stage.builder.frame();
    if let RenderTarget::Texture { id, .. } = target {
        frame.resolution = frame.textures.get(id).unwrap().descriptor().resolution;
    }
    stage.renderer.render(&mut frame, &options).unwrap();
}

/// The area whose pixels have a color: left, top, width and height.
async fn area_of(stage: &mut Stage, id: TextureId, color: [u8; 4]) -> [u32; 4] {
    let image = stage.read(id).await;
    let is_inside = |x, y| pixel(&image, x, y) == color;
    let places = (0..image.height).flat_map(|y| (0..image.width).map(move |x| (x, y)));
    let inside: Vec<_> = places.filter(|(x, y)| is_inside(*x, *y)).collect();
    let (left, top) = inside[0];
    let (right, bottom) = inside[inside.len() - 1];
    let area = [left, top, right - left + 1, bottom - top + 1];
    assert_eq!(inside.len() as u32, area[2] * area[3], "it has holes");
    area
}

fn fill(stage: &mut Stage, color: [f32; 4]) {
    let node = stage.builder.node();
    let everything = colored(0, [-999.0, -999.0, 9999.0, 9999.0], color);
    stage.write(|writer| draw(writer, node, &[everything]));
}

async fn textures_are_drawn_into_within_their_frame(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    fill(&mut stage, OPAQUE_RED);
    let id = target_of(&mut stage, TextureDescriptor::new(64, 64));
    let texture = part_of(id, [0.0, 0.0, 20.0, 10.0]);
    render(&mut stage, RenderTarget::from(&texture), Some([0.0; 4]));
    assert_eq!(area_of(&mut stage, id, RED).await, [0, 0, 20, 10]);

    // Something else in between does not matter.
    let other = target_of(&mut stage, TextureDescriptor::new(32, 32));
    render(&mut stage, RenderTarget::texture(other), Some([0.0; 4]));
    assert_eq!(area_of(&mut stage, other, RED).await, [0, 0, 32, 32]);
    render(&mut stage, RenderTarget::from(&texture), Some([0.0; 4]));
    assert_eq!(area_of(&mut stage, id, RED).await, [0, 0, 20, 10]);

    // The next frame of the texture counts, not that of the last call.
    let texture = part_of(id, [4.0, 8.0, 16.0, 12.0]);
    render(&mut stage, RenderTarget::from(&texture), Some([0.0; 4]));
    assert_eq!(area_of(&mut stage, id, RED).await, [4, 8, 16, 12]);

    // The whole texture is cleared, and without that everything around the frame stays.
    render(&mut stage, RenderTarget::from(&texture), Some(OPAQUE_BLUE));
    let shown = stage.read(id).await;
    assert_eq!(pixel(&shown, 0, 0), BLUE);
    assert_eq!(pixel(&shown, 63, 63), BLUE);
    fill(&mut stage, OPAQUE_GREEN);
    let texture = part_of(id, [60.0, 0.0, 8.0, 8.0]);
    render(&mut stage, RenderTarget::from(&texture), None);
    assert_eq!(area_of(&mut stage, id, GREEN).await, [60, 0, 4, 8]);
    assert_eq!(area_of(&mut stage, id, RED).await, [4, 8, 16, 12]);
    render(&mut stage, RenderTarget::texture(id), None);
    assert_eq!(area_of(&mut stage, id, GREEN).await, [0, 0, 64, 64]);
}

async fn frames_are_in_logical_units_of_the_first_level(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let one = colored(0, [1.0, 1.0, 1.0, 1.0], OPAQUE_RED);
    stage.write(|writer| draw(writer, node, &[one]));
    let sharp = TextureDescriptor {
        resolution: 2.0,
        ..TextureDescriptor::new(32, 32)
    };
    let id = target_of(&mut stage, sharp);
    let texture = part_of(id, [2.0, 3.0, 4.0, 4.0]);
    render(&mut stage, RenderTarget::from(&texture), None);
    assert_eq!(area_of(&mut stage, id, RED).await, [6, 8, 2, 2]);

    let levels = TextureDescriptor {
        mip_level_count: 3,
        ..TextureDescriptor::new(32, 16)
    };
    let id = target_of(&mut stage, levels);
    fill(&mut stage, OPAQUE_RED);
    for (mip_level, expected) in [(0, [8, 4, 6, 6]), (1, [4, 2, 3, 3]), (2, [2, 1, 2, 2])] {
        let target = RenderTarget::Texture {
            id,
            mip_level,
            layer: 0,
            frame: Some(Rectangle::new(8.0, 4.0, 6.0, 6.0)),
        };
        render(&mut stage, target, Some([0.0; 4]));
        let library = &stage.builder.textures;
        let region = TextureRegion {
            mip_level,
            width: 32 >> mip_level,
            height: 16 >> mip_level,
            ..TextureRegion::default()
        };
        let level = stage
            .renderer
            .read_texture(library, id, Some(region), TIMEOUT)
            .await
            .unwrap();
        let count = level.pixels.as_chunks::<4>().0.iter();
        let count = count.filter(|pixel| **pixel == RED).count() as u32;
        let [left, top, width, height] = expected;
        assert_eq!(count, width * height, "{mip_level}");
        assert_eq!(pixel(&level, left, top), RED);
        assert_eq!(pixel(&level, left + width - 1, top + height - 1), RED);
    }
}

/// Everything that depends on the size or place of the target looks the same in a part of a larger one.
async fn scenes_look_the_same_in_a_frame(backend: Backends) {
    for antialias in [false, true] {
        let mut stage = stage(backend).await;
        // Where the content is, the colors behind it are inverted.
        let inverted = "vec4f((texel.a - behind.rgb) * texel.a, texel.a)";
        let extensions = stage.renderer.extensions();
        extensions.add_filter(ID, Show::new(inverted));
        let filter = || Filter {
            blend_required: true,
            ..Filter::new(FilterProgram::Pipe {
                pipe: ID,
                parameters: Payload::new(0.0_f32),
            })
        };
        let cached = stage.builder.groups.insert(RenderGroup {
            cache: Some(CacheOptions {
                scale_mode: ScaleMode::Nearest,
                ..CacheOptions::default()
            }),
            bounds: Bounds::new(0.0, 0.0, 2.0, 2.0),
            transform: Matrix::new(1.0, 0.0, 0.0, 1.0, 5.0, 1.0),
            ..RenderGroup::default()
        });
        let node = stage.builder.node();
        stage.write_group(cached, |writer| {
            let corner = colored(0, [1.0, 0.0, 1.0, 1.0], OPAQUE_GREEN);
            draw(writer, node, &[corner])
        });
        let mesh = flat(
            &source(PLAIN),
            [0.0, 3.0, 2.0, 1.0],
            0.0,
            &[0.0, 0.0],
            OPAQUE_RED,
        );
        stage.write(|writer| {
            writer.begin_node(node);
            writer.element(&colored(0, [0.0, 0.0, 3.0, 9.0], [0.0, 1.0, 1.0, 1.0]))?;
            writer.element(&colored(1, [3.0, 0.0, 9.0, 1.5], [1.0, 1.0, 0.0, 1.0]))?;
            writer.custom(ElementKey(2), ID, BlendMode::Normal, Payload::new(mesh))?;
            let filters = [filter()].into();
            writer.begin_section(SectionKind::Filter { filters })?;
            writer.element(&colored(3, [1.0, 1.0, 9.0, 1.0], [1.0; 4]))?;
            writer.end_section()?;
            let blend = BlendMode::Add;
            writer.begin_section(SectionKind::Isolated { blend })?;
            writer.element(&colored(4, [2.0, 2.0, 2.0, 2.0], [1.0, 0.0, 0.0, 0.5]))?;
            writer.end_section()?;
            writer.group(cached);
            Ok(())
        });
        let set = &mut stage.root().instructions;
        let sections: Vec<_> = set.sections_with_index().map(|(index, _)| index).collect();
        for (index, bounds) in sections.into_iter().zip([
            Bounds::new(1.0, 1.0, 10.0, 2.0),
            Bounds::new(2.0, 2.0, 4.0, 4.0),
        ]) {
            set.set_section_bounds(index, bounds, Bounds::default());
        }

        let small = TextureDescriptor {
            antialias,
            ..TextureDescriptor::new(8, 5)
        };
        let large = TextureDescriptor {
            width: 20,
            height: 16,
            ..small.clone()
        };
        let (small, large) = (target_of(&mut stage, small), target_of(&mut stage, large));
        render(&mut stage, RenderTarget::texture(small), None);
        let expected = stage.read(small).await;
        assert_eq!(rows(&expected)[3], "RR?r....", "{:?}", rows(&expected));
        let part = part_of(large, [7.0, 6.0, 8.0, 5.0]);
        render(&mut stage, RenderTarget::from(&part), None);
        let shown = stage.read(large).await;
        for y in 0..16 {
            for x in 0..20 {
                let color = match (x, y) {
                    (7..15, 6..11) => pixel(&expected, x - 7, y - 6),
                    _ => [0; 4],
                };
                assert_near(pixel(&shown, x, y), color, 1);
            }
        }
    }
}

on_all_backends!(
    textures_are_drawn_into_within_their_frame,
    frames_are_in_logical_units_of_the_first_level,
    scenes_look_the_same_in_a_frame,
);
