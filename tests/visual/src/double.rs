//! A renderer made of a pixel buffer. It stands in for the real one to prove that the harness works.
//!
//! In the browser its pictures take a round trip through a texture of the requested backend, so a
//! passing self-test also shows that Chrome offers that backend. On the desktop it stays on the CPU.

use std::cell::Cell;

use crate::engine::{Backend, Engine, EngineInfo, SceneError, Setup};
use crate::frame::{Frame, FrameError};
use crate::scene::{Scene, SceneContext};

/// Defects the self-test injects. Every one of them has to end in a failed run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Nothing is drawn.
    Blank,
    /// The picture is moved by a few pixels.
    Shift,
    /// Red and blue are swapped.
    Recolor,
    /// The picture has one row less.
    Resize,
    /// The scene reports an error.
    Error,
    Panic,
    /// The scene waits for something that never happens.
    Hang,
    /// The scene never gives control back.
    Spin,
    /// Another backend than the requested one is used.
    Fallback,
}

impl Fault {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "blank" => Self::Blank,
            "shift" => Self::Shift,
            "recolor" => Self::Recolor,
            "resize" => Self::Resize,
            "error" => Self::Error,
            "panic" => Self::Panic,
            "hang" => Self::Hang,
            "spin" => Self::Spin,
            "fallback" => Self::Fallback,
            _ => return None,
        })
    }
}

thread_local! {
    static FAULT: Cell<Option<Fault>> = const { Cell::new(None) };
}

/// Makes every scene drawn on this thread from now on show the defect.
pub fn inject(fault: Option<Fault>) {
    FAULT.set(fault);
}

pub struct DoubleEngine {
    backend: Backend,
    adapter: String,
}

pub struct DoubleStage {
    setup: Setup,
    pixels: Vec<[u8; 4]>,
}

impl DoubleStage {
    /// Draws a rectangle. Coordinates may lie outside the stage.
    pub fn rect(&mut self, x: i32, y: i32, width: u32, height: u32, color: [u8; 4]) {
        for row in 0..height {
            for column in 0..width {
                self.blend(offset(x, column), offset(y, row), color);
            }
        }
    }

    /// Draws a picture in its natural size.
    pub fn image(&mut self, x: i32, y: i32, image: &Frame) {
        let width = image.width().max(1);
        for (index, color) in (0..).zip(image.pixels()) {
            self.blend(offset(x, index % width), offset(y, index / width), color);
        }
    }

    fn blend(&mut self, x: i64, y: i64, [r, g, b, a]: [u8; 4]) {
        let (width, height) = (i64::from(self.setup.width), i64::from(self.setup.height));
        if !(0..width).contains(&x) || !(0..height).contains(&y) {
            return;
        }
        let Some(target) = self.pixels.get_mut((y * width + x) as usize) else {
            return;
        };
        let alpha = u32::from(a);
        for (target, source) in target.iter_mut().zip([r, g, b]) {
            let mixed = u32::from(source) * alpha + u32::from(*target) * (255 - alpha);
            *target = ((mixed + 127) / 255) as u8;
        }
    }
}

fn offset(start: i32, distance: u32) -> i64 {
    i64::from(start) + i64::from(distance)
}

fn background(setup: &Setup) -> [u8; 4] {
    let [r, g, b] = setup.background;
    [r, g, b, 255]
}

impl Engine for DoubleEngine {
    const NAME: &'static str = "test-double";
    const IS_DOUBLE: bool = true;

    type Stage = DoubleStage;

    async fn open(backend: Backend) -> Result<Self, SceneError> {
        let backend = if FAULT.get() == Some(Fault::Fallback) {
            match backend {
                Backend::WebGpu => Backend::WebGl2,
                Backend::Metal | Backend::WebGl2 => Backend::WebGpu,
            }
        } else {
            backend
        };
        #[cfg(target_arch = "wasm32")]
        let adapter = if backend == Backend::Metal {
            "none".to_owned()
        } else {
            crate::web::adapter(backend).await?
        };
        #[cfg(not(target_arch = "wasm32"))]
        let adapter = "CPU".to_owned();
        Ok(Self { backend, adapter })
    }

