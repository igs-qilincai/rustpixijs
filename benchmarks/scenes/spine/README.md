# Spine

Not written yet. W4 (c) writes `pixi.js` and `rpixi.rs`, completes `scene.json`, and replaces this text.

- Several skeletons that play the same animation, each a little later. Numbers: 10, 50, 200.
- PixiJS uses the official `spine-pixi-v8` 4.3. Add it to `reference/npm`, and a line for it to the import map in
  `page/index.html`. It imports `pixi.js`, which the map already sends to the same file as everything else.
- `change` only computes the poses, by the number of the frame and not by a clock. Everything after that happens while
  drawing. The report shows how much of the time of the main thread was spent before drawing, so both can be told apart.
- The official examples may not be published. Name them under `files` in `scene.json`, with their path in `reference`,
  and do not commit them.
