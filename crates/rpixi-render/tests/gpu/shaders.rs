//! Custom pipes and filters, and the shaders they draw with.

use std::cell::Cell;
use std::rc::Rc;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, Buffer, BufferUsage, ElementKey, Filter, FilterProgram, Geometry, Payload,
    RenderError, Renderer, SectionKind, Shader, ShaderOverrides, ShaderResource, ShaderSource,
    State, Topology, UniformGroup, UniformValue,
};
use rpixi_core::math::Matrix;
use rpixi_render::registry::{FilterPass, FilterPipe, PipeContext};
use rpixi_render::shader::{ShaderCall, ShaderInput};
use rpixi_render::wgpu::{self, Backends};

use crate::harness::*;
use crate::meshes::*;

const TEXTURED: &str = "
struct Look { uTint: vec4f, uShift: vec2f }
@group(2) @binding(2) var uTextureSampler: sampler;
@group(2) @binding(1) var uTexture: texture_2d<f32>;
@group(2) @binding(0) var<uniform> look: Look;

struct Varying { @builtin(position) position: vec4f, @location(0) uv: vec2f }

@vertex
fn vs_main(@location(0) aUV: vec2f, @location(1) aPosition: vec2f) -> Varying {
    let local = localUniforms.uTransformMatrix * vec3f(aPosition + look.uShift, 1.0);
    let world = globalUniforms.uWorldTransformMatrix * local;
    let clip = globalUniforms.uProjectionMatrix * world;
    return Varying(vec4f(clip.xy, 0.0, 1.0), aUV);
}

@fragment
fn fs_main(in: Varying) -> @location(0) vec4f {
    return textureSample(uTexture, uTextureSampler, in.uv) * look.uTint * localUniforms.uColor;
}
";

fn look() -> UniformGroup {
    UniformGroup::new([
        ("uTint", UniformValue::from([1.0; 4])),
        ("uShift", [0.0, 0.0].into()),
    ])
}

async fn resources_are_found_by_name(backend: Backends) {
    let mut stage = stage(backend).await;
    let colors = texture(&mut stage.builder.textures, 2, &[RED, GREEN, BLUE, WHITE]);
    let look = look();
    let shader = Shader::new(source(TEXTURED))
        // The shader does not have this one.
        .with("aTexture", ShaderResource::Texture(colors))
        .with("uTexture", ShaderResource::Texture(colors))
        .with("look", ShaderResource::Uniforms(look.clone()));
    let geometry = square();
    let vertices = geometry.attributes[0].buffer.clone();
    let mesh = Mesh::new(geometry, shader);
    show(
        &mut stage,
        Matrix::new(1.0, 0.0, 0.0, 1.0, 1.0, 0.0),
        vec![mesh],
    );
    assert_eq!(rows(&stage.capture(4, 3).await), [".RG.", ".BW.", "...."]);
    assert_eq!(stage.renderer.stats().draw_calls, 1);

    // Nothing is uploaded twice.
    assert_eq!(rows(&stage.capture(4, 3).await), [".RG.", ".BW.", "...."]);
    let uploads = |stage: &Stage| {
        let stats = stage.renderer.stats();
        (
            stats.buffer_uploads,
            stats.uploaded_bytes,
            stats.texture_uploads,
        )
    };
    assert_eq!(uploads(&stage), (0, 0, 0));

    // Uniforms and vertices can change without anyone being told.
    look.set("uShift", [0.0, 1.0]).unwrap();
    look.set("uTint", [1.0, 0.0, 0.0, 1.0]).unwrap();
    assert_eq!(rows(&stage.capture(4, 3).await), ["....", ".RK.", ".KR."]);
    assert_eq!(uploads(&stage), (1, 32, 0));
    // Both vertices on the right side move, but not what is between them.
    vertices.write(16, bytemuck::bytes_of(&4.0_f32)).unwrap();
    vertices.write(32, bytemuck::bytes_of(&4.0_f32)).unwrap();
    look.set("uTint", [1.0; 4]).unwrap();
    assert_eq!(rows(&stage.capture(4, 3).await), ["....", ".RRG", ".BBW"]);
    assert_eq!(uploads(&stage), (3, 32 + 4 + 4, 0));
}