    fn info(&self) -> EngineInfo {
        EngineInfo {
            backend: self.backend,
            adapter: self.adapter.clone(),
        }
    }

    async fn stage(&mut self, setup: &Setup) -> Result<DoubleStage, SceneError> {
        match FAULT.get() {
            Some(Fault::Panic) => panic!("injected panic"),
            Some(Fault::Hang) => std::future::pending().await,
            Some(Fault::Spin) => loop {
                std::hint::spin_loop();
            },
            Some(Fault::Error) => return Err(SceneError::Engine("injected error".to_owned())),
            _ => {}
        }
        Ok(DoubleStage {
            setup: *setup,
            pixels: vec![background(setup); setup.width as usize * setup.height as usize],
        })
    }

    async fn capture(&mut self, stage: DoubleStage) -> Result<Frame, SceneError> {
        let frame = finish(&stage)?;
        #[cfg(target_arch = "wasm32")]
        let frame = crate::web::round_trip(self.backend, &frame).await?;
        Ok(frame)
    }
}

fn finish(stage: &DoubleStage) -> Result<Frame, FrameError> {
    let Setup { width, height, .. } = stage.setup;
    let frame = Frame::new(width, height, stage.pixels.as_flattened().to_vec())?;
    match FAULT.get() {
        Some(Fault::Blank) => Frame::filled(width, height, background(&stage.setup)),
        Some(Fault::Shift) => {
            Ok(frame.map(|x, y, color| frame.pixel((x + 5) % width, y).unwrap_or(color)))
        }
        Some(Fault::Recolor) => Ok(frame.map(|_, _, [r, g, b, a]| [b, g, r, a])),
        Some(Fault::Resize) => {
            let row = width as usize * 4;
            let shorter = &frame.rgba()[..frame.rgba().len() - row];
            Frame::new(width, height - 1, shorter.to_vec())
        }
        _ => Ok(frame),
    }
}

type Context = SceneContext<DoubleEngine>;

/// The scenes of the self-test. Their manifest and pictures are in `selftest/`.
pub const SCENES: &[Scene<DoubleEngine>] = &[
    Scene::new("double-shapes", |cx| Box::pin(shapes(cx))),
    // 100 pixels are 400 bytes per row, which GPU copies have to pad to a multiple of 256.
    Scene::new("double-odd-size", |cx| Box::pin(shapes(cx))).setup(Setup::sized(100, 60)),
    Scene::new("double-asset", |cx| Box::pin(asset(cx))),
    Scene::new("double-faint", |cx| Box::pin(faint(cx))),
    Scene::new("double-hidden", |cx| Box::pin(hidden(cx, false)))
        .control(|cx| Box::pin(hidden(cx, true))),
];

async fn shapes(cx: &mut Context) -> Result<(), SceneError> {
    // Different in every corner, so that a flipped picture cannot match.
    cx.stage.rect(0, 0, 40, 20, [255, 60, 0, 255]);
    cx.stage.rect(60, 0, 40, 10, [255, 255, 0, 255]);
    cx.stage.rect(0, 40, 20, 20, [0, 0, 0, 255]);
    cx.stage.rect(30, 10, 40, 40, [255, 255, 255, 128]);
    Ok(())
}

/// Only uses the size of the asset, because its picture must not end up in our repository.
async fn asset(cx: &mut Context) -> Result<(), SceneError> {
    let (width, height) = Frame::from_png(&cx.assets.load("bunny.png").await?)?.size();
    let block = Frame::filled(width, height, [255, 200, 0, 255])?;
    for (x, y) in [(10, 10), (50, 40), (90, 80)] {
        cx.stage.image(x, y, &block);
    }
    Ok(())
}

/// The colors of `graphics-roundrect`, which the upstream measure takes for equal.
async fn faint(cx: &mut Context) -> Result<(), SceneError> {
    cx.stage.rect(14, 24, 80, 80, [0x22, 0xbb, 0x55, 255]);
    Ok(())
}

async fn hidden(cx: &mut Context, visible: bool) -> Result<(), SceneError> {
    if visible {
        cx.stage.rect(20, 20, 60, 60, [255, 0, 0, 255]);
    }
    Ok(())
}
