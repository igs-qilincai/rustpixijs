//! Textures of the library on their way to the GPU and back.

use rpixi_core::interface::{
    AlphaMode, ElementColor, ElementDesc, ElementKey, GeometryRef, RenderError, SamplerStyle,
    ScaleMode, Texture, TextureDescriptor, TextureFormat, TextureFrame, TextureId, TextureRegion,
    TextureShape, WrapMode,
};
use rpixi_core::math::{GroupD8, Point};
use rpixi_core::shapes::Rectangle;
use rpixi_render::texture::texel_range_regions;
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;

/// Puts textures next to each other, each on one pixel.
fn show(stage: &mut Stage, textures: &[TextureId]) {
    let node = stage.builder.node();
    let elements: Vec<_> = (0..)
        .zip(textures)
        .map(|(index, id)| sprite(index, [index as f32, 0.0, 1.0, 1.0], *id))
        .collect();
    stage.write(|writer| draw(writer, node, &elements));
}

const fn region(x: u32, y: u32, width: u32, height: u32) -> TextureRegion {
    TextureRegion {
        mip_level: 0,
        layer: 0,
        x,
        y,
        width,
        height,
    }
}

async fn only_changed_parts_are_uploaded(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = texture(&mut stage.builder.textures, 4, &[RED; 16]);
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 4.0, 4.0], id)]));
    assert_eq!(rows(&stage.capture(4, 4).await), ["RRRR"; 4]);
    assert_eq!(stage.renderer.stats().texture_uploads, 1);

    let textures = &mut stage.builder.textures;
    textures
        .write(id, region(1, 1, 2, 1), [GREEN, BLUE].as_flattened())
        .unwrap();
    textures
        .write(id, region(3, 2, 1, 2), [WHITE; 2].as_flattened())
        .unwrap();
    let expected = ["RRRR", "RGBR", "RRRW", "RRRW"];
    assert_eq!(rows(&stage.capture(4, 4).await), expected);
    let stats = stage.renderer.stats();
    assert_eq!((stats.texture_uploads, stats.uploaded_bytes), (2, 16));

    let pixels = [[GREEN; 2], [BLUE; 2]]
        .as_flattened()
        .as_flattened()
        .to_vec();
    stage.builder.textures.replace(id, 2, 2, pixels).unwrap();
    assert_eq!(
        rows(&stage.capture(4, 4).await),
        ["GGGG", "GGGG", "BBBB", "BBBB"]
    );
}

async fn alpha_is_multiplied_once(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let mut create = |alpha_mode, pixel: [u8; 4]| {
        let descriptor = TextureDescriptor {
            alpha_mode,
            ..TextureDescriptor::new(1, 1)
        };
        stage
            .builder
            .textures
            .create(descriptor, pixel.to_vec())
            .unwrap()
    };
    let textures = [
        create(AlphaMode::PremultiplyOnUpload, [255, 0, 0, 128]),
        create(AlphaMode::Premultiplied, [128, 0, 0, 128]),
        create(AlphaMode::Straight, [255, 0, 0, 128]),
    ];
    show(&mut stage, &textures);
    assert_eq!(rows(&stage.capture(3, 1).await), ["rrr"]);
    let mut on_blue = image(3, 1);
    on_blue.clear = [0.0, 0.0, 1.0, 1.0];
    let shown = stage.capture_with(&on_blue).await;
    for x in 0..3 {
        assert_near(pixel(&shown, x, 0), [128, 0, 127, 255], 1);
    }

    // The same pixels are something else now.
    let library = &mut stage.builder.textures;
    library
        .set_alpha_mode(textures[1], AlphaMode::PremultiplyOnUpload)
        .unwrap();
    let shown = stage.capture(3, 1).await;
    assert_near(pixel(&shown, 1, 0), [128, 0, 0, 128], 1);
    for id in textures {
        let near = if id == textures[1] {
            [128, 0, 0, 128]
        } else {
            [255, 0, 0, 128]
        };
        assert_near(pixel(&stage.read(id).await, 0, 0), near, 1);
    }
}

