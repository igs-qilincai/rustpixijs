# rpixi-spine

Optional [Spine](https://esotericsoftware.com) 4.3 integration for rpixi. It loads atlases and skeletons, plays
animations and hands out the resulting geometry slot by slot. It does not draw: connecting it to the renderer is a later
milestone.

## License

**You need your own Spine Editor license to use this crate.** That applies to every developer who builds something with
it, whether directly or through rpixi. See the [Spine Editor license](https://esotericsoftware.com/spine-editor-license)
and the [Spine Runtimes License](LICENSE).

This crate is covered by the Spine Runtimes License in [LICENSE](LICENSE), Copyright (c) 2013-2026, Esoteric Software LLC,
unlike the rest of rpixi. Anything you distribute that contains it has to include that license and copyright notice. If
you do not use Spine, do not enable this crate. In rpixi only the test tool in `tests/visual` depends on it, which is not
published.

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

## Tests

```sh
cargo test -p rpixi-spine
```

Most tests use small skeletons written by hand. Those in `tests/official_examples.rs` need Esoteric Software's example
projects, which are not in this repository. Without them, the tests are reported as ignored along with the reason. To run
them, get the examples as described in [EVALUATION.md](EVALUATION.md#running-it-again). If they are somewhere else, set
`SPINE_EXAMPLES_DIR` to the absolute path of their `examples` directory.
