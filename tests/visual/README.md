# Visual tests

Draws scenes on Metal (offscreen), Chrome WebGPU and Chrome WebGL2, and compares the pictures with
those of PixiJS 8.24.0. It also runs Rust tests in Chrome, with real mouse, touch and wheel input.

## Setup

| What | Where | Override |
|---|---|---|
| PixiJS sources and pictures | `scripts/fetch-reference.sh` puts them into `reference/pixijs` | `RPIXI_REFERENCE_DIR` |
| Chrome for Testing 159.0.8154.112 | `.tools/chrome-for-testing/chrome-<platform>/` | `RPIXI_CHROME` |
| wasm-bindgen CLI and its test runner, in the version of `Cargo.lock` | `.tools/bin` | `RPIXI_TOOLS_DIR` replaces `.tools` |

Node 24 drives the browser over the DevTools protocol without any npm package. Every run starts its
own Chrome with an empty profile.

## Commands

```sh
node tests/visual/run.mjs scenes --milestone M1                 # acceptance of a milestone
node tests/visual/run.mjs scenes --milestone M1 --scene sprite-reparent --backend webgl2
node tests/visual/run.mjs test -p <crate> --test <name>         # Rust tests in Chrome
node tests/visual/run.mjs selftest                              # does the harness catch mistakes?
node tests/visual/run.mjs check                                 # do the lists match upstream?
cargo test -p rpixi-visual                                      # the comparison itself, and the lists
```

Exit codes: 0 everything passed, 1 something failed, 2 there is no verdict, for example because the
build failed or no scene was selected. `scenes` writes `target/visual/<milestone>/report`: `summary.md`,
`summary.json`, and for every failure a picture with the expected, the actual and the difference side
by side.

A milestone passes when a run without `--scene` and `--backend` exits with 0. Scenes that are listed
but not written count as failed.

`selftest` draws the scenes of the test double and those of M0, untouched and with defects that have to be
noticed on every backend. `scripts/check.sh` runs it on macOS, and `check` everywhere.

There is no verdict either when `reference/pixijs` is not exactly the pinned commit. `--out` has to name
a new or empty directory, or one of an earlier run, whose content is then removed.

## Adding scenes

`scenes.toml` lists every upstream scene with its milestone, backends, reference and limit. Only the
owner of a milestone writes its scenes, all inside `scenes/<milestone>/`:

1. Add `scenes/m1/<id with underscores>.rs`. The id is the one in `scenes.toml`.

   ```rust
   // Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/sprite-reparent.scene.ts.
   use rpixi_core::interface::Texture;
   use rpixi_core::scene::Sprite;

   use crate::engine::SceneError;
   use crate::scene::{Scene, SceneContext};

   pub const SCENE: Scene = Scene::new("sprite-reparent", |cx| Box::pin(build(cx)));

   async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
       let texture: Texture = cx.stage.load("bunny.png").await?;
       let bunny = cx.stage.add(Sprite::new(texture))?;
       cx.stage.scene().set_position(bunny, [64.0, 64.0])?;
       Ok(())
   }
   ```

2. Declare the module in `scenes/m1/mod.rs` and add `sprite_reparent::SCENE` to `SCENES`.

`.setup(Setup { .. })` changes the size, background, antialiasing or depth of the output.

`cx.stage` holds a whole application:

| | For what upstream writes as |
|---|---|
| `cx.stage.root`, `cx.stage.add(..)` | `scene`, `scene.addChild(new ..)` |
| `cx.stage.scene()` | everything that changes nodes and textures |
| `cx.stage.load(..).await` | `Assets.load`, with names below upstream's `tests/visual/assets` |
| `cx.stage.render()` | `renderer.render(scene)` before the scene goes on |
| `cx.stage.white()` | `Texture.WHITE` |
| `cx.stage.app.context()` | the `Context` of `rpixi::app`: `generate_texture`, `capture`, and with `app.wgpu()` the renderer, for example to add pipes |

`cx.assets.load_upstream` reads the bytes of any file in the checkout except the reference pictures. Embed files
of our own, such as fonts, with `include_bytes!`. Pictures in the source code of upstream scenes are read from there,
see `scenes/m1/embedded.rs`.

Browsers convert a PNG with a `gAMA` chunk to sRGB when they load it, so the image loader has to do the same,
before it multiplies by alpha. An `sRGB` chunk overrides `gAMA`. In the visual assets this only matters for
`blurredCircle.png`, whose gamma is 0.55: its green of 16 is 26 in the references and 19 in Chrome 159. Without
the conversion `nested-mask` and `non-premultiplied-alpha` fail.

