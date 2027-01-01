# Benchmarks

Compares the speed of rpixi and PixiJS 8.24.0. `PLAN.md`, section 8, says what is measured and when a result counts.
This file says how it is done. There are no conclusions here; they will be in `REPORT.md` and `DEMOS.md`.

    node benchmarks/run.mjs all                                 everything; go on with the same command after a stop
    node benchmarks/run.mjs build                               what is measured. Needed once before each of these:
    node benchmarks/run.mjs calibrate                           known differences have to be found
    node benchmarks/run.mjs scenes --scene sprites/moving       some scenes
    node benchmarks/run.mjs scenes --group P-GL,R-GL --metric time
    node benchmarks/run.mjs demos --demo container_tinting      some demos of the website
    node benchmarks/run.mjs report                              tables of what is there
    node benchmarks/run.mjs scenes --smoke --headless           seconds instead of hours, only to try things out

It needs the tools and the reference directory that `scripts/fetch-reference.sh` and the visual tests use, and
`wasm-opt`. Everything is written to `target/benchmarks/runs/<name>/`: `runs.jsonl` and `demos.jsonl` have every run,
also those that did not count, `data.json` and `demos.json` those of the present build, and `REPORT.md` and `DEMOS.md`
what follows from them.

The [Spine scene](scenes/spine/README.md) requires a Spine Editor license and separate reference files.
It is disabled by default. Set `RPIXI_BENCH_SPINE=1` for both the build and the run to include it.
With this flag the tool uses `target/benchmarks/runs/<name>/with-spine/` for the entire run. The default build
keeps its previous directory and records. Only the default build measures startup and download size.

| Group | What runs |
| --- | --- |
| P-GPU, P-GL | PixiJS, the official `pixi.min.mjs`, in Chrome for Testing with WebGPU and WebGL2 |
| R-GPU, R-GL | rpixi as WASM in the same Chrome, with the profile `wasm-release` and `wasm-opt` |
| R-N | rpixi on the desktop. It is never compared with PixiJS |

## What both sides do

The same page opens either of them, with a canvas of 1280 by 720 pixels at a resolution of 1 and the options that both
have by default. Both draw into a texture of that size in the format `rgba8unorm`, without antialiasing unless the scene
asks for it, so neither the display nor the compositor limits the rate. Positions are computed with the same formulas
from the same random numbers, and every directory in `scenes` explains line by line what corresponds to what.

The fixed scenes and the website demos suspend the renderer's periodic resource collection before measurement,
including warm-up. Fixed PixiJS scenes set `gcActive` to false. For a demo the harness sets `renderer.gc.enabled`
to false once the player is ready. Both rpixi players use `WgpuRenderer::set_gc_enabled(false)`. Each engine reports
the setting as `scheduledGc`. If a run or part of a demo lacks this reading, the report leaves it unverified.
Picture checks and ordinary demo playback keep the default schedule. Chrome still collects heap garbage before
the memory reading.

Before anything is measured, both draw 30 frames and the last one is compared: at most 0.6 % of the pixels may differ by
more than 4 in any channel, or none for scenes that show with a few pixels what has happened (`maxShare`). Otherwise the
group is not measured, and the report says so. Scenes whose texts cannot be the same pixel for pixel compare what the
texts say, how large they are, and how bright each part of the picture is instead (`"compares": "text"`).

## Metrics

Each one has runs of its own, and each run that is timed has a new Chrome with a new profile, or a new process on the
desktop. So none disturbs another.

- **Time of the main thread** (`time`): `performance.now()` around changing the scene and drawing it, up to the
  submission. The median of all frames is the result of a repetition. The report also shows how much of it was spent
  before drawing. These frames are drawn one at a time: at least 200, after those for the time per frame, each when the
  GPU is done with the one before.
  - Chrome hands everything to a process for the GPU. If that one has not finished the frame before, it can make the page
    wait in the middle of drawing, and the clock cannot tell that from work. Times can be several times as long then.
  - The report lists how long the calls take while there is another frame as well, but does not compare it.
  - It is no measure of all work. What the process for the GPU does is not in it, such as rasterizing the texts that
    PixiJS draws with a canvas. This is part of the time per frame.
  - A large frame can make the page wait for its own commands. For each repetition of a fixed scene, the report
    estimates a minimum share spent waiting when the main thread averages at least 0.05 ms per frame and the page
    process uses at least 20 % less CPU time. Smaller differences count as zero. Other threads in that process and
    changes in processor speed can hide some waiting.
  - If either side has a positive median waiting share, the report shows both times and omits the main thread
    comparison. If calibration left any repetition without process data, the waiting share for that side is unknown.
    The report still marks waiting if the other side shows it. In both cases the pair contributes no main thread
    verdict to the overview. Throughput, scene changes and the other backend keep their own comparisons.
