//! Plays a local Spine 4.3 export in a desktop window or on a web canvas.
//! See the README for the license requirement and commands.

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(target_arch = "wasm32")]
mod web;

use std::num::NonZeroU32;

use rpixi::app::{AppOptions, Context, UpdatePriority};
use rpixi_core::color::Color;
use rpixi_core::interface::{NodeId, SceneError};
use rpixi_core::shapes::Rectangle;
use rpixi_render::RendererOptions;
use rpixi_spine::{BoundsOptions, Spine, SpineData, SpineError};

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    desktop::run()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
}

struct Playback {
    skeleton: String,
    atlas: String,
    animation: Option<String>,
    skin: Option<String>,
    frames: Option<NonZeroU32>,
}

fn options() -> AppOptions<'static> {
    AppOptions {
        renderer: RendererOptions {
            width: 960.0,
            height: 600.0,
            antialias: true,
            ..Default::default()
        },
        background: Color::new("#243140").unwrap_or_default(),
        ..Default::default()
    }
}

fn start(
    cx: &mut Context<'_>,
    playback: Playback,
    ready: impl FnOnce(Result<String, String>) + 'static,
) {
    rpixi_spine::install(cx);
    let files = [("skeleton", playback.skeleton), ("atlas", playback.atlas)];
    let loaded = cx.app.assets.load_all(files, Default::default());
    cx.spawn(loaded, move |cx, loaded| {
        let result = loaded.map_err(|error| error.to_string()).and_then(|_| {
            play(
                cx,
                playback.animation,
                playback.skin.as_deref(),
                playback.frames,
            )
            .map_err(|error| error.to_string())
        });
        if result.is_err() {
            cx.app.exit();
        }
        ready(result);
    });
}

fn play(
    cx: &mut Context<'_>,
    animation: Option<String>,
    skin: Option<&str>,
    frames: Option<NonZeroU32>,
) -> Result<String, SpineError> {
    let data = SpineData::from_assets(&cx.app.assets, "skeleton", "atlas")?;
    let name = animation
        .or_else(|| data.animations().next().map(|(name, _)| name.to_owned()))
        .ok_or_else(|| SpineError::InvalidArgument("this skeleton has no animations".into()))?;
    let area = data.sample_bounds(BoundsOptions {
        animation: Some(&name),
        skins: skin.as_slice(),
        ..Default::default()
    })?;
    if !(area.width > 0.0 && area.height > 0.0) {
        return Err(SpineError::InvalidArgument(
            "no images to show with this skin".into(),
        ));
    }
    let mut spine = Spine::new(&data);
    spine.set_skins(skin.as_slice())?;
    spine.set_fixed_bounds(Some(area));
    spine.play(0, &name, true)?;
    spine.update(0.0);
    let node = cx.scene.create_view(spine);
    cx.scene.add_child(cx.app.stage(), node)?;
    cx.scene.set_pivot(
        node,
        (area.x + area.width * 0.5, area.y + area.height * 0.5),
    )?;
    let mut screen = cx.app.screen();
    fit(cx, node, area, screen)?;
    rpixi_spine::auto_update(cx, node);
    cx.app.ticker.add(move |cx, _| {
        let current = cx.app.screen();
        if current != screen {
            screen = current;
            _ = fit(cx, node, area, screen);
        }
        if let Some(spine) = cx.scene.view_mut::<Spine>(node) {
            drop(spine.drain_events());
        }
    });
    if let Some(frames) = frames {
        // Count the frame only after the stage has actually been drawn.
        let mut remaining = frames.get();
        cx.app
            .ticker
            .add_with(UpdatePriority::UTILITY, move |cx, _| {
                remaining -= 1;
                if remaining == 0 {
                    cx.app.exit();
                }
            });
    }
    Ok(name)
}

fn fit(
    cx: &mut Context<'_>,
    node: NodeId,
    area: Rectangle,
    screen: Rectangle,
) -> Result<(), SceneError> {
    let scale = 0.85 * (screen.width / area.width).min(screen.height / area.height);
    cx.scene.set_scale(node, (scale, scale))?;
    cx.scene
        .set_position(node, (screen.width * 0.5, screen.height * 0.5))
}