/// WebGL2 takes them from the last corner by default.
async fn flat_values_come_from_the_first_corner(backend: Backends) {
    let mut stage = stage(backend).await;
    show(&mut stage, Matrix::IDENTITY, vec![first_corner()]);
    assert_eq!(rows(&stage.capture(2, 2).await), ["KK"; 2]);
}

async fn instances_have_their_own_attributes(backend: Backends) {
    let mut stage = stage(backend).await;
    let plain = source(PLAIN);
    let unit = [0.0, 0.0, 1.0, 1.0];
    let three = flat(
        &plain,
        unit,
        0.0,
        &[0.0, 0.0, 2.0, 0.0, 1.0, 1.0],
        OPAQUE_RED,
    );
    let mut strip = flat(&plain, unit, 0.0, &[3.0, 0.0], OPAQUE_GREEN);
    // Strips with indices need another pipeline than those without.
    strip.geometry.indices = Some(indices(&[0, 1, 2, 3]));
    // More than there are would be an error of the GPU.
    strip.geometry.instance_count = Some(100);
    strip.geometry.count = Some(100);
    show(&mut stage, Matrix::IDENTITY, vec![three, strip]);
    assert_eq!(rows(&stage.capture(4, 2).await), ["R.RG", ".R.."]);
}

async fn depth_and_culling_follow_the_state(backend: Backends) {
    for antialias in [false, true] {
        let mut stage = stage(backend).await;
        let plain = source(PLAIN);
        let deep = State {
            depth_test: true,
            ..State::default()
        };
        let still = [0.0, 0.0];
        let mesh = |area, z, color, state| Mesh {
            state,
            ..flat(&plain, area, z, &still, color)
        };
        let front = mesh([0.0, 0.0, 2.0, 1.0], 0.2, OPAQUE_RED, deep);
        let behind = mesh([1.0, 0.0, 2.0, 1.0], 0.6, OPAQUE_GREEN, deep);
        // Content without the test leaves no depth behind, so it does not hide what comes after it.
        let corner = [3.0, 0.0, 1.0, 1.0];
        let without_test = mesh(corner, 0.0, OPAQUE_GREEN, State::default());
        let after_it = mesh(corner, 0.9, [0.0, 0.0, 1.0, 1.0], deep);
        // Neither does content with the test if it does not write.
        let next = [2.0, 1.0, 1.0, 1.0];
        let test_only = State {
            depth_test: true,
            ..State::DEFAULT_2D
        };
        let without_depth = mesh(next, 0.1, OPAQUE_RED, test_only);
        let behind_it = mesh(next, 0.5, OPAQUE_GREEN, deep);
        // Seen from the front, the strip goes around like a clock... unless it is told otherwise.
        let culling = |clockwise_front_face| State {
            culling: true,
            clockwise_front_face,
            ..State::default()
        };
        let one = [0.0, 1.0, 1.0, 1.0];
        let two = [1.0, 1.0, 1.0, 1.0];
        let meshes = vec![
            front,
            behind,
            without_test,
            after_it,
            without_depth,
            behind_it,
            mesh(one, 0.0, OPAQUE_RED, culling(false)),
            mesh(two, 0.0, OPAQUE_RED, culling(true)),
        ];
        show(&mut stage, Matrix::IDENTITY, meshes);
        let options = rpixi_core::interface::CaptureOptions {
            antialias,
            ..image(4, 2)
        };
        let shown = stage.capture_with(&options).await;
        assert_eq!(rows(&shown), ["RRGB", "R.G."], "{antialias}");
    }
}