- **What the processes use** (`time`, only in browsers): how much of the processor the process of the page and the one
  for the GPU have used, as Chrome says itself, per frame. All their threads count, also those that collect garbage
  and compile. So it is not the time of the main thread with that of the process for the GPU added. At least 200 other
  frames at the end of each run are for this, and at least 1 s, with less than two at the GPU. Here the page sleeps
  while it waits, and only asks for a fence once per millisecond, or asking would be most of what it does. The
  processor slows down then, so the numbers are too large, and more so the longer the page waits. They tell which
  process has the work, and are not compared. The report lists where rpixi uses more.
- **Time per frame** (`time`): how long all frames take, until the GPU is done with the last one, divided by their
  number. A frame only starts when less than two are with the GPU. `page/gpu.js` waits for the GPU in the same way for
  both sides: `onSubmittedWorkDone()`, or a fence that is asked between tasks. `src/desktop.rs` waits for the
  submission.
- **Time of the GPU** (`gpu`): timestamps around every pass, which `page/gpu-time.js` adds to whatever passes either
  side begins once the time counts. Both the page and the desktop sort each frame's passes by their start times on the
  GPU. A pass recorded later can run first, for example when it generates mipmaps. Overlapping time counts once. How long
  the GPU takes for the same work also depends on the pauses between the frames. So the report lists these times with
  the number of passes, but does not compare them, and `calibrate` measures how much longer the same work takes with 8
  ms more between the frames. WebGL2 has no timestamps. On the desktop, `src/desktop.rs` does the same with
  `Gpu::time_passes`. In browsers, the feature `timestamp-query` is added to the request for the device. Apart from it,
  both sides get the same features and limits as without measuring, which a test confirms.
- **Draw calls** (`draws`): `page/draws.js` counts what reaches the browser during a frame, with render bundles as often
  as they are used. rpixi says how many it made, and both numbers have to be the same.
- **Memory** (`memory`): what the system says about the process of the page and that of the GPU, after 30 frames and a
  garbage collection, and when it does not change any more: a program of the desktop has 170 MB more for a second or two
  after it has started. `performance.measureUserAgentSpecificMemory()` does not count WASM memory: 64 MB more changed
  nothing, while 64 MB in an `ArrayBuffer` were found.
- **First frame** and **download** (`start`): from the start of the navigation until the first frame is submitted, and
  the sizes of the files that the other runs use.

No frame waits for the display. At 60 frames per second, the processor would slow down between the frames, and take
several times as long for the same work. For the same reason, the page keeps its thread busy while it waits for the GPU
with one frame at a time.

## When a result counts

- Before, `calibrate` has to find known differences: twice as many pixels, 2 ms more in every frame, and 64 MB more
  memory. The 2 ms have to be there in the time of the main thread, in the time per frame, and in what the process of
  the page uses. At most 5 % of the time that more pixels take may be time of the main thread, or there is waiting in
  it. What it does not find with a group is not measured with it. It is valid for 12 hours, for this build and this
  version of Chrome, and `--group` does it again for some groups. What something disturbed is missing, and what an
  earlier calibration found still counts for it, which the report marks as kept. One that was only tried out does not
  count. It also measures frames with a single sprite.
- If calibration fails for process CPU time, the other measurements continue. The report gives the reason for the
  missing data. Resuming after a successful calibration keeps the earlier runs without process data. Another
  `--name` measures everything again.
