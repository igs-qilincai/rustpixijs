//! Layout from Basis Universal's transcoder/basisu_file_headers.h.
//! Version 0x13 has a 77-byte header and 23 bytes per slice.

use rpixi_core::interface::{AlphaMode, TextureFormat};

use super::{Container, Header, Source, dimensions, etc1s, pause};
use crate::assets::compressed::unsupported;
use crate::assets::{AssetError, LoadContext};

const HEADER: usize = 77;
const SLICE: usize = 23;

impl Header<'_> {
    fn word(&self, at: usize) -> Result<u16, AssetError> {
        self.array(at).map(u16::from_le_bytes)
    }

    fn short_count(&self, at: usize) -> Result<u32, AssetError> {
        let [a, b, c] = self.array(at)?;
        Ok(u32::from_le_bytes([a, b, c, 0]))
    }
}

pub(super) fn parse(
    header: Header<'_>,
    format: TextureFormat,
) -> Result<(Container, Source<'_>), AssetError> {
    let raw = header
        .bytes
        .get(..HEADER)
        .ok_or_else(|| header.truncated())?;
    if !raw.starts_with(b"sB") || header.word(2)? != 0x13 || header.word(4)? != HEADER as u16 {
        return Err(header.invalid("unknown signature, version or header size"));
    }
    if header.u32(8)? as usize != header.bytes.len() - HEADER
        || header.word(6)? != !crc(!0, &raw[8..])
    {
        return Err(header.invalid("wrong size or header checksum"));
    }
    if header.short_count(17)? != 1 || raw[23] != 0 {
        return Err(unsupported(header.kind, "arrays, video or cube maps"));
    }
    // Both codecs allow sRGB (bit 4) and alpha (bit 2). ETC1S
    // additionally sets bit 0 and carries alpha in separate slices.
    let flags = header.word(21)?;
    let etc = match raw[20] {
        0 if flags & !0x14 == 1 => true,
        1 if flags & !0x14 == 0 => false,
        _ => {
            return Err(unsupported(
                header.kind,
                "a codec or flags other than 2D UASTC LDR or ETC1S",
            ));
        }
    };
    if (!etc && raw[39..65].iter().any(|&b| b != 0)) || raw[69..].iter().any(|&b| b != 0) {
        return Err(unsupported(
            header.kind,
            "external codebooks or extended data",
        ));
    }
    let planes = if etc && flags & 4 != 0 { 2 } else { 1 };
    let slices = header.short_count(14)?;
    let levels = slices / planes;
    let descriptors = header.u32(65)? as usize;
    if !slices.is_multiple_of(planes) || levels == 0 || levels > 16 || descriptors != HEADER {
        return Err(header.invalid("invalid slice directory"));
    }
    let directory = header.level(Some(descriptors), Some(slices as usize * SLICE))?;
    let width = u32::from(header.word(descriptors + 5)?);
    let height = u32::from(header.word(descriptors + 7)?);
    header.check_size(width, height, levels)?;
    let mut next = directory.end;
    let mut source = if etc {
        let mut take = |offset, length: u32| {
            let range = header.level(Some(header.u32(offset)? as usize), Some(length as usize))?;
            if range.start != next {
                return Err(header.invalid("noncontiguous codebooks"));
            }
            next = range.end;
            Ok(&header.bytes[range])
        };
        Source::Etc1s(etc1s::Source {
            endpoints: (
                header.word(39)? as usize,
                take(41, header.short_count(45)?)?,
            ),
            selectors: (
                header.word(48)? as usize,
                take(50, header.short_count(54)?)?,
            ),
            models: take(57, header.u32(61)?)?,
            levels: Vec::new(),
        })
    } else {
        Source::Uastc { zstd: false }
    };
    let mut ranges = Vec::new();
    for level in 0..levels {
        let (w, h) = dimensions(width, height, level);
        let (x, y) = (w.div_ceil(4), h.div_ceil(4));
        let mut current = etc1s::Level {
            alpha: None,
            checksums: None,
        };
        let mut sums = [0; 2];
        for plane in 0..planes {
            let at = descriptors + (level * planes + plane) as usize * SLICE;
            let length = header.u32(at + 17)?;
            if header.short_count(at)? != 0
                || header.bytes[at + 3] != level as u8
                || header.bytes[at + 4] & !1 != 0
                || etc && header.bytes[at + 4] != plane as u8
                || u32::from(header.word(at + 5)?) != w
                || u32::from(header.word(at + 7)?) != h
                || u32::from(header.word(at + 9)?) != x
                || u32::from(header.word(at + 11)?) != y
                || !etc && u64::from(length) != u64::from(x) * u64::from(y) * 16
            {
                return Err(header.invalid(format!("inconsistent slice at mipmap level {level}")));
            }
            let range = header.level(Some(header.u32(at + 13)? as usize), Some(length as usize))?;
            if range.start != next {
                return Err(header.invalid("noncontiguous slice data"));
            }
            next = range.end;
            sums[plane as usize] = header.word(at + 21)?;
            if plane == 0 {
                ranges.push(range)
            } else {
                current.alpha = Some(&header.bytes[range]);
            }
        }
        if let Source::Etc1s(etc) = &mut source {
            current.checksums = Some(sums);
            etc.levels.push(current);
        }
    }
    if next != header.bytes.len() {
        return Err(header.invalid("unreferenced data after the last mipmap level"));
    }
    Ok((
        Container {
            format,
            alpha_mode: AlphaMode::Straight,
            width,
            height,
            levels: ranges,
            lacks_alpha: false,
        },
        source,
    ))
}

/// CRC-16/GENIBUS, with an initial value of 0xffff and a final inversion.
/// Keep the bounds checks independent of the checksum.
pub(super) fn crc(mut state: u16, bytes: &[u8]) -> u16 {
    const TABLE: [u16; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < table.len() {
            let mut value = (i as u16) << 8;
            let mut j = 0;
            while j < 8 {
                value = (value << 1) ^ if value & 0x8000 == 0 { 0 } else { 0x1021 };
                j += 1;
            }
            table[i] = value;
            i += 1;
        }
        table
    };
    for &byte in bytes {
        state = (state << 8) ^ TABLE[usize::from((state >> 8) as u8 ^ byte)];
    }
    state
}

async fn checksum(bytes: &[u8], ctx: &LoadContext) -> u16 {
    let mut state = !0;
    for (i, chunk) in bytes.chunks(512 << 10).enumerate() {
        if i != 0 {
            pause(ctx).await;
        }
        state = crc(state, chunk);
    }
    !state
}

pub(super) async fn verify(
    header: Header<'_>,
    image: &Container,
    ctx: &LoadContext,
) -> Result<(), AssetError> {
    if header.word(12)? != checksum(&header.bytes[HEADER..], ctx).await {
        return Err(header.invalid("incorrect data checksum"));
    }
    // ETC1S slice checksums cover decoded ETC1 blocks, checked in
    // etc1s::Decoder as they become available.
    if header.bytes[20] == 0 {
        return Ok(());
    }
    let first = header.u32(65)? as usize;
    for (i, range) in image.levels.iter().enumerate() {
        if header.word(first + i * SLICE + 21)? != checksum(&header.bytes[range.clone()], ctx).await
        {
            return Err(header.invalid(format!("incorrect slice checksum at mipmap level {i}")));
        }
    }
    Ok(())
}
