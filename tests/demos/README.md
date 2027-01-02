# Website demos

Runs the 115 demos of the PixiJS website in PixiJS 8.24.0 and compares the ports in `examples/demos` with them.
`tests/demos.toml` lists the demos, and its header explains the fields.

## Setup

| What | Where | Override |
|---|---|---|
| Original demos, their files, fonts and packages | `scripts/fetch-reference.sh` puts them into `reference` | `RPIXI_REFERENCE_DIR` |
| Chrome for Testing | as for `tests/visual` | `RPIXI_CHROME` |

Nothing in `reference` may be committed, and neither may pictures of the demos: some of their files have no license.

## Commands

```sh
node tests/demos/run.mjs check                          # does the list match upstream?
node tests/demos/run.mjs pixi                           # draw everything with PixiJS, twice (12 minutes)
node tests/demos/run.mjs pixi --demo events_click --cell p_gl
node tests/demos/run.mjs pixi --copies 4                # do the demos also run and react to input enlarged?
node tests/demos/run.mjs patches                        # why do pictures of WebGPU need patches and corrections?
node tests/demos/run.mjs copies --demo misc_slots --copies 64    # how many copies does PixiJS finish?
node tests/demos/run.mjs build                          # build examples/demos for the browser
node tests/demos/run.mjs rpixi --demo events_click      # draw with that build
cargo run -p demos -- --demo events_click               # draw on the desktop
node tests/demos/run.mjs compare --demo events_click    # rpixi against PixiJS
node tests/demos/run.mjs ports                          # the last four for everything that is ported, after a change
node tests/demos/run.mjs view                           # both sides next to each other
node --test "tests/demos/tests/*.test.mjs"              # does the harness catch mistakes?
```

Exit codes: 0 everything passed, 1 something failed, 2 there is no verdict. Pictures go to `target/demos`.

`pixi` fails when the two runs differ in a single pixel, and also when a demo reports an error, loses its device or
context, draws with another backend, asks for a file or character that is missing, does not load exactly the `assets` of
the list, uses other `fonts` or another `size`, or updates GSAP and PixiJS in another order than `gsap` says. It also
tries the comparison on every picture: an empty picture, that of the previous shot, and pictures without the texts, with
noise instead of them, with mirrored texts, or without what is behind them must not pass. Below the result it lists what
somebody has to look at: nodes that change nothing when they are left out, demos that are mostly text, and where the two
backends differ.

`patches` proves what the list says about PixiJS on WebGPU, by comparing with WebGL, which always draws the original:

- `patched`: the original reports the error of its `[[patch]]`. With the patch, the picture is that of WebGL.
- `wrong_on_webgpu`: the picture differs from that of WebGL, and no longer does with `page/corrections.js`. All pictures
  of these demos are drawn with it. The performance measurement uses PixiJS as it is.
  - `shadow`: on WebGPU, PixiJS only keeps the last value that a `UniformGroup` has in a frame. The `BlurFilter` that is
    part of PixiJS avoids this, but `KawaseBlurFilter` of pixi-filters 6.1.5, which draws the shadow of
    `DropShadowFilter`, writes another value before every pass and so blurs too little. The correction gives every pass
    uniforms of its own. A port of the filter does the same.
  - `soft-light`: the WGSL version of `SoftLightBlend` has the branches of `select` the wrong way round, compared to the
    GLSL version. The correction swaps them. rpixi uses the formula of the GLSL version everywhere.

## Porting a demo

1. Look the demo up in `tests/demos.toml`. Its `features` have to be there already. Watch the original with
   `run.mjs view`. If the source is below `pixijs-site`, it has no license: do not translate it. Write the demo anew
   after its picture and behavior, with sizes and times you may measure in the viewer.
2. Fill in `examples/demos/src/<group>/<id in snake case>.rs`, which exists. The README of `examples/demos` says how the
   code there works. Name the source in the first line:
   `// Ported from PixiJS v8.24.0 examples/events_click.ts.` If the entry has `origin`, handle that code as section 6
   of `PLAN.md` says. The `mod.rs` files stay as they are.
