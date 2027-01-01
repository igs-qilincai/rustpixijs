# Spine 4.3 player

Play a Spine animation in a desktop window or a web canvas. Both use the same asset parsers, scene, ticker and
automatic framing. The view samples an animation once to choose a stable rectangle that fits the display.

**You need a Spine Editor license.** See [rpixi-spine](../../crates/rpixi-spine/README.md#license).
The player ships without artwork. Supply your own trusted Spine 4.3 export with a `.skel` or `.json` skeleton,
its `.atlas` and all the images referenced by that atlas. Keep exports outside source control.
These commands assume an export under `target/export/` and run at the workspace root.

## Desktop

```sh
cargo run --locked -p spine-player -- target/export/hero.skel target/export/hero.atlas walk
```

Leave off the animation name to play the first one. Add `--skin NAME` to use a skin and `--frames 120` to close
the window after 120 frames of playback. Missing files, unknown names and loading errors cause a nonzero exit.

## Web

Use the project's WASM toolchain and a version of `wasm-bindgen` matching `Cargo.lock`.
Keep generated files under `target/`. Serve only the player directory on the loopback interface.

```sh
cargo build --locked -p spine-player --target wasm32-unknown-unknown --profile wasm-release
wasm-bindgen --target web --out-name player --out-dir target/spine-player \
    target/wasm32-unknown-unknown/wasm-release/spine-player.wasm
cp examples/spine/index.html examples/spine/play.mjs target/spine-player/
cp crates/rpixi-spine/LICENSE target/spine-player/LICENSE.txt
mkdir -p target/spine-player/export
cp -R target/export/. target/spine-player/export/
python3 -m http.server 8123 --bind 127.0.0.1 --directory target/spine-player
```

Open [the player](http://127.0.0.1:8123/). Enter `export/hero.skel`, `export/hero.atlas` and the animation name.
The renderer selector can force WebGPU or WebGL2. The form produces a reusable URL, for example
[`walk` on WebGL2](http://127.0.0.1:8123/?skeleton=export/hero.skel&atlas=export/hero.atlas&animation=walk&backend=webgl2).
Use **Pause** and **Resume** to stop and restart the ticker.
