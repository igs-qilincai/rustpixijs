# Spine

**You need a Spine Editor license.** See [rpixi-spine](../../../crates/rpixi-spine/README.md#license).
Keep the official examples, pictures and data derived from the skeletons local. The benchmark ships without artwork.

## Running the scene

Follow the [setup instructions](../../../crates/rpixi-spine/EVALUATION.md#running-it-again) for the official examples
in `reference/spine-examples`. The scene uses the straight-alpha atlas, PNG and binary skeleton in
`examples/spineboy/export` there. The [benchmark toolchain](../../README.md) also needs the PixiJS package.
Run these commands from the workspace root to check the scene with the pinned official `spine-pixi-v8` 4.3.17 runtime.

```sh
node crates/rpixi-spine/compare/fetch.mjs
RPIXI_BENCH_SPINE=1 node benchmarks/run.mjs build
RPIXI_BENCH_SPINE=1 node benchmarks/run.mjs scenes --scene spine --name spine-check --smoke --headless
```

This is a smoke test. The flag selects the optional `benchmarks/spine` Cargo feature on the desktop and the web.
The page loads the official runtime before creating the PixiJS renderer for this scene. The other scenes can run
without the runtime installed. Use the same flag for a report and rebuild after changing it.
The optional build writes results below `target/benchmarks/runs/<name>/with-spine/`. This keeps the default
calibration, measurements and reports intact. With Spine enabled, `all` omits the startup and size measurements
and `start` exits with instructions for rebuilding the default package.

## Work per frame

Both sides load one export and share its skeleton data and atlas across **10, 50 or 200** independent players.
The grid uses the same aspect ratio as the render target. Each setup pose is centered in a cell at a common scale
that fits it into 70% of the cell. Player `i` starts the looping walk at `i / 512` seconds.

The driver calls `change` once per frame. That advances every track by `65 / 4096` seconds and applies its pose.
Both intervals are exactly representable in both number formats. Tickers are disabled. The Rust adapter also
discards delivered events after each update. Attachment geometry, clipping and submission happen when drawing.

On both platforms the main-thread loop waits for the previous frame to finish before starting the next.
Each isolated frame supplies a pose interval and a draw interval ending when the commands have been submitted.
For each repetition, `changeMs` is the median pose time. To get `drawMs`, the harness subtracts the pose time
from the full time of **the same frame** before rounding, then takes the median of those differences. The report
shows the two columns side by side, using the median across repetitions. Their sum can differ from the median
full-frame time. Drawing can include waiting for work submitted during that frame. GPU time is recorded separately.