async fn wrap_modes_continue_the_texture(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let library = &mut stage.builder.textures;
    let modes = [
        (WrapMode::ClampToEdge, "RGGGGG"),
        (WrapMode::Repeat, "RGRGRG"),
        (WrapMode::MirrorRepeat, "RGGRRG"),
    ];
    let textures = modes.map(|(wrap, _)| {
        let id = texture(library, 2, &[RED, GREEN]);
        library
            .set_style(id, SamplerStyle::new(wrap, ScaleMode::Nearest))
            .unwrap();
        id
    });
    let node = stage.builder.node();
    let mut elements = Vec::new();
    for (index, id) in (0..).zip(textures) {
        elements.push(ElementDesc {
            texture: Some(id),
            ..ElementDesc::new(
                ElementKey(index),
                GeometryRef::Quad {
                    rect: Rectangle::new(0.0, index as f32, 6.0, 1.0),
                    uvs: [[0.0, 0.0], [3.0, 0.0], [3.0, 1.0], [0.0, 1.0]],
                },
            )
        });
    }
    stage.write(|writer| draw(writer, node, &elements));
    assert_eq!(rows(&stage.capture(6, 3).await), modes.map(|(_, row)| row));
    // The style can change without an upload of the pixels.
    let style = SamplerStyle::new(WrapMode::Repeat, ScaleMode::Nearest);
    stage
        .builder
        .textures
        .set_style(textures[0], style)
        .unwrap();
    assert_eq!(rows(&stage.capture(6, 1).await), ["RGRGRG"]);
    assert_eq!(stage.renderer.stats().texture_uploads, 0);
}

async fn mipmaps_are_generated_or_uploaded(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let mut descriptor = TextureDescriptor {
        mip_level_count: 3,
        generate_mipmaps: true,
        ..TextureDescriptor::new(4, 4)
    };
    let library = &mut stage.builder.textures;
    let stripes = [[255, 255, 255, 255], [0, 0, 0, 255]].repeat(8);
    let generated = library.create(descriptor.clone(), stripes.as_flattened().to_vec());
    descriptor.generate_mipmaps = false;
    let levels = [vec![RED; 16], vec![GREEN; 4], vec![BLUE; 1]];
    let levels = levels.map(|level| level.as_flattened().to_vec()).to_vec();
    let uploaded = library.create_with_mipmaps(descriptor, levels);
    let (generated, uploaded) = (generated.unwrap(), uploaded.unwrap());
    show(&mut stage, &[generated, uploaded]);
    let shown = stage.capture(2, 1).await;
    assert_near(pixel(&shown, 0, 0), [128, 128, 128, 255], 2);
    assert_near(pixel(&shown, 1, 0), BLUE, 0);

    // The levels follow the first one.
    let library = &mut stage.builder.textures;
    library
        .write(generated, region(0, 0, 4, 2), [RED; 8].as_flattened())
        .unwrap();
    library
        .write(generated, region(0, 2, 4, 2), [RED; 8].as_flattened())
        .unwrap();
    assert_eq!(rows(&stage.capture(2, 1).await), ["RB"]);
    for (mip_level, id, name) in [(1, generated, "R"), (1, uploaded, "G"), (2, uploaded, "B")] {
        let part = TextureRegion {
            mip_level,
            ..region(0, 0, 1, 1)
        };
        let library = &stage.builder.textures;
        let read = stage
            .renderer
            .read_texture(library, id, Some(part), TIMEOUT);
        assert_eq!(rows(&read.await.unwrap()), [name]);
    }
}

async fn mipmaps_of_targets_follow_what_is_drawn(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    // Textures with several samples per pixel cannot have mipmaps themselves.
    for antialias in [false, true] {
        let descriptor = TextureDescriptor {
            mip_level_count: 3,
            generate_mipmaps: true,
            antialias,
            ..TextureDescriptor::new(4, 4)
        };
        let id = stage.builder.textures.create_target(descriptor).unwrap();
        for (clear, expected) in [([1.0, 0.0, 0.0, 1.0], "R"), ([0.0, 1.0, 0.0, 1.0], "G")] {
            stage.write(|_| Ok(()));
            stage.render_to(id, Some(clear), None).unwrap();
            show(&mut stage, &[id]);
            assert_eq!(rows(&stage.capture(1, 1).await), [expected], "{antialias}");
        }
    }
}

