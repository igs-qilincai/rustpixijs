// Ported from PixiJS v8.24.0 tests/visual/scenes/compressed-textures/{astc-resolution,astc,dds,ktx-uncompressed-mipmap,
// ktx,restore-context}.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).
//! Textures in the formats of GPUs, and with mipmaps from the file.

use std::cell::Cell;
use std::fmt::Write;
use std::rc::Rc;

use rpixi::app::DeviceEvent;
use rpixi::assets::{AssetData, UnresolvedAsset};
use rpixi_core::interface::{NodeId, Texture};
use rpixi_core::scene::Sprite;

use crate::engine::{SceneError, Setup};
use crate::scene::{Scene, SceneContext};

/// The width and height of the images in ASTC files, which not all blocks divide.
const SIZE: u8 = 66;

pub const ASTC: Scene =
    Scene::new("astc", |cx| Box::pin(astc(cx))).setup(Setup::sized(SIZE as u32 * 3, SIZE as u32));
pub const ASTC_RESOLUTION: Scene =
    Scene::new("astc-resolution", |cx| Box::pin(astc_resolution(cx)));
pub const DDS: Scene = Scene::new("dds", |cx| Box::pin(file(cx, "explosion_dxt5_mip.dds")));
pub const KTX: Scene = Scene::new("ktx", |cx| Box::pin(file(cx, "test.bc3.mipmap.ktx")));
pub const KTX_MIPMAP: Scene = Scene::new("ktx-uncompressed-mipmap", |cx| Box::pin(ktx_mipmap(cx)))
    .setup(Setup::sized(128, 160));
pub const RESTORE_CONTEXT: Scene =
    Scene::new("restore-context", |cx| Box::pin(restore_context(cx)));

/// In place of the blob URLs of upstream.
fn built(bytes: &[u8], parser: &str) -> Result<UnresolvedAsset, SceneError> {
    let mut url = "data:application/octet-stream,".to_owned();
    for byte in bytes {
        write!(url, "%{byte:02x}").map_err(|error| SceneError::Engine(error.to_string()))?;
    }
    Ok(UnresolvedAsset::new(url).with_parser(parser))
}

/// A file whose square blocks have one color each, which depends on the column and row.
fn astc_file(block_size: u8, color: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    let mut bytes = 0x5ca1_ab13_u32.to_le_bytes().to_vec();
    bytes.extend([block_size, block_size, 1, SIZE, 0, 0, SIZE, 0, 0, 1, 0, 0]);
    let count = usize::from(SIZE.div_ceil(block_size));
    for (row, column) in (0..count).flat_map(|row| (0..count).map(move |column| (row, column))) {
        let [r, g, b] = color(column, row);
        // Such a block is a constant color, with 16 bits per channel.
        bytes.extend([0xfc, 0xfd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        bytes.extend([r, r, g, g, b, b, 255, 255]);
    }
    bytes
}

async fn astc(cx: &mut SceneContext) -> Result<(), SceneError> {
    const COLORS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];
    for (index, block_size) in [4, 5, 12].into_iter().enumerate() {
        let file = astc_file(block_size, |column, row| COLORS[(column + row * 2) % 4]);
        let texture: Texture = cx.stage.load(built(&file, "astc")?).await?;
        let sprite = cx.stage.add(Sprite::new(texture))?;
        let x = index as f32 * f32::from(SIZE);
        cx.stage.scene().set_position(sprite, (x, 0.0))?;
    }
    Ok(())
}

async fn astc_resolution(cx: &mut SceneContext) -> Result<(), SceneError> {
    let file = astc_file(12, |_, _| [255, 0, 0]);
    let data = AssetData::new().with("resolution", 2.0);
    let asset = built(&file, "astc")?.with_data(data);
    let texture: Texture = cx.stage.load(asset).await?;
    let sprite = cx.stage.add(Sprite::new(texture))?;
    cx.stage.scene().set_position(sprite, (8.0, 8.0))?;
    Ok(())
}

async fn file(cx: &mut SceneContext, name: &str) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load(name).await?;
    add_sized(cx, texture, [128.0, 128.0]).map(drop)
}

fn add_sized(
    cx: &mut SceneContext,
    texture: Texture,
    [width, height]: [f32; 2],
) -> Result<NodeId, SceneError> {
    let sprite = cx.stage.add(Sprite::new(texture))?;
    let scene = cx.stage.scene();
    scene.set_width(sprite, width)?;
    scene.set_height(sprite, height)?;
    Ok(sprite)
}

