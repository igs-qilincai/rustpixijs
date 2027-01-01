# Filters

Containers with 20 sprites each, which move a little in every frame, so nothing can be kept.

- **color**: each container has a `ColorMatrixFilter` of its own with another hue.
- **blur**: all containers share one `BlurFilter` of strength 4.
- **stacked** is not written yet: both of them and a mask, as soon as rpixi draws masks.

| | PixiJS | rpixi |
| --- | --- | --- |
| Each container | `filters`, `filterArea` | `set_effects` with `filters` and `filter_area` |
| Color | `new ColorMatrixFilter()`, `hue` | `ColorMatrixFilter::new`, `hue` |
| Blur | `new BlurFilter({ strength: 4 })` | `BlurFilter::new(4.0)` |
| Each frame | `position.set` of every container | `set_position` of every container |

- Both have the same defaults: a resolution of 1, no antialiasing, no padding for colors, and for the blur twice its
  strength as padding and a quality of 4, which makes eight passes.
- The size of the content is known, so `filterArea` is set, as the performance tips of PixiJS say. Without it, both
  would measure the sprites in every frame.
- There is nothing between the containers. Sprites after a filter would need another render pass with rpixi, but not
  with PixiJS, see `advanced` in [../blending](../blending/README.md).
- With WebGPU, PixiJS 8.24.0 cannot draw more than 120 containers of `blur` or 1023 of `color`, because it has no room
  for the uniforms of more filters. The size of that buffer is not an option. PixiJS with WebGL and rpixi have no such
  limit. But the pictures of R-GPU and R-N are compared with those of P-GPU, so there are no larger numbers.