3. Follow the rules below. Take easing, timelines, the drop shadow and the scenery of `shared/setup.ts` from
   `examples/demos/src/common`.
4. Draw both sides, and compare:

   ```sh
   node tests/demos/run.mjs pixi --demo <id>
   node tests/demos/run.mjs build
   node tests/demos/run.mjs rpixi --demo <id>
   cargo run -p demos -- --demo <id>
   node tests/demos/run.mjs compare --demo <id>
   ```

   Then watch both sides move in the viewer. Where text covers most of the picture, also compare by eye.
5. If a cell is `adapted`, its text has to say everything that was replaced. A cell that does not pass is a defect to
   report. Limits, steps and states in the list are not changed to make it pass.

### What a step does

A step is 1/60 s. In step n the clock, `performance.now()` for the original, stands at n × 1000/60 ms. While the demo
loads it stands at 0. Loading, including what the demo starts to load later, takes no time: the next step waits for it.

Each step runs in this order:

1. The input of the step, one event after the other. After each, everything that it started to load is awaited.
2. Videos seek to the time they show.
3. Timers that are due, in the order of their time.
4. The callbacks of the animation frame, in the order they were requested. These are the ticker of the application,
   with `deltaTime` 1, and that of GSAP. PixiJS draws in there.
5. The picture is taken.

GSAP always updates before PixiJS draws. `gsap` in the list gives the order for every demo: `1 gsap draw | 151 draw`
means that GSAP sleeps from step 151 on, since nothing moves any more. When an application stops and starts its ticker
during a step, PixiJS does not draw in that step.

`Math.random` is mulberry32 with the seed 0x5eed, which starts anew before each copy of the demo is loaded:

```js
state = (state + 0x6d2b79f5) | 0;
let t = Math.imul(state ^ (state >>> 15), 1 | state);
t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
```

A port has to ask for its numbers in the same order as the original. Everything that adds up over time, such as
positions in a simulation, uses `f64`.

### Fonts

Both sides use the same files, given by the `[[font]]` tables: Arimo for Arial, Helvetica and `sans-serif`, Cousine
for Courier New and `monospace`, and so on. That is why texts look different from the website. Characters from U+1F000
to U+1FAFF that the font of a text lacks come from Noto Color Emoji. Fonts among the `assets` are used as they are, also
those in WOFF and WOFF2. Names of fonts ignore the case, as in CSS: PixiJS registers `PixelifySans.ttf` as
`Pixelifysans`.

### Copies

For the performance measurement a demo runs 1, 4, 16, 64 or 256 times at once. The copies share the renderer and the
clock and are drawn together, once per step. Each has its own stage and sees an `app.screen` of the usual size. They
fill a grid of √N × √N cells, row by row. The node of a cell is outside the stage and scales it by 1/√N. Only the
first copy gets input, with the coordinates scaled the same way. Demos with `enlarge = "canvas"` run once, on a canvas
with N times the pixels. The list has the places of the input for 1280 × 720 pixels, and `driver/pages.mjs` multiplies
them by √N for these, so `input` in the address is already right for the canvas. `pixi --copies <N>` fails if a demo looks
the same without its input. Where HTML shows what the input does, that is the picture of the whole page.

What is timed is one synchronous call, `demo.frame()`: steps 3 and 4 above for all copies, until everything is submitted.
The clock already stands at the step. Input, loading and seeking (`demo.prepare(n)`) come before, and waiting for what
the frame started to load (`await demo.settled()`) comes after. `demo.step(n)` does all three. Pages for the measurement
are opened with `measure=1` (`measure: true` for `pageOf`), which switches off the corrections and what only exists for
checks.

A port offers the same three functions and has to divide its work among them in the same way, or the times of both sides
mean different things. `prepare` calls the event handlers, with everything they do at once: a picture that a handler
draws or extracts is not timed. It also seeks the videos and calls what waits for their frames, which uploads part of
them. `frame` never does any of this, and nothing that PixiJS does in `frame` may move to `prepare` or `settled`.

