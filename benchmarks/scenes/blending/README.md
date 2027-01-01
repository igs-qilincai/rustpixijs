# Blend modes in turn

Not written yet. W3 (b) writes `pixi.js` and `rpixi.rs`, completes `scene.json`, and replaces this text.

- Sprites with pictures of one `sheet`, placed like in `scenes/textures`, each with the next of the blend modes
  `normal`, `add`, `multiply` and `screen`.
- Variants: `static` and `moving`. Numbers: 1000, 10000, 50000.
- Every sprite ends the batch of the one before, so the draw calls of both sides should be as many as there are sprites.
- A variant `advanced` with `overlay` on 10 and 50 sprites, which copies what is behind them every time.