/// Two times the same tilted square: without an offset, the second one is not in front of the first.
async fn offsets_push_slopes_away(backend: Backends) {
    let mut stage = stage(backend).await;
    let plain = source(PLAIN);
    let corners = [0.0, 0.0, 0.2, 0.0, 1.0, 0.2, 1.0, 0.0, 0.8, 1.0, 1.0, 0.8];
    let corners = floats(BufferUsage::Vertex, &corners);
    let mesh = |color, polygon_offset| {
        let mut mesh = flat(&plain, [0.0; 4], 0.0, &[0.0; 2], color);
        mesh.geometry.attributes[0].buffer = corners.clone();
        mesh.state = State {
            depth_test: true,
            polygon_offset,
            ..State::default()
        };
        mesh
    };
    for (offset, expected) in [(0.0, "R"), (0.5, "R"), (-0.5, "G"), (f32::NAN, "R")] {
        let meshes = vec![mesh(OPAQUE_RED, 0.0), mesh(OPAQUE_GREEN, offset)];
        show(&mut stage, Matrix::IDENTITY, meshes);
        assert_eq!(rows(&stage.capture(1, 1).await), [expected], "{offset}");
    }
}

async fn constants_can_be_replaced(backend: Backends) {
    let mut stage = stage(backend).await;
    let color = "return select(vec4f(1.0 - GREEN, GREEN, 0.0, 1.0), color, IS_PLAIN)";
    let source = source(&format!(
        "override GREEN: f32 = 0.0; override IS_PLAIN: bool = false; {}",
        PLAIN.replace("return color", color)
    ));
    let mesh = |x: f32, overrides: &[(&str, f64)]| {
        let mut mesh = flat(&source, [x, 0.0, 1.0, 1.0], 0.0, &[0.0, 0.0], [1.0; 4]);
        mesh.shader.overrides = ShaderOverrides::new(overrides.iter().copied());
        mesh
    };
    let meshes = vec![
        mesh(0.0, &[]),
        mesh(1.0, &[("GREEN", 1.0)]),
        mesh(2.0, &[("GREEN", 1.0), ("IS_PLAIN", 1.0)]),
        mesh(3.0, &[]),
    ];
    show(&mut stage, Matrix::IDENTITY, meshes);
    assert_eq!(rows(&stage.capture(4, 1).await), ["RGWR"]);
    for (name, value, expected) in [
        ("RED", 1.0, ""),
        ("GREEN", f64::NAN, "`GREEN` cannot be NaN"),
        ("GREEN", f64::NEG_INFINITY, "`GREEN` cannot be -inf"),
    ] {
        let wrong = (name, value);
        show(&mut stage, Matrix::IDENTITY, vec![mesh(0.0, &[wrong])]);
        let mut frame = stage.builder.frame();
        let result = stage.renderer.capture(&mut frame, &image(1, 1)).await;
        let error = result.unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}

async fn mistakes_in_shaders_are_errors(backend: Backends) {
    let mut stage = stage(backend).await;
    let plain = source(PLAIN);
    let good = || flat(&plain, [0.0, 0.0, 1.0, 1.0], 0.0, &[0.0, 0.0], OPAQUE_RED);
    let colors = texture(&mut stage.builder.textures, 1, &[RED]);
    let missing = {
        let mut mesh = good();
        mesh.shader.resources.clear();
        mesh
    };
    let wrong_kind = {
        let mut mesh = good();
        mesh.shader.set("color", ShaderResource::Texture(colors));
        mesh
    };
    let too_small = {
        let mut mesh = good();
        let small = Buffer::new(BufferUsage::Uniform, vec![0; 8]);
        mesh.shader.set("color", ShaderResource::Buffer(small));
        mesh
    };
    let no_attribute = {
        let mut mesh = good();
        mesh.geometry.attributes.pop();
        mesh
    };
    let broken = |wgsl: &str| {
        let mut mesh = good();
        mesh.shader.source = source(wgsl);
        mesh
    };
    for (mesh, expected) in [
        (missing, "nothing was given for `color`"),
        (wrong_kind, "another type"),
        (too_small, "needs 16 bytes"),
        (no_attribute, "no attribute `aShift`"),
        (
            broken(&PLAIN.replace("color: vec4f;", "color: f32;")),
            "put it into a struct",
        ),
        (broken("@vertex fn vs_main( {"), ""),
        (broken(&PLAIN.replace("return color", "return colour")), ""),
        (broken(&PLAIN.replace("fs_main", "other")), ""),
    ] {
        show(&mut stage, Matrix::IDENTITY, vec![mesh, good()]);
        let mut frame = stage.builder.frame();
        let error = stage.renderer.capture(&mut frame, &image(1, 1)).await;
        let error = error.unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
    show(&mut stage, Matrix::IDENTITY, vec![good()]);
    assert_eq!(rows(&stage.capture(2, 1).await), ["R."]);
}

/// Shows a texture with a shader that ends with this function, and moved by some pixels of the input.
pub struct Show {
    source: ShaderSource,
    /// Draws more than the area, in units.
    pub spread: f32,
    /// What the last pass got.
    pub followed: Rc<Cell<Option<Matrix>>>,
}

impl Show {
    pub fn new(color: &str) -> Self {
        let wgsl = "
            struct Place { area: vec4f, uvs: vec4f, projection: mat3x3f, shift: vec2f }
            @group(0) @binding(0) var<uniform> place: Place;
            @group(0) @binding(1) var uTexture: texture_2d<f32>;
            @group(0) @binding(2) var uSampler: sampler;
            @group(0) @binding(3) var uBackdrop: texture_2d<f32>;

            struct Varying { @builtin(position) position: vec4f, @location(0) uv: vec2f }

            @vertex
            fn vs_main(@builtin(vertex_index) index: u32) -> Varying {
                let corner = vec2f(f32(index & 1u), f32(index >> 1u));
                let position = place.projection * vec3f(place.area.xy + corner * place.area.zw, 1.0);
                let uv = place.uvs.xy + corner * place.uvs.zw - place.shift;
                return Varying(vec4f(position.xy, 0.0, 1.0), uv);
            }

            @fragment
            fn fs_main(in: Varying) -> @location(0) vec4f {
                let texel = textureSample(uTexture, uSampler, in.uv);
                let behind = textureSample(uBackdrop, uSampler, in.uv);
                return COLOR;
            }";
        Self {
            source: ShaderSource::new("show", wgsl.replace("COLOR", color)),
            spread: 0.0,
            followed: Rc::default(),
        }
    }
}

impl FilterPipe for Show {
    fn apply(
        &mut self,
        ctx: &mut PipeContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
        pass: &FilterPass<'_>,
    ) -> Result<(), RenderError> {
        let shift = pass.parameters.get::<f32>().copied().unwrap_or(0.0);
        self.followed.set(pass.followed);
        let [u, v, width, height] = pass.input_uvs();
        let [across, down] = [width / pass.area.width, height / pass.area.height];
        let [across, down] = [across, down].map(|scale| scale * self.spread);
        let mut area = pass.area;
        area.pad(self.spread, self.spread);
        let Matrix { a, b, c, d, tx, ty } = pass.target.projection;
        let pixel = 1.0 / pass.input.texture().width() as f32;
        #[rustfmt::skip]
        let place = [
            area.x, area.y, area.width, area.height,
            u - across, v - down, width + 2.0 * across, height + 2.0 * down,
            a, b, 0.0, 0.0,
            c, d, 0.0, 0.0,
            tx, ty, 1.0, 0.0,
            shift * pixel, 0.0, 0.0, 0.0,
        ];
        let geometry = Geometry {
            topology: Topology::TriangleStrip,
            count: Some(4),
            ..Geometry::default()
        };
        let inputs = [
            ("place", ShaderInput::Uniforms(bytemuck::cast_slice(&place))),
            ("uTexture", ShaderInput::Texture(pass.input)),
            (
                "uBackdrop",
                ShaderInput::Texture(pass.backdrop.unwrap_or(pass.input)),
            ),
        ];
        let shader =
            Shader::new(self.source.clone()).with("uSampler", ShaderResource::Sampler(NEAREST));
        let call = ShaderCall {
            inputs: &inputs,
            ..ShaderCall::new(&shader, &geometry)
        };
        let prepared = ctx.prepare_shader(&call, &pass.target)?.unwrap();
        prepared.draw(&mut pass.begin(encoder), ctx.stats);
        Ok(())
    }

    fn reset(&mut self) {}
}

async fn filters_get_the_content_of_their_section(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let extensions = stage.renderer.extensions();
    assert!(extensions.add_filter(ID, Show::new("texel.grba")).is_none());
    let filter = |shift: f32| {
        Filter::new(FilterProgram::Pipe {
            pipe: ID,
            parameters: Payload::new(shift),
        })
    };
    let node = stage.builder.node();
    let draw_with = |stage: &mut Stage, filters: Vec<Filter>| {
        stage.write(|writer| {
            writer.begin_node(node);
            writer.element(&colored(0, [0.0, 0.0, 5.0, 1.0], [0.0, 0.0, 1.0, 1.0]))?;
            let filters = filters.into();
            writer.begin_section(SectionKind::Filter { filters })?;
            writer.element(&colored(1, [1.0, 0.0, 1.0, 1.0], OPAQUE_RED))?;
            writer.element(&colored(2, [2.0, 0.0, 1.0, 1.0], OPAQUE_GREEN))?;
            writer.end_section()?;
            writer.element(&colored(3, [4.0, 0.0, 1.0, 1.0], [1.0; 4]))?;
            Ok(())
        });
        let bounds = Bounds::new(1.0, 0.0, 4.0, 1.0);
        let set = &mut stage.root().instructions;
        let (index, _) = set.sections_with_index().next().unwrap();
        set.set_section_bounds(index, bounds, Bounds::default());
    };
    draw_with(&mut stage, vec![filter(0.0)]);
    assert_eq!(rows(&stage.capture(5, 1).await), ["BGRBW"]);
    // The second one undoes the swap, but not the movement. Left of the input is its first column again.
    draw_with(&mut stage, vec![filter(1.0), filter(0.0)]);
    assert_eq!(rows(&stage.capture(5, 1).await), ["BRRGW"]);
}

/// What a small pass needed must not be there any more in the larger one behind it, which would be cut to its size.
async fn depth_ends_with_its_pass(backend: Backends) {
    let mut stage = stage(backend).await;
    stage
        .renderer
        .extensions()
        .add_filter(ID, Show::new("texel"));
    let deep = State {
        depth_test: true,
        ..State::default()
    };
    let mesh = Mesh {
        state: deep,
        ..flat(
            &source(PLAIN),
            [0.0, 0.0, 2.0, 2.0],
            0.5,
            &[0.0; 2],
            OPAQUE_RED,
        )
    };
    let filter = Filter::new(FilterProgram::Pipe {
        pipe: ID,
        parameters: Payload::new(0.0_f32),
    });
    let node = stage.builder.node();
    stage.write(|writer| {
        writer.begin_node(node);
        let filters = [filter].into();
        writer.begin_section(SectionKind::Filter { filters })?;
        writer.custom(ElementKey(0), ID, BlendMode::Normal, Payload::new(mesh))?;
        writer.end_section()?;
        writer.element(&colored(1, [2.0, 0.0, 30.0, 32.0], OPAQUE_GREEN))
    });
    let set = &mut stage.root().instructions;
    let (index, _) = set.sections_with_index().next().unwrap();
    set.set_section_bounds(index, Bounds::new(0.0, 0.0, 2.0, 2.0), Bounds::default());
    let shown = stage.capture(32, 32).await;
    let expected = |x, y| match (x, y) {
        (0..2, 0..2) => RED,
        (0..2, _) => [0; 4],
        _ => GREEN,
    };
    for (x, y) in (0..32).flat_map(|x| (0..32).map(move |y| (x, y))) {
        assert_eq!(pixel(&shown, x, y), expected(x, y), "{x}, {y}");
    }
}

/// Filters may draw too much, and nothing of earlier frames is left in the textures between them.
async fn filters_only_change_their_area(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let show = Show {
        spread: 1.0,
        ..Show::new("texel")
    };
    let followed = show.followed.clone();
    stage.renderer.extensions().add_filter(ID, show);
    let filter = |shift: f32, padding| Filter {
        padding,
        ..Filter::new(FilterProgram::Pipe {
            pipe: ID,
            parameters: Payload::new(shift),
        })
    };
    let node = stage.builder.node();
    let moved = Matrix::new(1.0, 0.0, 0.0, 1.0, 3.0, 4.0);
    let mut capture = async |filters: Vec<Filter>, alpha, width: f32| {
        stage.write(|writer| {
            writer.begin_node(node);
            let filters = filters.into();
            writer.begin_section(SectionKind::Filter { filters })?;
            writer.element(&colored(0, [2.0, 0.0, width, 1.0], [1.0, 0.0, 0.0, alpha]))?;
            writer.end_section()
        });
        let set = &mut stage.root().instructions;
        let (index, _) = set.sections_with_index().next().unwrap();
        set.set_section_bounds(index, Bounds::new(2.0, 0.0, 4.0, 1.0), Bounds::default());
        set.set_followed(index, vec![Some(moved)]);
        stage.capture(6, 1).await
    };
    let one = capture(vec![filter(0.0, 0.0)], 1.0, 2.0).await;
    assert_eq!(rows(&one), ["..RR.."]);
    assert_eq!(followed.get(), Some(moved));
    // Padding makes room for the movement, and adds up.
    let one = capture(vec![filter(1.0, 1.0)], 1.0, 2.0).await;
    assert_eq!(rows(&one), ["...RR."]);
    let two = || vec![filter(1.0, 1.0), filter(1.0, 1.0)];
    assert_eq!(rows(&capture(two(), 1.0, 2.0).await), ["....RR"]);
    // Would be mixed with what is there already.
    for _ in 0..3 {
        let shown = capture(two(), 0.5, 1.0).await;
        let alphas: Vec<_> = (0..6).map(|x| pixel(&shown, x, 0)[3]).collect();
        assert!(alphas[4].abs_diff(128) <= 1, "{alphas:?}");
        assert_eq!([&alphas[..4], &alphas[5..]].concat(), [0; 5]);
    }
}

/// As in PixiJS, filters are left out if their area is empty or outside of the target, but the content is drawn. It
/// can be somewhere else, because the area can be set by hand.
async fn filters_without_an_area_are_left_out(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let extensions = stage.renderer.extensions();
    extensions.add_filter(ID, Show::new("texel.grba"));
    let filter = Filter::new(FilterProgram::Pipe {
        pipe: ID,
        parameters: Payload::new(0.0_f32),
    });
    let node = stage.builder.node();
    for (bounds, expected) in [
        (Bounds::new(0.0, 0.0, 2.0, 1.0), "GG."),
        (Bounds::new(0.0, 0.0, 0.0, 1.0), "RR."),
        (Bounds::default(), "RR."),
        (Bounds::new(-9.0, 0.0, -5.0, 1.0), "RR."),
        (Bounds::new(5.0, 0.0, 9.0, 1.0), "RR."),
    ] {
        stage.write(|writer| {
            writer.begin_node(node);
            let filters = [filter.clone()].into();
            writer.begin_section(SectionKind::Filter { filters })?;
            writer.element(&colored(0, [0.0, 0.0, 2.0, 1.0], OPAQUE_RED))?;
            writer.end_section()
        });
        let set = &mut stage.root().instructions;
        let (index, _) = set.sections_with_index().next().unwrap();
        set.set_section_bounds(index, bounds.clone(), Bounds::default());
        assert_eq!(rows(&stage.capture(3, 1).await), [expected], "{bounds:?}");
    }
}

/// A filter divides what is around it into two passes, both of which begin with the mask that applies there.
async fn color_masks_can_contain_filters(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    stage
        .renderer
        .extensions()
        .add_filter(ID, Show::new("texel"));
    let filter = Filter::new(FilterProgram::Pipe {
        pipe: ID,
        parameters: Payload::new(0.0_f32),
    });
    let node = stage.builder.node();
    let white = |key: u8| colored(key.into(), [key.into(), 0.0, 1.0, 1.0], [1.0; 4]);
    let red = [true, false, false, true];
    stage.write(|writer| {
        draw(writer, node, &[white(0)])?;
        writer.begin_section(SectionKind::ColorMask { channels: red })?;
        writer.element(&white(1))?;
        let filters = [filter].into();
        writer.begin_section(SectionKind::Filter { filters })?;
        writer.element(&white(2))?;
        writer.end_section()?;
        writer.element(&white(3))?;
        writer.end_section()?;
        writer.element(&white(4))
    });
    let set = &mut stage.root().instructions;
    let (index, _) = set
        .sections_with_index()
        .find(|(_, section)| matches!(section.kind, SectionKind::Filter { .. }))
        .unwrap();
    set.set_section_bounds(index, Bounds::new(2.0, 0.0, 3.0, 1.0), Bounds::default());
    assert_eq!(rows(&stage.capture(5, 1).await), ["WRRRW"]);
}

async fn filters_can_see_what_is_behind(backend: Backends) {
    for antialias in [false, true] {
        let mut stage = Stage::new(backend).await;
        // Where the content is, the colors behind it are inverted.
        let inverted = "vec4f((texel.a - behind.rgb) * texel.a, texel.a)";
        let extensions = stage.renderer.extensions();
        extensions.add_filter(ID, Show::new(inverted));
        let filter = Filter {
            blend_required: true,
            ..Filter::new(FilterProgram::Pipe {
                pipe: ID,
                parameters: Payload::new(0.0_f32),
            })
        };
        let node = stage.builder.node();
        stage.write(|writer| {
            writer.begin_node(node);
            writer.element(&colored(0, [0.0, 0.0, 2.0, 1.0], [0.0, 1.0, 1.0, 1.0]))?;
            writer.element(&colored(1, [2.0, 0.0, 2.0, 1.0], [1.0, 1.0, 0.0, 1.0]))?;
            let filters = [filter].into();
            writer.begin_section(SectionKind::Filter { filters })?;
            writer.element(&colored(2, [1.0, 0.0, 2.0, 1.0], [1.0; 4]))?;
            writer.end_section()?;
            writer.element(&colored(3, [4.0, 0.0, 1.0, 1.0], [1.0; 4]))
        });
        let set = &mut stage.root().instructions;
        let (index, _) = set.sections_with_index().next().unwrap();
        set.set_section_bounds(index, Bounds::new(1.0, 0.0, 3.0, 1.0), Bounds::default());
        let descriptor = rpixi_core::interface::TextureDescriptor {
            antialias,
            ..rpixi_core::interface::TextureDescriptor::new(5, 1)
        };
        let id = stage.builder.textures.create_target(descriptor).unwrap();
        stage.render_to(id, None, None).unwrap();
        assert_eq!(rows(&stage.read(id).await), ["?RB?W"]);
    }
}

on_all_backends!(
    filters_can_see_what_is_behind,
    color_masks_can_contain_filters,
    resources_are_found_by_name,
    flat_values_come_from_the_first_corner,
    instances_have_their_own_attributes,
    depth_and_culling_follow_the_state,
    constants_can_be_replaced,
    mistakes_in_shaders_are_errors,
    filters_get_the_content_of_their_section,
    filters_only_change_their_area,
    filters_without_an_area_are_left_out,
    offsets_push_slopes_away,
    depth_ends_with_its_pass,
);