- Warming up takes at least 5 s, until the medians of two sequences of 60 frames differ by at most 5 %, or 30 s. Then at
  least 600 frames are measured, and at least 2 s. Another 200 and at least 0.5 s are for the time of the main thread,
  and then the frames for the processes follow.
- There are 5 repetitions. Each goes through all scenes and groups, in another order each time.
- A run only starts when no compiler is running, other programs use less than 250 % of a core and 5 % of the GPU, the
  machine is on power and not hot, and the screen is not locked. It is repeated if that changes meanwhile, if the
  display is not refreshed 60 times per second before and after, or if a single frame takes longer than 100 ms and 20
  times the mean of the frames at the same pace. If only such a frame is wrong three times in a row, it belongs to the
  result. These rules are the same for all groups. The report lists how often each group was measured again, why, and the
  times that did not count, and what other programs used during the runs that count.
- Once per second, the driver asks `top` for the processor, and the driver of the GPU for the time that each program has
  used it. Only GPUs of Apple tell this; with others, nothing is known about it and nothing is refused for it.
- The window server of macOS puts the windows of all programs on the screen, also that of Chrome, and nobody tells for
  whom. So what it uses of the GPU is noted apart and nothing is refused for it. R-N has no window. Before a formal run,
  when there is no window of ours, it counts like any other program.
- Nothing is concluded from less than all repetitions, and the report says what is missing.
- Two results are only told apart if the ranges of their repetitions do not overlap and the medians differ by at least
  5 %. The clock of browsers has steps of 0.005 ms. So medians of the main thread that differ by up to 0.02 ms are not
  told apart either, and there is no ratio if one is below 0.05 ms. This is not used for other times, which are more
  precise.
- A frame with a single sprite is the limit of measuring, because most of its time is not the scene. What it takes the
  faster one of PixiJS and rpixi counts for both, or rpixi could hide what every frame costs it. If the time per frame
  is less than twice as long with both sides, the report has the difference, but does not say which is faster. The
  overview tells how many there are, and how many of them take rpixi longer. If that is so with only one side, the other
  one is slower for certain, and the report has the difference instead of a ratio. This is not used for the main thread.
- What the overviews do not count, they still list where rpixi is slower: changing the scene, the first frame, the scene
  for calibration, and demos as they are. They also name what could not be compared, because rpixi may be slower there.
- If anything changes on either side or in how it is measured, all groups of a scene are measured again. The report only
  uses the files that are there when it is written. `build` notes the commit that they are made from.

Objects at 60 frames per second are interpolated between the two measured numbers around 16.7 ms. The numbers in
`bracket` are only measured for groups whose median has not reached this time with the number before.

## Before a formal run

The command looks at the machine for 10 seconds first. It does not start if other programs use too much, and lists the
largest ones, or if the power, the heat or the lock of the screen is wrong. Later it waits for other programs instead,
so they do not stop it in the middle of the night.

- Restart the machine and wait some minutes. Services of macOS such as `dasd` can keep a core busy for days.
- Stop Docker, close browsers and editors, and let nothing compile, back up or synchronize.
- All other programs together use less than **150 % of a core and 2 % of the GPU** on average. Both go up and down, so
  the limits during a run are higher. With about 200 % on average, every second run was refused and two groups could not
  be calibrated.
- The machine is on power, does not save energy, and is not hot.
- The screen is unlocked, shows the window of Chrome and is refreshed 60 times per second.

With `--headless`, the screen may be locked and the command only tells what is wrong, because such a run only tries
things out.

What is not known yet: a complete calibration of P-GPU and R-GPU in one go, and how much the window uses of the GPU
through the window server of macOS. Both limits for the GPU come from a machine with a locked screen, where other
programs used 0 % most of the time and 1.3 % at most. With an unlocked screen, the window server alone may use more than
2 % before the run, and then something on the screen moves.

## The demos of the website

`tests/demos` has the pages that run the original demos and the ports step by step, and its README explains what belongs
to `prepare`, `frame` and `settled`. `page/demo.js` adds the same measurements to these pages, and `src/demo.rs` does so
on the desktop.

- Each is measured **as it is**, and **enlarged**: as many copies at once as `demos.toml` says, or a larger canvas. Only
  the enlarged ones lead to conclusions.
