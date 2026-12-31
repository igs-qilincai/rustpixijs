//! Textures of the library on their way to the GPU and back.

use rpixi_core::interface::{
    AlphaMode, ElementColor, ElementDesc, ElementKey, GeometryRef, RenderError, SamplerStyle,
    ScaleMode, TextureDescriptor, TextureFormat, TextureId, TextureRegion, TextureShape, WrapMode,
};
use rpixi_core::shapes::Rectangle;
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
        stage.renderer.bind_texture(id, texture);
        assert_eq!(rows(&stage.capture(1, 1).await), [name]);
    }
    assert!(stage.renderer.unbind_texture(id).is_some());
    assert!(stage.renderer.unbind_texture(id).is_none());
    assert_eq!(rows(&stage.capture(1, 1).await), ["."]);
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

on_all_backends!(
    only_changed_parts_are_uploaded,
    alpha_is_multiplied_once,
    wrap_modes_continue_the_texture,
    mipmaps_are_generated_or_uploaded,
    other_formats_can_be_shown,
    parts_of_textures_can_be_read,
    textures_can_come_from_elsewhere,
    impossible_textures_are_left_out,
    targets_do_not_contain_themselves,
);
