//! Textures as render targets, renderers that share a device, and pictures of scenes.
//!
//! Ported from PixiJS v8.24.0 src/rendering/renderers/__tests__/{Extract,RenderTarget,RenderTargetSystem,
//! BindGroupSystem,Renderer}.test.ts, src/rendering/renderers/gpu/{pipeline,renderTarget}/__tests__,
//! src/rendering/renderers/shared/texture/__tests__/GenerateTexture.test.ts and
//! src/scene/container/__tests__/display-status.test.ts. What is private there is observed through pixels and
//! statistics.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rpixi_core::color::Color;
use rpixi_core::interface::{
    AlphaMode, BlendMode, Buffer, BufferUsage, ElementKey, Payload, PipeId, RenderError, Renderer,
    Shader, ShaderResource, State, TextureDescriptor, TextureFormat, TextureId, UniformGroup,
    UniformValue, VertexFormat,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use rpixi_render::registry::{CustomItem, CustomPipe, DrawPass, PipeContext, TargetInfo};
use rpixi_render::wgpu::Backends;
use rpixi_render::{GenerateTextureOptions, RendererOptions, WgpuRenderer, png_data_url};

use crate::harness::*;
use crate::meshes::*;

const HALF_RED: [u8; 4] = [255, 0, 0, 128];

fn target_of(stage: &mut Stage, size: u32, antialias: bool) -> TextureId {
    let descriptor = TextureDescriptor {
        antialias,
        ..TextureDescriptor::new(size, size)
    };
    stage.builder.textures.create_target(descriptor).unwrap()
}

fn depth_tested(mesh: Mesh) -> Mesh {
    Mesh {
        state: State {
            depth_test: true,
            depth_write: true,
            ..State::default()
        },
        ..mesh
    }
}

/// Every target continues with its own samples and depth, whatever was drawn in between.
async fn targets_continue_where_they_stopped(backend: Backends) {
    for antialias in [false, true] {
        let mut stage = stage(backend).await;
        let plain = source(PLAIN);
        let layer = |x: f32, z, color| {
            depth_tested(flat(&plain, [x, 0.0, 16.0, 16.0], z, &[0.0, 0.0], color))
        };
        let targets = [2, 8, 4].map(|size| target_of(&mut stage, size, antialias));
        for (id, x) in targets.into_iter().zip([1.0, 4.0, 2.0]) {
            show(
                &mut stage,
                Matrix::IDENTITY,
                vec![layer(x, 0.2, OPAQUE_RED)],
            );
            stage.render_to(id, Some([0.0; 4]), None).unwrap();
        }
        // Behind what is there already.
        show(
            &mut stage,
            Matrix::IDENTITY,
            vec![layer(0.0, 0.8, OPAQUE_GREEN)],
        );
        for id in targets {
            stage.render_to(id, None, None).unwrap();
        }
        assert_eq!(rows(&stage.read(targets[0]).await), ["GR"; 2]);
        assert_eq!(rows(&stage.read(targets[1]).await), ["GGGGRRRR"; 8]);
        assert_eq!(rows(&stage.read(targets[2]).await), ["GGRR"; 4]);

        // Clearing forgets the depth too, and so does another size.
        stage.render_to(targets[0], Some([0.0; 4]), None).unwrap();
        assert_eq!(rows(&stage.read(targets[0]).await), ["GG"; 2]);
        let library = &mut stage.builder.textures;
        library.resize_target(targets[2], 3, 1).unwrap();
        stage.render_to(targets[2], None, None).unwrap();
        assert_eq!(rows(&stage.read(targets[2]).await), ["GGG"]);
        assert_eq!(rows(&stage.read(targets[1]).await), ["GGGGRRRR"; 8]);

        let live = stage.renderer.stats().live_textures;
        for id in targets {
            assert!(stage.builder.textures.destroy(id));
            assert!(!stage.builder.textures.destroy(id));
        }
        show(&mut stage, Matrix::IDENTITY, Vec::new());
        stage.capture(1, 1).await;
        // At least the samples or the depth of each go with it.
        let left = stage.renderer.stats().live_textures;
        assert!(left + 3 <= live, "{left} of {live} textures are left");
    }
}

async fn targets_belong_to_the_library(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let library = &mut stage.builder.textures;
    let default = library
        .create_target(TextureDescriptor::new(100, 50))
        .unwrap();
    let size = library.size(default).unwrap();
    assert_eq!((size.x, size.y), (100.0, 50.0));
    let sharp = TextureDescriptor {
        resolution: 2.0,
        label: "sharp".to_owned(),
        ..TextureDescriptor::new(4, 2)
    };
    let id = library.create_target(sharp).unwrap();
    let size = library.size(id).unwrap();
    assert_eq!((size.x, size.y), (2.0, 1.0));
    assert_eq!(library.get(id).unwrap().descriptor().label, "sharp");

    let node = stage.builder.node();
    let red = colored(0, [0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]);
    stage.write(|writer| draw(writer, node, &[red]));
    stage.render_to(id, None, None).unwrap();
    assert_eq!(rows(&stage.read(id).await), ["R...", "...."]);
    stage.renderer.destroy();
    // It still exists, but its pixels were on the GPU.
    let library = &mut stage.builder.textures;
    assert_eq!(library.get(id).unwrap().descriptor().width, 4);
    library.resize_target(id, 3, 1).unwrap();
    stage.renderer = WgpuRenderer::new(options(backend)).await.unwrap();
    stage.render_to(id, None, None).unwrap();
    assert_eq!(rows(&stage.read(id).await), ["R.."]);
}

/// Formats and depth are parts of a pipeline, so going back and forth needs several of them.
async fn pipelines_fit_their_target(backend: Backends) {
    let mut stage = stage(backend).await;
    let plain = source(PLAIN);
    let corners = [0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0];
    // The same shader with buffers of another layout.
    let mut other = flat(&plain, [0.0; 4], 0.0, &[1.0, 0.0], OPAQUE_GREEN);
    let corners: Vec<f32> = corners
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|[x, y]| [9.0, *x, *y, 0.0, 9.0])
        .collect();
    let position = &mut other.geometry.attributes[0];
    position.buffer = floats(BufferUsage::Vertex, &corners);
    (position.stride, position.offset) = (20, 4);
    let first = flat(&plain, [0.0, 0.0, 1.0, 1.0], 0.0, &[0.0, 0.0], OPAQUE_RED);
    let formats = [TextureFormat::Rgba8Unorm, TextureFormat::Bgra8Unorm];
    let targets = formats.map(|format| {
        let descriptor = TextureDescriptor {
            format,
            ..TextureDescriptor::new(3, 1)
        };
        stage.builder.textures.create_target(descriptor).unwrap()
    });
    for depth in [false, true, false, true] {
        let with = |mesh: &Mesh| match depth {
            true => depth_tested(mesh.clone()),
            false => mesh.clone(),
        };
        show(
            &mut stage,
            Matrix::IDENTITY,
            vec![with(&first), with(&other)],
        );
        for id in targets.into_iter().chain(targets) {
            stage.render_to(id, Some([0.0; 4]), None).unwrap();
            assert_eq!(rows(&stage.read(id).await), ["RG."], "{depth}");
        }
    }
}

