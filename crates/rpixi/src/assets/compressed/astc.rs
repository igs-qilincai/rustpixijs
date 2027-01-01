// Ported from PixiJS v8.24.0 src/compressed-textures/astc/parseASTC.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{AlphaMode, AstcBlock, TextureFormat};

use super::{Container, Header, level_length, unsupported};
use crate::assets::AssetError;

const KIND: &str = "ASTC file";
const MAGIC: u32 = 0x5CA1_AB13;
const HEADER_SIZE: usize = 16;

/// The header has no color space, so the application has to know it.
pub fn read(bytes: &[u8], srgb: bool) -> Result<Container, AssetError> {
    let header = Header::new(KIND, bytes);
    let [_, _, _, _, x, y, z, sizes @ ..] = header.array::<HEADER_SIZE>(0)?;
    if header.u32(0)? != MAGIC {
        return Err(header.invalid("it does not begin like one"));
    }
    let [width, height, depth] =
        [0, 3, 6].map(|at| u32::from_le_bytes([sizes[at], sizes[at + 1], sizes[at + 2], 0]));
    if z != 1 || depth != 1 {
        return Err(unsupported(KIND, "3D textures"));
    }
    header.check_size(width, height, 1)?;
    let block = AstcBlock::from_size(x.into(), y.into())
        .ok_or_else(|| header.invalid(format!("there are no blocks of {x}x{y} pixels")))?;
    let format = TextureFormat::Astc { block, srgb };
    let level = header.level(Some(HEADER_SIZE), level_length(format, (width, height), 0))?;
    if level.end != bytes.len() {
        return Err(header.invalid("it is longer than its blocks"));
    }
    Ok(Container {
        format,
        alpha_mode: AlphaMode::Straight,
        width,
        height,
        levels: vec![level],
        lacks_alpha: false,
    })
}
