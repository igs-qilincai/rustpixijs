// Ported from PixiJS v8.24.0 examples/sprite_svg_custom-data.ts.

use rpixi::assets::AssetData;

use super::sprite_svg::{SETUP, show_tiger};
use crate::demo::Demo;

pub const DEMO: Demo = Demo::new("sprite_svg_custom-data", |cx, demo| {
    show_tiger(cx, demo, AssetData::new().with("resolution", 4));
    Ok(())
})
.with_setup(SETUP);
