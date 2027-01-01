// Ported from PixiJS v8.24.0 tests/visual/scenes/gpu/{rebind-repointed-bindgroup,
// shared-bindgroup-cross-program,shared-buffer-second-renderer}.scene.ts and
// tests/visual/scenes/mesh/shared-bind-group-layout.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{
    GLOBAL_UNIFORMS_WGSL, Geometry, LOCAL_UNIFORMS_WGSL, Mesh, MeshBatchMode, Shader,
    ShaderResource, ShaderSource, StepMode, UniformGroup, UniformValue, mesh_geometry,
};
use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    Backend, BlendMode, ElementKey, EmitContext, FrameInput, Payload, PipeId, RenderError,
    RenderOptions, RenderTarget, Renderer, Structure, Texture, TextureDescriptor, UpdateContext,
    ValidateContext, View,
};
use rpixi_render::gpu::GpuOptions;
use rpixi_render::registry::{CustomItem, CustomPipe, DrawPass, PipeContext, TargetInfo};
use rpixi_render::shader::{PreparedShader, ShaderCall};
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};

use super::{Scene, SceneContext, SceneError, add, shaders::attribute};

pub const REPOINT: Scene = Scene::new("rebind-repointed-bindgroup", |cx| Box::pin(pair(cx, false)));
pub const PROGRAMS: Scene = Scene::new("shared-bindgroup-cross-program", |cx| {
    Box::pin(pair(cx, true))
});
pub const BUFFER: Scene = Scene::new("shared-buffer-second-renderer", |cx| {
    Box::pin(second_renderer(cx))
});
pub const LAYOUTS: Scene = Scene::new("shared-bind-group-layout", |cx| Box::pin(layouts(cx)));

fn triangle(x: f32) -> Geometry {
    Geometry {
        attributes: vec![attribute(
            "aPosition",
            &[[x - 0.3, -0.3], [x + 0.3, -0.3], [x, 0.3]],
            StepMode::Vertex,
        )],
        ..Geometry::default()
    }
}

fn color(value: [f32; 4]) -> ShaderResource {
    ShaderResource::Uniforms(UniformGroup::new([("uColor", UniformValue::Vec4(value))]))
}

fn solid(shift: &str, declarations: &str) -> ShaderSource {
    ShaderSource::new(
        "clip-space triangle",
        format!(
            "
        struct Globals {{ uColor: vec4f }}
        @group(0) @binding(0) var<uniform> g: Globals;
        {declarations}
        @vertex
        fn vs_main(@location(0) aPosition:vec2f) -> @builtin(position) vec4f {{
            return vec4f(aPosition{shift},0.0,1.0);
        }}
        @fragment
        fn fs_main()->@location(0) vec4f {{ return g.uColor; }}
    "
        ),
    )
}

const PIPE: PipeId = PipeId("two-triangles");

struct Pair;