async fn other_formats_can_be_shown(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let mut create = |format, pixel: &[u8]| {
        let descriptor = TextureDescriptor {
            format,
            style: NEAREST,
            ..TextureDescriptor::new(1, 1)
        };
        stage
            .builder
            .textures
            .create(descriptor, pixel.to_vec())
            .unwrap()
    };
    // 1.0 as a half float is 0x3c00.
    let [low, high] = 0x3c00_u16.to_ne_bytes();
    let textures = [
        create(TextureFormat::Bgra8Unorm, &[255, 0, 0, 255]),
        create(TextureFormat::R8Unorm, &[255]),
        create(TextureFormat::Rg8Unorm, &[0, 255]),
        create(TextureFormat::Rgba8UnormSrgb, &[255, 255, 255, 255]),
        create(
            TextureFormat::Rgba16Float,
            &[0, 0, low, high, 0, 0, low, high],
        ),
    ];
    show(&mut stage, &textures);
    assert_eq!(rows(&stage.capture(6, 1).await), ["BRGWG."]);

    // Only 8-bit colors with alpha can be read.
    let library = &stage.builder.textures;
    let read = stage
        .renderer
        .read_texture(library, textures[1], None, TIMEOUT)
        .await;
    assert!(matches!(read, Err(RenderError::Gpu(_))), "{read:?}");
}

async fn parts_of_textures_can_be_read(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let descriptor = TextureDescriptor {
        shape: TextureShape::D2Array { layers: 2 },
        ..TextureDescriptor::new(2, 2)
    };
    let layers = [[RED; 4], [GREEN, BLUE, WHITE, [255, 0, 0, 128]]];
    let pixels = layers.as_flattened().as_flattened().to_vec();
    let id = stage.builder.textures.create(descriptor, pixels).unwrap();
    let mut read = async |part| {
        let library = &stage.builder.textures;
        stage
            .renderer
            .read_texture(library, id, Some(part), TIMEOUT)
            .await
    };
    let second = |part| TextureRegion { layer: 1, ..part };
    assert_eq!(rows(&read(region(0, 0, 2, 2)).await.unwrap()), ["RR", "RR"]);
    assert_eq!(
        rows(&read(second(region(0, 0, 2, 2))).await.unwrap()),
        ["GB", "Wr"]
    );
    assert_eq!(
        rows(&read(second(region(1, 0, 1, 2))).await.unwrap()),
        ["B", "r"]
    );
    let mut third = region(0, 0, 1, 1);
    third.layer = 2;
    let mut level = region(0, 0, 1, 1);
    level.mip_level = u32::MAX;
    for wrong in [
        region(1, 1, 2, 1),
        region(0, 0, 0, 1),
        region(u32::MAX, 0, 1, 1),
        third,
        level,
    ] {
        let RenderError::Size { width, height } = read(wrong).await.unwrap_err() else {
            panic!("{wrong:?} exists");
        };
        assert_eq!((width, height), (wrong.width, wrong.height));
    }
}

async fn textures_can_come_from_elsewhere(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = stage
        .builder
        .textures
        .create_target(TextureDescriptor::new(1, 1))
        .unwrap();
    show(&mut stage, &[id]);
    // Nobody drew into it yet.
    assert_eq!(rows(&stage.capture(1, 1).await), ["."]);
    for (name, color) in [("G", GREEN), ("B", BLUE)] {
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
        let library = &stage.builder.textures;
        stage.renderer.bind_texture(library, id, texture);
        assert_eq!(rows(&stage.capture(1, 1).await), [name]);
    }
    let library = &stage.builder.textures;
    let texture = stage.renderer.unbind_texture(library, id).unwrap();
    assert!(stage.renderer.unbind_texture(library, id).is_none());
    assert_eq!(rows(&stage.capture(1, 1).await), ["."]);

    // It belongs to whoever made it, so it outlives the textures of the library.
    let library = &stage.builder.textures;
    stage.renderer.bind_texture(library, id, texture.clone());
    stage.capture(1, 1).await;
    let library = &mut stage.builder.textures;
    library.destroy(id);
    let next = library.create_target(TextureDescriptor::new(1, 1)).unwrap();
    show(&mut stage, &[next]);
    assert_eq!(rows(&stage.capture(1, 1).await), ["."]);
    let library = &stage.builder.textures;
    stage.renderer.bind_texture(library, next, texture);
    assert_eq!(rows(&stage.capture(1, 1).await), ["B"]);
}

