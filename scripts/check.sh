#!/usr/bin/env bash
# Acceptance gate for every work line. Stops with a non-zero status at the first failing step.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
command -v cargo >/dev/null || export PATH="$HOME/.cargo/bin:$PATH"

step() {
    printf '\n==> %s\n' "$*"
    "$@"
}

step cargo fmt --check
step cargo clippy --locked --workspace --all-targets -- -D warnings
step cargo test --locked --workspace

# Checked one crate at a time so that features enabled by one crate cannot hide a gap in another.
wasm_check() {
    step cargo clippy --locked --target wasm32-unknown-unknown "$@" -- -D warnings
    step cargo build --locked --target wasm32-unknown-unknown "$@"
}

wasm_check -p rpixi-core
wasm_check -p rpixi-render --no-default-features --features webgpu,webgl
wasm_check -p rpixi-text
wasm_check -p rpixi-spine
wasm_check -p rpixi
wasm_check -p rpixi-visual
wasm_check -p spike

printf '\nAll checks passed.\n'
