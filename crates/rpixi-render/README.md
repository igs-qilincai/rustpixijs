# rpixi-render

Draws the scenes of `rpixi-core` with wgpu 31.0.1 on Metal, WebGPU and WebGL2. `WgpuRenderer` is the entry point.
[INTERFACES.md](../../docs/INTERFACES.md) describes the types it draws and how other crates add pipes, filters and
materials.

Everything here was measured with Rust 1.101.0, wasm-bindgen 0.2.131, binaryen 134 and Chrome 159 on an Apple M4 Pro,
macOS. Other GPUs, Vulkan and DirectX 12 are untested.

## Tests

```sh
cargo test -p rpixi-render                                    # Metal
node tests/visual/run.mjs test -p rpixi-render --test gpu     # Chrome, WebGPU and WebGL2
node examples/spike/harness/run.mjs [render] [fallback] [probe] [size] [bench] [compare]
```

The last one compares the backends with each other, tries what happens if parts of WebGPU are missing or the device is
lost, and makes the measurements below. Set `HEADLESS_ONLY=1` while the screen is locked.

After changes of `gpu/webgl_filter.js` or an update of wgpu, run the tests in Chrome in two more ways:
`RPIXI_WEBGL_CALLS=check` compares the real state of WebGL2 with the recorded one before every draw call, and
`RPIXI_WEBGL_CALLS=all` drops no calls. All pictures have to stay the same.

## Pictures

Largest difference per channel, on a scale of 0 to 255:

| Comparison | Result |
| --- | --- |
| Metal window and Metal offscreen | identical |
| Chrome WebGL2 and Chrome WebGPU | identical |
| Chrome and Metal | 1 in 2 of 65,536 pixels (rotated, scaled and blended sprites); other scenes identical |
| Chrome WebGL2 on SwiftShader and Metal | up to 255 in 78 pixels at sprite edges, otherwise at most 2 |

