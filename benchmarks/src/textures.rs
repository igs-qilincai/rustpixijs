//! Images that both sides compute, so that nothing has to be loaded. `page/textures.js` has the same.

use rpixi_core::interface::{Texture, TextureDescriptor, TextureFrame, TextureLibrary};
use rpixi_core::shapes::Rectangle;

use crate::scene::Error;

/// Width and height of each picture.
pub const SIDE: u32 = 16;
const COLUMNS: u32 = 8;

/// A disc without half transparent pixels, so it does not matter who multiplies with alpha.
fn pixel(index: u32, x: u32, y: u32) -> [u8; 4] {
    let [dx, dy] = [x, y].map(|place| 2 * place as i32 + 1 - SIDE as i32);
    if dx * dx + dy * dy > (SIDE * SIDE) as i32 {
        return [0; 4];
    }
    let [red, green] = [64 + index * 53 % 192, 64 + index * 97 % 192];
    [red as u8, green as u8, (96 + x * 8) as u8, 255]
}

/// Pictures that share one source, like those of a spritesheet.
pub fn sheet(library: &mut TextureLibrary, count: u32) -> Result<Vec<Texture>, Error> {
    let rows = count.div_ceil(COLUMNS);
    let (width, height) = (COLUMNS * SIDE, rows * SIDE);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.extend(pixel(x / SIDE + y / SIDE * COLUMNS, x % SIDE, y % SIDE));
        }
    }
    let source = library.create(TextureDescriptor::new(width, height), pixels)?;
    let part = |index: u32| {
        let [x, y] = [index % COLUMNS * SIDE, index / COLUMNS * SIDE].map(|place| place as f32);
        let frame = TextureFrame {
            frame: Some(Rectangle::new(x, y, SIDE as f32, SIDE as f32)),
            ..TextureFrame::default()
        };
        Texture::new(source, frame)
    };
    Ok((0..count).map(part).collect())
}

/// Pictures with a source each, like files that are loaded one by one.
pub fn singles(library: &mut TextureLibrary, count: u32) -> Result<Vec<Texture>, Error> {
    let single = |index| {
        let places = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| [x, y]));
        let pixels = places.flat_map(|[x, y]| pixel(index, x, y)).collect();
        let source = library.create(TextureDescriptor::new(SIDE, SIDE), pixels)?;
        Ok(Texture::from(source))
    };
    (0..count).map(single).collect()
}