async fn devices_can_be_shared(backend: Backends) {
    let mut first = stage(backend).await;
    let mut second = stage_with(RendererOptions {
        share: Some(first.renderer.gpu()),
        ..options(backend)
    })
    .await;
    assert_eq!(
        first.renderer.info().adapter,
        second.renderer.info().adapter
    );
    // Both draw the same mesh with a group and a buffer that they share.
    let color = |color: [f32; 4]| UniformGroup::new([("color", UniformValue::from(color))]);
    let look = color(OPAQUE_RED);
    let plain = source(PLAIN);
    let mut mesh = flat(&plain, [0.0, 0.0, 1.0, 1.0], 0.0, &[0.0, 0.0], [0.0; 4]);
    mesh.shader
        .set("color", ShaderResource::Uniforms(look.clone()));
    for stage in [&mut first, &mut second] {
        show(stage, Matrix::IDENTITY, vec![mesh.clone()]);
        assert_eq!(rows(&stage.capture(2, 1).await), ["R."]);
    }
    first.renderer.destroy();
    let mut frame = first.builder.frame();
    let error = first.renderer.capture(&mut frame, &image(1, 1)).await;
    assert_eq!(error, Err(RenderError::Destroyed));
    // Bind groups that exist already, and new ones.
    assert_eq!(rows(&second.capture(2, 1).await), ["R."]);
    look.set("color", OPAQUE_GREEN).unwrap();
    assert_eq!(rows(&second.capture(2, 1).await), ["G."]);
    mesh.shader.set(
        "color",
        ShaderResource::Uniforms(color([0.0, 0.0, 1.0, 1.0])),
    );
    show(&mut second, Matrix::IDENTITY, vec![mesh]);
    assert_eq!(rows(&second.capture(2, 1).await), ["B."]);

    // There is nothing left to share.
    let gpu = second.renderer.gpu().clone();
    second.renderer.destroy();
    let refused = WgpuRenderer::new(RendererOptions {
        share: Some(&gpu),
        ..options(backend)
    });
    assert!(refused.await.is_err());
}

