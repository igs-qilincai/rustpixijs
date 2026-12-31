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
node examples/spike/harness/run.mjs [render] [fallback] [probe] [size] [bench]
```

The last one compares the backends with each other, tries what happens if parts of WebGPU are missing or the device is
lost, and makes the measurements below. Set `HEADLESS_ONLY=1` while the screen is locked.

## Pictures

Largest difference per channel, on a scale of 0 to 255:

| Comparison | Result |
| --- | --- |
| Metal window and Metal offscreen | identical |
| Chrome WebGL2 and Chrome WebGPU | identical |
| Chrome and Metal | 1 in 2 of 65,536 pixels (rotated, scaled and blended sprites); other scenes identical |
| Chrome WebGL2 on SwiftShader and Metal | up to 255 in 78 pixels at sprite edges, otherwise at most 2 |

A few pixels can differ from PixiJS where an edge, or the border between two texels, goes exactly through the center of a
pixel. The texture coordinates and positions are rounded in another order there. In 480 random scenes with groups, many of
them cached, that happened in 4: up to 27 pixels, all inside of cached groups with a resolution or scale of their own.

## Speed

Milliseconds per frame with 100,000 sprites, unless the case says otherwise. The first number is the CPU time of the
renderer, the median of 200 frames. The second is what a frame takes in total, including the GPU, if 60 of them follow
each other as fast as possible:

| Case | Metal | WebGPU | WebGL2 | Draw calls | Uploaded bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| nothing changes | 0.013 / 0.3 | 0.035 / 0.47 | 0.07 / 0.7 | 1 | 0 |
| nothing changes, 16 textures | 0.017 / 0.37 | 0.035 / 0.7 | 0.075 / 0.75 | 1 | 0 |
| nothing changes, 64 textures in turn | 3.95 / 4.07 | 0.46 / 4.26 | 16.8 / 17.0 | 6,250 | 0 |
| nothing changes, 10,000 sprites with two blend modes in turn | 2.04 / 3.55 | 0.88 / 3.96 | 9.79 / 9.77 | 10,000 | 0 |
| nothing changes, 10,000 sprites, 2 textures per batch | 0.99 / 1.75 | 0.46 / 1.96 | 4.96 / 5.07 | 5,000 | 0 |
| nothing changes, 1,000 render groups | 0.47 / 0.69 | 0.66 / 1.03 | 1.70 / 1.50 | 1,000 | 0 |
| the whole group moves | 0.028 / 0.19 | 0.035 / 0.49 | 0.075 / 0.63 | 1 | 128 |
| 1 % move | 0.46 / 0.5 | 0.4 / 0.8 | 0.61 / 0.89 | 1 | 256,000 |
| all move | 2.73 / 3.27 | 4.08 / 4.86 | 4.24 / 4.71 | 1 | 9,600,000 |
| all move, 64 textures in turn | 6.78 / 7.41 | 4.55 / 5.45 | 20.6 / 21.3 | 6,250 | 9,600,000 |
| 1 % get another of 64 textures | 5.37 / 5.55 | 2.77 / 4.70 | 19.3 / 19.8 | 6,188 | 256,000 |
| the instructions are written again | 6.58 / 10.3 | 10.0 / 12.9 | 9.75 / 12.7 | 1 | 12,000,000 |

This is the renderer alone, without the scene that writes the instructions. A batch has at most 16 textures and one blend
mode, which is why some cases need so many draw calls. The browser builds are optimized for size (opt-level z).

## Size

The renderer and `rpixi-core` without text, fonts, image decoding, assets and events. Bytes, with the `wasm-size`
profile, `wasm-opt`, gzip 9 and brotli 11:

| Build | opt-level | WASM | gzip | brotli | JS gzip |
| --- | --- | ---: | ---: | ---: | ---: |
| WebGPU and WebGL2 | z | 2,123,355 | 862,861 | 680,562 | 21,576 |
| WebGL2 only | z | 2,041,973 | 826,283 | 654,716 | 13,334 |
| WebGPU only | z | 346,888 | 156,585 | 130,647 | 15,379 |
| WebGPU and WebGL2 | s | 2,487,710 | 970,527 | 746,648 | 21,565 |
| WebGL2 only | s | 2,392,510 | 930,384 | 716,879 | 13,333 |
| WebGPU only | s | 389,002 | 169,173 | 137,599 | 15,370 |
| WebGPU and WebGL2 | 3 | 3,241,474 | 1,176,803 | 862,567 | 21,567 |
| WebGL2 only | 3 | 3,129,015 | 1,129,095 | 828,386 | 13,326 |
| WebGPU only | 3 | 485,938 | 194,388 | 152,844 | 15,347 |

- This crate itself has 99 KB of code. WebGL2 costs so much because wgpu then brings its own validation and shader
  translation: naga, wgpu-core and the GLES backend.
- That is why shaders are only scanned for their bindings here and not parsed with naga. A test compares both.
- Two separate builds would save WebGPU users 81 % of the download (gzip, with JS), and WebGL2 users 5 %.
- The files contain paths of the machine that built them, from panic messages of dependencies. Remap them before
  publishing a build.

## What to know about the backends

- **The first context binds a canvas for good.** `Gpu::open` gets the WebGPU device before it touches the canvas, and
  tries WebGL2 after that. `wgpu::util::new_instance_with_webgpu_detection` only looks for an adapter, so it fails where
  an adapter exists but does not hand out a device.
- **wgpu does not report that a WebGL2 context was lost.** Drawing appears to succeed and reading back never ends.
  `Gpu` listens to `webglcontextlost` and cancels it, so that the browser restores the context. Until then, a new
  renderer on the same canvas is refused, because glow 0.18.0 panics on a lost context.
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
  `--enable-webgpu-developer-features`. wgpu has no timer for WebGL2.