/// With one color per mipmap level, which shows which one is drawn.
fn ktx_file(size: u32) -> Vec<u8> {
    const COLORS: [[u8; 3]; 7] = [
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [255, 255, 0],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    const UNSIGNED_BYTE: u32 = 0x1401;
    const RGBA: u32 = 0x1908;
    let mut bytes = b"\xabKTX 11\xbb\r\n\x1a\n".to_vec();
    let levels = COLORS.len() as u32;
    let fields = [
        0x0403_0201,
        UNSIGNED_BYTE,
        1,
        RGBA,
        RGBA,
        RGBA,
        size,
        size,
        0,
        0,
        1,
        levels,
        0,
    ];
    bytes.extend(fields.iter().flat_map(|field| field.to_le_bytes()));
    for (level, [r, g, b]) in COLORS.into_iter().enumerate() {
        let side = (size >> level).max(1);
        let count = side * side;
        bytes.extend((count * 4).to_le_bytes());
        bytes.extend([r, g, b, 255].repeat(count as usize));
    }
    bytes
}

/// Each bar is as high as one of the levels.
async fn ktx_mipmap(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load(built(&ktx_file(64), "ktx")?).await?;
    let mut y = 0.0;
    for level in 0..7 {
        let height = (64_u32 >> level) as f32;
        let sprite = add_sized(cx, texture.clone(), [128.0, height])?;
        cx.stage.scene().set_position(sprite, (0.0, y))?;
        y += height + 3.0;
    }
    Ok(())
}

/// Upstream only takes the device away with WebGL.
async fn restore_context(cx: &mut SceneContext) -> Result<(), SceneError> {
    #[cfg(target_arch = "wasm32")]
    let context = web::LostContext::of(cx).await?;
    let is_lost = Rc::new(Cell::new(false));
    let is_restored = Rc::new(Cell::new(false));
    let services = cx.stage.app.context().app;
    services.on_device({
        let (is_lost, is_restored) = (Rc::clone(&is_lost), Rc::clone(&is_restored));
        move |_, event| match event {
            DeviceEvent::Lost(_) => is_lost.set(true),
            DeviceEvent::Restored => is_restored.set(true),
            _ => {}
        }
    });
    #[cfg(target_arch = "wasm32")]
    let is_taken = context.lose();
    #[cfg(not(target_arch = "wasm32"))]
    let is_taken = false;
    if !is_taken && let Some(renderer) = services.wgpu() {
        renderer.gpu().device().destroy();
        // Otherwise it is only noticed when something is drawn.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let wait = rpixi_render::wgpu::PollType::wait_indefinitely();
            _ = renderer.gpu().device().poll(wait);
        }
    }

    file(cx, "explosion_dxt5_mip.dds").await?;
    draw_until(cx, &is_lost).await?;
    #[cfg(target_arch = "wasm32")]
    context.restore().await;
    draw_until(cx, &is_restored).await
}

async fn draw_until(cx: &mut SceneContext, condition: &Cell<bool>) -> Result<(), SceneError> {
    for _ in 0..1000 {
        if condition.get() {
            return Ok(());
        }
        cx.stage.app.frame()?;
        cx.stage.app.settled().await;
        #[cfg(target_arch = "wasm32")]
        web::sleep(1).await;
    }
    let message = "the device was not lost, or there is no new one";
    Err(SceneError::Engine(message.to_owned()))
}

#[cfg(target_arch = "wasm32")]
mod web {
    use rpixi::app::{App, AppOptions};
    use rpixi::assets::Assets;
    use rpixi_core::interface::{Backend, NodeKind};
    use rpixi_render::gpu::GpuOptions;
    use rpixi_render::{RendererOptions, wgpu};
    use wasm_bindgen::{JsCast, JsValue};
    use web_sys::{HtmlCanvasElement, WebGl2RenderingContext, WebglLoseContext};

    use super::{SceneContext, SceneError};
    use crate::platform::UpstreamPlatform;

    fn failed(error: impl Into<JsValue>) -> SceneError {
        SceneError::Engine(format!("{:?}", error.into()))
    }

    /// How to take the context of WebGL2 away. WebGPU has none.
    pub struct LostContext(Option<WebglLoseContext>);

    impl LostContext {
        /// Lets the stage draw with a canvas that is known here, because the one of the harness is not.
        pub async fn of(cx: &mut SceneContext) -> Result<Self, SceneError> {
            let renderer = cx.stage.app.context().app.wgpu();
            if renderer.is_none_or(|renderer| renderer.gpu().info().backend != Backend::WebGl2) {
                return Ok(Self(None));
            }
            let canvas = web_sys::window()
                .and_then(|window| window.document())
                .ok_or_else(|| failed("there is no document"))?
                .create_element("canvas")
                .map_err(failed)?;
            let canvas: HtmlCanvasElement = canvas.dyn_into().map_err(failed)?;
            let options = AppOptions {
                renderer: RendererOptions {
                    screen: Some(canvas.clone().into()),
                    gpu: GpuOptions {
                        backends: wgpu::Backends::GL,
                        ..GpuOptions::default()
                    },
                    ..RendererOptions::default()
                },
                auto_start: false,
                assets: Assets::with_platform(UpstreamPlatform::new(cx.assets.clone())),
                ..AppOptions::default()
            };
            let opened = App::open(options).await;
            let mut app = opened.map_err(|error| SceneError::Engine(error.to_string()))?;
            let context = app.context();
            let root = context.scene.create(NodeKind::Container);
            context.scene.add_child(context.app.stage(), root)?;
            cx.stage.app = app;
            cx.stage.root = root;

            let context = canvas.get_context("webgl2").map_err(failed)?;
            let context: WebGl2RenderingContext = context
                .ok_or_else(|| failed("there is no context"))?
                .dyn_into()
                .map_err(failed)?;
            let extension = context.get_extension("WEBGL_lose_context");
            let extension = extension.map_err(failed)?;
            Ok(Self(extension.map(JsCast::unchecked_into)))
        }

        /// Returns false if this is not WebGL2.
        pub fn lose(&self) -> bool {
            self.0
                .as_ref()
                .inspect(|context| context.lose_context())
                .is_some()
        }

        pub async fn restore(&self) {
            if let Some(context) = &self.0 {
                // The browser refuses to before it has sent the event about the loss.
                sleep(20).await;
                context.restore_context();
            }
        }
    }

    pub async fn sleep(ms: i32) {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            if let Some(window) = web_sys::window() {
                _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
            }
        });
        _ = wasm_bindgen_futures::JsFuture::from(promise).await;
    }
}
