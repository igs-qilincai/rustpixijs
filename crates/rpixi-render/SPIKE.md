# Backend spike: results and advice

The spike draws sprites with one code path on Metal, WebGPU and WebGL2 through wgpu 31.0.1. It answers
whether the three backends agree and what WebAssembly costs. Its code is not meant to become the
renderer as it is; see [Do not reuse as is](#do-not-reuse-as-is). W1.5 keeps the existing public API with
unchanged signatures, and W2 (b) does the actual rewrite.

Measured with Rust 1.101.0, wasm-bindgen 0.2.131, binaryen 134 and Chrome 159 on an Apple M4 Pro, macOS.
`node examples/spike/harness/run.mjs [render] [fallback] [probe] [size]` repeats the measurements.

## Pictures

Largest difference per channel, on a scale of 0 to 255:

| Comparison | Result |
| --- | --- |
| Metal window and Metal offscreen | identical |
| Chrome WebGL2 and Chrome WebGPU | identical |
| Chrome and Metal | 1 in 2 of 65,536 pixels (rotated, scaled and blended sprites); other scenes identical |
| Chrome WebGL2 on SwiftShader and Metal | up to 255 in 78 pixels at sprite edges, otherwise at most 2 |

- Except for SwiftShader, everything ran on the same GPU. Other GPUs, Vulkan and DirectX 12 are untested.
- 16 textures with their own samplers take one draw call, 17 take two, on every backend.
- Chrome does not enforce the lower limits that `Gpu::open` requests for WebGPU. Only tests on Metal or
  WebGL2 can prove that the renderer stays within them.

## Size

Only the sprite spike: no text, fonts, image decoding, assets or events. Bytes, with the `wasm-size`
profile, `wasm-opt`, gzip 9 and brotli 11:

| Build | opt-level | WASM | gzip | brotli | JS gzip |
| --- | --- | ---: | ---: | ---: | ---: |
| WebGPU and WebGL2 | z | 2,009,872 | 805,886 | 637,608 | 21,203 |
| WebGL2 only | z | 1,932,537 | 774,476 | 612,970 | 12,785 |
| WebGPU only | z | 259,489 | 121,347 | 101,978 | 14,229 |
| WebGPU and WebGL2 | s | 2,330,279 | 897,343 | 691,845 | 21,197 |
| WebGL2 only | s | 2,242,381 | 860,690 | 665,482 | 12,786 |
| WebGPU only | s | 229,501 | 96,653 | 80,439 | 14,148 |
| WebGPU and WebGL2 | 3 | 3,030,766 | 1,083,751 | 797,206 | 21,197 |
| WebGL2 only | 3 | 2,923,410 | 1,040,871 | 767,816 | 12,786 |
| WebGPU only | 3 | 275,708 | 106,312 | 86,219 | 14,148 |

- WebGL2 costs so much because wgpu then brings its own validation and shader translation. naga takes
  623 KB of the combined build at opt-level z, wgpu-core at least 257 KB and the GLES backend 113 KB.
- Two separate builds would save WebGPU users 84 % of the download (gzip, with JS), and WebGL2 users 5 %.
- The files contain paths of the machine that built them, from panic messages of dependencies. Remap
  them before publishing a build.

## Advice for the interfaces

1. **Try the backends one after the other**, WebGPU first, as `Gpu::open` does.
   `wgpu::util::new_instance_with_webgpu_detection` only looks for an adapter, so it fails where an
   adapter exists but does not hand out a device. The first context binds a canvas for good: get the
   WebGPU device before touching the canvas. A WebGL2 adapter can only be found through a surface.
   Switching to another backend takes a new canvas, and so does a failure of WebGPU after its surface was
   created.
2. **Capturing is asynchronous and can fail.** A browser page cannot block on the GPU.
3. **Report a lost device in one way on every backend.** wgpu does not report the loss of a WebGL2
   context: drawing appears to succeed and a readback never ends. `Gpu::lost_reason` combines
   `is_context_lost()` with the `webglcontextlost` event, because the former is false again once the
   context is restored, although its objects stay unusable. Both work for a context lost through
   `WEBGL_lose_context` and for a crash of the GPU process, and a capture then fails at once. Its limit
   of 10 seconds remains for a GPU that hangs. Recovery needs a new device and new resources; for the
   browser to restore the context, the event has to be canceled with `preventDefault`.

   **Do not open a new renderer on the same canvas before its context is restored.** glow 0.18.0 panics
   on a lost context (`web_sys.rs:282`), and the promise of the caller never settles. This happens with
   `webgl` and with `auto`. When W2 (b) rebuilds after a loss, it has to wait until the context is
   restored or use a new canvas. If `destroy` calls `loseContext()` one day, reopening the same canvas
   runs into this too.
4. **Give every device an error handler**, or wgpu panics on the first validation error. Never use
   `mapped_at_creation`, nor `create_buffer_init`, which relies on it: it can panic after the device is
   lost.
5. **Check whether configuring a surface worked.** If a surface was never configured successfully,
   `get_current_texture` panics on Metal and WebGL2. `Gpu::configure_surface` checks the size against the
   device limit. It returns other failures as errors too, but only if the device is destroyed with
   `Gpu::destroy` and not with `device.destroy()`, after which wgpu drops the error. W2 (b) should make
   the `device` field private.
6. **Make the target format part of the pipeline key.** It is BGRA8 on Metal and in a WebGPU canvas on
   macOS, and RGBA8 in WebGL2 and offscreen.
7. **Ask for premultiplied canvas alpha on WebGPU.** WebGL2 always composites that way, although wgpu
   lists only `Opaque` for it.
8. **Sample batched textures with `textureSampleGrad`** and take the derivatives before the switch, since
   WGSL forbids implicit derivatives in non-uniform control flow.
9. **The 24-byte vertex of PixiJS works on all backends**: position, UV, straight-alpha color, flags and
   texture index. The shader multiplies color and alpha. The flag for `roundPixels` is reserved but has
   no effect yet. This is only the default format; the vertex format has to be customizable.

Timestamps work on Metal and in Chrome with WebGPU, but Chrome rounds them to 65.5 µs unless it runs with
`--enable-webgpu-developer-features`. wgpu has no timer for WebGL2.

## Do not reuse as is

- `SpriteRenderer::draw` creates buffers and bind groups on every call.
- `draw` still returns `Ok` after the device was lost, and the list behind `Gpu::take_errors` grows
  without a limit until someone takes it.
- Resources have no `destroy`. `Gpu::destroy` neither removes the `webglcontextlost` listener nor frees
  the WebGL2 context; W2 (b) takes care of both. After 40 contexts on one page Chrome had dropped 24 of
  them. PixiJS calls `loseContext()` when it is destroyed.
- `Texture` only knows the filter; wrap modes and mipmaps are missing.
- `max_buffer_size` stays at the 256 MiB of the WebGL2 defaults even if the adapter allows more, so
  capturing 8200×8200 pixels fails.
- `PowerPreference::HighPerformance` is hard-coded.
- The clear color is premultiplied here, but PixiJS passes it to `gl.clearColor` unchanged. A capture has
  straight alpha here, but `getPixels` of PixiJS returns premultiplied values on WebGL and straight ones on
  WebGPU. Transparent backgrounds need a decision before they are compared with PixiJS.