- Steps 1 to 300 are for warming up, and 301 to 600 are measured, unless `demos.toml` has other numbers. They are
  divided into six parts. The first, third and fifth are for the time per frame, and the others for the time of the main
  thread, with one frame at a time. They take turns because a demo does not do the same all the time.
- Demos with less than 300 steps to measure are not divided, because it would matter too much how each part begins and
  ends. They run twice for each result, each time in a new Chrome, and all steps are for one of both times.
- If the mean time of the main thread is less than half of the time per frame, the report says `limited outside the main
  thread`: by the GPU, or by the process of Chrome for it. Both times are from different steps, so it is only a hint.
- There are 3 repetitions. If enlarged demos overlap or are apart by 5 to 15 %, 5 others decide.
- If the calibration gets too old meanwhile, it is repeated before the next demo, and once more for the groups with
  which something was wrong. A group that is wrong again is left out of all demos that follow. The report says from
  which one on, and lists every calibration of the build.
- Demos that are `light` in `demos.toml` have lines of their own in the overview, and a list of their own of what is
  slower.
- In browsers, they draw to the canvas as usual. The desktop draws into a texture of the same size.
- Input, loading and seeking in videos are not part of the time. Both pages let other tasks run equally often in the
  meantime. If something really has to be waited for, the frames that are with the GPU are waited for first, and that
  counts. Otherwise the GPU would finish them for free.
- A group is only measured if its pictures pass the comparison of `tests/demos`, with the builds that are measured.
  Those of PixiJS have to be there already (`node tests/demos/run.mjs pixi`). The others are drawn again, so
  `run.mjs compare` of `tests/demos` calls its own build out of date afterwards.

Two things are decided before the formal run, with a few demos that the GPU limits, and are then set in `FULL_DEMOS`:

    node benchmarks/run.mjs parts --demo <ids>                  the time per frame in parts, and in a row
    node benchmarks/run.mjs parts --demo <ids> --skip 10        without the first 10 steps of each part
    node benchmarks/run.mjs parts --demo <ids> --until 900      with steps 301 to 900

If both differ by more than 3 %, the first 10 steps of each part do not count. If the repetitions are too far apart,
there are more steps. `demos` takes `--skip` and `--until` as well, and its report calls itself a trial then.

`copies` finds out how many copies there have to be: the first number with which P-GL needs 4 ms per frame, or less if
PixiJS fails with so many. If it needs less than 4 ms with the result, the demo is `light`. With `--write`, it sets
`copies` and `light` in `demos.toml`, before rpixi is measured for the first time. Neither changes afterwards.
`check-demos` then runs all ports with these numbers once. What fails has to be corrected before measuring, because a
new build means that everything is measured again.

## Another scene

A scene is a directory in `scenes`. Those of later milestones are there already, and their README says what to write:

- `scene.json`: `title`, `measures`, and `variants` with their `params`. `counts`, `bracket` and `antialias` can be
  given for all variants or for one. `"maxShare": 0` asks for equal pictures. `files` gives names to files that the
  scene loads, such as `{ "font": "reference/some/font.ttf" }`. Remove `missing`.
- `pixi.js`: exports `create({ PIXI, renderer, stage }, { count, params, files })`. It returns what is called with the
  number of each frame before it is drawn, or an object with this as `change`. `files` has the content by name. Plugins
  that import `pixi.js` get the same one. For `"compares": "text"`, the object also has `blocks()`, which returns
  `{ text, size, lines, width, height }` of every text.
- `rpixi.rs`: has `CREATE` with the same, see `src/scene.rs`.
- `README.md`: what corresponds to what, and what differs and why.

PixiJS is used as its performance tips say. Neither side may do less than the other, or something that an application
would not do. Files and programs that may not be published stay in the reference directory.

## Tests

    node --test 'benchmarks/tests/*.test.mjs'
    node --test --test-concurrency=1 'benchmarks/tests/browser/*.test.mjs'

The first ones need nothing. The others draw every scene with both sides, with builds for debugging: all groups have to
look the same and make the draw calls that are known, and a side that draws less has to be refused. None looks at how
long anything takes.
