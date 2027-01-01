# Blend modes in turn

- **moving**, **static**: sprites with the 16 pictures of one sheet, each with the next of the blend modes `normal`,
  `add`, `multiply` and `screen`. No sprite fits into the batch of the one before, so each is a draw call.
- **advanced**: sprites eight times as large with `overlay`, which the GPU cannot do by itself, on a colored background.
  After each of them there is a small one with `normal`. Otherwise both sides would draw all of them with one copy of
  what is behind. The numbers are those of the large ones.

An application would put sprites with the same blend mode next to each other, as the performance tips of PixiJS say.
This is for those that cannot.

| | PixiJS | rpixi |
| --- | --- | --- |
| Pictures | `Texture` with a `frame` of one source | `Texture` with a `TextureFrame` of one source |
| Each sprite | `new Sprite({ texture, anchor, scale, blendMode })` | `set_anchor`, `set_scale`, `set_blend` |
| Each frame | `position.set` | `set_position` |
| `overlay` | the official `advanced-blend-modes.min.js` | always there |

PixiJS only draws `overlay` with WebGL if it is opened with `useBackBuffer`. Everything is drawn into a texture here, so
it does not use that buffer, and the option costs nothing.

With WebGPU, rpixi needs three render passes for each `overlay` and the sprite after it, and PixiJS two. It draws that
sprite in the pass in which it has blended, and rpixi begins another.

With WebGPU, PixiJS 8.24.0 cannot draw more than 1023 sprites of `advanced`, because it has no room for the uniforms of
more filters. So there are no larger numbers.
