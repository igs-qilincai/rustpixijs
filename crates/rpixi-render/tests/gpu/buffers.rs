//! Buffers and uniforms that the application changes, and what the shaders see of them.
//!
//! Ported from PixiJS v8.24.0 src/rendering/renderers/__tests__/BufferResourceRange.test.ts, BufferWriteCopy.test.ts and
//! BindGroup.test.ts, and src/rendering/renderers/shared/{buffer,shader}/__tests__. What is private there is observed
//! through pixels and statistics.

use std::rc::Rc;

use rpixi_core::interface::{
    Buffer, BufferUsage, Geometry, RenderError, Renderer, SamplerStyle, ScaleMode, Shader,
    ShaderResource, UniformGroup, UniformValue, VertexFormat, WrapMode,
};
use rpixi_core::math::Matrix;
use rpixi_render::RendererOptions;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::meshes::*;

const ROW: usize = 256;
const NOTHING: [u8; 4] = [0; 4];
const YELLOW: [u8; 4] = [255, 255, 0, 255];

fn color_bytes(color: [u8; 4]) -> [u8; 16] {
    bytemuck::cast(color.map(|channel| f32::from(channel) / 255.0))
}

/// Uniforms with one color every 256 bytes.
fn swatches(colors: &[[u8; 4]]) -> Buffer {
    let mut data = vec![0; colors.len() * ROW];
    for (row, color) in data.chunks_mut(ROW).zip(colors) {
        row[..16].copy_from_slice(&color_bytes(*color));
    }
    Buffer::new(BufferUsage::Uniform, data)
}

fn write_row(buffer: &Buffer, row: usize, color: [u8; 4]) {
    buffer.write(row * ROW, &color_bytes(color)).unwrap();
}

fn part(buffer: &Buffer, offset: usize, size: Option<usize>) -> Range {
    Range {
        buffer: buffer.clone(),
        offset,
        size,
    }
}

fn row(buffer: &Buffer, index: usize) -> Range {
    part(buffer, index * ROW, Some(ROW))
}

/// Covers everything, whatever the projection is.
fn everything() -> Geometry {
    let corners = [-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0];
    let corners = floats(BufferUsage::Vertex, &corners);
    Geometry {
        attributes: vec![attribute("aPosition", &corners, VertexFormat::Float32x2)],
        indices: Some(indices(&[0, 1, 2, 0, 2, 3])),
        ..Geometry::default()
    }
}