N follows from PixiJS alone (section 8 of `PLAN.md`). It is the first number at which P-GL needs 4 ms per frame, or 256.
If one of the backends of PixiJS runs out of memory, reports an error, crashes, or needs more than three minutes for a
measurement, N goes down level by level until both finish. `copies` in the list has the result, and `light` whether P-GL
needs less than 4 ms even so. Both are written on an idle machine before rpixi is measured, by `benchmarks/run.mjs copies
--write`. They do not change afterwards, whatever rpixi does with that number.

`run.mjs copies --copies <N>` does the second part: it starts at N, runs all steps of a measurement on both backends,
goes down while one fails, and prints why. With `--write` it sets `copies` and `copies_failed` in the list. It measures no
times, so it finds neither the N to start at nor `light`, which the command of `benchmarks` does. Numbers that are known
to fail are in `copies_failed` already. Most of them fail because PixiJS has room for a fixed amount of uniforms per frame
on WebGPU, which filters use up (`ubo batch got too big`).

## Comparison

R-GPU and R-N are compared with P-GPU. R-GL is compared with P-GL and P-GPU at once, and may show any color between the
two: on WebGL, wgpu draws upside down compared to PixiJS, so it samples edges at other places. Where P-GPU is
`unsupported`, all three are compared with P-GL alone.

Every shot is drawn twice, with and without its texts. The picture without texts is compared as a whole, the one with
texts outside of their bounds:

- A pixel differs if one of its channels, with alpha multiplied in, is off by more than 4.
- At most 0.6 % as many pixels may differ as the picture of PixiJS has that are not background, but always 20.
- In no block of 32 × 32 pixels may more than a quarter differ. There is a block every 16 pixels.
- For every node that is not a text, at most half of the pixels that change in PixiJS when the node is left out may
  differ. Nodes with fewer than 20 such pixels are taken together. Of more than 200 nodes, 200 are tried. If nothing
  changes, for example inside of a cache, the parent is left out instead.

Within the bounds of a text, and the padding of its filters around them, the rasterizers differ. So there other things
are compared:

- The string, font (family, weight and style), size, number of lines, fill, stroke, shadow, styles of tags, alpha and
  tint have to be the same. For gradients that means the place and color of every stop, for patterns the transform. Font
  weights may have the names that CSS has for them, such as `lighter`, which is 100 on a canvas. The position has to be
  the same within 2 pixels, width and height within 5 %.
- The ink of a pixel is the largest change of a channel between the pictures with and without texts. The sum has to be
  within 25 %. The average color of the tenth of the pixels with the most ink, at least 20, may be off by 40 per channel.
- Texts of one color on one color: what these pixels change by, brought to the same strength, may be off by 5 per
  channel. This notices a wrong color where the one above has to put up with thin strokes. It does not apply where a
  channel of what is behind these pixels varies by more than 32, since the change then depends on which pixels they are.
- The ink is divided by its sum and blurred by 3 × 3 pixels. With the best shift of up to 2 pixels, at most 12 % of it may
  be elsewhere. This notices other letters and most other fonts.

A `BitmapText` whose font comes from a file (XML or fnt) is no text here, but a node like a sprite.

These limits were tried with the original demos, in which only the glyphs came from `rpixi-text`. All 222 cells passed:
the color was off by at most 34.5, the hue by 1.0, and 8.2 % of the ink was elsewhere. With all glyphs moved by up to a
quarter of a pixel, as another rounding of their places would, these are 35.8, 3.3 and 10.0 %.

Chrome on macOS makes strokes thicker the brighter a text is, and rpixi does not. So in all pictures of PixiJS, texts get
the glyphs of black text (`page/takeover.js`). The tests prove that nothing else changes. `<step>-as-chrome.png` is the
picture without this correction. `compare` tells for every text how much ink rpixi has compared to it, which decides
nothing.

Whatever the pictures show, a cell fails if one side reported an error, lost its device or context, or drew with another
backend, if a file is missing or comes from another build, or if a picture has only one color. The picture without texts
may have one color if that of PixiJS does.

