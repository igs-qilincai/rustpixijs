// Based on PixiJS v8.24.0 src/rendering/renderers/__tests__/Extract.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::{App, ExtractError, ExtractOptions, ExtractTarget};
use rpixi_core::interface::{
    CapturedImage, NodeKind, RenderError, Texture, TextureDescriptor, TextureFrame,
};
use rpixi_core::shapes::Rectangle;
use rpixi_render::wgpu::Backends;

use crate::drawing::{on_all_backends, options};
use crate::support::{Stand, square};

fn source(stand: &mut Stand) -> Texture {
    stand
        .app
        .context()
        .scene
        .textures
        .create(TextureDescriptor::new(2, 1), vec![0; 8])
        .unwrap()
        .into()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), pollster::test)]
async fn all_outputs_propagate_capture_errors() {
    let mut stand = Stand::new();
    let mut cx = stand.app.context();
    let missing = cx.scene.create(NodeKind::Container);
    cx.scene.destroy(missing).unwrap();
    let opt = ExtractOptions::default();
    for error in [
        cx.extract_image(missing, &opt).await.unwrap_err(),
        cx.extract_base64(missing, &opt).await.unwrap_err(),
        cx.extract_canvas(missing, &opt).await.unwrap_err(),
        cx.extract_download(missing, &opt, None).await.unwrap_err(),
    ] {
        assert!(matches!(error, ExtractError::Render(RenderError::Hidden)));
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), pollster::test)]
async fn the_texture_frame_is_captured_before_waiting_for_the_result() {
    let mut stand = Stand::new();
    let texture = source(&mut stand);
    let mut cx = stand.app.context();
    texture.set_frame(TextureFrame {
        frame: Some(Rectangle::new(1.0, 0.0, 1.0, 1.0)),
        ..Default::default()
    });
    let opt = ExtractOptions {
        resolution: Some(2.0),
        ..Default::default()
    };
    let canvas = cx.extract_canvas(texture.clone(), &opt);
    let image = cx.extract_image(texture.clone(), &opt);
    let url = cx.extract_base64(texture.clone(), &opt);
    assert!(cx.scene.textures.destroy(texture.source()));
    let expected = CapturedImage {
        width: 1,
        height: 1,
        pixels: vec![0; 4],
    };
    let canvas = canvas.await.unwrap();
    let image = image.await.unwrap();
    let url = url.await.unwrap();
    assert_eq!(url, rpixi_render::png_data_url(&expected).unwrap());
    #[cfg(not(target_arch = "wasm32"))]
    {
        assert_eq!(canvas, expected);
        assert_eq!(image, rpixi_render::encode_png(&expected).unwrap());
    }
    #[cfg(target_arch = "wasm32")]
    {
        assert_eq!((canvas.width(), canvas.height()), (1, 1));
        assert_eq!(crate::canvas::shown(&canvas), ["."]);
        assert!(image.complete());
        assert_eq!(image.src(), url);
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), pollster::test)]
async fn the_device_error_reaches_the_caller_without_starting_a_download() {
    let mut stand = Stand::new();
    let texture = source(&mut stand);
    stand.devices.lose("gone");
    let opt = ExtractOptions::default();
    let mut cx = stand.app.context();
    for error in [
        cx.extract_image(texture.clone(), &opt).await.unwrap_err(),
        cx.extract_base64(texture.clone(), &opt).await.unwrap_err(),
        cx.extract_canvas(texture.clone(), &opt).await.unwrap_err(),
        cx.extract_download(texture, &opt, None).await.unwrap_err(),
    ] {
        assert!(
            matches!(error, ExtractError::Render(RenderError::Lost(message)) if message == "gone")
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[pollster::test]
async fn saving_creates_a_png_and_never_overwrites_an_existing_file() {
    let mut stand = Stand::new();
    let texture = source(&mut stand);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rpixi-extract-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("shot.png");
    let mut cx = stand.app.context();
    let opt = ExtractOptions::default();
    let name = Some(path.to_str().unwrap());
    cx.extract_download(texture.clone(), &opt, name)
        .await
        .unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(
        bytes,
        cx.extract_image(texture.clone(), &opt).await.unwrap()
    );
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    std::fs::write(&path, b"keep").unwrap();
    let error = cx.extract_download(texture, &opt, name).await.unwrap_err();
    assert!(matches!(error, ExtractError::Save(e) if e.kind()==std::io::ErrorKind::AlreadyExists));
    assert_eq!(std::fs::read(&path).unwrap(), b"keep");
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_download_clicks_then_removes_the_link() {
    use std::cell::RefCell;
    use std::rc::Rc;
    use wasm_bindgen::{JsCast, closure::Closure};
    use web_sys::{Event, HtmlAnchorElement};
    let mut stand = Stand::new();
    let texture = source(&mut stand);
    let document = crate::canvas::window().document().unwrap();
    let clicked = Rc::new(RefCell::new(None));
    let link = clicked.clone();
    let intercept = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        event.prevent_default();
        *link.borrow_mut() = event
            .target()
            .and_then(|target| target.dyn_into::<HtmlAnchorElement>().ok());
    });
    let callback = intercept.as_ref().unchecked_ref();
    document
        .add_event_listener_with_callback("click", callback)
        .unwrap();
    for name in [None, Some("sprite.png")] {
        let opt = ExtractOptions::default();
        stand
            .app
            .context()
            .extract_download(texture.clone(), &opt, name)
            .await
            .unwrap();
        let link = clicked.take().unwrap();
        assert!(!link.is_connected());
        assert_eq!(link.download(), name.unwrap_or("image.png"));
        assert!(link.href().starts_with("data:image/png;base64,iVBOR"));
    }
    document
        .remove_event_listener_with_callback("click", callback)
        .unwrap();
}

async fn outputs(
    app: &mut App,
    target: ExtractTarget,
    opt: &ExtractOptions,
    expected: &CapturedImage,
) {
    let mut cx = app.context();
    let count = cx.scene.textures.iter().count();
    let canvas = cx.extract_canvas(target.clone(), opt);
    let image = cx.extract_image(target.clone(), opt);
    let url = cx.extract_base64(target, opt);
    assert_eq!(cx.scene.textures.iter().count(), count);

    let canvas = canvas.await.unwrap();
    let image = image.await.unwrap();
    let url = url.await.unwrap();
    assert_eq!(url, rpixi_render::png_data_url(expected).unwrap());
    #[cfg(not(target_arch = "wasm32"))]
    {
        assert_eq!(canvas, *expected);
        assert_eq!(image, rpixi_render::encode_png(expected).unwrap());
    }
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        use web_sys::CanvasRenderingContext2d;
        let size = (expected.width, expected.height);
        assert_eq!((canvas.width(), canvas.height()), size);
        assert_eq!(
            crate::canvas::shown(&canvas),
            crate::drawing::rows(expected)
        );
        assert!(image.complete());
        assert_eq!((image.natural_width(), image.natural_height()), size);
        assert_eq!(image.src(), url);
        let copy = crate::canvas::new_canvas();
        copy.set_width(expected.width);
        copy.set_height(expected.height);
        let context: CanvasRenderingContext2d =
            copy.get_context("2d").unwrap().unwrap().unchecked_into();
        context
            .draw_image_with_html_image_element(&image, 0.0, 0.0)
            .unwrap();
        assert_eq!(crate::canvas::shown(&copy), crate::drawing::rows(expected));
    }
}

async fn images_and_canvases_from_nodes_and_render_textures_at_two_resolutions(backends: Backends) {
    let mut app = App::open(options(backends)).await.unwrap();
    let group = app.with(|cx| {
        let group = cx.scene.create(NodeKind::Container);
        square(cx.scene, group, 1, [255, 0, 0, 255]);
        let green = square(cx.scene, group, 1, [0, 255, 0, 255]);
        cx.scene.set_position(green, [1.0, 0.0]).unwrap();
        group
    });
    for resolution in [1, 2] {
        let opt = ExtractOptions {
            resolution: Some(resolution as f32),
            antialias: Some(resolution == 2),
            ..Default::default()
        };
        let width = resolution * 2;
        let row = [
            [255, 0, 0, 255].repeat(resolution as usize),
            [0, 255, 0, 255].repeat(resolution as usize),
        ]
        .concat();
        let expected = CapturedImage {
            width,
            height: resolution,
            pixels: row.repeat(resolution as usize),
        };
        outputs(&mut app, group.into(), &opt, &expected).await;
        let id = app.context().extract_texture(group, &opt).unwrap();
        outputs(&mut app, Texture::from(id).into(), &opt, &expected).await;
        app.context().scene.textures.destroy(id);
    }

    // PixiJS uses at least one pixel even for an empty requested frame.
    let opt = ExtractOptions {
        region: Some(Rectangle::new(0.0, 0.0, 0.0, 0.0)),
        ..Default::default()
    };
    let red = CapturedImage {
        width: 1,
        height: 1,
        pixels: vec![255, 0, 0, 255],
    };
    outputs(&mut app, group.into(), &opt, &red).await;

    app.context().scene.set_visible(group, false).unwrap();
    let hidden = CapturedImage {
        width: 2,
        height: 1,
        pixels: vec![0; 8],
    };
    let opt = ExtractOptions {
        region: Some(Rectangle::new(0.0, 0.0, 2.0, 1.0)),
        clear: [0.0, 0.0, 1.0, 1.0],
        ..Default::default()
    };
    outputs(&mut app, group.into(), &opt, &hidden).await;
}

on_all_backends!(images_and_canvases_from_nodes_and_render_textures_at_two_resolutions);
