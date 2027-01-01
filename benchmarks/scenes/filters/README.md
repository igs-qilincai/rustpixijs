# Filters

Not written yet. W3 (b) writes `pixi.js` and `rpixi.rs`, completes `scene.json`, and replaces this text.

- Containers with 20 sprites each. Variants: `color`, a `ColorMatrixFilter` on each container; `blur`, a `BlurFilter` of
  strength 4 on each; `stacked`, both of them and a mask. Numbers: 1, 10, 100 containers.
- The containers move a little in every frame, so nothing can be kept.
- Look at the passes in the draw calls as well. They should be as many on both sides.
- The filters need the same `resolution`, `padding` and `antialias` on both sides, also where the defaults differ.
