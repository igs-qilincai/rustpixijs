// Ported from PixiJS v8.24.0 tests/visual/scenes/text-bitmap/bitmap-text.scene.ts, text/text-filter-style.scene.ts,
// text/tagged/text-filter-style-tagged.scene.ts and text-split/text-filter-style{,-tagged}-split.scene.ts (MIT, see
// THIRD_PARTY_NOTICES.md).
//! Texts with filters, in their style or on their node, and with blend modes that read what is behind them.

use std::rc::Rc;

use rpixi_core::interface::{BlendMode, Effects, Filter, NodeId};
use rpixi_core::scene::{Scene as Nodes, Sprite};
use rpixi_render::filter::{AlphaFilter, BlurFilter};
use rpixi_text::style::TextStyle;

use super::kinds::{Kind, Kinds, kinds, load_fonts};
use super::painted::tiles;
use super::{LOADED, SANS, add_bitmap, colored, stroked, style, tags};
use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::Scene;

fn add_filter(scene: &mut Nodes, node: NodeId, filter: Filter) -> Result<(), SceneError> {
    let effects = Effects {
        filters: Some([filter].into()),
        ..Effects::default()
    };
    Ok(scene.set_effects(node, effects)?)
}

pub const TINTED: Scene = Scene::new("bitmap-text", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let canvas = TextStyle {
            letter_spacing: 5.0,
            line_height: 20.0,
            ..colored(LOADED, 12.0, "white")
        };
        Kind::Text.show(stage, "Im canvas 🔥", canvas, [0.0; 2])?;
        let bitmap = TextStyle {
            letter_spacing: 5.0,
            ..style(LOADED, 16.0)
        };
        let text = add_bitmap(stage, "Im dynamic \nbitmap 🔥", bitmap, [0.0, 30.0])?;
        let scene = stage.scene();
        scene.set_tint(text, [255, 0, 0])?;
        add_filter(scene, text, AlphaFilter::new(0.5).filter())
    })
});

fn blurred(text_style: TextStyle) -> TextStyle {
    let filter = BlurFilter::default();
    filter.set_quality(3);
    TextStyle {
        filters: Some(Rc::new([filter.filter()])),
        ..text_style
    }
}

pub const STYLE: Kinds = kinds!("text-filter-style", build in_style);

async fn in_style(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let style = blurred(colored(SANS, 100.0, "white"));
    kind.show(stage, "HI", style, [0.0; 2]).map(drop)
}

pub const TAGGED: Kinds = kinds!("text-filter-style-tagged", build in_tagged_style);

async fn in_tagged_style(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let style = TextStyle {
        tag_styles: tags([("red", "red"), ("blue", "blue")]),
        ..blurred(colored(SANS, 100.0, "white"))
    };
    let text = "<red>H</red><blue>I</blue>";
    kind.show(stage, text, style, [0.0; 2]).map(drop)
}

/// Not from upstream. Every kind of text in front of something colorful, with each way to read or filter it.
pub const EFFECTS: Scene = Scene::new("m4-text-effects", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let tiles = tiles(stage, [300, 200], 25)?;
        let root = stage.root;
        let scene = stage.scene();
        let tiles = scene.create(Sprite::new(tiles));
        scene.add_child(root, tiles)?;
        let outlined = || TextStyle {
            stroke: stroked("black", 4.0),
            ..colored(SANS, 32.0, "orange")
        };
        let rows = [
            (Kind::Text, "Text"),
            (Kind::Bitmap, "Bitmap"),
            (Kind::Split, "Split"),
            (Kind::SplitBitmap, "Pieces"),
        ];
        for ((kind, text), y) in rows.into_iter().zip([5.0, 55.0, 105.0, 155.0]) {
            let node = kind.show(stage, text, outlined(), [5.0, y])?.node();
            stage.scene().set_blend(node, BlendMode::Difference)?;
            let node = kind.show(stage, text, outlined(), [105.0, y])?.node();
            stage.scene().set_blend(node, BlendMode::Overlay)?;
            let node = kind.show(stage, text, outlined(), [205.0, y])?.node();
            let scene = stage.scene();
            scene.set_alpha(node, 0.8)?;
            add_filter(scene, node, BlurFilter::new(2.0).filter())?;
        }
        Ok(())
    })
})
.setup(Setup::sized(300, 200));