impl View for Pair {
    fn bounds(&self) -> Bounds {
        Bounds::new(-0.8, -0.3, 0.8, 0.3)
    }
    fn validate(&mut self, _: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }
    fn emit(&self, ctx: &mut EmitContext<'_>) {
        ctx.custom(ElementKey(0), PIPE, BlendMode::Normal, Payload::new(()));
    }
    fn update(&self, _: &mut UpdateContext<'_>) {}
}

/// The same shader object is used for both draws. Only its resource or its program changes.
struct PairPipe {
    shader: Shader,
    programs: Option<[ShaderSource; 2]>,
    geometry: [Geometry; 2],
    prepared: Vec<PreparedShader>,
}

impl CustomPipe for PairPipe {
    fn prepare(
        &mut self,
        ctx: &mut PipeContext<'_>,
        _item: &CustomItem<'_>,
        target: &TargetInfo,
    ) -> Result<(), RenderError> {
        self.prepared.clear();
        for (index, geometry) in self.geometry.iter().enumerate() {
            if let Some(programs) = &self.programs {
                self.shader.source = programs[index].clone();
            } else {
                self.shader.set(
                    "g",
                    color(if index == 0 {
                        [1., 0., 0., 1.]
                    } else {
                        [0., 1., 0., 1.]
                    }),
                );
            }
            let call = ShaderCall::new(&self.shader, geometry);
            let draw = ctx
                .prepare_shader(&call, target)?
                .ok_or_else(|| RenderError::Gpu("the triangle had no draw call".into()))?;
            self.prepared.push(draw);
        }
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut PipeContext<'_>,
        pass: &mut DrawPass<'_>,
        _: &CustomItem<'_>,
        _: &TargetInfo,
    ) -> Result<(), RenderError> {
        for draw in &self.prepared {
            draw.draw(pass, ctx.stats);
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.prepared.clear();
    }
}

async fn pair(cx: &mut SceneContext, programs: bool) -> Result<(), SceneError> {
    let (shader, programs, geometry) = if programs {
        let a = solid(" - vec2f(0.5, 0.0)", "");
        let b = solid(
            " + o.uOffset.xy",
            "struct Offset { uOffset: vec4f }
            @group(0) @binding(1) var<uniform> o: Offset;",
        );
        let offset = UniformGroup::new([("uOffset", UniformValue::Vec4([0.5, 0., 0., 0.]))]);
        let shader = Shader::new(a.clone())
            .with("g", color([1., 0.5, 0.2, 1.]))
            .with("o", ShaderResource::Uniforms(offset));
        let geometry = triangle(0.);
        (shader, Some([a, b]), [geometry.clone(), geometry])
    } else {
        (
            Shader::new(solid("", "")),
            None,
            [triangle(-0.5), triangle(0.5)],
        )
    };
    let pipe = PairPipe {
        shader,
        programs,
        geometry,
        prepared: Vec::new(),
    };
    let renderer = cx
        .stage
        .app
        .context()
        .app
        .wgpu()
        .ok_or_else(|| SceneError::Engine("no renderer".into()))?;
    renderer.extensions().add_pipe(PIPE, pipe);
    add(cx, Pair)?;
    cx.stage.expect_draw_calls(2);
    Ok(())
}

async fn second_renderer(cx: &mut SceneContext) -> Result<(), SceneError> {
    let backend = cx.stage.app.context().app.renderer().info().backend;
    let backends = match backend {
        Backend::Metal => Backends::METAL,
        Backend::WebGpu => Backends::BROWSER_WEBGPU,
        _ => {
            return Err(SceneError::Engine(format!(
                "unexpected backend {backend:?}"
            )));
        }
    };
    let mut other = WgpuRenderer::new(RendererOptions {
        width: 128.,
        height: 128.,
        gpu: GpuOptions {
            backends,
            ..GpuOptions::default()
        },
        ..RendererOptions::default()
    })
    .await
    .map_err(|error| SceneError::Engine(error.to_string()))?;
    let geometry = mesh_geometry(
        &[
            [16., 44.],
            [56., 44.],
            [56., 84.],
            [16., 84.],
            [0.; 2],
            [0.; 2],
            [0.; 2],
            [0.; 2],
        ],
        &[[0.; 2]; 8],
        Some(&[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]),
    );
    let positions = geometry.attributes[0].buffer.clone();
    let mut mesh = Mesh::new(geometry, cx.stage.white()?);
    mesh.batch_mode = MeshBatchMode::NoBatch;
    let root = cx.stage.root;
    let scene = cx.stage.scene();
    let node = scene.create_view(mesh);
    let target = scene
        .textures
        .create_target(TextureDescriptor::new(128, 128))?;
    let options = RenderOptions {
        target: RenderTarget::texture(target),
        clear: Some([0.; 4]),
        transform: None,
    };
    let mut render_other = |scene: &mut rpixi_core::scene::Scene| {
        let report = scene.update(&FrameInput {
            root: node,
            resolution: 1.,
            delta_ms: 0.,
        });
        if !report.errors.is_empty() {
            return Err(SceneError::Engine(format!("{:?}", report.errors)));
        }
        other.render(
            &mut scene.render_frame().ok_or(RenderError::Hidden)?,
            &options,
        )?;
        Ok(())
    };
    render_other(scene)?;
    cx.stage.app.context().render(node, &options)?;
    let right = [72_f32, 44., 112., 44., 112., 84., 72., 84.];
    let bytes: Vec<_> = right.into_iter().flat_map(f32::to_ne_bytes).collect();
    positions
        .write(32, &bytes)
        .map_err(|error| SceneError::Engine(error.to_string()))?;
    let scene = cx.stage.scene();
    // PixiJS notifies both renderers during update(). Here each reads the changed ranges at draw
    // time, so make the first renderer read them before the harness draws the final picture.
    render_other(scene)?;
    other.destroy();
    scene.textures.destroy(target);
    scene.add_child(root, node)?;
    Ok(())
}

async fn layouts(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let tint = UniformGroup::new([("uTint", UniformValue::Vec4([1., 0.5, 0.5, 1.]))]);
    let offset = UniformGroup::new([("uOffset", UniformValue::Vec2([0.25, 0.]))]);
    let vertex = "
        struct VertexOutput { @builtin(position) position:vec4f, @location(0) uv:vec2f }
        @vertex
        fn vs_main(@location(0) aPosition:vec2f, @location(1) aUV:vec2f)->VertexOutput {
            let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix
                * localUniforms.uTransformMatrix;
            return VertexOutput(vec4f(mvp * vec3f(aPosition,1.0),1.0),aUV);
        }
        struct Tint { uTint: vec4f }
    ";
    let shadow = "
        @group(2) @binding(0) var uTexture: texture_2d<f32>;
        @group(2) @binding(1) var uTextureSampler: sampler;
        @group(2) @binding(2) var<uniform> tintUniforms: Tint;
        @fragment
        fn fs_main(@location(0) vUV: vec2f) -> @location(0) vec4f {
            return textureSample(uTexture,uTextureSampler,vUV) * tintUniforms.uTint;
        }
    ";
    let main = "
        struct Offset { uOffset: vec2f }
        @group(2) @binding(0) var<uniform> tintUniforms: Tint;
        @group(2) @binding(1) var uTexture: texture_2d<f32>;
        @group(2) @binding(2) var uTextureSampler: sampler;
        @group(2) @binding(3) var<uniform> offsetUniforms: Offset;
        @fragment
        fn fs_main(@location(0) vUV: vec2f) -> @location(0) vec4f {
            return textureSample(uTexture,uTextureSampler,vUV+offsetUniforms.uOffset) * tintUniforms.uTint;
        }
    ";
    for (x0, x1, fragment) in [(72., 120., shadow), (8., 56., main)] {
        let geometry = mesh_geometry(
            &[[x0, 16.], [x1, 16.], [x1, 112.], [x0, 112.]],
            &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            Some(&[0, 1, 2, 0, 2, 3]),
        );
        let code = format!("{GLOBAL_UNIFORMS_WGSL}{LOCAL_UNIFORMS_WGSL}{vertex}{fragment}");
        let shader = Shader::new(ShaderSource::new("shared group", code))
            .with("tintUniforms", ShaderResource::Uniforms(tint.clone()))
            .with("uTexture", ShaderResource::Texture(texture.source()))
            .with("offsetUniforms", ShaderResource::Uniforms(offset.clone()));
        add(cx, Mesh::with_shader(geometry, shader))?;
    }
    Ok(())
}
