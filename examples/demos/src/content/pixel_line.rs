// Ported from PixiJS v8.24.0 src/scene/__docs__/examples/pixelLine.ts (MIT, see THIRD_PARTY_NOTICES.md).

use crate::demo::Demo;
use crate::objects::graphics_pixel_line_antialiasing as grid;

pub const DEMO: Demo = Demo::new("pixelLine", grid::start).with_setup(grid::DEMO.setup);
