# Filters

Containers with 20 sprites each, which move a little in every frame, so nothing can be kept.

- In **color**, each container has a `ColorMatrixFilter` of its own. The hue advances by 36 degrees per container.
- In **blur**, all containers share one `BlurFilter` of strength 4.
- In **stacked**, each container applies color and then blur. A circular stencil mask clips the result.
  Each mask is a child of its container. The masks share a drawing with center (50, 40) and radius 40.

| | PixiJS | rpixi |
| --- | --- | --- |
| Each container | `filters`, `filterArea` | `set_effects` with `filters` and `filter_area` |
| Color | `new ColorMatrixFilter()`, `hue` | `ColorMatrixFilter::new`, `hue` |
| Blur | `new BlurFilter({ strength: 4 })` | `BlurFilter::new(4.0)` |
| Clip the filtered result | `new Graphics(context)` and `mask` | `Graphics::from_context` and `set_mask` |
| Each frame | `position.set` of every container | `set_position` of every container |

- Both have the same defaults: a resolution of 1, no antialiasing, no padding for colors, and for the blur twice its
  strength as padding and a quality of 4, which makes eight passes.
- The size of the content is known, so `filterArea` is set, as the performance tips of PixiJS say. Without it, both
  would measure the sprites in every frame.
- For one stacked container, expect 12 draw calls. Two draw the stencil shape, one draws the sprites, one applies
  color and eight apply blur. The last blur pass also draws the shape to restore the stencil. With the stencil
  attachment ready, this takes 11 WebGPU passes in total.
- With WebGPU, PixiJS 8.24.0 cannot draw more than 120 containers of `blur` or 1023 of `color`, because it has no room
  for the uniforms of more filters. The size of that buffer is not an option. PixiJS with WebGL and rpixi have no such
  limit. The pictures of R-GPU and R-N are compared with those of P-GPU. Only `color` has an extra count of 1000.
  Both `blur` and `stacked` use 1, 10 and 100 containers.
