//! Measurements, not tests:
//!
//! ```text
//! RPIXI_SPEED_DIR=<directory with images> cargo test --release -p rpixi --test assets speed -- --ignored --nocapture
//! node tests/visual/run.mjs test --release -p rpixi --test assets -- --include-ignored speed
//! ```
//!
//! What the decoders of the desktop would cost on the web is measured by `tests/measure-decoders.mjs`, which also
//! names images to compare with.

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{Asset, Assets, LoadContext, LoadOptions};
use rpixi_core::interface::{Texture, TextureLibrary};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;
use web_time::Instant;

use crate::support::PICTURE;

macro_rules! report {
    ($($argument:tt)*) => {
        report(&format!($($argument)*))
    };
}

#[cfg(not(target_arch = "wasm32"))]
fn report(line: &str) {
    println!("{line}");
}

/// The runner only shows what is on the page.
#[cfg(target_arch = "wasm32")]
fn report(line: &str) {
    let document = web_sys::window().unwrap().document().unwrap();
    let output = document.get_element_by_id("output").unwrap();
    output.append_with_str_1(&format!("{line}\n")).unwrap();
}

/// Milliseconds.
fn since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

const COUNT: usize = 1000;

#[async_test]
#[ignore = "a measurement"]
async fn speed_of_many_assets() {
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    for index in 0..COUNT {
        assets.add_file(&format!("{index}.png"), PICTURE);
        assets.add_file(&format!("{index}.json"), br#"{"a": [1, 2, 3]}"#);
    }
    let start = Instant::now();
    let names: Vec<_> = (0..COUNT).map(|index| format!("{index}.json")).collect();
    let loading = assets.load_all(&names, LoadOptions::default());
    assets.complete(&mut textures, loading).await.unwrap();
    report!("{COUNT} small JSON files: {:.2} ms", since(start));

    let start = Instant::now();
    let names: Vec<_> = (0..COUNT).map(|index| format!("{index}.png")).collect();
    let loading = assets.load_all(&names, LoadOptions::default());
    assets.complete(&mut textures, loading).await.unwrap();
    report!("{COUNT} images of 26 x 37 pixels: {:.2} ms", since(start));

    let start = Instant::now();
    let loading = assets.load_all(&names, LoadOptions::default());
    assets.complete(&mut textures, loading).await.unwrap();
    report!("the same again, from the cache: {:.2} ms", since(start));

    let start = Instant::now();
    for name in &names {
        assert!(assets.get::<Texture>(name).is_some());
    }
    report!("get: {:.0} ns each", since(start) * 1e6 / COUNT as f64);

    let start = Instant::now();
    let rounds = 1_000_000;
    for _ in 0..rounds {
        assets.update(&mut textures);
    }
    let time = since(start) * 1e6 / f64::from(rounds);
    report!("an update with nothing to do: {time:.1} ns");

    let start = Instant::now();
    let unloading = assets.unload_all(names.iter().map(String::as_str));
    assets.complete(&mut textures, unloading).await.unwrap();
    report!("unloading them: {:.2} ms", since(start));
    assert!(textures.is_empty());
}

#[async_test]
#[ignore = "a measurement"]
async fn speed_of_a_large_spritesheet() {
    let frames: Vec<_> = (0..COUNT)
        .map(|index| {
            let (x, y) = (index % 16, index / 63);
            format!(r#""{index}.png": {{"frame": {{"x": {x}, "y": {y}, "w": 4, "h": 4}}}}"#)
        })
        .collect();
    let sheet = format!(
        r#"{{"frames": {{{}}}, "meta": {{"image": "sheet.png"}}}}"#,
        frames.join(",")
    );
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    assets.add_file("sheet.json", sheet.into_bytes());
    assets.add_file("sheet.png", PICTURE);
    let start = Instant::now();
    let loading = assets.load::<Asset>("sheet.json");
    assets.complete(&mut textures, loading).await.unwrap();
    report!("a spritesheet with {COUNT} frames: {:.2} ms", since(start));
}

async fn measure(context: &LoadContext, name: &str, bytes: Vec<u8>) {
    let bytes = rpixi::assets::Bytes::from(bytes);
    for is_premultiplied in [false, true] {
        let mut best = f64::MAX;
        let mut size = (0, 0);
        for _ in 0..5 {
            let start = Instant::now();
            let image = context.decode_image(bytes.clone(), is_premultiplied);
            let image = image.await.unwrap();
            best = best.min(since(start));
            size = (image.width, image.height);
        }
        let pixels = f64::from(size.0) * f64::from(size.1);
        report!(
            "{name}, {} x {}, premultiplied: {is_premultiplied}: {best:.2} ms, {:.0} Mpx/s",
            size.0,
            size.1,
            pixels / best / 1000.0
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[async_test]
#[ignore = "a measurement"]
async fn speed_of_decoders() {
    let Ok(directory) = std::env::var("RPIXI_SPEED_DIR") else {
        report!("RPIXI_SPEED_DIR is not set");
        return;
    };
    let context = Assets::new().context();
    let mut files: Vec<_> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        measure(&context, &name, std::fs::read(&path).unwrap()).await;
    }
}

/// The browser draws and encodes the images itself.
#[cfg(target_arch = "wasm32")]
#[async_test]
#[ignore = "a measurement"]
async fn speed_of_decoders() {
    use js_sys::{Array, Function, Promise, Uint8Array};
    use wasm_bindgen::JsCast;

    let draw = Function::new_no_args(
        "return (async () => {
            const canvas = new OffscreenCanvas(2048, 2048);
            const context = canvas.getContext('2d');
            const gradient = context.createLinearGradient(0, 0, 2048, 2048);
            for (let i = 0; i <= 8; i++) gradient.addColorStop(i / 8, `hsl(${i * 83} 80% 50%)`);
            context.fillStyle = gradient;
            context.fillRect(0, 0, 2048, 2048);
            for (let i = 0; i < 3000; i++) {
                context.fillStyle = `hsl(${i * 37} 70% ${i % 90}% / 0.6)`;
                context.beginPath();
                context.arc((i * 397) % 2048, (i * 911) % 2048, 4 + i % 60, 0, 7);
                context.fill();
            }
            const files = [];
            for (const type of ['image/png', 'image/jpeg', 'image/webp']) {
                const blob = await canvas.convertToBlob({ type });
                files.push(new Uint8Array(await blob.arrayBuffer()));
            }
            return files;
        })()",
    );
    let promise: Promise = draw
        .call0(&wasm_bindgen::JsValue::NULL)
        .unwrap()
        .unchecked_into();
    let files = wasm_bindgen_futures::JsFuture::from(promise).await.unwrap();
    let context = Assets::new().context();
    for (name, file) in ["png", "jpeg", "webp"]
        .iter()
        .zip(Array::from(&files).iter())
    {
        measure(&context, name, file.unchecked_into::<Uint8Array>().to_vec()).await;
    }
}
