//! ETC1S uses shared palettes and a pair of independent entropy streams
//! per mip level (color, then optional alpha). Decode both in lockstep
//! so there is no intermediate image or image-sized array of indices.

mod entropy;

use basisu::basislz::{
    etc1s::{Endpoint, Selector, convert_etc1s_to_etc1},
    etc1s_astc::{convert_etc1s_to_astc_4x4, convert_etc1s_to_astc_4x4_rgba},
    etc1s_bc7::{convert_etc1s_to_bc7_m5_alpha, convert_etc1s_to_bc7_m5_color},
    etc1s_etc2::convert_etc1s_to_etc2_eac_a8,
};
use basisu::etc::block::DecoderEtcBlock;
use rpixi_core::interface::TextureFormat;

use super::{file::crc, pause};
use crate::assets::{AssetError, LoadContext};
use entropy::{Slice, Tables, padded};

const KIND: &str = "Basis Universal ETC1S data";

pub(in super::super) struct Source<'a> {
    pub endpoints: (usize, &'a [u8]),
    pub selectors: (usize, &'a [u8]),
    pub models: &'a [u8],
    pub levels: Vec<Level<'a>>,
}

pub(in super::super) struct Level<'a> {
    pub alpha: Option<&'a [u8]>,
    pub checksums: Option<[u16; 2]>,
}

pub(super) struct Decoder<'a> {
    tables: Tables,
    levels: Vec<Level<'a>>,
}

impl<'a> Source<'a> {
    pub(super) fn prepare(self) -> Result<Decoder<'a>, AssetError> {
        let tables = Tables::read(
            self.endpoints.0,
            self.endpoints.1,
            self.selectors.0,
            self.selectors.1,
            self.models,
        )
        .ok_or_else(|| AssetError::invalid(KIND, "invalid palettes or entropy tables"))?;
        Ok(Decoder {
            tables,
            levels: self.levels,
        })
    }
}

type Block<'a> = (&'a Endpoint, &'a Selector);

fn pixels(
    out: &mut [u8],
    (w, h): (usize, usize),
    i: usize,
    (ep, s): Block<'_>,
    alpha: Option<Block<'_>>,
) {
    let columns = w.div_ceil(4);
    let (x, y) = (i % columns * 4, i / columns * 4);
    let colors = DecoderEtcBlock::get_block_colors5(ep.color5, ep.inten5.into());
    let opacity = alpha.map(|(a, v)| {
        (
            DecoderEtcBlock::get_block_colors5_g(a.color5, a.inten5.into()),
            v,
        )
    });
    for dy in 0..4.min(h - y) {
        for dx in 0..4.min(w - x) {
            let index = |sel: &Selector| sel.get_selector(dx as u32, dy as u32) as usize;
            let c = colors[index(s)];
            let a = opacity.map_or(255, |(values, v)| values[index(v)] as u8);
            let j = ((y + dy) * w + x + dx) * 4;
            out[j..j + 4].copy_from_slice(&[c.r(), c.g(), c.b(), a]);
        }
    }
}

fn compressed(
    format: TextureFormat,
    (ep, s): Block<'_>,
    alpha: Option<Block<'_>>,
) -> Result<[u8; 16], AssetError> {
    Ok(match format {
        TextureFormat::Bc7RgbaUnorm => {
            let mut bc7 = convert_etc1s_to_bc7_m5_color(ep, s);
            if let Some((a, v)) = alpha {
                convert_etc1s_to_bc7_m5_alpha(&mut bc7, a, v);
            }
            bc7
        }
        TextureFormat::Astc { .. } => match alpha {
            Some((a, v)) => convert_etc1s_to_astc_4x4_rgba(ep, s, a, v),
            None => convert_etc1s_to_astc_4x4(ep, s),
        },
        TextureFormat::Etc2Rgba8Unorm => {
            let mut rgba = [0; 16];
            let opacity = match alpha {
                Some((a, v)) => convert_etc1s_to_etc2_eac_a8(a, v),
                None => [255, 29, 0x92, 0x49, 0x24, 0x92, 0x49, 0x24],
            };
            rgba[..8].copy_from_slice(&opacity);
            rgba[8..].copy_from_slice(&convert_etc1s_to_etc1(ep, s));
            // Both subblocks share an endpoint. PixiJS's transcoder
            // chooses a horizontal split, unlike the ETC1 checksum.
            rgba[11] |= 1;
            rgba
        }
        _ => return Err(AssetError::invalid(KIND, "unsupported target format")),
    })
}

impl Decoder<'_> {
    pub(super) async fn decode(
        &self,
        level: usize,
        rgb: &[u8],
        (w, h): (u32, u32),
        format: TextureFormat,
        ctx: &LoadContext,
    ) -> Result<Vec<u8>, AssetError> {
        let current = self
            .levels
            .get(level)
            .ok_or_else(|| AssetError::invalid(KIND, "missing level"))?;
        // check_budget already bounded the number of blocks and output bytes.
        let columns = w.div_ceil(4) as usize;
        let count = columns * h.div_ceil(4) as usize;
        let stream = |bytes: &[u8]| {
            if bytes.is_empty() || bytes.len() > count * 8 + 32 {
                return Err(AssetError::invalid(KIND, "invalid slice length"));
            }
            Ok(padded(bytes))
        };
        let color = stream(rgb)?;
        let alpha = current.alpha.map(stream).transpose()?;
        let mut color = Slice::new(&color, &self.tables, columns);
        let mut alpha = alpha.as_ref().map(|b| Slice::new(b, &self.tables, columns));
        let size = format
            .block_size()
            .byte_length(w, h)
            .ok_or_else(|| AssetError::invalid(KIND, "dimensions overflow"))?;
        let mut out = vec![0; size];
        let mut sums = [!0; 2];
        for i in 0..count {
            if i != 0 && i.is_multiple_of(8192) {
                pause(ctx).await;
            }
            let bad = || AssetError::invalid(KIND, format!("invalid block {i} at level {level}"));
            let rgb = color.next(&self.tables, i, count).ok_or_else(bad)?;
            let opacity = alpha
                .as_mut()
                .map(|plane| plane.next(&self.tables, i, count).ok_or_else(bad))
                .transpose()?;
            if current.checksums.is_some() {
                sums[0] = crc(sums[0], &convert_etc1s_to_etc1(rgb.0, rgb.1));
                if let Some((a, v)) = opacity {
                    sums[1] = crc(sums[1], &convert_etc1s_to_etc1(a, v))
                }
            }
            if format == TextureFormat::Rgba8Unorm {
                pixels(&mut out, (w as usize, h as usize), i, rgb, opacity);
            } else {
                out[i * 16..i * 16 + 16].copy_from_slice(&compressed(format, rgb, opacity)?);
            }
        }
        if !color.done() || alpha.is_some_and(|a| !a.done()) {
            return Err(AssetError::invalid(
                KIND,
                "unexpected data or unfinished run",
            ));
        }
        if current
            .checksums
            .is_some_and(|expected| expected != sums.map(|state| !state))
        {
            return Err(AssetError::invalid(
                KIND,
                "incorrect decoded ETC1 slice checksum",
            ));
        }
        Ok(out)
    }
}
