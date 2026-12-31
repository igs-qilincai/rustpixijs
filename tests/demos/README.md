# Website demos

Runs the 115 demos of the PixiJS website, unchanged, in PixiJS 8.24.0 and compares the ports in `examples/demos` with
them. `tests/demos.toml` lists the demos, and its header explains the fields.

## Setup

| What | Where | Override |
|---|---|---|
| Original demos, their files, fonts and packages | `scripts/fetch-reference.sh` puts them into `reference` | `RPIXI_REFERENCE_DIR` |
| Chrome for Testing | as for `tests/visual` | `RPIXI_CHROME` |

Nothing in `reference` may be committed, and neither may pictures of the demos: some of their files have no license.

## Commands

```sh
node tests/demos/run.mjs check                          # does the list match upstream?
node tests/demos/run.mjs pixi                           # draw everything with PixiJS, twice (about 2 minutes)
node tests/demos/run.mjs pixi --demo events_click --cell p_gl
node tests/demos/run.mjs pixi --copies 4                # do the demos also run enlarged?
node tests/demos/run.mjs patches                        # are the patches for WebGPU needed and right?
node tests/demos/run.mjs rpixi --demo events_click      # draw with the web build of rpixi
node tests/demos/run.mjs compare --demo events_click    # rpixi against PixiJS
node tests/demos/run.mjs fonts                          # TrueType versions of WOFF fonts, for rpixi
node tests/demos/run.mjs view                           # both sides next to each other
node --test "tests/demos/tests/*.test.mjs"              # does the harness catch mistakes?
```

Exit codes: 0 everything passed, 1 something failed, 2 there is no verdict. Pictures go to `target/demos`.

`pixi` fails when the two runs differ in a single pixel, and also when a demo reports an error (WebGPU validation
errors included), asks for a file or character that is missing, does not load exactly the `assets` of the list, uses
other `fonts` or another `size`, updates GSAP and PixiJS in another order than `gsap` says, or when an empty picture
or that of the previous shot would pass for a shot.

`patches` fails at the moment. The patches do what they should, but `KawaseBlurFilter` of pixi-filters, which draws the
shadows of these demos, blurs less on WebGPU than on WebGL. It changes a uniform between the passes of one frame, and
WebGPU only sees the last value. The demos with `DropShadowFilter` that need no patch are affected as well.

## Porting a demo

1. Look the demo up in `tests/demos.toml`. Its `features` have to be there already. Watch the original with
   `run.mjs view`. If the source is below `pixijs-site`, it has no license: do not translate it. Write the demo anew
   after its picture and behavior, with sizes and times you may measure in the viewer.
2. Fill in `examples/demos/src/<group>/<id in snake case>.rs`, which exists. Name the source in the first line:
   `// Ported from PixiJS v8.24.0 examples/events_click.ts.` If the entry has `origin`, handle that code as section 6
   of `PLAN.md` says. The `mod.rs` files stay as they are.
3. Follow the rules below. Take easing, timelines, the drop shadow and the scenery of `shared/setup.ts` from
   `examples/demos/src/common`.
4. Draw both sides, and compare:

   ```sh
   node tests/demos/run.mjs pixi --demo <id>
   node tests/demos/run.mjs rpixi --demo <id>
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
   with `deltaTime` 1, and that of GSAP.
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
to U+1FAFF that the font of a text lacks come from Noto Color Emoji. Fonts among the `assets` are used as they are, but
rpixi cannot read WOFF, so `run.mjs fonts` unpacks these. Names of fonts ignore the case, as in CSS: PixiJS registers
`PixelifySans.ttf` as `Pixelifysans`.

### Copies

For the performance measurement a demo runs 1, 4, 16, 64 or 256 times at once. The copies share the renderer and the
clock and are drawn together, once per step. Each has its own stage and sees an `app.screen` of the usual size. They
fill a grid of √N × √N cells, row by row. The node of a cell is outside the stage and scales it by 1/√N. Only the
first copy gets input, with the coordinates scaled the same way. Demos with `enlarge = "canvas"` run once, on a canvas
with N times the pixels.

Not every N works. PixiJS reserves a fixed amount for the uniforms of a frame on WebGPU, and filters use it up
(`ubo batch got too big`): `gsap_physics` fails from 16 copies on, 6 demos do at 64 and 19 at 256. The page of
`rendering_render-group`, with 100,000 sprites per copy, crashes at 64 on both backends. On WebGL 2, `gsap_physics`
and `container_blend-modes_comparison` do not reach their last shot within three minutes at 256.

## Comparison

R-GPU is compared with P-GPU, R-GL with P-GL, and R-N with P-GPU. Where P-GPU is `unsupported`, P-GL takes its place.

- A pixel differs if one of its channels, with alpha multiplied in, is off by more than 4.
- At most 0.6 % as many pixels may differ as the picture of PixiJS has that are not background, but always 20.
- In no block of 32 × 32 pixels may more than a quarter differ.
- Text is left out of these, because the rasterizers differ. For each text node the string, size, number of lines and
  color have to be the same, the position within 2 pixels, width and height within 5 %, and the number of pixels it
  covers within 25 %.
- With `page = true` the web cells also compare the page with its HTML. The desktop compares the canvas alone.

## What a port has to provide

In the browser, `run.mjs rpixi` and the viewer open the web build in `target/demos/rpixi/pkg`:

- `ported.json`: the ids of the demos it contains, as a list.
- `index.html?demo=<id>&backend=<webgpu|webgl2>&copies=<N>&input=<JSON>`, which offers `globalThis.demo` exactly as
  `page/runner.js` does. `page/takeover.js` can be used for the clock.

On the desktop, a program writes the same files as `run.mjs rpixi` to `target/demos/rpixi/r_n/<id>`, for every shot:

- `<step>.png`: RGBA, alpha not multiplied in.
- `<step>.json`: `{ "background": [r, g, b, a], "texts": [...] }`, where the texts are those of the scene in the order
  they are drawn, as `describeTexts` in `page/pixi.js` returns them.

## What differs from the website

The original files run unchanged, except on WebGPU for the demos with `patched = true`. Only their surroundings differ:

- `preference` is overridden, and it is an error if PixiJS then uses another backend.
- The clock, timers, animation frames and random numbers are those above. Videos stay paused and seek.
- Requests to other hosts are answered with files of `reference`. There is no connection to the internet.
- `webfont.js` of Google is replaced by `page/webfont.js`, which waits for the fonts that are there already.
- Canvas 2D draws without the GPU, because Chrome otherwise changes between the two and edges differ. With
  `measure=1` in the address it is left alone. Use that to measure performance.