With `page = true` the web cells also compare the page with its HTML. Texts on the canvas are treated as above, those in
HTML like everything else. The desktop compares the canvas for every demo. In `misc_screen-shot` it also compares the
whole page. A sprite displays the decoded PNG in place of the HTML image. The regular frame includes this sprite and
the desktop comparison captures a second picture with the overlay hidden, without advancing time.

The limits are in `driver/compare.mjs`. They are not loosened for a demo.

## What both programs of the ports provide

`examples/demos` does all of this for every port. In the browser, `run.mjs rpixi` and the viewer open the web build in
`target/demos/rpixi/pkg`:

- `ported.json`: the ids of the demos it contains, as a list.
- `index.html?demo=<id>&backend=<webgpu|webgl2>&copies=<N>&input=<JSON>&texts=<0|1>`, which offers `globalThis.demo`
  exactly as `page/runner.js` does. `page/takeover.js` can be used for the clock. With `texts=0` all texts are left out
  while it draws, by `renderable = false`. `visible` would change bounds, and so what filters cover. A `BitmapText` with
  a font from a file stays, and is not listed among the texts.

On the desktop, a program writes the files to `target/demos/rpixi/r_n/<id>`. These are the same as `run.mjs rpixi` writes:

- `<step>.png`, for every shot: RGBA, alpha not multiplied in.
- `<step>-plain.png`: the same without texts, from a second run.
- For `misc_screen-shot`, `<step>-page.png` and `<step>-page-plain.png` show the whole page with and without texts.
  The JSON includes `"place": [0, 0, 1]` because the canvas covers the page.
- `<step>.json`: `{ "background": [r, g, b, a], "texts": [...] }`, where the texts are those of the scene in the order
  they are drawn, as `describeTexts` in `page/pixi.js` returns them. `padding` can be left out.
- `result.json`: `{ "errors": [], "backend": "metal", "build": "<anything that names the build>" }`. `errors` has
  everything that went wrong in both runs, validation errors and a lost device included. `backend` is what the device
  reports, not what was asked for.

In the browser the harness finds out errors and the backend itself.

Demos with `rasterized` in the list show an SVG file as a texture. The desktop rasterizes it with `resvg`, whose edges
differ from those of Chrome, so there are two checks, and both have to pass:

1. For these pictures, the desktop program does not rasterize the file, but loads what Chrome made of it. The
   `result.json` of PixiJS, in the directory of the cell it is compared with, lists it under `svgs`: the `file`, the
   `picture` next to it (alpha not multiplied in), its `resolution`, and a `hash`. The `result.json` of the desktop has
   to list the same `file` and `hash` under `svgs`, or `compare` fails the cell. Everything else is as usual.
2. The texture of `resvg` is compared with that of Chrome in blocks of 8 × 8 pixels. The tests of the asset loader do
   that, not `compare`.

## What differs from the website

The original files run as they are, apart from the types and comments of TypeScript, which are removed. On WebGPU, demos
with `patched` or `wrong_on_webgpu` get the changes that `patches` proves. Only their surroundings differ:

- `preference` is overridden, and it is an error if PixiJS then uses another backend.
- The clock, timers, animation frames and random numbers are those above. Videos stay paused and seek.
- Requests to other hosts are answered with files of `reference`. Chrome cannot reach the internet.
- `Assets` loads images in the page instead of a worker (`preferWorkers: false`), because only the page can tell when a
  file has arrived.
- `webfont.js` of Google is replaced by `page/webfont.js`, which waits for the fonts that are there already.
- Canvas 2D draws without the GPU (`page/canvas2d.js`), because Chrome otherwise changes between the two and edges
  differ. The driver does the same to the page of rpixi, which also rasterizes SVG files this way. For the viewer, that
  page has to load `/harness/canvas2d.js` itself. With `measure=1` in the address (`measure: true` for `pageOf`) it is
  left alone. Use that to measure performance, but not for pictures: all demos run with it, but the edges of texts and
  SVG files change, and in the two demos with `rasterized` by far more than the comparison allows.