/// The samples start with what somebody else drew into the image.
async fn drawing_goes_on_over_foreign_content(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let descriptor = TextureDescriptor {
        antialias: true,
        ..TextureDescriptor::new(2, 1)
    };
    let id = stage.builder.textures.create_target(descriptor).unwrap();
    let size = wgpu::Extent3d {
        width: 2,
        ..Default::default()
    };
    let gpu = stage.renderer.gpu();
    let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        texture_binding_view_dimension: None,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let layout = wgpu::TexelCopyBufferLayout {
        bytes_per_row: Some(8),
        ..Default::default()
    };
    let pixels = [GREEN, BLUE];
    gpu.queue()
        .write_texture(texture.as_image_copy(), pixels.as_flattened(), layout, size);
    let library = &stage.builder.textures;
    stage.renderer.bind_texture(library, id, texture);
    let node = stage.builder.node();
    let red = colored(0, [0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]);
    stage.write(|writer| draw(writer, node, &[red]));
    stage.render_to(id, None, None).unwrap();
    assert_eq!(rows(&stage.read(id).await), ["RB"]);
}

/// What the GPU cannot do is left out, and everything else is drawn.
async fn impossible_textures_are_left_out(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let max = stage.renderer.gpu().max_texture_size();
    let library = &mut stage.builder.textures;
    let long = library.create(
        TextureDescriptor::new(max + 1, 1),
        vec![255; (max as usize + 1) * 4],
    );
    let red = texture(library, 1, &[RED]);
    let descriptor = TextureDescriptor {
        shape: TextureShape::Cube,
        ..TextureDescriptor::new(1, 1)
    };
    let cube = library.create(descriptor, vec![255; 24]).unwrap();
    show(&mut stage, &[long.unwrap(), red, cube]);
    assert_eq!(rows(&stage.capture(3, 1).await), [".R."]);
    assert_eq!(rows(&stage.capture(3, 1).await), [".R."]);
}

/// A texture that is drawn into cannot be read at the same time.
async fn targets_do_not_contain_themselves(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = stage
        .builder
        .textures
        .create_target(TextureDescriptor::new(2, 1))
        .unwrap();
    let node = stage.builder.node();
    let elements = [
        sprite(0, [0.0, 0.0, 1.0, 1.0], id),
        ElementDesc {
            color: ElementColor::Uniform([0.0, 1.0, 0.0, 1.0]),
            ..quad(1, [1.0, 0.0, 1.0, 1.0])
        },
    ];
    stage.write(|writer| draw(writer, node, &elements));
    stage
        .render_to(id, Some([1.0, 0.0, 0.0, 1.0]), None)
        .unwrap();
    assert_eq!(rows(&stage.read(id).await), ["RG"]);
    // It can be shown somewhere else.
    assert_eq!(rows(&stage.capture(2, 1).await), ["?G"]);
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/__tests__/{TextureSource,Textures}.test.ts.
async fn textures_can_change_completely(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = texture(&mut stage.builder.textures, 2, &[RED, BLUE]);
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 4.0, 1.0], id)]));
    assert_eq!(rows(&stage.capture(4, 1).await), ["RRBB"]);
    let live = stage.renderer.stats().live_textures;

    // Another filter needs no upload.
    let smooth = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Linear);
    stage.builder.textures.set_style(id, smooth).unwrap();
    let shown = stage.capture(4, 1).await;
    assert_eq!(rows(&shown), ["R??B"]);
    assert_near(pixel(&shown, 1, 0), [191, 0, 64, 255], 2);
    assert_eq!(stage.renderer.stats().texture_uploads, 0);

    // Another size needs another texture, and unloading does too.
    stage.builder.textures.set_style(id, NEAREST).unwrap();
    let pixels = [RED, GREEN, BLUE, WHITE].as_flattened().to_vec();
    stage.builder.textures.replace(id, 4, 1, pixels).unwrap();
    assert_eq!(rows(&stage.capture(4, 1).await), ["RGBW"]);
    assert_eq!(stage.renderer.stats().live_textures, live);
    for _ in 0..3 {
        stage.builder.textures.unload(id).unwrap();
        assert_eq!(rows(&stage.capture(4, 1).await), ["RGBW"]);
        let stats = stage.renderer.stats();
        assert_eq!((stats.live_textures, stats.texture_uploads), (live, 1));
    }
    assert!(stage.builder.textures.destroy(id));
    assert!(!stage.builder.textures.destroy(id));
    assert_eq!(rows(&stage.capture(4, 1).await), ["...."]);
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/__tests__/BufferImageSource.test.ts.
async fn ranges_of_texels_can_be_uploaded(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = texture(&mut stage.builder.textures, 4, &[RED; 12]);
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 4.0, 3.0], id)]));
    let fill = |stage: &mut Stage, start, end, color: [u8; 4]| {
        for region in texel_range_regions(start, end, 4, 3, 1) {
            let pixels = vec![color; (region.width * region.height) as usize];
            let library = &mut stage.builder.textures;
            library.write(id, region, pixels.as_flattened()).unwrap();
        }
    };
    // Before the first upload, everything is uploaded at once.
    fill(&mut stage, 0, 1, BLUE);
    assert_eq!(rows(&stage.capture(4, 3).await), ["BRRR", "RRRR", "RRRR"]);
    let stats = *stage.renderer.stats();
    assert_eq!(
        (stats.texture_uploads, stats.uploaded_bytes >= 48),
        (1, true)
    );
    for (range, color, bytes, expected) in [
        (5..7, GREEN, 8, ["BRRR", "RGGR", "RRRR"]),
        // Partial and whole rows.
        (3..9, WHITE, 24, ["BRRW", "WWWW", "WRRR"]),
        (0..12, BLUE, 48, ["BBBB"; 3]),
    ] {
        fill(&mut stage, range.start, range.end, color);
        assert_eq!(rows(&stage.capture(4, 3).await), expected);
        assert_eq!(stage.renderer.stats().uploaded_bytes, bytes);
        stage.capture(4, 3).await;
        assert_eq!(stage.renderer.stats().uploaded_bytes, 0);
    }
}