fn premultiplied(stage: &mut Stage) -> TextureId {
    let pixels = [RED, [0, 153, 0, 153], [0, 0, 102, 102], [51, 51, 0, 51]];
    let descriptor = TextureDescriptor {
        alpha_mode: AlphaMode::Premultiplied,
        style: NEAREST,
        ..TextureDescriptor::new(2, 2)
    };
    let library = &mut stage.builder.textures;
    library
        .create(descriptor, pixels.as_flattened().to_vec())
        .unwrap()
}

/// PixiJS compares with the premultiplied pixels as if they were straight, and here they are divided by alpha.
const STRAIGHT: [[u8; 4]; 4] = [RED, [0, 255, 0, 153], [0, 0, 255, 102], [255, 255, 0, 51]];

async fn pictures_have_the_pixels_of_the_scene(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let id = premultiplied(&mut stage);
    let node = stage.builder.node();
    stage.write(|writer| draw(writer, node, &[sprite(0, [0.0, 0.0, 2.0, 2.0], id)]));
    assert_eq!(stage.capture(2, 2).await.pixels, STRAIGHT.as_flattened());
    let mut take = async |region, resolution, antialias| {
        let options = GenerateTextureOptions {
            resolution: Some(resolution),
            antialias: Some(antialias),
            ..GenerateTextureOptions::new(region)
        };
        let mut frame = stage.builder.frame();
        let id = stage.renderer.generate_texture(&mut frame, &options);
        let id = id.unwrap();
        let picture = stage.read(id).await;
        assert!(stage.builder.textures.destroy(id));
        picture
    };
    let whole = Rectangle::new(0.0, 0.0, 2.0, 2.0);
    for antialias in [false, true] {
        let picture = take(whole, 1.0, antialias).await;
        assert_eq!((picture.width, picture.height), (2, 2));
        assert_eq!(picture.pixels, STRAIGHT.as_flattened());
        let picture = take(whole, 2.0, antialias).await;
        assert_eq!((picture.width, picture.height), (4, 4));
        let expected = (0..16).map(|index| STRAIGHT[index / 8 * 2 + index % 4 / 2]);
        assert_eq!(picture.pixels, expected.flatten().collect::<Vec<_>>());
    }
    for (index, expected) in STRAIGHT.into_iter().enumerate() {
        let (x, y) = ((index % 2) as f32, (index / 2) as f32);
        let picture = take(Rectangle::new(x, y, 1.0, 1.0), 1.0, false).await;
        assert_eq!(picture.pixels, expected);
        // Without a size it is still one pixel.
        let picture = take(Rectangle::new(x, y, 0.0, 0.0), 1.0, false).await;
        assert_eq!((picture.width, picture.height), (1, 1));
        assert_eq!(picture.pixels, expected);
    }
    // They can be saved.
    let url = png_data_url(&take(whole, 1.0, false).await).unwrap();
    assert!(
        url.starts_with("data:image/png;base64,iVBORw0KGgo"),
        "{url}"
    );
}

async fn unreadable_formats_are_named(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let library = &mut stage.builder.textures;
    let mut create = |format| {
        let descriptor = TextureDescriptor {
            format,
            ..TextureDescriptor::new(1, 1)
        };
        library.create_target(descriptor).unwrap()
    };
    let formats = [TextureFormat::Rgba8Unorm, TextureFormat::Bgra8Unorm];
    let readable = formats.map(&mut create);
    let unreadable = [TextureFormat::Rgba16Float, TextureFormat::R32Float];
    let unreadable = unreadable.map(|format| (format, create(format)));
    let node = stage.builder.node();
    let red = colored(0, [0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 0.503]);
    stage.write(|writer| draw(writer, node, &[red]));
    for id in readable {
        stage.render_to(id, None, None).unwrap();
        assert_eq!(stage.read(id).await.pixels, HALF_RED);
    }
    for (format, id) in unreadable {
        let library = &stage.builder.textures;
        let read = stage.renderer.read_texture(library, id, None, TIMEOUT);
        let error = read.await.unwrap_err().to_string();
        assert!(error.contains(&format!("{format:?}")), "{error}");
    }
}

