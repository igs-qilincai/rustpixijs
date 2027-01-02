#!/usr/bin/env bash
# Acceptance gate for every work line. Stops with a non-zero status at the first failing step.
#
# On macOS every step has to run, so a missing tool is a failure. Elsewhere, for example in a Linux
# container, the steps that cannot run are left out, and the end of the output lists them.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
command -v cargo >/dev/null || export PATH="$HOME/.cargo/bin:$PATH"

step() {
    printf '\n==> %s\n' "$*"
    "$@"
}

skipped=()
skip() {
    printf '\n==> SKIPPED: %s\n' "$1"
    skipped+=("$1")
}

# In rpixi-text, cosmic-text needs an older skrifa than swash would pick, and only Cargo.lock keeps them on the
# same one. It also shares harfrust with rpixi-text. resvg has others of its own.
single_version() {
    local name count tree
    tree=$(cargo tree --locked -p rpixi-text --all-features -e normal --target all --prefix none |
        cut -d' ' -f1,2 | sort -u)
    for name in "$@"; do
        count=$(grep -c "^$name v" <<<"$tree" || true)
        if [[ $count != 1 ]]; then
            echo "rpixi-text uses $count versions of $name instead of one." >&2
            echo "Go back with: cargo update -p $name@<newer> --precise <older>" >&2
            return 1
        fi
    done
}

# Neither decoder belongs in a default build.
basis_is_optional() {
    local tree
    tree=$(cargo tree --locked -p rpixi -e normal --prefix none "$@")
    if grep -Eq '^(basisu|ruzstd) v' <<<"$tree"; then
        echo "The Basis decoder was included without the basis feature." >&2
        return 1
    fi
}

is_macos=false
[[ $(uname) == Darwin ]] && is_macos=true
has_reference=true
$is_macos || [[ -d ${RPIXI_REFERENCE_DIR:-reference}/pixijs ]] || has_reference=false
has_website=$has_reference
$is_macos || [[ -d ${RPIXI_REFERENCE_DIR:-reference}/pixijs-site ]] || has_website=false
# Needs a license of its own, so nobody has to have it.
has_spine=true
[[ -d ${RPIXI_REFERENCE_DIR:-reference}/npm/@esotericsoftware/spine-pixi-v8 ]] || has_spine=false
[[ -d ${SPINE_EXAMPLES_DIR:-${RPIXI_REFERENCE_DIR:-reference}/spine-examples/examples} ]] || has_spine=false

step cargo fmt --check
step single_version skrifa read-fonts font-types harfrust
step cargo clippy --locked --workspace --all-targets -- -D warnings
# For broken links, above all.
step env RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps --workspace
# What a build without some features does only shows in its own tests.
step cargo test --locked -p rpixi --lib --no-default-features --features webgpu,webgl,woff
step cargo test --locked -p rpixi --test assets --no-default-features \
    --features webgpu,webgl,text,png,jpeg,webp,svg -- fonts
# The optional Basis decoder must work even when the rest of the workspace leaves it disabled.
step basis_is_optional
step basis_is_optional --target wasm32-unknown-unknown
step cargo clippy --locked -p rpixi --features basis --test assets -- -D warnings
step cargo test --locked -p rpixi --features basis --test assets -- basis::
if $has_reference; then
    step cargo test --locked --workspace
    step node tests/visual/run.mjs check
else
    step cargo test --locked --workspace --exclude rpixi-visual
    step cargo test --locked -p rpixi-visual --lib --bins --test both --test m0 -- \
        --skip judge::tests::scenes_that_are_not_written_fail
    skip 'the other tests of rpixi-visual, and run.mjs check: reference/pixijs is missing (scripts/fetch-reference.sh)'
fi
if $has_website; then
    step node tests/demos/run.mjs check
else
    skip 'the list of demos: reference/pixijs-site is missing (scripts/fetch-reference.sh)'
fi
# Some tests draw much more with optimizations.
step cargo test --locked --release -p rpixi-core -p rpixi-text
# Off by default, so no other step builds it.
step cargo clippy --locked --all-targets -p rpixi-text --features distance-fields -- -D warnings
step cargo test --locked --release -p rpixi-text --features distance-fields

# Checked one crate at a time so that features enabled by one crate cannot hide a gap in another.
wasm_check() {
    step cargo clippy --locked --target wasm32-unknown-unknown "$@" -- -D warnings
    step cargo build --locked --target wasm32-unknown-unknown "$@"
}

wasm_check -p rpixi-core
wasm_check -p rpixi-render --no-default-features --features webgpu,webgl
for text in '' text bitmap-text text,bitmap-text; do
    for selection in "-p rpixi-text --features=$text" "-p rpixi --features=webgpu,webgl,$text"; do
        read -ra selection <<<"$selection --no-default-features"
        step cargo clippy --locked --all-targets "${selection[@]}" -- -D warnings
        wasm_check "${selection[@]}"
    done
