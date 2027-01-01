// Ported from PixiJS v8.24.0 tests/visual/scenes/text-bitmap/{bitmap-text-glyphless-wordbreak,bitmap-text-no-base-xml,
// bitmap-text-no-base,msdf-text,sdf-text}.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).
//! Fonts from files.

use std::f32::consts::FRAC_PI_4;
use std::rc::Rc;

use rpixi::assets::BitmapFont;
use rpixi_core::interface::NodeId;

use super::{add_anchored, style};
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

/// A white text in a font that is loaded first.
struct Sample {
    file: &'static str,
    family: &'static str,
    font_size: f32,
    text: &'static str,
    anchor: f32,
    position: [f32; 2],
}

async fn show(cx: &mut SceneContext, sample: Sample) -> Result<NodeId, SceneError> {
    let _: Rc<BitmapFont> = cx.stage.load(sample.file).await?;
    let style = style(sample.family, sample.font_size);
    let anchor = [sample.anchor; 2];
    add_anchored(&mut cx.stage, sample.text, style, anchor, sample.position)
}

/// The font has no glyph for the no-break space.
pub const GLYPHLESS_WORD_BREAK: Scene = Scene::new("bitmap-text-glyphless-wordbreak", |cx| {
    Box::pin(async {
        let sample = Sample {
            file: "fonts/msdf/Roboto-Regular.fnt",
            family: "Roboto-Regular",
            font_size: 32.0,
            text: "ABC\u{a0}X",
            anchor: 0.0,
            position: [4.0, 40.0],
        };
        show(cx, sample).await.map(drop)
    })
});

pub const NO_BASE_XML: Scene = Scene::new("bitmap-text-no-base-xml", |cx| {
    Box::pin(no_base(cx, "fonts/font-xml-no-base.fnt", "fontXMLNoBase"))
});

pub const NO_BASE: Scene = Scene::new("bitmap-text-no-base", |cx| {
    Box::pin(no_base(cx, "fonts/font-text-no-base.fnt", "fontTextNoBase"))
});

async fn no_base(
    cx: &mut SceneContext,
    file: &'static str,
    family: &'static str,
) -> Result<(), SceneError> {
    let sample = Sample {
        file,
        family,
        font_size: 24.0,
        text: "ABCD",
        anchor: 0.0,
        position: [8.0, 8.0],
    };
    show(cx, sample).await.map(drop)
}

pub const MSDF: Scene = Scene::new("msdf-text", |cx| {
    Box::pin(async {
        let sample = Sample {
            file: "fonts/msdf/Roboto-Regular.fnt",
            family: "Roboto-Regular",
            font_size: 70.0,
            text: "MXA",
            anchor: 0.5,
            position: [64.0, 64.0],
        };
        let text = show(cx, sample).await?;
        Ok(cx.stage.scene().set_rotation(text, FRAC_PI_4)?)
    })
});

pub const SDF: Scene = Scene::new("sdf-text", |cx| {
    Box::pin(async {
        let sample = Sample {
            file: "fonts/sdf/comicsdf.fnt",
            family: "comicsdf",
            font_size: 150.0,
            text: "M",
            anchor: 0.0,
            position: [-3.0, -50.0],
        };
        show(cx, sample).await.map(drop)
    })
});
