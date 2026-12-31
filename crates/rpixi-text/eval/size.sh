#!/bin/sh
# Prints the size of a WASM build with different parts of the crate, in bytes: after wasm-opt, after
# gzip, and after brotli.
#
#   crates/rpixi-text/eval/size.sh
#
# WASM_BINDGEN and WASM_OPT override the tools expected in .tools.
set -eu
cd "$(dirname "$0")/../../.."

wasm_bindgen=${WASM_BINDGEN:-.tools/bin/wasm-bindgen}
wasm_opt=${WASM_OPT:-.tools/binaryen/bin/wasm-opt}
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}/text-size"

for probe in none bitmap_font layout raster all; do
    out="$CARGO_TARGET_DIR/$probe"
    RUSTFLAGS="--cfg probe=\"$probe\"" cargo build --locked --quiet --profile wasm-size \
        --target wasm32-unknown-unknown -p rpixi-text --example size_probe
    "$wasm_bindgen" --target web --out-dir "$out" \
        "$CARGO_TARGET_DIR/wasm32-unknown-unknown/wasm-size/examples/size_probe.wasm"
    "$wasm_opt" -Oz --all-features "$out/size_probe_bg.wasm" -o "$out/probe.wasm"
    printf '%-12s wasm %8d  gzip %8d  brotli %8d\n' "$probe" \
        "$(wc -c < "$out/probe.wasm")" \
        "$(gzip -9 -n -c "$out/probe.wasm" | wc -c)" \
        "$(node -e 'process.stdout.write(require("zlib").brotliCompressSync(require("fs").readFileSync(process.argv[1])))' "$out/probe.wasm" | wc -c)"
done