These scenes do not shrink textures with mipmaps. With antialiasing, such textures can differ by up to 72 levels between
WebGL2 and WebGPU if they are skewed, and they do in PixiJS as well. [Below](#textures-with-webgl2) is why.

A few pixels can differ from PixiJS where an edge, or the border between two texels, goes exactly through the center of
a pixel. The texture coordinates and positions are rounded in another order there. On Metal and WebGPU, that happened in
1 of 610 random scenes with sprites and meshes, and in none of 740 with groups, many of them cached.

## Speed

Milliseconds per frame with 100,000 sprites, unless the case says otherwise. The first number is the CPU time of the
renderer, the median of 200 frames. The second is what a frame takes in total, including the GPU, if they follow each
other as fast as possible:

| Case | Metal | WebGPU | WebGL2 | Draw calls | Uploaded bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| nothing changes | 0.031 / 0.31 | 0.015 / 0.21 | 0.030 / 0.32 | 1 | 0 |
| nothing changes, 16 textures | 0.015 / 0.24 | 0.010 / 0.28 | 0.035 / 0.36 | 1 | 0 |
| nothing changes, 64 textures in turn | 3.09 / 3.17 | 0.015 / 3.39 | 10.4 / 10.7 | 6,250 | 0 |
| nothing changes, 10,000 sprites with two blend modes in turn | 1.44 / 2.22 | 0.015 / 1.86 | 3.26 / 6.30 | 10,000 | 0 |
| nothing changes, 10,000 sprites, 2 textures per batch | 0.74 / 0.91 | 0.015 / 1.65 | 1.61 / 3.32 | 5,000 | 0 |
| nothing changes, 1,000 render groups | 0.49 / 0.66 | 0.53 / 0.98 | 1.13 / 1.34 | 1,000 | 0 |
| the whole group moves | 0.032 / 0.19 | 0.010 / 0.33 | 0.025 / 0.31 | 1 | 128 |
| 1 % move | 0.41 / 0.48 | 0.26 / 0.59 | 0.56 / 0.72 | 1 | 256,000 |
| all move | 2.22 / 2.81 | 2.15 / 2.97 | 2.39 / 3.21 | 1 | 9,600,000 |
| all move, 64 textures in turn | 5.39 / 5.96 | 2.19 / 4.18 | 12.1 / 12.8 | 6,250 | 9,600,000 |
| 1 % get another of 64 textures | 5.54 / 5.79 | 1.88 / 4.58 | 13.9 / 14.1 | 6,188 | 256,000 |
| the instructions are written again | 5.27 / 8.91 | 6.53 / 9.48 | 5.79 / 8.85 | 1 | 12,000,000 |

This is the renderer alone, without the scene that writes the instructions. A batch has at most 16 textures and one
blend mode, which is why some cases need so many draw calls. The browser builds use the profile `wasm-release`.

### Compared with PixiJS

Milliseconds per frame of a whole `Scene`, with the changes, its update and the renderer. PixiJS 8.24.0 draws the same,
also with its scene graph. Medians of three runs that took turns, 150 frames each after 150 to warm up:

| Case | WebGPU | PixiJS | WebGL2 | PixiJS |
| --- | ---: | ---: | ---: | ---: |
| 100,000 sprites, 64 textures in turn | 2.99 | 5.34 | 10.96 | 10.95 |
| the same, and all move | 5.09 | 9.01 | 13.94 | 14.41 |
| 10,000 sprites with two blend modes in turn | 1.83 | 4.50 | 6.62 | 7.53 |
| 10,000 sprites, 2 textures per batch | 2.00 | 2.25 | 3.37 | 3.79 |
| 100,000 sprites in 1,000 render groups | 0.97 | 1.13 | 1.42 | 1.21 |
| 10,000 sprites get another texture | 0.92 | 0.88 | 0.74 | 0.62 |
| 10,000 sprites get another part of an atlas | 0.88 | 0.75 | 0.69 | 0.66 |
| 10,000 sprites of fixed size get another texture | 1.23 | 1.00 | 1.05 | 0.70 |

With WebGL2, rpixi keeps the CPU busy for longer: 3.2 instead of 0.9 ms with two blend modes in turn, and 1.6 instead of
0.4 ms with 2 textures per batch. Nearly all of that is wgpu and its calls into JavaScript.

Three runs are too few for the other part of an atlas with WebGL2, because the CPU time of PixiJS varies from 0.47 to
0.69 ms there. That time is the median of 30 runs. In CPU time, rpixi takes about 1.15 to 1.2 times as long as PixiJS,
0.67 ms.

Of the time for sprites of fixed size, `Scene::update` takes 0.63 ms, and 0.33 ms if the size follows the texture.

To repeat this, run `scripts/fetch-reference.sh` and `node examples/spike/harness/run.mjs compare`.

### Textures with WebGL2

On WebGPU and Metal, shaders take the derivatives of the texture coordinates before they branch to one of the textures
of a batch, and use `textureSampleGrad`. With WebGL2, they use `texture` in the branches like PixiJS, because
`textureGrad` is slow there. Milliseconds per frame of rpixi with both ways, and of PixiJS 8.24.0, which took turns.
Medians of 15 rounds with 20 frames each, 1024 × 768 pixels:

| Case | `textureGrad` | `texture` | PixiJS |
| --- | ---: | ---: | ---: |
| 200 layers that fill the screen, 1 texture | 3.85 | 2.12 | 2.35 |
| 100 layers, 1 texture, with antialiasing | 2.31 | 2.10 | 2.01 |
| 200 layers, 16 textures, all use the first | 3.94 | 2.39 | 2.35 |
| 200 layers, 16 textures, all use the last | 4.10 | 3.66 | 7.24 |
| 200 layers, 16 textures in turn | 3.98 | 3.56 | 4.85 |
| 200 layers, 4 textures in turn | 3.90 | 2.68 | 2.85 |
| 20,000 sprites of 64 pixels, 16 textures | 2.20 | 1.99 | 2.68 |
| 100,000 sprites of 8 pixels, 16 textures | 0.42 | 0.40 | 0.44 |

The first pixels of a new shader do not take longer: 54 instead of 58 ms with one texture, and 61 instead of 65 ms with
16, from compiling it to reading the pixels.

The pictures come closer to PixiJS, too. In a scene with 1,500 skewed and partly very thin sprites and 1,500 triangles,
whose textures have mipmaps, 233 of 786,432 pixels differ from PixiJS with WebGL2, instead of 138,200. With anisotropic
filtering, it is 380 instead of 193,640. In both cases, only 2 pixels are off by more than 8 levels, instead of 18,163
and 53,829. Sprites that have the same scale in both directions hardly change: with 2,000 of them, rotated and with
mipmaps, about 80 pixels were off by at most 2 levels.

#### Finding the texture

A shader for 16 textures has to find the one that a triangle uses. This is how long that takes in different ways, in
milliseconds for 200 layers of 1260 × 700 pixels that all use the same slot, or all slots in turn. These are shaders
written for this test in plain WebGL2, not frames of rpixi or PixiJS. Each number is the best of six rounds, on a
computer that had other work to do, so a few percent mean nothing:

| Shader | Slot 0 | 1 | 3 | 7 | 15 | In turn |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| one comparison after the other, like PixiJS | 2.69 | 3.11 | 3.81 | 5.31 | 8.15 | 5.46 |
| `switch` | 3.88 | 4.03 | 4.01 | 4.00 | 4.35 | 4.20 |
| halving the slots | 3.84 | 3.86 | 3.75 | 3.74 | 3.72 | 3.69 |
| slot 0 first, then halving, like rpixi | 2.72 | 3.81 | 4.20 | 4.14 | 4.11 | 4.02 |

- **Slot 0 comes first** because it belongs to what is drawn first, often a background that fills the screen.
- **Slots 1 to 3 pay for it.** With 9 to 16 textures they take 10 to 25 % longer than the way of PixiJS. Slot 2, from
  another run, takes 4.70 instead of 3.79 ms. With 5 to 8 textures it is 2 to 13 %. From about slot 5 on, rpixi is
  faster.
- **With 3 or 4 textures**, rpixi only halves, since a branch for slot 0 gains nothing there. That slot then takes 3.38
  instead of 2.84 ms, and the others are about as fast as in PixiJS or faster.
- **With a single texture** there is a pipeline without branches, which takes 2.43 ms.

All of these use `texture`. With a single texture, `textureGrad` takes 1.5 to 2.8 times as long, depending on the size
of the texture and its mipmaps. WebGPU and Metal still have to do without derivatives in branches, because WGSL leaves
them undefined there.

## Profile for the web

Cargo reads profiles from the top-level workspace. Add a separate profile for browser builds to keep the desktop
release settings. This one optimizes scene updates, rendering and text for speed, with size as the default.
Applications without text can omit the line for `rpixi-text`.

```toml
[profile.web]
inherits = "release"
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"

[profile.web.package]
rpixi-core.opt-level = 3
rpixi-render.opt-level = 3
rpixi-text.opt-level = 3
wgpu-hal.opt-level = "s"
```

Build with `cargo build --profile web --target wasm32-unknown-unknown`, and run `wasm-opt -Oz` on what `wasm-bindgen`
writes. In the sprite example, which has no text, this adds 0.1 MB to the download over `opt-level = "z"` throughout.
With WebGL2, a frame in which
100,000 sprites with 64 textures move takes 13.9 instead of 17.1 ms, and another texture for 10,000 sprites costs 0.7
instead of 1.0 ms of CPU time.

For an application with both `Text` and `BitmapText`, the [text evaluation](../rpixi-text/EVALUATION.md#text-in-a-browser)
measured an extra 85,915 bytes after gzip for the change from `z` to `3` in `rpixi-text` alone. The benefit was
clearest when many labels changed content or size in each frame.

- **Without a profile**, Cargo's own release profile makes the download 0.3 MB larger: 3.63 instead of 2.69 MB, or 1.41
  instead of 1.09 MB with gzip. The speed is about the same, but 10,000 sprites of fixed size that get another texture
  take about 9 % longer.
- **`strip = true`** makes `wasm-bindgen` warn that the section `target_features` is missing, so that it cannot see
  which features of WebAssembly are enabled. It is not needed: `wasm-opt` removes the names as well, and the results
  differ by less than 3 KB. Without `wasm-opt`, they add 1.1 MB. The profile `wasm-release` in the
  [Cargo.toml](../../Cargo.toml) of this repository, with which the speeds here were measured, does set it.

With WebGL2, this crate brings a JavaScript module. `wasm-bindgen` supports these with the targets `web`, `bundler` and
others, but not with `no-modules`.

## Size

The renderer and `rpixi-core` without text, fonts, image decoding, assets and events. Bytes, with the profile
`wasm-release` or one level for everything, `wasm-opt`, gzip 9 and brotli 11:

| Build | Profile or level | WASM | gzip | brotli | JS gzip |
| --- | --- | ---: | ---: | ---: | ---: |
| WebGPU and WebGL2 | `wasm-release` | 2,690,326 | 1,094,276 | 843,301 | 26,995 |
| WebGL2 only | `wasm-release` | 2,630,363 | 1,055,772 | 813,604 | 18,126 |
| WebGPU only | `wasm-release` | 793,498 | 337,833 | 263,192 | 16,057 |
| WebGPU and WebGL2 | z | 2,394,465 | 988,923 | 778,342 | 27,001 |
| WebGL2 only | z | 2,308,532 | 951,245 | 750,868 | 18,128 |
| WebGPU only | z | 594,989 | 270,682 | 223,558 | 16,250 |
| WebGPU and WebGL2 | s | 2,816,137 | 1,121,735 | 856,755 | 26,983 |
| WebGL2 only | s | 2,713,599 | 1,078,608 | 825,145 | 18,127 |
| WebGPU only | s | 683,474 | 299,080 | 240,364 | 16,241 |
| WebGPU and WebGL2 | 3 | 3,680,869 | 1,362,303 | 992,949 | 26,986 |
| WebGL2 only | 3 | 3,557,387 | 1,310,146 | 957,212 | 18,120 |
| WebGPU only | 3 | 884,423 | 359,534 | 274,768 | 16,211 |

- This crate itself has 212 KB of code with `wasm-release`, and `rpixi-core` 315 KB. WebGL2 costs so much because wgpu
  then brings its own validation and shader translation: naga, wgpu-core and the GLES backend.
- That is why shaders are only scanned for their bindings here and not parsed with naga. A test compares both.
- Two separate builds would save WebGPU users 68 % of the download (gzip, with JS), and WebGL2 users 4 %.
- The files contain paths of the machine that built them, from panic messages of dependencies. Remap them before
  publishing a build.

## What to know about the backends

- **The first context binds a canvas for good.** `Gpu::open` gets the WebGPU device before it touches the canvas, and
  tries WebGL2 after that. `wgpu::util::new_instance_with_webgpu_detection` only looks for an adapter, so it fails where
  an adapter exists but does not hand out a device.
- **wgpu does not report that a WebGL2 context was lost.** Drawing appears to succeed and reading back never ends.
  `Gpu` listens to `webglcontextlost` and cancels it, so that the browser restores the context. Until then, a new
  renderer on the same canvas is refused, because glow 0.18.0 panics on a lost context.
- **wgpu sets the whole state of WebGL2 for every draw call**, and empties its framebuffer before every pass.
  `gpu/webgl_filter.js` drops the calls that change nothing, and uses one program for all pipelines that only differ in
  their state. What it knows is kept between passes if they are submitted with `Gpu::submit`.
  `GpuOptions::filter_webgl_calls` turns it off. It has no effect on `Screen::Surface`.
- **An application should not use the WebGL2 context of a renderer itself**, or has to turn that filter off. wgpu starts
  every submission with `useProgram(null)` and ends it with `flush()`, and the filter holds calls back between the two.
  After an application calls `useProgram(null)`, for example, `WEBGL_multi_draw` draws nothing and reports no error.
- **Render bundles** hold the draw calls of a group from the second frame on in which its batches stay the same, if
  there are at least eight. Vertices may change meanwhile.
- **WebGL2 takes flat values from the last corner of a triangle**, all others from the first. `Gpu::open` changes that
  with `WEBGL_provoking_vertex`, also for a context that was restored. It matters for the speed too: otherwise Chrome
  takes about twice as long for thousands of draw calls. Without the extension, batches still look right, because all
  corners of an element have the same texture slot, but other shaders with flat values can look different.
- **Destroying a renderer gives the WebGL2 context back**, since a browser only has a few of them.
- **Never use `mapped_at_creation`**, nor `create_buffer_init`, which relies on it: it can panic after the device was
  lost.
- **`write_buffer` and `write_texture` take effect with the next submission.** A frame can have several calls, so each
  one submits before the next one writes.
- **Chrome does not enforce the lower limits** that `Gpu::open` requests for WebGPU. Only tests on Metal or WebGL2 can
  prove that the renderer stays within them.
- **The format of the target is a part of every pipeline.** A WebGPU canvas has BGRA8 on macOS, and WebGL2 has RGBA8.
- **Timestamps** work on Metal and in Chrome with WebGPU, but Chrome rounds them to 65.5 µs unless it runs with
  `--enable-webgpu-developer-features`. wgpu has no timer for WebGL2. On the desktop, `Gpu::time_passes` and
  `Gpu::take_pass_times` tell when each pass began and ended. Metal allows 32 sets of queries per process, and wgpu
  reports the device as lost when it asks for more. So these never use more than 24, which is enough for 49,152 passes.
