// Ported from PixiJS v8.24.0 examples/mesh_shader-toy/index.ts (MIT, see THIRD_PARTY_NOTICES.md).
// The external shader is supplied locally and never embedded or distributed.
use rpixi::app::Context;
use rpixi::{Mesh, Shader, ShaderResource, UniformGroup, UniformValue};

use super::mesh_custom_texture_uv::{program, quad};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("mesh_shader-toy", start);

const FILE: &str = "rpixi-local/mesh_shader_toy.wgsl";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let file = cx.app.assets.context().fetch(&DemoApp::reference(FILE));
    let source = async move {
        let bytes = file
            .await
            .map_err(|e| format!("mesh_shader-toy needs a local reference/{FILE}: {e}"))?;
        String::from_utf8(bytes.into_vec())
            .map_err(|e| format!("invalid UTF-8 in reference/{FILE}: {e}"))
    };
    let app = demo.clone();
    demo.wait_for(cx, source, move |cx, wgsl| {
        let uniforms = UniformGroup::new([
            ("iResolution", UniformValue::Vec3([640., 360., 1.])),
            ("iTime", UniformValue::F32(0.)),
        ]);
        let shader = Shader::new(program("shader toy", "", &wgsl)).with(
            "shaderToyUniforms",
            ShaderResource::Uniforms(uniforms.clone()),
        );
        let node = cx.scene.create_view(Mesh::with_shader(quad(), shader));
        let screen = app.screen();
        cx.scene.set_size(node, [screen.width, screen.height])?;
        cx.scene
            .set_position(node, [screen.width / 2., screen.height / 2.])?;
        cx.scene.add_child(app.stage(), node)?;
        let mut time = 0.;
        app.on_tick(cx, move |_, tick| {
            time += tick.elapsed_ms / 1000.;
            uniforms.set("iTime", time as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn validate_the_local_program_when_supplied() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../reference")
        .join(FILE);
    match std::fs::read_to_string(path) {
        Ok(wgsl) => super::mesh_custom_texture_uv::check(&program("shader toy", "", &wgsl)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => panic!("cannot read reference/{FILE}: {e}"),
    }
}
