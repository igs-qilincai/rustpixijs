# Ports of the website demos

The demos of the PixiJS website, written with rpixi. `tests/demos` compares them with the originals: its
[README](../../tests/demos/README.md) has the rules and what a step is, and this one says how the code here works.

| Path | Purpose |
|---|---|
| `src/{content,objects,effects}` | One file for each demo of `tests/demos.toml`, named after its id. All of them exist |
| `src/common` | What several demos share |
| `src/demo.rs` | `Demo`, `Setup` and `DemoApp`, which are all that a demo needs besides rpixi |
| `src/player` | Runs a demo step by step: clock, timers, random numbers, input, copies, descriptions of texts |
| `src/web.rs`, `web` | The page that the harness opens |
| `src/desktop.rs` | The program that writes the pictures of the desktop |

## Porting one

1. Read "Porting a demo" in `tests/demos/README.md`, and what `tests/demos.toml` says about the demo.
2. Replace the contents of its file, except for the id. `sprite_transform_rotation` shows everything that a demo usually
   needs. `rendering_render-group` has input, `misc_star-warp` a timer, and `rendering_render-texture_buffer` draws
   into textures.
3. Draw and compare. `pixi` is only needed once for a demo:

   ```sh
   node tests/demos/run.mjs pixi --demo <id>       # PixiJS, on WebGPU and WebGL2
   node tests/demos/run.mjs build                  # this crate for the browser
   node tests/demos/run.mjs rpixi --demo <id>      # R-GPU and R-GL
   cargo run -p demos -- --demo <id>               # R-N
   node tests/demos/run.mjs compare --demo <id>
   node tests/demos/run.mjs view                   # both sides next to each other
   ```

   `compare` notices pictures of another build, so all three cells have to be drawn again after a change. The command
   `ports` does everything between `pixi` and `view`, without `--demo` for all that are ported.
   `cargo test -p demos` checks the player and that the files agree with the list.

## Rules that are easy to miss

- For the performance measurement, many copies of a demo run in one application, and each has a stage of its own. So
  note `demo.stage()` and `demo.screen()` at the start and use them in all callbacks, never those of `cx.app`.
- Add callbacks with `demo.on_tick`, `demo.on_tick_with`, `demo.wait_for` and the others of `DemoApp`, not with
  `cx.app.ticker` and `cx.spawn`. In these, `cx.app.stage()` is the stage of the copy as well. In all others, it is a
  node that is never drawn, and it is an error to add something to it.
- What the original passes to `Application.init` belongs into `Setup`. `size` is only for demos that do not fill the
  window.
- Ask for random numbers with `demo.random()`, in the order of the original. JavaScript evaluates the arguments of a
  call and the fields of an object from left to right.
- Calculate in `f64` what adds up over time, and convert it when it goes to the scene. JavaScript has no `f32`, and
  the difference grows. PixiJS keeps positions as they are, so do not read them back from the scene to go on with
  them.
- Time comes from the ticker or `cx.app.now_ms()`. A clock of the system would not stand still.
- Load everything with `cx.app.assets` and the address of the original. Both programs answer it with the files below
  `reference`. Whatever is spawned with `demo.wait_for` or `cx.spawn` is done before the next step.
- Return errors. They go to the log, and the demo has failed then. A callback of the ticker that fails is called
  again.
- GSAP updates before PixiJS draws and not together with the ticker of the application. Timelines run in
  `demo.on_tick_with`, with the priority that puts them where `gsap` in the list says, usually `UpdatePriority::HIGH`.
- The application draws the stage, at the end of its ticker. The player only notices that. `three_basic-integration`,
  whose original calls `render` for the screen itself, has to leave it to the application, too.
- `demo.on_mouse_move` is `mousemove` on the canvas or window, in whole pixels as in Chrome. `demo.on_control` is what
  an HTML control does.

## What is missing

These parts of rpixi do not exist yet. Whoever adds one connects it here, in one place each:

| Missing | Where it belongs |
|---|---|
| Nodes with text | `text_of` in `src/player/texts.rs`, which describes a node. Hiding and comparing follow from it |
| Events of nodes | `apply` in `src/player/input.rs`: `Down`, `Up`, `Tap`, and also `Move` |
| Videos | `Player::prepare`, which has to seek them after the input |
| HTML of demos with `page = true` | `web/page.js`, which makes the page and shows what the input sets. `on_control` gets that already |