/// Atlases rotate their images. Ported from the last case of PixiJS v8.24.0
/// src/scene/sprite/__tests__/Sprite.test.ts.
async fn frames_can_be_rotated(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let half = |[r, g, b, _]: [u8; 4]| [r, g, b, 128];
    let pixels = [RED, half(GREEN), BLUE, half(WHITE), RED, half(BLUE)];
    let id = texture(&mut stage.builder.textures, 2, &pixels);
    let node = stage.builder.node();
    // All of it, 2 wide and 3 high, but shown as 3 wide and 2 high.
    for (rotate, expected) in [
        (GroupD8::E, ["Rg.", "Bw.", "Rb."]),
        (GroupD8::S, ["gwb", "RBR", "..."]),
        (GroupD8::N, ["RBR", "bwg", "..."]),
    ] {
        let swapped = rotate != GroupD8::E;
        let size = if swapped { [3.0, 2.0] } else { [2.0, 3.0] };
        let picture = Texture::with_defaults(
            id,
            TextureFrame {
                frame: Some(Rectangle::new(0.0, 0.0, 2.0, 3.0)),
                orig: Some(Rectangle::new(0.0, 0.0, size[0], size[1])),
                rotate,
                ..TextureFrame::default()
            },
            Some(Point::new(0.5, 0.5)),
            None,
        );
        assert_eq!(picture.default_anchor().map(|anchor| anchor.x), Some(0.5));
        let layout = stage.builder.textures.layout(&picture).unwrap();
        let element = ElementDesc {
            texture: Some(id),
            ..ElementDesc::new(
                ElementKey(0),
                GeometryRef::Quad {
                    rect: Rectangle::new(0.0, 0.0, size[0], size[1]),
                    uvs: layout.uvs,
                },
            )
        };
        stage.write(|writer| draw(writer, node, &[element]));
        assert_eq!(rows(&stage.capture(3, 3).await), expected, "{rotate:?}");
    }
}

on_all_backends!(
    textures_can_change_completely,
    ranges_of_texels_can_be_uploaded,
    frames_can_be_rotated,
    only_changed_parts_are_uploaded,
    alpha_is_multiplied_once,
    wrap_modes_continue_the_texture,
    mipmaps_are_generated_or_uploaded,
    mipmaps_of_targets_follow_what_is_drawn,
    drawing_goes_on_over_foreign_content,
    other_formats_can_be_shown,
    parts_of_textures_can_be_read,
    textures_can_come_from_elsewhere,
    impossible_textures_are_left_out,
    targets_do_not_contain_themselves,
);