async fn invisible_roots_only_clear(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let node = stage.builder.node();
    let red = colored(0, [0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]);
    stage.write(|writer| draw(writer, node, &[red]));
    let id = target_of(&mut stage, 2, false);
    // Also the colors of a background, straight as they come from the color type.
    let background = |alpha| Color::new("red").unwrap().set_alpha(alpha).to_array();
    for (alpha, clear, expected) in [
        (0.0, [0.0; 4], ".."),
        (1.0, [0.0; 4], "R."),
        (0.0, [0.0, 0.0, 1.0, 1.0], "BB"),
        (1.0, [0.0, 0.0, 1.0, 1.0], "RB"),
        (0.0, background(0.5), "rr"),
        (0.0, background(1.0), "RR"),
    ] {
        stage.root().alpha = alpha;
        stage.render_to(id, Some(clear), None).unwrap();
        assert_eq!(rows(&stage.read(id).await)[0], expected);
    }
}

async fn resizing_is_announced(backend: Backends) {
    let mut renderer = open(backend).await;
    let sizes = Rc::new(RefCell::new(Vec::new()));
    for _ in 0..2 {
        let sizes = Rc::clone(&sizes);
        renderer.on_resize(move |width, height, resolution| {
            sizes.borrow_mut().push([width, height, resolution]);
        });
    }
    renderer.resize(100.0, 50.0, 1.0);
    renderer.resize(33.3, 10.0, 2.0);
    renderer.resize(5.0, 5.0, f32::NAN);
    let expected = [[100.0, 50.0, 1.0], [33.5, 10.0, 2.0], [5.0, 5.0, 1.0]];
    let twice: Vec<_> = expected.into_iter().flat_map(|size| [size; 2]).collect();
    assert_eq!(*sizes.borrow(), twice);
    assert_eq!(renderer.size(), (5, 5));
    assert_eq!(renderer.screen_format(), None);
}

/// The blend mode decides about blending, for meshes too.
async fn meshes_are_blended(backend: Backends) {
    let mut stage = stage(backend).await;
    let plain = source(PLAIN);
    let half = [1.0, 0.0, 0.0, 0.503];
    for (blend, expected) in [
        (BlendMode::Inherit, [128, 0, 127, 255]),
        (BlendMode::Normal, [128, 0, 127, 255]),
        (BlendMode::None, [255, 0, 0, 128]),
        (BlendMode::Add, [128, 0, 255, 255]),
    ] {
        // The shader returns premultiplied colors.
        let mut mesh = flat(&plain, [0.0, 0.0, 1.0, 1.0], 0.0, &[0.0, 0.0], half);
        let [red, _, _, alpha] = half;
        let color =
            UniformGroup::new([("color", UniformValue::from([red * alpha, 0.0, 0.0, alpha]))]);
        mesh.shader.set("color", ShaderResource::Uniforms(color));
        mesh.state.blend = blend;
        show(&mut stage, Matrix::IDENTITY, vec![mesh]);
        let mut options = image(1, 1);
        options.clear = [0.0, 0.0, 1.0, 1.0];
        let shown = stage.capture_with(&options).await;
        assert_near(pixel(&shown, 0, 0), expected, 2);
    }
}

/// Buffers can belong to several geometries, and live as long as one of them.
async fn geometries_share_buffers(backend: Backends) {
    let mut stage = stage(backend).await;
    let plain = source(PLAIN);
    let first = flat(&plain, [0.0, 0.0, 1.0, 1.0], 0.0, &[0.0, 0.0], OPAQUE_RED);
    let mut second = flat(&plain, [0.0; 4], 0.0, &[1.0, 0.0], OPAQUE_GREEN);
    second.geometry.attributes[0] = first.geometry.attributes[0].clone();
    let shared: Buffer = first.geometry.attributes[0].buffer.clone();
    show(
        &mut stage,
        Matrix::IDENTITY,
        vec![first.clone(), second.clone()],
    );
    assert_eq!(rows(&stage.capture(3, 1).await), ["RG."]);
    show(&mut stage, Matrix::IDENTITY, vec![second]);
    drop(first);
    assert_eq!(rows(&stage.capture(3, 1).await), [".G."]);
    // Changes reach the one that is left.
    let wide = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 2.0, 1.0, 0.0];
    let wide = wide.iter().flat_map(|value: &f32| value.to_ne_bytes());
    shared.replace(wide.collect()).unwrap();
    assert_eq!(rows(&stage.capture(3, 1).await), [".GG"]);
}