A scene of our own that has no upstream counterpart goes into `scenes/<milestone>/extra.toml`. It has the
format of `scenes.toml` without `source`, uses `baseline = "self"` and needs a `reason`.

### Pictures of our own

For `baseline = "self"` run `node tests/visual/run.mjs bless --milestone M4 --scene <id>`. This stores the
Metal picture in `scenes/<milestone>/baselines/`, and all three backends are compared with it. The
picture proves nothing until a reviewer has looked at it. `--replace` overwrites an existing one.

Then run `cargo test -p rpixi-visual`. It names the parts of the new picture that could be missing
unnoticed. Tighten `strict` until only specks are left, and enter the rest as `unnoticed`.

The scenes of M0 go further. `scenes/m0` describes them as plain numbers, and `tests/m0.rs` computes the same
pictures on the CPU without any code of the renderer. Every pixel of the references has to agree with that
within two levels, and the limits have to notice every single sprite that is missing, moved by one pixel, or
drawn with another image or color.

### Limits

A picture has to stay within two limits:

- `max_diff`: the pixels that differ by upstream's own measure. It is lenient: whole shapes can be
  missing if they are, for example, green on blue.
- `strict`: the pixels with a channel that is off by more than `tolerance`. Unless an entry says
  otherwise, the tolerance is 4 and `max_diff` pixels are allowed. Both upstream renderers agree within
  the limits of every scene, or `reference` selects one of the two pictures for all backends.

A shape or block of color that is not larger than the limit can still be missing. `unnoticed` counts
these parts, and the tests keep the numbers up to date. Look at them when you review a scene.

An empty picture proves nothing. A scene that shows nothing on purpose needs `control_min_diff` and has
to define `.control(..)`, the same scene with the property under test reversed. Its picture has to
differ in at least that many pixels, which proves that the content could have been drawn.

Limits are calibrated with what PixiJS 8.24.0 really draws, not only by comparing the two upstream
pictures with each other: some of them were made by older versions or on other machines. When you set a
limit, run the upstream scene in Chrome and judge its output with it; this repository contains no tool for
that. If the original fails, either the limit is wrong or the entry has to explain the difference. Do not
commit that output. The first run of all scenes led to the exceptions under `CALIBRATED` in
`tests/reference.rs`.

A passing scene does not prove that every pixel is right. A picture passes if it is off by 4 levels
everywhere. If everything is one pixel further to the right, 32 of the 505 upstream pictures still pass, and
30 if it is further down: they are empty, or no more than `max_diff` pixels change enough. The scenes of M0
and the unit tests have to cover such mistakes.

Never raise a limit to make a scene pass. Leaving out scenes or backends, raising limits and replacing
references also requires a change in `tests/reference.rs`, so that nobody does it in passing.

## Rust tests in Chrome

`run.mjs test` passes its arguments to `cargo test --target wasm32-unknown-unknown`, and gives no verdict
if no test matches them. The crate needs
`wasm-bindgen-test` as a dev-dependency. This is how a test runs on the desktop and in Chrome:

```rust
#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn works_everywhere() {}
```

The page can fetch files below the directory of the crate under test. `rpixi_visual::web::input::send`
sends trusted input through the browser's own hit testing, and resizes the viewport; `tests/web.rs` shows
how. `RPIXI_TEST_TIMEOUT` sets the seconds a test file may take, 300 by default.

## Engines

Scenes draw into `Engine::Stage` and know nothing else about the renderer. `ActiveEngine` in
`src/engine.rs` names the engine that milestones are judged with: `RpixiEngine` in `src/rpixi.rs`. It opens an
application of `rpixi::app` without a window and captures its stage. A scene fails if a node or the GPU reports an
error. The test double only serves the self-test; its pictures never count for a milestone.

- `capture` returns tightly packed RGBA8: straight alpha, sRGB-encoded, first row at the top.
- `info` has to report the backend that wgpu really picked. A silent fallback then fails the run.
- Everything is `async`, because the browser must not block. On the desktop it runs to the end at once.

## Upstream unit tests

`tests/upstream-tests.toml` lists all unit test files of upstream with the work line and milestone that
ports them, and every case that is not ported with the reason. Its header explains the fields.

The comparison is a port of pixelmatch 5.3.0. `tests/pixelmatch.mjs` records results of the original,
`tests/pixelmatch.rs` compares the port with them.