/// Shows the sum of all colors.
fn swatch_mesh(ranges: Vec<(&'static str, Range)>) -> Mesh {
    let names: Vec<_> = ranges.iter().map(|(name, _)| *name).collect();
    let declarations = names
        .iter()
        .enumerate()
        .map(|(binding, name)| {
            format!("@group(2) @binding({binding}) var<uniform> {name}: vec4f;\n")
        })
        .collect::<String>();
    let sum = names.join(" + ");
    let shader = Shader::new(source(&format!(
        "{declarations}
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {{
            return vec4f(aPosition, 0.0, 1.0);
        }}
        @fragment fn fs_main() -> @location(0) vec4f {{
            return min({sum}, vec4f(1.0));
        }}"
    )));
    Mesh {
        ranges,
        ..Mesh::new(everything(), shader)
    }
}

/// The same mesh, whose shader names the parts instead of the pipe.
fn with_resources(mut mesh: Mesh) -> Mesh {
    for (name, range) in std::mem::take(&mut mesh.ranges) {
        let Range {
            buffer,
            offset,
            size,
        } = range;
        let resource = ShaderResource::BufferRange {
            buffer,
            offset,
            size,
        };
        mesh.shader.set(name, resource);
    }
    mesh
}

async fn colors_of(stage: &mut Stage, mesh: Mesh) -> Vec<[u8; 4]> {
    show(stage, Matrix::IDENTITY, vec![mesh]);
    let shown = stage.capture(4, 4).await;
    shown.pixels.as_chunks::<4>().0.to_vec()
}

async fn swatch(stage: &mut Stage, ranges: Vec<(&'static str, Range)>) -> [u8; 4] {
    let mesh = swatch_mesh(ranges);
    let colors = colors_of(stage, mesh.clone()).await;
    assert!(colors.iter().all(|color| *color == colors[0]));
    assert_eq!(colors_of(stage, with_resources(mesh)).await, colors);
    colors[0]
}

async fn failure(stage: &mut Stage, mesh: Mesh) -> String {
    show(stage, Matrix::IDENTITY, vec![mesh]);
    let mut frame = stage.builder.frame();
    let result = stage.renderer.capture(&mut frame, &image(1, 1)).await;
    let Err(RenderError::Gpu(reason)) = result else {
        panic!("{result:?}");
    };
    reason
}

async fn ranges_are_bound_on_their_own(backend: Backends) {
    let mut stage = stage(backend).await;
    let limits = stage.renderer.gpu().limits();
    let alignment = limits.min_uniform_buffer_offset_alignment as usize;
    assert!((1..=ROW).contains(&alignment));

    let buffer = swatches(&[RED, GREEN]);
    let whole = part(&buffer, 0, None);
    for (range, expected) in [
        (row(&buffer, 0), RED),
        (row(&buffer, 1), GREEN),
        (part(&buffer, ROW, None), GREEN),
        (whole.clone(), RED),
        (part(&buffer, 256, None), GREEN),
        (part(&buffer, 0, Some(256)), RED),
    ] {
        assert_eq!(swatch(&mut stage, vec![("swatch", range)]).await, expected);
    }
    let both = [("whole", whole), ("part", row(&buffer, 1))];
    assert_eq!(swatch(&mut stage, both.to_vec()).await, YELLOW);
    let [whole, part_only] = both;
    assert_eq!(swatch(&mut stage, vec![part_only, whole]).await, YELLOW);

    for (range, expected) in [
        (part(&buffer, alignment / 2, Some(16)), "no multiple of"),
        (
            part(&buffer, ROW, Some(ROW + 1)),
            "not inside of its buffer",
        ),
        (part(&buffer, 2 * ROW, None), "not inside of its buffer"),
        (part(&buffer, ROW, Some(8)), "needs 16 bytes"),
    ] {
        let mesh = swatch_mesh(vec![("swatch", range)]);
        let error = failure(&mut stage, mesh.clone()).await;
        assert!(error.contains(expected), "{error}");
        assert_eq!(failure(&mut stage, with_resources(mesh)).await, error);
    }
}

/// No multiple of 16 bytes, which WebGL2 would not take.
async fn uniforms_can_have_any_size(backend: Backends) {
    let mut stage = stage(backend).await;
    let wgsl = "
        struct Look { uRed: f32, uShift: vec2f, uBlue: f32 }
        struct Unused { look: Look }
        @group(2) @binding(0) var<uniform> look: Look;
        fn color(look: Look) -> vec4f {
            return vec4f(look.uRed, look.uShift.x - look.uShift.y, look.uBlue, 1.0);
        }
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment fn fs_main() -> @location(0) vec4f {
            var copy: Unused;
            copy.look = look;
            return color(copy.look);
        }";
    let shader = Shader::new(source(wgsl));
    let purple = [[255, 0, 255, 255]; 16];
    let group = UniformGroup::new([
        ("uRed", UniformValue::F32(1.0)),
        ("uShift", [3.0, 3.0].into()),
        ("uBlue", UniformValue::F32(1.0)),
    ]);
    let with = |resource| Mesh::new(everything(), shader.clone().with("look", resource));
    let mesh = with(ShaderResource::Uniforms(group));
    assert_eq!(colors_of(&mut stage, mesh).await, purple);

    // Buffers that end with the last member, and a part of one.
    let values = [1.0, 0.0, 3.0, 3.0, 1.0, 0.0];
    let exact = floats(BufferUsage::Uniform, &values);
    let mesh = with(ShaderResource::Buffer(exact.clone()));
    assert_eq!(colors_of(&mut stage, mesh.clone()).await, purple);
    exact.write(8, bytemuck::bytes_of(&4.0_f32)).unwrap();
    assert_eq!(colors_of(&mut stage, mesh).await, [WHITE; 16]);
    let at_the_end = [&[0.0; 64], values.as_slice()].concat();
    let mut mesh = Mesh::new(everything(), shader.clone());
    let buffer = floats(BufferUsage::Uniform, &at_the_end);
    mesh.ranges = vec![("look", part(&buffer, 256, Some(24)))];
    assert_eq!(colors_of(&mut stage, mesh).await, purple);

    // What is missing is that of the struct as it was written.
    let small = floats(BufferUsage::Uniform, &values[..4]);
    let error = failure(&mut stage, with(ShaderResource::Buffer(small))).await;
    assert!(error.contains("needs 24 bytes, but only 16"), "{error}");
}

/// The struct is changed for WebGL2, but not where anything is.
async fn errors_have_the_line_of_the_source(backend: Backends) {
    let mut stage = stage(backend).await;
    let source = source(
        "struct Look { uRed: f32 }
        @group(2) @binding(0) var<uniform> look: Look;
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment fn fs_main() -> @location(0) vec4f {
            return vec4f(look.uGreen);
        }",
    );
    let lines = source.wgsl().lines();
    let line = 1 + lines.take_while(|line| !line.contains("uGreen")).count();
    let look = UniformGroup::new([("uRed", UniformValue::F32(1.0))]);
    let shader = Shader::new(source).with("look", ShaderResource::Uniforms(look));
    let mesh = Mesh::new(everything(), shader);
    // Browsers tell with a delay what is wrong.
    failure(&mut stage, mesh.clone()).await;
    let error = failure(&mut stage, mesh).await;
    for expected in [format!(":{line}:"), "uGreen".to_owned()] {
        assert!(error.contains(&expected), "{expected} in {error}");
    }
}

async fn every_change_arrives(backend: Backends) {
    let mut stage = stage(backend).await;
    let check = async |stage: &mut Stage, buffer: &Buffer, index, expected| {
        let range = row(buffer, index);
        assert_eq!(swatch(stage, vec![("swatch", range)]).await, expected);
    };
    // Before anything is drawn.
    let fresh = swatches(&[NOTHING, NOTHING]);
    write_row(&fresh, 0, BLUE);
    write_row(&fresh, 1, WHITE);
    check(&mut stage, &fresh, 0, BLUE).await;
    check(&mut stage, &fresh, 1, WHITE).await;

    // Between two frames.
    let buffer = swatches(&[RED, GREEN]);
    check(&mut stage, &buffer, 0, RED).await;
    write_row(&buffer, 0, BLUE);
    write_row(&buffer, 1, WHITE);
    check(&mut stage, &buffer, 0, BLUE).await;
    check(&mut stage, &buffer, 1, WHITE).await;

    // While something else is drawn.
    write_row(&buffer, 0, GREEN);
    check(&mut stage, &fresh, 0, BLUE).await;
    write_row(&buffer, 1, RED);
    check(&mut stage, &buffer, 0, GREEN).await;
    check(&mut stage, &buffer, 1, RED).await;

    // Behind the old end.
    let small = swatches(&[RED]);
    check(&mut stage, &small, 0, RED).await;
    let mut grown = small.read(<[u8]>::to_vec);
    grown.resize(2 * ROW, 0);
    small.replace(grown).unwrap();
    write_row(&small, 1, GREEN);
    check(&mut stage, &small, 1, GREEN).await;
    check(&mut stage, &small, 0, RED).await;

    // All of it after a part of it.
    write_row(&buffer, 1, WHITE);
    let other = swatches(&[BLUE, GREEN]).read(<[u8]>::to_vec);
    buffer.replace(other).unwrap();
    check(&mut stage, &buffer, 0, BLUE).await;
    check(&mut stage, &buffer, 1, GREEN).await;
}

async fn every_renderer_gets_the_changes(backend: Backends) {
    let mut first = stage(backend).await;
    let mut second = stage(backend).await;
    let buffer = swatches(&[RED]);
    for color in [RED, BLUE] {
        write_row(&buffer, 0, color);
        for stage in [&mut first, &mut second] {
            let range = row(&buffer, 0);
            assert_eq!(swatch(stage, vec![("swatch", range)]).await, color);
        }
    }
}

async fn indices_can_change_in_parts(backend: Backends) {
    let mut stage = stage(backend).await;
    let mut mesh = swatch_mesh(vec![("swatch", row(&swatches(&[RED]), 0))]);
    let order = indices(&[0; 6]);
    mesh.geometry.indices = Some(order.clone());
    assert_eq!(colors_of(&mut stage, mesh.clone()).await, [NOTHING; 16]);
    let write = |offset, values: [u32; 3]| {
        order.write(offset, bytemuck::bytes_of(&values)).unwrap();
    };
    write(0, [0, 1, 2]);
    write(12, [0, 2, 3]);
    assert_eq!(colors_of(&mut stage, mesh).await, [RED; 16]);
}

/// Shows eight integers as the red of eight pixels.
fn numbers_mesh(numbers: &Buffer) -> Mesh {
    let shader = Shader::new(source(
        "@group(2) @binding(0) var<uniform> numbers: array<vec4u, 2>;
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment fn fs_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
            let index = u32(position.x);
            return vec4f(f32(numbers[index / 4u][index % 4u]) / 255.0, 0.0, 0.0, 1.0);
        }",
    ));
    let shader = shader.with("numbers", ShaderResource::Buffer(numbers.clone()));
    Mesh::new(everything(), shader)
}

async fn numbers_in(stage: &mut Stage, buffer: &Buffer) -> Vec<u8> {
    show(stage, Matrix::IDENTITY, vec![numbers_mesh(buffer)]);
    let shown = stage.capture(8, 1).await;
    shown.pixels.iter().step_by(4).copied().collect()
}

async fn bytes_can_be_written_and_copied(backend: Backends) {
    let mut stage = stage(backend).await;
    let empty = |size| Buffer::new(BufferUsage::Uniform, vec![0; size]);
    let buffer = empty(32);
    let values: [u32; 6] = [0xdead, 0xbeef, 1, 2, 3, 0xcafe];
    let middle = bytemuck::cast_slice(&values[2..5]);
    buffer.write(8, middle).unwrap();
    assert_eq!(
        numbers_in(&mut stage, &buffer).await,
        [0, 0, 1, 2, 3, 0, 0, 0]
    );

    let (from, to) = (empty(32), empty(32));
    let values: [u32; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
    from.write(0, bytemuck::bytes_of(&values)).unwrap();
    from.read(|bytes| to.write(16, &bytes[8..20])).unwrap();
    assert_eq!(numbers_in(&mut stage, &to).await, [0, 0, 0, 0, 3, 4, 5, 0]);

    // Vertices and indices that were empty at first, in a buffer that is larger than needed.
    let mut mesh = swatch_mesh(vec![("swatch", row(&swatches(&[WHITE]), 0))]);
    let small = mesh.geometry.attributes[0].buffer.clone();
    let grown = Buffer::new(BufferUsage::Vertex, vec![0; 64]);
    small.read(|bytes| grown.write(0, bytes)).unwrap();
    mesh.geometry.attributes[0].buffer = grown;
    let order = Buffer::new(BufferUsage::Index, vec![0; 24]);
    let values: [u32; 6] = [0, 1, 2, 0, 2, 3];
    order.write(0, bytemuck::bytes_of(&values)).unwrap();
    mesh.geometry.indices = Some(order);
    assert_eq!(colors_of(&mut stage, mesh).await, [WHITE; 16]);
}

/// Frees what was not used in the last minute.
async fn stage_with_clock(backend: Backends) -> (Stage, ManualClock) {
    let clock = ManualClock::default();
    let options = RendererOptions {
        clock: Rc::new(clock.clone()),
        max_idle_ms: Some(60_000.0),
        ..options(backend)
    };
    (stage_with(options).await, clock)
}

/// BufferWriteCopy.test.ts. A pipe can allocate a buffer by size alone.
/// Unlike a mesh buffer, its only copy must survive an idle collection.
async fn a_size_only_buffer_survives_collection(backend: Backends) {
    use rpixi_core::interface::{
        AlphaMode, BlendMode, ElementKey, Payload, PipeId, TextureDescriptor,
    };
    use rpixi_render::registry::{
        CustomItem, CustomPipe, DrawPass, Handle, PipeContext, TargetInfo,
    };
    use rpixi_render::wgpu;

    struct Probe {
        handle: Option<Handle<wgpu::Buffer>>,
        output: wgpu::Texture,
    }

    impl CustomPipe for Probe {
        fn prepare(
            &mut self,
            ctx: &mut PipeContext<'_>,
            _: &CustomItem<'_>,
            _: &TargetInfo,
        ) -> Result<(), RenderError> {
            if let Some(handle) = self.handle {
                let buffer = ctx.resources.buffers.touch(handle).unwrap();
                let mut encoder = ctx.gpu.device().create_command_encoder(&Default::default());
                encoder.copy_buffer_to_texture(
                    wgpu::TexelCopyBufferInfo {
                        buffer,
                        layout: Default::default(),
                    },
                    self.output.as_image_copy(),
                    self.output.size(),
                );
                ctx.gpu.submit([encoder.finish()]);
            } else {
                let descriptor = wgpu::BufferDescriptor {
                    label: None,
                    size: 32,
                    usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                };
                let handle = ctx.resources.create_buffer(ctx.gpu, &descriptor);
                let buffer = ctx.resources.buffers.get(handle).unwrap();
                let bytes = bytemuck::bytes_of(&[1_u32, 2, 3, 4]);
                ctx.gpu.queue().write_buffer(buffer, 0, bytes);
                self.handle = Some(handle);
            }
            Ok(())
        }

        fn draw(
            &mut self,
            _: &mut PipeContext<'_>,
            _: &mut DrawPass<'_>,
            _: &CustomItem<'_>,
            _: &TargetInfo,
        ) -> Result<(), RenderError> {
            unreachable!()
        }

        fn reset(&mut self) {
            self.handle = None;
        }
    }

    let (mut stage, clock) = stage_with_clock(backend).await;
    // Straight alpha lets the test read the eight words without color conversion.
    let descriptor = TextureDescriptor {
        alpha_mode: AlphaMode::Straight,
        ..TextureDescriptor::new(8, 1)
    };
    let id = stage.builder.textures.create_target(descriptor).unwrap();
    let output = stage.renderer.texture(&stage.builder.textures, id).unwrap();
    let pipe = PipeId("size-only");
    stage.renderer.extensions().add_pipe(
        pipe,
        Probe {
            handle: None,
            output,
        },
    );
    let mesh = numbers_mesh(&Buffer::new(BufferUsage::Uniform, vec![0; 32]));
    let node = stage.builder.node();
    stage.write(|writer| {
        writer.begin_node(node);
        writer.custom(ElementKey(0), pipe, BlendMode::Normal, Payload::new(()))?;
        writer.custom(ElementKey(1), ID, BlendMode::Normal, Payload::new(mesh))
    });
    stage.renderer.upload(&mut stage.builder.frame()).unwrap();
    let before = stage.renderer.stats().live_buffers;
    clock.advance(60_001.);
    stage.renderer.collect_garbage();
    // The mesh still owns its vertices, indices and uniform, so all three can be uploaded again.
    assert_eq!(stage.renderer.stats().live_buffers, before - 3);
    stage.renderer.upload(&mut stage.builder.frame()).unwrap();
    assert_eq!(stage.renderer.stats().buffer_uploads, 3);
    let expected = [1_u32, 2, 3, 4, 0, 0, 0, 0];
    assert_eq!(stage.read(id).await.pixels, bytemuck::bytes_of(&expected));
}

async fn only_new_bytes_are_uploaded(backend: Backends) {
    let (mut stage, clock) = stage_with_clock(backend).await;
    let numbers = |values: &[u32]| {
        values
            .iter()
            .flat_map(|value| value.to_ne_bytes())
            .collect()
    };
    let buffer = Buffer::new(BufferUsage::Uniform, numbers(&[1, 2, 3, 4, 5, 6, 7, 8]));
    let mesh = numbers_mesh(&buffer);
    show(&mut stage, Matrix::IDENTITY, vec![mesh]);
    let check = async |stage: &mut Stage, bytes: u64, expected: [u8; 8]| {
        let shown = stage.capture(8, 1).await;
        let reds: Vec<_> = shown.pixels.iter().step_by(4).copied().collect();
        assert_eq!(reds, expected);
        let stats = stage.renderer.stats();
        assert_eq!(stats.uploaded_bytes, bytes);
        assert_eq!(stats.buffer_uploads, u32::from(bytes > 0));
        stats.live_buffers
    };
    stage.capture(8, 1).await;
    let live = check(&mut stage, 0, [1, 2, 3, 4, 5, 6, 7, 8]).await;
    // A part goes to its own place.
    buffer.write(8, &numbers(&[9, 10]) as &Vec<u8>).unwrap();
    check(&mut stage, 8, [1, 2, 9, 10, 5, 6, 7, 8]).await;
    // New contents of the same size, and of another one.
    buffer.replace(numbers(&[8, 7, 6, 5, 4, 3, 2, 1])).unwrap();
    assert_eq!(check(&mut stage, 32, [8, 7, 6, 5, 4, 3, 2, 1]).await, live);
    buffer.replace(numbers(&[3; 12])).unwrap();
    assert_eq!(check(&mut stage, 48, [3; 8]).await, live);
    buffer.replace(numbers(&[4; 8])).unwrap();
    assert_eq!(check(&mut stage, 32, [4; 8]).await, live);
    buffer.write(0, &numbers(&[5, 6]) as &Vec<u8>).unwrap();
    assert_eq!(check(&mut stage, 8, [5, 6, 4, 4, 4, 4, 4, 4]).await, live);

    // It is freed with its last owner.
    show(&mut stage, Matrix::IDENTITY, Vec::new());
    drop(buffer);
    clock.advance(31_000.0);
    stage.capture(1, 1).await;
    // The vertices and indices are gone too.
    assert_eq!(stage.renderer.stats().live_buffers, live - 3);
}

/// The copies on the GPU can disappear at any time, which nobody should notice.
async fn freed_copies_come_back(backend: Backends) {
    let (mut stage, clock) = stage_with_clock(backend).await;
    let shader = |group: &UniformGroup| {
        let source = source(
            "struct Colors { uFirst: vec4f, uSecond: vec4f }
            @group(2) @binding(0) var<uniform> colors: Colors;
            @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
                return vec4f(aPosition, 0.0, 1.0);
            }
            @fragment fn fs_main() -> @location(0) vec4f {
                return colors.uFirst + colors.uSecond;
            }",
        );
        Shader::new(source).with("colors", ShaderResource::Uniforms(group.clone()))
    };
    let group = |first: [f32; 4], second: [f32; 4]| {
        UniformGroup::new([
            ("uFirst", UniformValue::from(first)),
            ("uSecond", second.into()),
        ])
    };
    let red = group([1.0, 0.0, 0.0, 0.5], [0.0, 0.0, 0.0, 0.5]);
    assert_eq!(red.get("uSecond"), Some([0.0, 0.0, 0.0, 0.5].into()));
    let mut mesh = Mesh::new(everything(), shader(&red));
    assert_eq!(colors_of(&mut stage, mesh.clone()).await, [RED; 16]);
    let live = stage.renderer.stats().live_buffers;

    // Nothing is freed while it is used, even if it is never uploaded again.
    for _ in 0..4 {
        clock.advance(31_000.0);
        stage.capture(4, 4).await;
        let stats = stage.renderer.stats();
        assert_eq!((stats.live_buffers, stats.buffer_uploads), (live, 0));
    }
    show(&mut stage, Matrix::IDENTITY, Vec::new());
    for _ in 0..3 {
        clock.advance(31_000.0);
        stage.capture(1, 1).await;
    }
    assert!(stage.renderer.stats().live_buffers < live);
    assert_eq!(colors_of(&mut stage, mesh.clone()).await, [RED; 16]);

    // Another group takes over, and the old one does not matter any more.
    let green = group([0.0, 0.5, 0.0, 1.0], [0.0, 0.5, 0.0, 0.0]);
    mesh.shader
        .set("colors", ShaderResource::Uniforms(green.clone()));
    assert_eq!(colors_of(&mut stage, mesh.clone()).await, [GREEN; 16]);
    red.set("uFirst", [0.0; 4]).unwrap();
    drop(red);
    for _ in 0..3 {
        clock.advance(31_000.0);
        assert_eq!(stage.capture(4, 4).await.pixels[..4], GREEN);
        assert_eq!(stage.renderer.stats().buffer_uploads, 0);
    }
    green.set("uSecond", [1.0, 0.5, 0.0, 0.0]).unwrap();
    assert_eq!(stage.capture(1, 1).await.pixels, YELLOW);
}

async fn textures_of_shaders_can_change(backend: Backends) {
    let mut stage = stage(backend).await;
    let library = &mut stage.builder.textures;
    let [first, second] = [[RED, GREEN], [BLUE, WHITE]].map(|pixels| texture(library, 2, &pixels));
    let source = source(
        "@group(2) @binding(0) var uTexture: texture_2d<f32>;
        @group(2) @binding(1) var uSampler: sampler;
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment fn fs_main() -> @location(0) vec4f {
            // Right of the texture, but close to its left side if it is repeated.
            return textureSample(uTexture, uSampler, vec2f(1.25, 0.5));
        }",
    );
    let nearest = |wrap| ShaderResource::Sampler(SamplerStyle::new(wrap, ScaleMode::Nearest));
    let shader = Shader::new(source)
        .with("uTexture", ShaderResource::Texture(first))
        .with("uSampler", nearest(WrapMode::ClampToEdge));
    let mut mesh = Mesh::new(everything(), shader);
    assert!(matches!(
        mesh.shader.get("uTexture"),
        Some(ShaderResource::Texture(id)) if *id == first
    ));
    assert!(mesh.shader.get("typo").is_none());
    assert_eq!(colors_of(&mut stage, mesh.clone()).await, [GREEN; 16]);
    for (id, wrap, expected) in [
        (second, WrapMode::ClampToEdge, WHITE),
        (first, WrapMode::ClampToEdge, GREEN),
        (first, WrapMode::Repeat, RED),
        (second, WrapMode::Repeat, BLUE),
        (first, WrapMode::ClampToEdge, GREEN),
    ] {
        mesh.shader.set("uTexture", ShaderResource::Texture(id));
        mesh.shader.set("uSampler", nearest(wrap));
        assert_eq!(colors_of(&mut stage, mesh.clone()).await, [expected; 16]);
    }

    // Unloading is not noticed, destroying is.
    stage.builder.textures.unload(first).unwrap();
    assert_eq!(colors_of(&mut stage, mesh.clone()).await, [GREEN; 16]);
    stage.builder.textures.destroy(first);
    let error = failure(&mut stage, mesh.clone()).await;
    assert!(error.contains("`uTexture` was destroyed"), "{error}");
    mesh.shader.set("uTexture", ShaderResource::Texture(second));
    assert_eq!(colors_of(&mut stage, mesh.clone()).await, [WHITE; 16]);
    mesh.shader.resources.retain(|(name, _)| name != "uTexture");
    let error = failure(&mut stage, mesh).await;
    assert!(
        error.contains("nothing was given for `uTexture`"),
        "{error}"
    );
}

/// Like a texture of a sprite, one that only a shader uses is not idle.
async fn textures_of_shaders_stay_while_used(backend: Backends) {
    let (mut stage, clock) = stage_with_clock(backend).await;
    let library = &mut stage.builder.textures;
    let [first, second] = [RED, GREEN].map(|color| texture(library, 1, &[color]));
    let source = source(
        "@group(2) @binding(0) var uTexture: texture_2d<f32>;
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, 0.0, 1.0);
        }
        @fragment fn fs_main() -> @location(0) vec4f {
            return textureLoad(uTexture, vec2i(0), 0);
        }",
    );
    let shader = Shader::new(source).with("uTexture", ShaderResource::Texture(first));
    let mut mesh = Mesh::new(everything(), shader);
    // Also one that takes the place of another.
    for (id, expected) in [(first, RED), (second, GREEN)] {
        mesh.shader.set("uTexture", ShaderResource::Texture(id));
        assert_eq!(colors_of(&mut stage, mesh.clone()).await, [expected; 16]);
        for _ in 0..4 {
            clock.advance(31_000.0);
            assert_eq!(stage.capture(1, 1).await.pixels, expected);
            assert_eq!(stage.renderer.stats().texture_uploads, 0);
        }
    }
}

on_all_backends!(
    ranges_are_bound_on_their_own,
    uniforms_can_have_any_size,
    errors_have_the_line_of_the_source,
    every_change_arrives,
    every_renderer_gets_the_changes,
    indices_can_change_in_parts,
    bytes_can_be_written_and_copied,
    a_size_only_buffer_survives_collection,
    only_new_bytes_are_uploaded,
    freed_copies_come_back,
    textures_of_shaders_can_change,
    textures_of_shaders_stay_while_used,
);
