# rpixi

A 2D engine written in Rust that follows the architecture and API semantics of
[PixiJS](https://github.com/pixijs/pixijs) 8.24.0. It targets desktop and the web equally, through
[wgpu](https://github.com/gfx-rs/wgpu): Metal, Vulkan and DirectX 12 on desktop, WebGPU and WebGL2 in the browser.

This is a technical experiment. It is not a drop-in replacement for PixiJS in JavaScript projects, and
it is not published to crates.io.

## Status

rpixi draws sprites, vector graphics, masks, filters, `Text`, `BitmapText` and `SplitText`. Applications can
load assets, run a ticker and handle pointer and wheel events in a desktop window or on a canvas.

The [visual tests](tests/visual/README.md) for milestones M1 through M4 pass on Metal, WebGPU and WebGL2.
They use PixiJS reference images and, for platform-dependent text, fixed fonts and reviewed reference images.
The [demo tests](tests/demos/README.md) also pass on all three backends for the
[28 ports](examples/demos/README.md) of the 115 PixiJS website demos.

Work continues on the remaining demos, more display objects and the Spine 4.3 renderer. The
[text evaluation](crates/rpixi-text/EVALUATION.md#text-in-a-browser) explains the browser build settings.
The full [benchmark comparison](benchmarks/README.md) with PixiJS is still to come.
[PLAN.md](PLAN.md) describes the scope and milestones in Traditional Chinese.

## Crates

| Path | Purpose |
|---|---|
| `crates/rpixi-core` | Renderer-independent foundation: math, colors, shapes, scene graph, hit testing |
| `crates/rpixi-render` | wgpu renderer |
| `crates/rpixi-text` | Text layout and fonts |
| `crates/rpixi-spine` | Optional Spine integration used by `tests/visual`, the [player](examples/spine/README.md) and the [opt-in benchmark](benchmarks/scenes/spine/README.md) |
| `crates/rpixi` | Main crate: application, assets, events |
| `tests/visual` | Image comparison against the PixiJS visual tests |
| `tests/demos` | Image comparison against the demos of the PixiJS website |
| `benchmarks` | Tools to compare the performance of rpixi and PixiJS |
| `examples/demos` | Ports of these demos |
| `examples/spine` | Desktop and web player for your own Spine 4.3 exports |
| `examples/spike` | Backend experiment |

## Build and check

Install [rustup](https://rustup.rs). It reads the toolchain version and the WebAssembly target from
`rust-toolchain.toml`.

```sh
cargo build --workspace
scripts/check.sh    # formatting, lints, tests and WebAssembly builds
```

Maintainers run `scripts/install-hooks.sh` once per clone. The pre-push hook then runs
`scripts/prepush-check.sh`, which needs Node 24, macOS and a private `info/denylist.txt` in the git directory.
Do not set `core.hooksPath`: git would then skip the hook without a warning.

## License

The source is public, but the project as a whole has no open-source license.

- **Original code and documentation:** all rights reserved. No permission to use, copy, modify or
  distribute them has been granted yet.
- **Parts ported from other projects:** covered by their original licenses. See
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md); ported files name their source in their first lines.
- **`crates/rpixi-spine`:** additionally subject to the
  [Spine Runtimes License](https://esotericsoftware.com/spine-runtimes-license). Every developer who uses
  this crate needs their own [Spine Editor](https://esotericsoftware.com/spine-purchase) license.

rpixi is not affiliated with or endorsed by the PixiJS project or Esoteric Software.