/// An amount in the geometry, for example one quad of two.
async fn geometries_can_be_drawn_in_part(backend: Backends) {
    let mut stage = stage(backend).await;
    let shader = Shader::new(source(
        "@vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            let place = localUniforms.uTransformMatrix * vec3f(aPosition, 1.0);
            return vec4f((globalUniforms.uProjectionMatrix * place).xy, 0.0, 1.0);
        }
        @fragment fn fs_main() -> @location(0) vec4f {
            return vec4f(1.0);
        }",
    ));
    let corners = [
        0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 2.0, 0.0, 3.0, 0.0, 3.0, 1.0, 2.0, 1.0,
    ];
    let corners = floats(BufferUsage::Vertex, &corners);
    let mut mesh = Mesh::new(square(), shader);
    mesh.geometry.attributes = vec![attribute("aPosition", &corners, VertexFormat::Float32x2)];
    mesh.geometry.indices = Some(indices(&[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]));
    // The second square with the indices of the first.
    let far = 8 * size_of::<f32>() as u32;
    for (offset, in_geometry, start, in_call, expected) in [
        (0, None, 0, None, "W.W"),
        (0, Some(6), 0, None, "W.."),
        (0, Some(6), 0, Some(12), "W.W"),
        (0, None, 0, Some(6), "W.."),
        (0, None, 6, None, "..W"),
        (0, None, 6, Some(6), "..W"),
        (0, None, 12, None, "..."),
        (0, Some(0), 0, None, "..."),
        (0, Some(100), 0, None, "W.W"),
        (far, None, 0, Some(6), "..W"),
    ] {
        mesh.geometry.attributes[0].offset = offset;
        mesh.geometry.count = in_geometry;
        mesh.start = start;
        mesh.count = in_call;
        show(&mut stage, Matrix::IDENTITY, vec![mesh.clone()]);
        assert_eq!(rows(&stage.capture(3, 1).await), [expected]);
    }
}

/// Notes whether its target has a depth buffer, but does not ask for one.
struct Probe(Rc<Cell<Option<bool>>>);

impl CustomPipe for Probe {
    fn prepare(
        &mut self,
        _: &mut PipeContext<'_>,
        _: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError> {
        self.0.set(Some(target.depth_stencil.is_some()));
        Ok(())
    }

    fn draw(
        &mut self,
        _: &mut PipeContext<'_>,
        _: &mut DrawPass<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        Ok(())
    }

    fn reset(&mut self) {}
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/view/__tests__/ViewSystem.test.ts.
async fn renderers_can_ask_for_depth(backend: Backends) {
    const PROBE: PipeId = PipeId("probe");
    for depth in [false, true] {
        let options = RendererOptions {
            depth,
            ..options(backend)
        };
        let mut stage = Stage::with(options).await;
        let seen = Rc::new(Cell::new(None));
        let extensions = stage.renderer.extensions();
        extensions.add_pipe(PROBE, Probe(seen.clone()));
        let node = stage.builder.node();
        stage.write(|writer| {
            writer.begin_node(node);
            writer.custom(ElementKey(0), PROBE, BlendMode::Normal, Payload::new(()))
        });
        stage.capture(1, 1).await;
        assert_eq!(seen.get(), Some(depth));
    }
}

on_all_backends!(
    renderers_can_ask_for_depth,
    targets_continue_where_they_stopped,
    targets_belong_to_the_library,
    pipelines_fit_their_target,
    devices_can_be_shared,
    pictures_have_the_pixels_of_the_scene,
    unreadable_formats_are_named,
    invisible_roots_only_clear,
    resizing_is_announced,
    meshes_are_blended,
    geometries_share_buffers,
    geometries_can_be_drawn_in_part,
);
