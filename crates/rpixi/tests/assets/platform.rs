//! The real platforms: files on the desktop, and the server of the test page in Chrome. Both find the fixtures
//! below the directory of the crate.

use std::rc::Rc;
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::{AssetError, AssetLimits, Assets, LoadOptions, UnresolvedAsset};
use rpixi_core::interface::{AlphaMode, Texture, TextureLibrary};
use serde_json::Value;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as async_test;

use crate::support::PICTURE;

const URL: &str = "tests/fixtures/picture.png";

#[async_test]
async fn files_are_loaded() {
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    for url in [
        URL,
        "tests/fixtures/picture.png?v=1",
        "./tests/../tests/fixtures/picture.png",
    ] {
        let loading = assets.load::<Texture>(url);
        let texture = assets.complete(&mut textures, loading).await.unwrap();
        let source = textures.get(texture.source()).unwrap();
        let descriptor = source.descriptor();
        assert_eq!((descriptor.width, descriptor.height), (26, 37));
        assert_eq!(descriptor.alpha_mode, AlphaMode::PremultiplyOnUpload);
    }
    let bytes = assets.context().fetch(URL).await.unwrap();
    assert_eq!(&*bytes, PICTURE);
}

#[async_test]
async fn several_files_are_loaded_at_the_same_time() {
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    let urls = [
        "photo.jpg",
        "photo.webp",
        "swatch.png",
        "picture.png",
        "swatch.webp",
    ]
    .map(|name| format!("tests/fixtures/{name}"));
    for _ in 0..5 {
        let loading = assets.load_all(urls.iter(), LoadOptions::default());
        let loaded = assets.complete(&mut textures, loading).await.unwrap();
        assert!(urls.iter().all(|url| loaded.contains(url)));
        assert_eq!(textures.len(), urls.len());
        let unloading = assets.unload_all(urls.iter().map(String::as_str));
        assets.complete(&mut textures, unloading).await.unwrap();
        assert!(textures.is_empty());
    }
}

#[async_test]
async fn missing_files_are_errors() {
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    for name in ["none.png", "none.json", "none.txt"] {
        let loading = assets.load::<rpixi::assets::Asset>(format!("tests/fixtures/{name}"));
        let error = assets.complete(&mut textures, loading).await.unwrap_err();
        let is_missing = match error.cause() {
            AssetError::NotFound(path) => cfg!(not(target_arch = "wasm32")) && path.ends_with(name),
            AssetError::Status { status: 404, .. } => cfg!(target_arch = "wasm32"),
            _ => false,
        };
        assert!(is_missing, "{error}");
    }
}

#[async_test]
async fn servers_that_cannot_be_reached_are_errors() {
    let assets = Assets::new();
    // Nothing listens there. On the desktop there is no network at all.
    let error = assets.context().fetch("http://127.0.0.1:9/a.png").await;
    assert!(matches!(
        error,
        Err(AssetError::Io(_) | AssetError::Unsupported(_))
    ));
}

#[async_test]
async fn files_of_the_wrong_kind_are_errors() {
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    // A URL keeps the parser that it was loaded with first.
    let script = |parser| {
        let url = format!("tests/fixtures/generate.py?{parser}");
        UnresolvedAsset::new(url).with_parser(parser)
    };
    for parser in ["texture", "json"] {
        let loading = assets.load::<rpixi::assets::Asset>(script(parser));
        let error = assets.complete(&mut textures, loading).await.unwrap_err();
        assert!(
            matches!(error.cause(), AssetError::Invalid { .. }),
            "{error}"
        );
    }
    let loading = assets.load::<Rc<Value>>(script("text"));
    let error = assets.complete(&mut textures, loading).await.unwrap_err();
    assert!(matches!(error, AssetError::WrongType { .. }), "{error}");
    assert!(textures.is_empty());
}

#[async_test]
async fn files_above_the_limit_are_refused() {
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    for limits in [
        AssetLimits {
            file_bytes: PICTURE.len() as u64 - 1,
            ..Default::default()
        },
        AssetLimits {
            image_side: 36,
            ..Default::default()
        },
        AssetLimits {
            image_pixels: 26 * 37 - 1,
            ..Default::default()
        },
    ] {
        assets.set_limits(limits);
        let loading = assets.load::<Texture>(URL);
        let error = assets.complete(&mut textures, loading).await.unwrap_err();
        assert!(
            matches!(error.cause(), AssetError::TooLarge { .. }),
            "{error}"
        );
    }
    assets.set_limits(AssetLimits {
        file_bytes: PICTURE.len() as u64,
        image_side: 37,
        image_pixels: 26 * 37,
    });
    let loading = assets.load::<Texture>(URL);
    assets.complete(&mut textures, loading).await.unwrap();
}

#[async_test]
async fn retries_wait() {
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    let start = web_time::Instant::now();
    let options = LoadOptions::default().with_retries(2, Duration::from_millis(30));
    let loading = assets.load_with::<Texture>("tests/fixtures/none.png", options);
    let result = assets.complete(&mut textures, loading).await;
    assert!(result.is_err());
    assert!(start.elapsed() >= Duration::from_millis(59));
}

/// A frame does not wait for a file, and an application that draws only on demand learns when to go on.
#[cfg(not(target_arch = "wasm32"))]
#[async_test]
async fn other_threads_wake_the_application() {
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    let (sender, receiver) = std::sync::mpsc::channel();
    assets.on_ready(move || {
        sender.send(()).ok();
    });
    let loading = assets.load::<Texture>(URL);
    while !loading.is_finished() {
        receiver.recv_timeout(Duration::from_secs(20)).unwrap();
        assets.update(&mut textures);
    }
    loading.try_result().unwrap().unwrap();
}

/// In a browser, files are read and decoded between frames, without anyone who waits.
#[cfg(target_arch = "wasm32")]
#[async_test]
async fn files_are_read_between_frames() {
    let assets = Assets::new();
    let mut textures = TextureLibrary::default();
    let loading = assets.load::<Texture>(URL);
    let text = assets
        .load::<String>(UnresolvedAsset::new("tests/fixtures/generate.py").with_parser("text"));
    let context = assets.context();
    for _ in 0..200 {
        if text.is_finished() {
            break;
        }
        context.sleep(Duration::from_millis(10)).await;
    }
    assert!(text.try_result().unwrap().is_ok());
    assert!(!loading.is_finished());
    context.sleep(Duration::from_millis(200)).await;
    assets.update(&mut textures);
    loading.try_result().unwrap().unwrap();
}
