// Ported from PixiJS v8.24.0 tests/visual/scenes/text-bitmap/bitmap-text-orient-texture.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::assets::Spritesheet;
use rpixi_text::bitmap_font::{
    BitmapChar, BitmapFontData, BitmapFontPage, DistanceField, DistanceFieldKind,
};
use rpixi_text::bitmap_library::BitmapFontLibrary;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::style::TextStyle;

use super::frame;
use crate::engine::SceneError;
use crate::scene::Scene;

const FAMILY: &str = "MyCustomFont";

pub const SCENE: Scene = Scene::new("bitmap-text-orient-texture", |cx| {
    Box::pin(async {
        let sheet: Rc<Spritesheet> = cx.stage.load("fonts/font-spritesheet.json").await?;
        let page = frame(&sheet, "fontsdf-copy.png")?;
        let root = cx.stage.root;
        let scene = cx.stage.scene();
        scene
            .resources
            .get_mut::<BitmapFontLibrary>()
            .map_err(|error| SceneError::Engine(error.to_string()))?
            .add([FAMILY], &font(), vec![page], &mut scene.textures);
        let style = TextStyle {
            font_family: vec![FAMILY.to_owned()],
            font_size: 42.0,
            ..BitmapText::default_style()
        };
        let text = scene.create_view(BitmapText::new("A", style));
        Ok(scene.add_child(root, text)?)
    })
});

fn font() -> BitmapFontData {
    let glyph = BitmapChar {
        id: 65,
        page: 0,
        x: 248.0,
        y: 74.0,
        width: 29.0,
        height: 35.0,
        x_offset: 1.0,
        y_offset: 6.0,
        x_advance: 31.0,
        ..Default::default()
    };
    BitmapFontData {
        font_family: FAMILY.to_owned(),
        font_size: 42.0,
        line_height: 45.0,
        base_line_offset: 6.0,
        distance_field: Some(DistanceField {
            kind: DistanceFieldKind::Sdf,
            range: 4.0,
        }),
        pages: vec![BitmapFontPage {
            id: 0,
            file: String::new(),
        }],
        chars: [("A".to_owned(), glyph)].into(),
    }
}
