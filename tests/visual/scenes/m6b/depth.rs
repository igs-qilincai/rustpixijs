// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/{copyDepthRegion.ts,
// copy-depth-*.scene.ts,depth-read-only.scene.ts} (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::{
    Geometry, Mesh, Shader, ShaderResource, ShaderSource, StepMode, UniformGroup, UniformValue,
};
use rpixi_core::interface::{
    AttachmentSet, BlendMode, ColorAttachment, DepthStencilAttachment, NodeKind, RenderOptions,
    RenderTarget, ScaleMode, TextureAspect, TextureDescriptor, TextureFormat, TextureId,
    TextureViewDescriptor,
};
use rpixi_core::scene::Sprite;
use rpixi_render::wgpu;

use super::quad::{UV_VERTEX, screen};
use super::shaders::attribute;
use super::{Scene, SceneContext, SceneError, add};
use crate::engine::Setup;

pub const CANVAS_MSAA: Scene = Scene::new("copy-depth-canvas-region-msaa", |cx| {
    Box::pin(copy(cx, Source::Canvas))
})
.setup(Setup {
    antialias: true,
    ..Setup::DEFAULT
});
pub const CANVAS: Scene = Scene::new("copy-depth-canvas-region", |cx| {
    Box::pin(copy(cx, Source::Canvas))
});
pub const TEXTURE_MSAA: Scene = Scene::new("copy-depth-texture-msaa", |cx| {
    Box::pin(copy(cx, Source::Texture(true)))
});
pub const REGION: Scene = Scene::new("copy-depth-texture-region", |cx| {
    Box::pin(copy(cx, Source::Texture(false)))
});
pub const FULL: Scene = Scene::new("copy-depth-texture", |cx| Box::pin(copy(cx, Source::Whole)));
pub const READ_ONLY: Scene = Scene::new("depth-read-only", |cx| Box::pin(async { readonly(cx) }));

const BLACK: [f32; 4] = [0., 0., 0., 1.];

#[derive(Clone, Copy)]
enum Source {
    Canvas,
    Texture(bool),
    Whole,
}

fn images(cx: &mut SceneContext, antialias: bool) -> Result<[TextureId; 2], SceneError> {
    let mut create = |format| {
        let mut desc = TextureDescriptor {
            format,
            antialias,
            ..TextureDescriptor::new(128, 128)
        };
        if format == TextureFormat::Depth24PlusStencil8 {
            desc.style.min_filter = ScaleMode::Nearest;
            desc.style.mag_filter = ScaleMode::Nearest;
        }
        cx.stage.scene().textures.create_target(desc)
    };
    Ok([
        create(TextureFormat::Rgba8Unorm)?,
        create(TextureFormat::Depth24PlusStencil8)?,
    ])
}

fn target(
    cx: &mut SceneContext,
    [color, depth]: [TextureId; 2],
    read_only: bool,
    clear_depth: bool,
) -> RenderTarget {
    let id = cx
        .stage
        .scene()
        .textures
        .create_attachment_set(AttachmentSet {
            colors: vec![ColorAttachment {
                id: color,
                load: read_only,
                clear_value: Some(BLACK.map(f64::from)),
            }],
            depth_stencil: Some(DepthStencilAttachment {
                depth_read_only: read_only,
                ..DepthStencilAttachment::new(depth)
            }),
        });
    RenderTarget::Attachments {
        id,
        mip_level: 0,
        layer: 0,
        frame: None,
        flip_y: false,
        clear_depth: Some(clear_depth),
        clear_stencil: Some(clear_depth),
    }
}

fn geometry(right: f32) -> Geometry {
    let positions = [
        [-1., -1.],
        [right, -1.],
        [right, 1.],
        [-1., -1.],
        [right, 1.],
        [-1., 1.],
    ];
    Geometry {
        attributes: vec![attribute("aPosition", &positions, StepMode::Vertex)],
        ..Geometry::default()
    }
}

fn quad(right: f32, color: [f32; 4], depth: f32) -> Mesh {
    let shader = Shader::new(ShaderSource::new(
        "depth quad",
        "
        struct Uniforms { uTestColor: vec4f, uDepth: f32 }
        @group(0) @binding(0) var<uniform> uniforms: Uniforms;
        @vertex fn vs_main(@location(0) aPosition: vec2f) -> @builtin(position) vec4f {
            return vec4f(aPosition, uniforms.uDepth, 1.);
        }
        @fragment fn fs_main() -> @location(0) vec4f { return uniforms.uTestColor; }
    ",
    ))
    .with(
        "uniforms",
        ShaderResource::Uniforms(UniformGroup::new([
            ("uTestColor", UniformValue::Vec4(color)),
            ("uDepth", UniformValue::F32(depth)),
        ])),
    );
    let mut mesh = Mesh::with_shader(geometry(right), shader);
    mesh.state.depth_test = true;
    mesh.state.depth_write = true;
    mesh.state.blend = BlendMode::None;
    mesh
}