done
step cargo clippy --locked --target wasm32-unknown-unknown -p rpixi --examples -- -D warnings
wasm_check -p rpixi --features basis --test assets
wasm_check -p rpixi-spine --features rpixi-render/webgpu,rpixi-render/webgl
wasm_check -p spine-player
wasm_check -p rpixi-visual
wasm_check -p spike
wasm_check -p demos
wasm_check -p game
wasm_check -p benchmarks
# Nothing here looks at how long anything takes.
step node --test 'benchmarks/tests/*.test.mjs'
step node --test 'crates/rpixi-spine/compare/*.test.mjs'

if $is_macos; then
    step node tests/visual/run.mjs test --locked -p rpixi-core --lib
    step node tests/visual/run.mjs test --locked -p game --bin game
    step node tests/visual/run.mjs test --locked -p demos --test filters
    step node tests/visual/run.mjs test --locked -p rpixi --lib --test app --test assets
    step node tests/visual/run.mjs test --locked -p rpixi --features basis --test assets -- basis::
    step node crates/rpixi/tests/compare-svg.mjs
    step node tests/visual/run.mjs test --locked -p rpixi-render --lib --test gpu
    # Again, comparing the state of WebGL2 with what webgl_filter.js recorded before every draw call.
    step env RPIXI_WEBGL_CALLS=check node tests/visual/run.mjs test --locked -p rpixi-render --test gpu -- --skip webgpu::
    step node tests/visual/run.mjs test --locked -p rpixi-spine --test gpu
    # A part of them, since all take three minutes.
    if $has_spine; then
        step node crates/rpixi-spine/compare/run.mjs spineboy-pro raptor-pro celestial-circus-pro
    else
        skip 'the comparison of rpixi-spine with the official runtime, whose files are missing (crates/rpixi-spine/README.md)'
    fi
    step node tests/visual/run.mjs selftest
    step node tests/visual/run.mjs scenes --milestone M1
    step node tests/visual/run.mjs scenes --milestone M2
    step node tests/visual/run.mjs scenes --milestone M3
    step node tests/visual/run.mjs scenes --milestone M4
    step node tests/visual/run.mjs scenes --milestone M5
    step node tests/visual/run.mjs scenes --milestone M6a
    # The M6b scenes other than depth reads and copies.
    step node tests/visual/run.mjs scenes --milestone M6b --scene color-read --scene cube-texture \
        --scene cube-texture-rg11b10ufloat --scene culling-flipy --scene culling-flipy-rebind \
        --scene culling-texture --scene custom-mesh --scene custom-mesh-instanced \
        --scene front-facing-winding --scene fully-custom-mesh --scene geometry-from-path \
        --scene mesh-textures --scene meshplane --scene meshrope --scene mrt-render-to-mip-level \
        --scene multiple-render-targets --scene perspective-mesh --scene rebind-repointed-bindgroup \
        --scene render-to-3d-slice --scene render-to-array-layer --scene render-to-cube-face \
        --scene render-to-cube-face-depth --scene render-to-mip-level \
        --scene render-to-mip-level-with-frame --scene shared-bind-group-layout \
        --scene shared-bindgroup-cross-program --scene shared-buffer-second-renderer \
        --scene sprite-sheet-mesh --scene texture-2d-array --scene texture-3d --scene texture-3d-mipmaps \
        --scene texture-ranged-update --scene triangle
    step node --test 'tests/demos/tests/*.test.mjs'
    # Only that a port can be built and drawn at all. Each is compared with PixiJS by whoever works on it.
    step node tests/demos/run.mjs build
    step node tests/demos/run.mjs rpixi --demo container_tinting
    step cargo run --locked -p demos -- --demo container_tinting
    step node --test --test-concurrency=1 'benchmarks/tests/browser/*.test.mjs'
else
    skip 'the contract tests of rpixi-core on wasm32: they need Chrome for Testing on macOS'
    skip 'the game and shared demo filter tests on wasm32: they need Chrome for Testing on macOS'
    skip 'the tests of rpixi on wasm32: they need Chrome for Testing on macOS'
    skip 'compare-svg.mjs: it needs Chrome for Testing and the fonts of macOS'
    skip 'the library and pixel tests of rpixi-render on wasm32, also in check mode: they need Chrome for Testing on macOS'
    skip 'the pixel tests of rpixi-spine with WebGPU and WebGL2, and its comparison with the official runtime: they need macOS'
    skip 'the visual scenes of M0 to M6b, and run.mjs selftest: they need Metal and Chrome for Testing on macOS'
    skip 'the self-tests of tests/demos, and drawing a port: they need Metal and Chrome for Testing on macOS'
    skip 'the tests of benchmarks that draw: they need Metal and Chrome for Testing on macOS'
fi

if [[ ${#skipped[@]} -gt 0 ]]; then
    printf '\nAll other checks passed. Not checked here:\n'
    printf -- '- %s\n' "${skipped[@]}"
else
    printf '\nAll checks passed.\n'
fi
