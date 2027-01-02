// Ported from PixiJS v8.24.0 tests/visual/scenes/textures/{multiple-render-targets,
// mrt-render-to-mip-level}.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::quad::{UV_VERTEX, screen};
use super::{Scene, SceneContext, SceneError};
use rpixi::{Buffer, BufferUsage, Mesh, Shader, ShaderSource};
use rpixi_core::interface::{
    AttachmentSet, ColorAttachment, RenderOptions, RenderTarget, ScaleMode, TextureDescriptor,
};
use rpixi_core::scene::Sprite;

pub const COLORS: Scene = Scene::new("multiple-render-targets", |cx| {
    Box::pin(async { draw(cx, false) })
});
pub const MIP: Scene = Scene::new("mrt-render-to-mip-level", |cx| {
    Box::pin(async { draw(cx, true) })
});

fn draw(cx: &mut SceneContext, mip: bool) -> Result<(), SceneError> {
    let (n, side, levels) = if mip { (2, 128, 4) } else { (3, 64, 1) };
    let descriptor = TextureDescriptor {
        mip_level_count: levels,
        ..TextureDescriptor::new(side, side)
    };
    let mut style = descriptor.style;
    let mut colors = Vec::new();
    for _ in 0..n {
        let id = cx
            .stage
            .scene()
            .textures
            .create_target(descriptor.clone())?;
        colors.push(ColorAttachment::new(id));
    }
    let id = cx
        .stage
        .scene()
        .textures
        .create_attachment_set(AttachmentSet {
            colors: colors.clone(),
            depth_stencil: None,
        });
    let mut geometry = screen(false);
    let indices = (0..6u32).flat_map(u32::to_ne_bytes).collect();
    geometry.indices = Some(Buffer::new(BufferUsage::Index, indices));
    for mip_level in 0..=u32::from(mip) {
        let (third, values) = if !mip {
            (
                ", @location(2) blue: vec4f",
                "vec4f(uv.x,0.,0.,1.), vec4f(0.,uv.y,0.,1.), vec4f(0.,0.,uv.x*uv.y,1.)",
            )
        } else if mip_level == 0 {
            ("", "vec4f(0.,0.,1.,1.), vec4f(1.,1.,0.,1.)")
        } else {
            ("", "vec4f(uv.x,0.,0.,1.), vec4f(0.,uv.y,0.,1.)")
        };
        let code = format!(
            "
            {UV_VERTEX}
            struct Colors {{ @location(0) red: vec4f, @location(1) green: vec4f {third} }}
            @fragment fn fs_main(@location(0) uv: vec2f) -> Colors {{ return Colors({values}); }}
        "
        );
        let shader = Shader::new(ShaderSource::new("multiple outputs", code));
        let node = cx
            .stage
            .scene()
            .create_view(Mesh::with_shader(geometry.clone(), shader));
        let options = RenderOptions {
            target: RenderTarget::Attachments {
                id,
                mip_level,
                layer: 0,
                frame: None,
                flip_y: false,
                clear_depth: None,
                clear_stencil: None,
            },
            clear: Some([0., 0., 0., if mip { 1. } else { 0. }]),
            transform: None,
        };
        cx.stage.app.context().render(node, &options)?;
    }
    style.min_filter = ScaleMode::Linear;
    style.mipmap_filter = ScaleMode::Linear;
    for (color, position) in colors.iter().zip([[0., 0.], [64., 0.], [0., 64.]]) {
        let sprite = cx.stage.add(Sprite::new(color.id))?;
        let scene = cx.stage.scene();
        scene.set_position(sprite, position)?;
        if mip {
            scene.textures.set_style(color.id, style)?;
            scene.set_scale(sprite, [0.5, 0.5])?;
        }
    }
    Ok(())
}

// PixiJS v8.24.0 tests/visual/scenes/textures/color-read.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).
pub const READ: Scene = Scene::new("color-read", |cx| Box::pin(async { read(cx) }));

fn read(cx: &mut SceneContext) -> Result<(), SceneError> {
    use super::shaders::attribute;
    use rpixi::{Geometry, ShaderResource, StepMode};

    let mut shared = None;
    for pass in 0..2 {
        let scene = cx.stage.scene();
        let color = scene
            .textures
            .create_target(TextureDescriptor::new(128, 128))?;
        let target = scene.textures.create_attachment_set(AttachmentSet {
            colors: vec![ColorAttachment {
                clear_value: Some([0., 0., 0., 1.]),
                ..ColorAttachment::new(color)
            }],
            depth_stencil: None,
        });
        let mesh = if let Some(previous) = shared {
            let code = format!(
                "
                {UV_VERTEX}
                @group(0) @binding(1) var uColorTexture: texture_2d<f32>;
                @fragment fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {{
                    let coord = vec2i(uv * vec2f(textureDimensions(uColorTexture)));
                    return textureLoad(uColorTexture, coord, 0);
                }}
            "
            );
            let shader = Shader::new(ShaderSource::new("read color", code))
                .with("uColorTexture", ShaderResource::Texture(previous));
            Mesh::with_shader(screen(false), shader)
        } else {
            let positions = [
                [-1., -1.],
                [0., -1.],
                [0., 1.],
                [-1., -1.],
                [0., 1.],
                [-1., 1.],
            ];
            let geometry = Geometry {
                attributes: vec![attribute("aPosition", &positions, StepMode::Vertex)],
                ..Geometry::default()
            };
            let shader = Shader::new(ShaderSource::new(
                "write color",
                "
                struct Vertex { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
                @vertex fn vs_main(@location(0) aPosition: vec2f) -> Vertex {
                    return Vertex(vec4f(aPosition,0.,1.), aPosition * 0.5 + 0.5);
                }
                @fragment fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {
                    return vec4f(1. - uv.x, uv.x, uv.y, 1.);
                }
            ",
            ));
            Mesh::with_shader(geometry, shader)
        };
        let node = scene.create_view(mesh);
        cx.stage.app.context().render(
            node,
            &RenderOptions {
                target: RenderTarget::attachments(target),
                clear: Some([0., 0., 0., 1.]),
                transform: None,
            },
        )?;
        if pass == 1 {
            cx.stage.add(Sprite::new(color))?;
        }
        shared = Some(color);
    }
    Ok(())
}
