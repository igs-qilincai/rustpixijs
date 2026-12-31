# Which Rust runtime for Spine 4.3

Evaluated on 2026-12-31: [spine2d](https://crates.io/crates/spine2d) 0.7.1,
[spine_runtime](https://crates.io/crates/spine_runtime) 0.2.4 and [chine](https://crates.io/crates/chine) 0.2.0, each the
newest version at that time. There is no official Rust runtime.

## Conclusion

**`rpixi-spine` uses `spine2d` =0.7.1.**

- It is the only one that matches the official C++ runtime. Of 1,091 scenarios, 1 is off by 0.055 units, just over the
  limit of 0.05. The others stay within it and agree on colors, texture coordinates and everything structural.
- It is the only one that both survived 135,000 corrupted inputs without a panic, hang or crash and covers every feature
  on the list.
- It reports the slot of every mesh and supports y-down output, including physics.

Known problems, none of which rules it out:

- Its JSON loader rejects animations with a `drawOrderFolder` timeline, which both official loaders accept. No official
  example uses one. Its `.skel` loader handles them, see [Loading](#loading).
- For `.skel` files from before Spine 4.0 it reports invalid UTF-8 instead of the version. `rpixi-spine` recognizes them.
- It accepts any version that starts with `4.3`, such as `4.30.0`. `rpixi-spine` checks the version itself.
- Its license statement does not match what its code looks like, see [below](#licenses-and-origin).
- It is one year old and is mostly the work of one person.

`spine_runtime` is the fallback. It would need fixes for lost color changes, inaccurate blending of some layered
animations, and panics on corrupted files. `chine` does not qualify: no additive tracks, queue delays, skin combinations or
slot indices, and wrong poses while animations are mixed.

## Method

The reference is the official TypeScript runtime, `@esotericsoftware/spine-core` 4.3.17, run in Node. It played
1,093 scenarios on 91 skeletons and recorded 4,499 frames:

- 43 official example skeletons, each as `.skel` and as `.json` (spine-runtimes commit `a58210a5f2e4230ddf3a4286b3161d23ba773af0`).
  `spinosaurus` was left out because it has no exported atlas.
- 5 hand-written skeletons for what the examples do not use: every way of inheriting transforms, all blend modes, active
  bounding boxes, draw order folders, combinations of constraints, a rotated and a trimmed atlas region.
- Every animation on its own, plus mixing, queues with delays and empty animations, additive layers, single and combined
  skins, y-down output, gravity, wind and a moving skeleton.

A scenario counts as a wrong pose or mesh when the position of a bone, vertex or bounding box is off by more than
0.05 units, or when anything structural differs: active bones, draw order, attachments, drawn slots, texture page, blend
mode or whether there is a dark color. Counted separately are scenarios with a slot color off by more than 1/255, with a
texture coordinate off by more than a tenth of a texel, and with other events.

The TypeScript runtime computes in f64 and the candidates in f32, so the official C++ runtime, spine-cpp of the same
commit, replayed all scenarios as a second reference. It covers everything except attachment names and events. The two
official runtimes themselves differ in 5 scenarios: by up to 246 units in 2 of `diamond-pro`, and by up to 0.056 units in 3
of `raptor-pro`. They also pick different sequence frames in 26 frames of `diamond-pro`, which gives 5 scenarios other
texture coordinates.

Time advances by 65/4096 s per step. With 1/64 s or 1/60 s, steps land exactly on keys and physics steps, where f64 and f32
round to different sides: the two official runtimes then differ in 98 and 204 scenarios. The comparison with spine-cpp
hardly changes and was repeated with both.

Two differences are not counted as errors. Quads may start at another corner, and clipped meshes may be split into other
triangles; those are compared by area and centroid.

Corruption was tested on 9 skeletons, 1,500 cases each for 10 kinds of damage, with overflow checks on. Whatever loaded was
also played. Each case ran in a child process with a limit of 10 s and 1 GiB.

## Results

"Not measured" always comes with the reason.

### Loading

| | spine2d 0.7.1 | spine_runtime 0.2.4 | chine 0.2.0 |
|---|---|---|---|
| `.skel`, 43 examples | all load | all load | all load |
| `.json`, 43 examples and 5 hand-written | 47 of 48, fails on `drawOrderFolder` | all load | all load |
| 4.0, 4.1, 4.2 and 4.4 as `.skel` | error naming the version | error naming the version | error naming the version |
| 3.7 and 3.8 as `.skel` | **error about invalid UTF-8** | **error about invalid UTF-8** | error with the version amid unreadable text |
| 3.8, 4.2 and 4.4 as `.json`, and a real 3.7 export | error naming the version | error naming the version | **accepted** |
| version 4.30.0 | accepted | accepted | `.skel` error, `.json` accepted |
| empty version | error | `.skel` error, `.json` accepted | accepted |
| truncated, 27,000 cases | all rejected | all rejected | all rejected |
| other corruption of skeletons, 94,500 cases | no panic, hang or crash | **1,939 panics, 1 hang, 69 aborts** | no panic, hang or crash |
| corrupted atlas, 13,500 cases | no panic, hang or crash | no panic, hang or crash | no panic, hang or crash |

No real `.skel` of another version was available. Those in the table are 4.3 files with another version string, and for 3.7
and 3.8 also with the older header, in which the hash is a string instead of 8 bytes. The `.json` files other than the
3.7 export only have their version string changed.

`rpixi-spine` names the version in all of these cases and asks for a new export. It was also given 1.4 million damaged
`.skel` files, a third of them with an old header, without a panic.

`drawOrderFolder` as `.skel` was checked separately, not by the scripts here: the hand-written skeleton, encoded by spine2d,
had the same draw order in spine2d and spine-core in all 200 frames, and the same as the `.json` in spine-core.

The panics of spine_runtime come from 40 places, mostly unchecked indices in its loaders and in the vertex computation.

### Correctness

| | spine2d 0.7.1 | spine_runtime 0.2.4 | chine 0.2.0 |
|---|---|---|---|
| scenarios that could be played | 1,091 | 1,093 | 828 |
| **against spine-cpp:** wrong poses or meshes | **1** | 27 | 426 |
| wrong slot colors | **0** | 16 | 22 |
| wrong texture coordinates | 0 | 0 | 477 |
| bone position error: mean, 99.9th percentile, max | 1.0e-5, 3.1e-4, 0.041 | 1.1e-3, 2.0e-2, 7.3 | 4.0, 500, 1350 |
| vertex position error: mean, 99.9th percentile, max | 1.6e-5, 3.7e-4, 0.055 | 1.3e-3, 8.2e-2, 7.4 | 5.2, 494, 7.9e4 |
| slot color error: max | 6.6e-7 | 0.89 | 0.88 |
| wrong poses or meshes with steps of 1/64 s and 1/60 s | 0 and 1 | 30 and 29 | 426 and 428 |
| **against spine-core:** wrong poses or meshes | 4 | 29 | 426 |
| wrong slot colors | 0 | 16 | 22 |
| wrong texture coordinates | 5 | 5 | 477 |
| wrong events | 0 | 0 | 5 |
| bone position error: mean, 99.9th percentile, max | 2.9e-5, 4.9e-4, 0.041 | 1.1e-3, 2.0e-2, 7.3 | 4.0, 500, 1350 |
| vertex position error: mean, 99.9th percentile, max | 2.1e-2, 6.4e-4, 246 | 2.2e-2, 0.13, 246 | 5.2, 493, 7.9e4 |
| clipped area and centroid error: max | 4.6e-4 | 0.23 | 2200 |
| texture coordinate error: 99.9th percentile, max | 6.0e-8, 0.49 | 6.0e-8, 0.49 | 0.59, 0.97 |

The one scenario in which spine2d misses spine-cpp is an additive layer of `raptor-pro`, by 0.055 units. spine-cpp is just
as far from spine-core there, while spine2d stays within the limit, which points to rounding and not to a mistake.

spine2d against spine-core, one by one:

- Two scenarios of `diamond-pro` account for the errors of 246 and 173 units. A bone is mixed across exactly 180 degrees
  there, and f32 and f64 rotate it in opposite directions. spine-cpp turns it the same way as spine2d.
- `raptor-pro` is off by 0.069 and 0.062 units, just over the limit. In both scenarios spine2d matches spine-cpp, which is
  itself off by 0.056 and 0.054 units.
- The five scenarios with other texture coordinates are the sequence frames of `diamond-pro` on which the official runtimes
  disagree. spine2d picks the same frames as spine-cpp.

The wrong colors of spine_runtime have a known cause: its color type clamps to 0..1, which loses negative differences while
animations are added or mixed. The causes of its wrong poses and those of chine were not traced.

### Features

Measured with the scenarios above. A feature works if its scenarios pass, apart from the exceptions listed above. The
numbers for mixing, layers and queues are wrong poses or meshes against spine-cpp.

| | spine2d 0.7.1 | spine_runtime 0.2.4 | chine 0.2.0 |
|---|---|---|---|
| meshes and linked meshes | works | works | drawn, but the size of regions that are rotated by 90 degrees in the atlas is swapped |
| clipping | works | works | drawn, not always correct |
| combined skins | works | works | missing |
| sequences | works | works | drawn, not always correct |
| IK, transform, path, physics and slider constraints | works | works | loads, poses not always correct |
| mixing animations | works | 11 of 125 wrong | 125 of 125 wrong |
| additive layers | works, 1 of 125 just over the limit | 11 of 125 wrong | missing |
| queue with delay, empty animation | works | 1 of 125 wrong | missing |
| keyed events | works | works | 5 scenarios wrong |
| start, interrupt, end, complete and dispose events | works | works | missing |
| two-color tint | works | works | works, presence wrong in 4 meshes |
| normal, additive, multiply and screen | works | works | works |
| several atlas pages | works | works | works |
| premultiplied pages | works, checked through `rpixi-spine` | not measured, only the chosen crate was tested further | not measured, same reason |

Among the official examples, 3 atlases have several pages, 3 skeletons use clipping, 3 linked meshes, 3 two-color tinting,
2 sequences, 1 a slider, and none uses screen blending or shows a bounding box. The hand-written skeletons cover screen
blending and bounding boxes.

### Integration

| | spine2d 0.7.1 | spine_runtime 0.2.4 | chine 0.2.0 |
|---|---|---|---|
| vertices without a renderer | yes | yes | yes |
| slot index per mesh | yes | yes | **no** |
| y-down | built in, 0 of 227 scenarios wrong | only by a negative scale, 4 of 228 wrong; 0 when its y-up output is mirrored | only by a negative scale, 99 of 221 wrong; 97 when its y-up output is mirrored |
| physics direction with y-down | correct | wrong by up to 1.9 units with a negative scale | not measured, gravity cannot be set |
| world transforms of bones | yes | yes | yes |
| bounds | yes, max error 4.9e-3 | no function for a skeleton | no function for a skeleton |
| bounding box polygons for hit tests | yes, 58 of 58 correct | yes, 58 of 58 correct | no |

The bounds were compared with the box around the drawn vertices. The official `getBoundsRect` also counts fully transparent
slots, which made a difference in 103 of the 4,499 frames.

### Everything else

| | spine2d 0.7.1 | spine_runtime 0.2.4 | chine 0.2.0 |
|---|---|---|---|
| `wasm32-unknown-unknown` | builds, runs, same result as native to the last bit | builds, runs, relative difference 2e-9 | builds, runs, relative difference 2e-9 |
| size of a WASM module that plays one skeleton, not compressed | 488 kB | 311 kB | 368 kB |
| heap allocations per frame, 6 skeletons | 0 | 0 | 0 to 28 |
| time per frame, same skeletons, pose and meshes together | 1.4 to 15 us | 1.7 to 13 us | 0.7 to 12 us |
| license field | `MIT OR Apache-2.0` | Spine Runtimes License | `MIT` |
| first release, releases | 2025-12-21, 8 | 2026-10-01, 5 | 2026-10-02, 1 |
| last commit | 2026-12-30 | 2026-12-13 | 2026-10-02 |
| contributors | 2, one with 392 of 395 commits | 1 | 1 |
| downloads | 2,855 | 355 | 559 |
| minimum Rust version | 1.98 | 1.99 | not stated |
| `unsafe` | forbidden | denied | only in its tests |

The module sizes include the evaluation's own glue code and were measured after `wasm-opt -O3`. The times are single runs on
an Apple M4 Pro that was under heavy load from other work, and varied by a factor of two or more. They are no benchmark and
only show that no candidate is out of line.

## Licenses and origin

This section records observations. It is not legal advice, and not a statement about how the authors worked.

The Spine Runtimes License covers derivative works of the official runtimes, whatever language they are in.

| | what it says | what the code shows |
|---|---|---|
| spine2d | `MIT OR Apache-2.0`, "independent, clean-room Rust implementation" | comments refer to files and lines of a specific spine-cpp commit, and the solvers have the structure and local variable names of spine-cpp; the published package contains no license text |
| spine_runtime | a translation of spine-cpp under the Spine Runtimes License | consistent |
| chine | `MIT`, with the Spine Runtimes License reproduced in its license file | partly close to spine-cpp |

`eval/reference/similarity.mjs` compares three functions with spine-cpp. The first number is how many of the C++ local
variables the Rust function also has, the second how much of the C++ token sequence appears in it in the same order:

| | spine2d | spine_runtime | chine |
|---|---|---|---|
| physics update | 16 of 16, 62% | 16 of 16, 78% | 7 of 16, 35% |
| two-bone IK | 31 of 35, 67% | 31 of 35, 77% | 27 of 35, 66% |
| path positions | 32 of 34, 73% | 32 of 34, 74% | 31 of 34, 51% |
| unrelated functions, for scale | 21% | 21% | 20% |

spine2d is about as close to spine-cpp as spine_runtime, which calls itself a translation. `rpixi-spine` therefore does not
rely on the MIT or Apache license of spine2d. It is under the Spine Runtimes License itself, includes the full text and
requires a Spine Editor license.

## The adapter

`rpixi-spine` only exposes its own types, so that the runtime can be replaced:

| needed | where |
|---|---|
| meshes per slot with slot index, page, blend mode, light and dark color | `Spine::for_each_slot`, `SlotMesh` |
| bone transforms | `Spine::bone_transform` |
| bounds and hit test | `Spine::bounds`, `Spine::hit_test` |
| animation events | `Spine::drain_events`, `SpineEvent` |
| error for another version | `SpineError::UnsupportedVersion` |

Two things differ from the official Pixi integration. Its hit test only looks at the bounds, a rectangle, while `hit_test`
looks at the polygons of the bounding box attachments. And its bounds are those of the bounding box attachments if any are
active, while `bounds` always encloses what is drawn.

## What the `View` trait has to provide

Derived from `SpinePipe` and `Spine` of the official `spine-pixi-v8` 4.3. To see how often the structure changes, every
animation of the examples was played at 60 frames per second through the adapter, 23,943 frames in total:

| compared with the frame before | frames |
|---|---|
| other slots, pages, blend modes or tinting | 392 (1.6%) |
| same slots, but other indices, because of clipping | 98 (0.4%) |
| only positions, colors or texture coordinates | the rest, 98% |

With clipping, one animation can rebuild most of the time: 90 of 159 frames in `coin-pro`. The first row also counts frames
in which only the page changes, which does not need a rebuild.

The order of a frame is fixed in section 3 of the plan: `onRender`, `prepare`, transforms, `validate`, then `emit` or
`update`. `Spine::update` with the time of the frame belongs into the first step, because `prepare` may run several times and
does not advance time.

To decide first: **whether views must be `Send`**. `Spine` is `Send` and `Sync`, so it can live with either answer, but the
bound applies to every view an application writes, and on the web those may hold JavaScript objects, which are not `Send`.
Adding the bound later breaks such views.

Needed for the first version:

1. **`prepare` and `validate` need `&mut self`.** Clipping changes vertex and index counts, so finding out whether the
   structure changed already computes all meshes, and so do the bounds. Later steps must be able to reuse them.
2. **Every changed view is validated before it is updated**, in every frame, as a rule callers can rely on.
   `SpinePipe.updateRenderable` can run without it, validates again and may then ask for a rebuild in the middle of an
   update. With the rule, `update` never has to report anything.
3. **One view emits many elements**, each with its own texture, blend mode, color and geometry, and `update` has to address
   each of them again. A key chosen by the view, here the slot index, is enough.
4. **`update` changes positions, texture coordinates, colors and the texture.** Sequences switch pages without changing the
   structure. If the new page does not fit into the batch, the renderer divides the batches again without another `emit`.
   Other indices or another number of vertices mean a rebuild.
5. **Elements are in local coordinates.** The batcher applies the node's transform and multiplies its tint and alpha, so that
   moving a skeleton does not touch its vertices. The `roundPixels` setting has to get through as well.
6. **A material with a second color per vertex.** `SpinePipe` uses it for the whole skeleton if any slot has a dark color, which
   avoids splitting batches. Light and dark colors are passed without premultiplication.
7. **Indices are `u32`.** Meshes are borrowed for the duration of a call, so elements should accept slices rather than own
   their data.
8. **A child subtree between two elements.** `emit` names a child node, which is then collected at that place and not again
   with the other children. Slot objects need this.
9. **`bounds` and `contains_point` take `&self` and read what `prepare` cached**, because computing them needs working memory.
   Animation changes them without any change to the node, so advancing a skeleton has to mark the view as changed.
   `Spine::hit_test` still does both and has to be split into an update for `prepare` and a query.
10. **Access to the concrete type.** Applications call `play` and `drain_events` on the view in the scene, so a `Custom` node
    needs a typed accessor that also marks the view as changed.
11. **`onRender` passes the time since the last frame**, because that is where a skeleton is advanced when the application does
    not do it itself.
12. **Textures know whether their file is premultiplied**, given per atlas page, so that uploading does not premultiply twice.
    Pages also ask for separate filters for shrinking and enlarging, mipmaps and repetition per axis.

Only needed for slot objects, physics and cleaning up, but part of the same interface:

13. **The view places the children from point 8.** In `prepare` it sets their transform from the bone, their alpha from the slot
    and whether they are visible, before world transforms are computed.
14. **A mask around such a child.** Clipping attachments also clip slot objects. `emit` begins and ends a section that is
    masked by a polygon.
15. **The node's world transform**, which the context of `prepare` provides. Physics can follow the movement of the display
    object.
16. **A notification when the node leaves the scene** or is deleted, to release data kept per view.

## Running it again

The examples and the official runtimes are not part of this repository and may not be added to it. `reference/` and
`target/` are ignored by git. From the root of the repository:

```sh
# Official examples and runtimes
git init reference/spine-examples && cd reference/spine-examples
git remote add origin https://github.com/EsotericSoftware/spine-runtimes.git
git sparse-checkout set examples spine-cpp
git fetch --depth 1 --filter=blob:none origin a58210a5f2e4230ddf3a4286b3161d23ba773af0
git checkout FETCH_HEAD
cd ../..
npm install --ignore-scripts --prefix target/spine-core @esotericsoftware/spine-core@4.3.17

# Tests of this crate. They look in reference/spine-examples unless SPINE_EXAMPLES_DIR is set
export SPINE_EXAMPLES_DIR="$PWD/reference/spine-examples/examples"
cargo test -p rpixi-spine

# References. SPINE_EVAL_DT=0.015625 selects another step
cd crates/rpixi-spine/eval
export CARGO_TARGET_DIR="$PWD/../../../target/spine-eval"
OUT="$PWD/../../../target/spine-reference" CPP="$PWD/../../../reference/spine-examples/spine-cpp"
node reference/generate.mjs ../../../target/spine-core/node_modules/@esotericsoftware/spine-core "$SPINE_EXAMPLES_DIR" "$OUT"
clang++ -std=c++17 -O2 -ffp-contract=off -I "$CPP/include" reference/cross_check.cpp "$CPP"/src/spine/*.cpp -o "$OUT/cross_check"
"$OUT/cross_check" "$OUT" "$SPINE_EXAMPLES_DIR"

# Comparison, corruption (about 4 minutes) and cost
cargo run --release --bin compare -- "$OUT" "$SPINE_EXAMPLES_DIR"
cargo run --release --bin robustness -- "$OUT" "$SPINE_EXAMPLES_DIR" 1500
CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=false cargo run --release --bin cost -- "$OUT" "$SPINE_EXAMPLES_DIR"

# Similarity, with the unpacked .crate files of the candidates
node reference/similarity.mjs "$CPP" <spine2d dir> <spine_runtime dir> <chine dir>
```

`eval/` is a workspace of its own so that the rejected crates never become dependencies of rpixi.
