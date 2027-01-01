# Benchmarks

Compares the speed of rpixi and PixiJS 8.24.0. `PLAN.md`, section 8, says what is measured and when a result counts.
This file says how it is done. There are no conclusions here; they will be in `REPORT.md` and `DEMOS.md`.

    node benchmarks/run.mjs all                                 everything; go on with the same command after a stop
    node benchmarks/run.mjs scenes --scene sprites/moving       some scenes
    node benchmarks/run.mjs scenes --group P-GL,R-GL --metric time
    node benchmarks/run.mjs calibrate                           known differences have to be found
    node benchmarks/run.mjs scenes --smoke --headless           seconds instead of hours, only to try things out

It needs the tools and the reference directory that `scripts/fetch-reference.sh` and the visual tests use, and
`wasm-opt`. Everything is written to `target/benchmarks/runs/<name>/`: `runs.jsonl` has every run, also those that did
not count, `data.json` the ones that count, and `REPORT.md` what follows from them.

| Group | What runs |
| --- | --- |
| P-GPU, P-GL | PixiJS, the official `pixi.min.mjs`, in Chrome for Testing with WebGPU and WebGL2 |
| R-GPU, R-GL | rpixi as WASM in the same Chrome, with the profile `wasm-release` and `wasm-opt` |
| R-N | rpixi on the desktop. It is never compared with PixiJS |

## What both sides do

The same page opens either of them, with a canvas of 1280 by 720 pixels at a resolution of 1 and the options that both
have by default. Both draw into a texture of that size in the format `rgba8unorm`, without antialiasing, so neither the
display nor the compositor limits the rate. Positions are computed with the same formulas from the same random numbers,
and every directory in `scenes` explains line by line what corresponds to what. No clock of either side runs between the
frames.

Before anything is measured, both draw 30 frames and the last one is compared: at most 0.6 % of the pixels may differ by
more than 4 in any channel. Otherwise the group is not measured, and the report says so.

## Metrics

Each one has runs of its own, in a new Chrome with a new profile, so none disturbs another.

- **Time of the processor** (`time`): `performance.now()` around changing the scene and drawing it, up to the
  submission. The median of 600 frames is the result of a repetition.
- **Time per frame** (`time`): how long all 600 frames take, until the GPU is done with the last one, divided by 600. A
  frame only starts when less than two are with the GPU. `page/gpu.js` waits for the GPU in the same way for both sides:
  `onSubmittedWorkDone()`, or a fence that is asked between tasks. `src/desktop.rs` waits for the submission.
- **Time of the GPU** (`gpu`): timestamps around every pass, which `page/gpu-time.js` adds to whatever passes either
  side begins. Passes can overlap, so the time counts in which at least one was running. Only with WebGPU. The desktop
  has to wait until `rpixi-render` can write timestamps.
- **Draw calls** (`draws`): `page/draws.js` counts what reaches the browser, with render bundles as often as they are
  used. rpixi says how many it made, and both numbers have to be the same.
- **Memory** (`memory`): what the system says about the process of the page and that of the GPU, after 30 frames and a
  garbage collection. `performance.measureUserAgentSpecificMemory()` does not count WASM memory: 64 MB more changed
  nothing, while 64 MB in an `ArrayBuffer` were found.
- **First frame** and **download** (`start`): from the start of the navigation until the first frame is submitted, and
  the sizes of the files that the other runs use.

Both times come from one loop without pauses. At 60 frames per second, the processor would slow down between the frames,
and take several times as long for the same work.

## When a result counts

- Warming up takes at least 5 s, until the medians of two sequences of 60 frames differ by at most 5 %, or 30 s.
- There are 5 repetitions. Each goes through all scenes and groups, starting with another group each time.
- A run only starts when no compiler is running, other programs use less than two and a half cores, the machine is on
  power and not hot, and the screen is not locked. It is repeated if that changes meanwhile, if the display is not
  refreshed 60 times per second before and after, or if a single frame takes very long. If that happens three times in a
  row, the long frame belongs to the result.
- Two results are only told apart if the ranges of their repetitions do not overlap and the medians differ by at least 5
  %. The clock of browsers has steps of 0.005 ms. So differences up to 0.02 ms are not told apart either, and there is
  no ratio if a time is below 0.05 ms.
- What was measured is only used again with the same builds, options and Chrome.

Objects at 60 frames per second are interpolated between the two measured numbers around 16.7 ms. The numbers in
`bracket` are only measured for groups that have not reached this time before.

## Another scene

A scene is a directory in `scenes`. Those of later milestones are there already, and their README says what to write:

- `scene.json`: `title`, `measures`, and `variants` with their `params`. `counts` and `bracket` can be given for all
  variants or for one. Remove `missing`.
- `pixi.js`: exports `create({ PIXI, renderer, stage }, { count, params })`, which returns what is called with the
  number of each frame before it is drawn.
- `rpixi.rs`: has `CREATE` with the same, see `src/scene.rs`.
- `README.md`: what corresponds to what, and what differs and why.

PixiJS is used as its performance tips say. Neither side may do less than the other, or something that an application
would not do. `node --test 'benchmarks/tests/**/*.test.mjs'` draws every scene once with both.
