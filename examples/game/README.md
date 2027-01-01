# Lantern Bay

Catch twelve lanterns before three touch the water. Click or tap anywhere in the bay to sail.
Steer the boat by moving the pointer or dragging a finger. Each catch makes the next lantern fall
faster. Click or tap again after a win or loss for another round.

The window and web page share an 800 × 500 playfield. Graphics draws the scenery, boat and lettering.
An AnimatedSprite switches between four small RGBA textures for the flame. All artwork is created
at startup or drawn as needed, with no assets to fetch.

## Desktop

From the repository root, run `cargo run --locked -p game`. Close the window to quit.

## Web

With the repository's Rust toolchain, wasm32 target and matching wasm-bindgen CLI installed,
run the following from the root.

```sh
cargo build --locked -p game --target wasm32-unknown-unknown
.tools/bin/wasm-bindgen target/wasm32-unknown-unknown/debug/game.wasm --target web --out-dir examples/game/pkg
python3 -m http.server 8000 --bind 127.0.0.1 --directory examples/game
```

Open [Lantern Bay](http://127.0.0.1:8000/) in a browser with WebGPU or WebGL2.

## Automated play

The tests drive the same event listeners, ticker and scene using a manual clock and recording
renderer. They steer through a win, a loss and another win, check sizing and verify that a tick
crossing the deck preserves the rest of the flight.

```sh
cargo test --locked -p game
node tests/visual/run.mjs test --locked -p game --bin game
```
