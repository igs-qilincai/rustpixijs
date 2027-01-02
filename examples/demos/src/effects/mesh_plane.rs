// Ported from PixiJS v8.24.0 examples/mesh_plane.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi_core::interface::Texture;
use rpixi_core::objects::MeshPlane;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("mesh_plane", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let grass = cx.app.assets.load("https://pixijs.com/assets/bg_grass.jpg");
    let app = demo.clone();
    demo.wait_for(cx, grass, move |cx, grass: Texture| {
        let plane = MeshPlane::with_grid(grass, &cx.scene.textures, [10, 10])?;
        let buffer = plane
            .mesh
            .geometry
            .attributes
            .iter()
            .find(|attribute| attribute.name == "aPosition")
            .ok_or("the plane has no positions")?
            .buffer
            .clone();
        let mut positions = buffer.read(<[u8]>::to_vec);
        let plane = cx.scene.create_view(plane);
        cx.scene.set_position(plane, [100., 100.])?;
        cx.scene.add_child(app.stage(), plane)?;

        let mut timer = 0.;
        app.on_tick(cx, move |_, _| {
            // The original writes each result back to a Float32Array.
            for (i, bytes) in positions.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let value = f64::from(f32::from_ne_bytes(*bytes));
                let shift = (timer / 10. + i as f64).sin() * 0.5;
                *bytes = ((value + shift) as f32).to_ne_bytes();
            }
            buffer.write(0, &positions)?;
            timer += 1.;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}
