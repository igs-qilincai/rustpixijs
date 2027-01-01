//! Decode one 16-byte UASTC LDR block at a time. The output is either
//! another 4 by 4 block or the pixels inside the image's logical bounds.

use crate::assets::{AssetError, LoadContext};
use basisu::etc::uastc_to_etc2::transcode_uastc_to_etc2_rgba;
use basisu::uastc::{
    astc_pack::transcode_uastc_to_astc, bc7::transcode_uastc_to_bc7, unpack::unpack_uastc,
};
use rpixi_core::interface::TextureFormat;

use super::pause;

const KIND: &str = "Basis Universal UASTC level";

pub(super) async fn decode(
    source: &[u8],
    (w, h): (u32, u32),
    format: TextureFormat,
    ctx: &LoadContext,
) -> Result<Vec<u8>, AssetError> {
    let cols = w.div_ceil(4) as usize;
    let (blocks, rest) = source.as_chunks::<16>();
    if !rest.is_empty() || cols.checked_mul(h.div_ceil(4) as usize) != Some(blocks.len()) {
        return Err(AssetError::invalid(KIND, "wrong block count"));
    }
    let size = format
        .block_size()
        .byte_length(w, h)
        .ok_or_else(|| AssetError::invalid(KIND, "dimensions overflow"))?;
    let mut out = vec![0; size];
    for (i, block) in blocks.iter().enumerate() {
        if i != 0 && i.is_multiple_of(8192) {
            pause(ctx).await;
        }
        let bad = || AssetError::invalid(KIND, format!("invalid block {i}"));
        let converted = match format {
            TextureFormat::Bc7RgbaUnorm => transcode_uastc_to_bc7(block),
            TextureFormat::Etc2Rgba8Unorm => transcode_uastc_to_etc2_rgba(block),
            TextureFormat::Astc { .. } => transcode_uastc_to_astc(block),
            TextureFormat::Rgba8Unorm => {
                let pixels = unpack_uastc(block, false).ok_or_else(bad)?;
                let (x, y) = (i % cols * 4, i / cols * 4);
                let width = (w as usize - x).min(4);
                let height = (h as usize - y).min(4);
                for dy in 0..height {
                    let at = ((y + dy) * w as usize + x) * 4;
                    for dx in 0..width {
                        let c = pixels[dy * 4 + dx];
                        let pos = at + dx * 4;
                        out[pos..pos + 4].copy_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
                    }
                }
                continue;
            }
            _ => return Err(AssetError::invalid(KIND, "unsupported target format")),
        };
        out[i * 16..i * 16 + 16].copy_from_slice(&converted.ok_or_else(bad)?);
    }
    Ok(out)
}
