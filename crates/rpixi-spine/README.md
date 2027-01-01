# rpixi-spine

Optional [Spine](https://esotericsoftware.com) 4.3 integration for rpixi. It loads atlases and skeletons, plays
animations and draws them as nodes of a scene.

## License

**You need your own Spine Editor license to use this crate.** That applies to every developer who builds something with
it, whether directly or through rpixi. See the [Spine Editor license](https://esotericsoftware.com/spine-editor-license)
and the [Spine Runtimes License](LICENSE).

This crate is covered by the Spine Runtimes License in [LICENSE](LICENSE), Copyright (c) 2013-2026, Esoteric Software LLC,
unlike the rest of rpixi. Anything you distribute that contains it has to include that license and copyright notice. If
you do not use Spine, do not enable this crate. The test tool in `tests/visual`, the
[desktop and web player](../../examples/spine/README.md) and the
[optional benchmark](../../benchmarks/scenes/spine/README.md) depend on it. All three are unpublished.

The poses are computed by the third-party crate [spine2d](https://crates.io/crates/spine2d). It is published as
`MIT OR Apache-2.0`, but parts of it follow the official C++ runtime closely, so treat it as covered by the Spine Runtimes
License as well. [EVALUATION.md](EVALUATION.md#licenses-and-origin) has the details. None of this is legal advice.

Spine and Spine Runtimes are products of Esoteric Software LLC, which is not involved in this project.

## Exports

- Only exports of Spine **4.3** load, as `.skel` or `.json`. Those of any other version, including 3.x, fail with
  `SpineError::UnsupportedVersion`, which names the version found. They have to be exported again with the 4.3 editor.
- Prefer `.skel`. The JSON loader rejects animations that change the draw order of a folder of slots.
- Every image an attachment needs must be in the atlas, otherwise loading fails with `SpineError::MissingRegion`.
- Pages may be exported with or without premultiplied alpha. `AtlasPage::premultiplied_alpha` tells which, and
  `SlotMesh` colors are never premultiplied.

Coordinates have y pointing down, like everything in rpixi. The skeleton's origin is at 0, 0.

## In an application

```rust
rpixi_spine::install(cx); // once

let files = [("hero", "hero.skel"), ("hero atlas", "hero.atlas")];
cx.app.assets.load_all(files, LoadOptions::default());

// Once both are there:
let data = SpineData::from_assets(&cx.app.assets, "hero", "hero atlas")?;
let mut spine = Spine::new(&data);
spine.play(0, "walk", true)?;
let node = cx.scene.create_view(spine);
cx.scene.add_child(cx.app.stage(), node)?;
rpixi_spine::auto_update(cx, node);
```

An atlas is loaded with its images and with what it says about them, such as filters. `SpineAtlasOptions` can replace
images, and `scale` in the data of a skeleton makes it larger or smaller. Without `auto_update`, advance time manually
with `Spine::update` or `Spine::update_in_scene`.

Atlases that point at the same image URL share a texture. Its first load determines the image options.
Unloading the last atlas frees the image unless you also loaded it separately with `Assets::load`.
In that case unload the image separately too. A texture supplied as `SpineImage::Texture` stays yours.
Destroying a page invalidates all its cached atlases on the next `Assets::update`.

Call `Spine::drain_events` regularly to read animation events in order. Each skeleton keeps the latest 1,024 unread
events, including during automatic playback. It logs a warning on the first overflow. `Spine::dropped_events` reports
the total number discarded due to overflow over the skeleton's lifetime.

## Physics

`Spine::update` advances constraints along with the animations. To make them react to scene motion too, call
`spine.set_physics_inheritance(1.0, 1.0, 1.0)?` and use `Spine::update_in_scene(scene, node, seconds)?` or
`rpixi_spine::auto_update`. The factors scale translation on each skeleton axis and rotation about the origin.
All default to zero. The first scene update after enabling each kind of movement records a baseline. Call
`reset_physics_transform` when teleporting a character. Standalone updates forget the baseline and accept manual
movement via `physics_translate` and `physics_rotate`.

## Drawing

`Spine` is a view, so `scene.create_view(Spine::new(&data))` makes a node. It draws one element for each visible slot, in
the order of the skeleton, and behaves like the official runtime for PixiJS, `spine-pixi-v8` 4.3:

- **Batches:** neighboring slots, and neighboring skeletons, share a draw call as long as their blend mode and material are
  the same.
- **Two colors:** if any slot has a dark color, the whole skeleton is drawn with a material for two colors. Renderers only
  know it after `rpixi_spine::register(renderer.extensions())`. `Spine::set_two_color` overrides the choice.
- **Slots with nodes:** `Spine::add_slot_object` draws any other node right after a slot and moves it with the bone.
  Its alpha follows the skeleton and slot. Set `SlotObjectOptions::follow_slot_color` to multiply its tint by their
  colors as well, or `follow_attachment` to hide it when the slot has no attachment. Both options default to false.
- **Bounds:** those of the bounding box attachments, or if there is none, of all images, even where they are clipped or
  transparent. `Spine::visible_bounds` leaves those parts out.

Nothing has to be built again as long as only positions, colors or images change. A new draw order, another attachment with
other triangles, and clipping that cuts in another way make the render group start over, which takes a little longer.

## Fixed bounds

Use `spine.set_fixed_bounds(Some(rect))` to keep a view's size stable through animation. Use `None` to follow the
current pose again. The rectangle can be supplied directly or measured on a separate skeleton.

```rust
let rect = data.sample_bounds(rpixi_spine::BoundsOptions {
    animation: Some("walk"),
    clipping: true,
    ..Default::default()
})?;
spine.set_fixed_bounds(Some(rect));
```

Default options measure images in the setup pose, including fully transparent and clipped parts. Set `skins` to
measure a particular combination. Animation samples start at zero and stop before the end, at intervals of
`time_step` seconds (default 0.05). Motion between samples may exceed the measured area. The interval must be
finite and positive, with at most one million samples. Unknown animations and skins return errors.

## Tests

```sh
cargo test -p rpixi-spine
node --test 'crates/rpixi-spine/compare/*.test.mjs'
```

Most tests use small skeletons written by hand. `tests/gpu` draws with Metal, and in Chrome with WebGPU and WebGL2:

```sh
node tests/visual/run.mjs test -p rpixi-spine --test gpu
```

`compare/run.mjs` draws every animation of Esoteric Software's example projects at five times, with both kinds of atlases,
with Metal, WebGPU and WebGL2. It compares the pictures with those of PixiJS and `spine-pixi-v8` 4.3.17, by the rules of
`tests/demos`: where the two differ by more than 4 in a channel, at most 0.6 % of the pixels that are not background may,
and at most a quarter of any block of 32 × 32. All three builds must match the active bones and each component of their
world transforms (within 0.05), the draw order and attachments of all slots, and the atlas pages, blend modes and
colors of the images. Each vertex must match
in both position (within 0.05 units) and texture coordinates (within 0.0001). Mesh triangles must match in draw order,
but each can start at any of its three corners. Rectangular regions can use either diagonal if the interpolated position
and texture coordinates at the center agree. When clipping subdivides a slot differently, the comparison checks coverage
and the interpolated texture coordinates at each triangle intersection. With one of the atlases, both sides also have
nodes in some slots, including the first active slot after each clipping outline.
The [comparison notes](compare/README.md) explain how the tool detects and records a stale slot mask on the
official first draw.

```sh
scripts/fetch-reference.sh pixijs npm
node crates/rpixi-spine/compare/fetch.mjs
node crates/rpixi-spine/compare/run.mjs [part of the name of a skeleton]...
```

The previous pixel comparison matched all 2,026 shots of 43 skeletons. The largest difference used 0.3 % of the allowed
pixel count. That run predates the checks on interpolated texture coordinates. Left out are
`spinosaurus-ess`, which has no atlas, and an animation of `diamond-pro` in which the official runtimes for C++ and
TypeScript do not agree with each other either. Use `--include-disputed` to compare that animation as well.

Those in `tests/official_examples.rs` need Esoteric Software's example projects, which are not in this repository. Without
them, the tests are reported as ignored along with the reason. To run them, get the examples as described in
[EVALUATION.md](EVALUATION.md#running-it-again). If they are somewhere else, set `SPINE_EXAMPLES_DIR` to the absolute path
of their `examples` directory.