fn draw(
    cx: &mut SceneContext,
    mesh: Mesh,
    target: RenderTarget,
    clear: bool,
) -> Result<(), SceneError> {
    let node = cx.stage.scene().create_view(mesh);
    cx.stage.app.context().render(
        node,
        &RenderOptions {
            target,
            clear: clear.then_some(BLACK),
            transform: None,
        },
    )?;
    Ok(())
}

async fn copy(cx: &mut SceneContext, source: Source) -> Result<(), SceneError> {
    let scope = cx
        .stage
        .app
        .context()
        .app
        .wgpu()
        .ok_or_else(|| SceneError::Engine("no renderer".into()))?
        .gpu()
        .device()
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let result = build_copy(cx, source);
    if let Some(error) = scope.pop().await {
        return Err(SceneError::Engine(format!(
            "depth copy validation failed: {error}"
        )));
    }
    result
}

fn build_copy(cx: &mut SceneContext, source: Source) -> Result<(), SceneError> {
    let near = quad(0., [0., 1., 0., 1.], 0.3);
    let source_target = match source {
        Source::Canvas => {
            // The harness uses its own root texture in place of a window or canvas.
            let node = add(cx, near)?;
            cx.stage.render()?;
            cx.stage.scene().destroy(node)?;
            let root = cx
                .stage
                .rendered_target()
                .ok_or_else(|| SceneError::Engine("no root target".into()))?;
            RenderTarget::texture(root)
        }
        Source::Texture(_) | Source::Whole => {
            let images = images(cx, matches!(source, Source::Texture(true)))?;
            let target = target(cx, images, false, true);
            draw(cx, near, target, true)?;
            target
        }
    };
    let out = images(cx, false)?;
    let (src, size, dst) = if matches!(source, Source::Whole) {
        ([0, 0], [128, 128], [0, 0])
    } else {
        let target = target(cx, out, false, true);
        let empty = cx.stage.scene().create(NodeKind::Container);
        cx.stage.app.context().render(
            empty,
            &RenderOptions {
                target,
                clear: Some(BLACK),
                transform: None,
            },
        )?;
        ([32, 16], [64, 96], [16, 0])
    };
    let context = cx.stage.app.context();
    context
        .app
        .wgpu()
        .ok_or_else(|| SceneError::Engine("no renderer".into()))?
        .copy_depth_texture(
            &context.scene.textures,
            source_target,
            out[1],
            src,
            size,
            dst,
        )?;
    let destination = target(cx, out, false, false);
    draw(cx, quad(1., [1., 0., 0., 1.], 0.5), destination, true)?;
    cx.stage.add(Sprite::new(out[0]))?;
    Ok(())
}

fn readonly(cx: &mut SceneContext) -> Result<(), SceneError> {
    let images = images(cx, false)?;
    let write = target(cx, images, false, true);
    let read = target(cx, images, true, false);
    draw(cx, quad(0., [1., 0., 0., 1.], 0.5), write, true)?;
    let shader = Shader::new(ShaderSource::new(
        "read attached depth",
        format!(
            "
        {UV_VERTEX}
        @group(0) @binding(1) var uDepthTexture: texture_depth_2d;
        @fragment fn fs_main(@location(0) uv:vec2f) -> @location(0) vec4f {{
            let coord=vec2i(uv * vec2f(textureDimensions(uDepthTexture)));
            let depth=textureLoad(uDepthTexture,coord,0);
            return vec4f(depth,depth,depth,1.);
        }}
    "
        ),
    ))
    .with(
        "uDepthTexture",
        ShaderResource::TextureView {
            id: images[1],
            view: TextureViewDescriptor {
                aspect: TextureAspect::DepthOnly,
                ..Default::default()
            },
        },
    );
    let mut mesh = Mesh::with_shader(screen(false), shader);
    mesh.state.depth_test = true;
    mesh.state.depth_write = false;
    draw(cx, mesh, read, false)?;
    cx.stage.add(Sprite::new(images[0]))?;
    Ok(())
}
