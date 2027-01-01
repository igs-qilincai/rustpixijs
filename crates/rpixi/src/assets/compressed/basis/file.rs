//! Layout from Basis Universal's transcoder/basisu_file_headers.h.
//! Version 0x13 has a 77-byte header and 23 bytes per slice.

use rpixi_core::interface::{AlphaMode, TextureFormat};

use super::{Container, Header, dimensions, pause};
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

pub(super) fn parse(header: Header<'_>, format: TextureFormat) -> Result<Container, AssetError> {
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
    let flags = header.word(21)?;
    if raw[20] != 1 || flags & !0x14 != 0 {
        return Err(unsupported(
            header.kind,
            "a codec or flags other than 2D UASTC LDR",
        ));
    }
    if raw[39..65].iter().chain(&raw[69..]).any(|&b| b != 0) {
        return Err(unsupported(header.kind, "codebooks or extended UASTC data"));
    }
    let levels = header.short_count(14)?;
    let descriptors = header.u32(65)? as usize;
    if levels == 0 || levels > 16 || descriptors != HEADER {
        return Err(header.invalid("invalid slice directory"));
    }
    let directory = header.level(Some(descriptors), Some(levels as usize * SLICE))?;
    let width = u32::from(header.word(descriptors + 5)?);
    let height = u32::from(header.word(descriptors + 7)?);
    header.check_size(width, height, levels)?;
    let mut next = directory.end;
    let mut ranges = Vec::new();
    for level in 0..levels {
        let at = descriptors + level as usize * SLICE;
        let (w, h) = dimensions(width, height, level);
        let (x, y) = (w.div_ceil(4), h.div_ceil(4));
        let length = header.u32(at + 17)?;
        if header.short_count(at)? != 0
            || header.bytes[at + 3] != level as u8
            || header.bytes[at + 4] & !1 != 0
            || u32::from(header.word(at + 5)?) != w
            || u32::from(header.word(at + 7)?) != h
            || u32::from(header.word(at + 9)?) != x
            || u32::from(header.word(at + 11)?) != y
            || u64::from(length) != u64::from(x) * u64::from(y) * 16
        {
            return Err(header.invalid(format!("inconsistent slice at mipmap level {level}")));
        }
        let range = header.level(Some(header.u32(at + 13)? as usize), Some(length as usize))?;
        if range.start != next {
            return Err(header.invalid("noncontiguous slice data"));
        }
        next = range.end;
        ranges.push(range);
    }
    if next != header.bytes.len() {
        return Err(header.invalid("unreferenced data after the last mipmap level"));
    }
    Ok(Container {
        format,
        alpha_mode: AlphaMode::Straight,
        width,
        height,
        levels: ranges,
        lacks_alpha: false,
    })
}

/// CRC-16/GENIBUS, with an initial value of 0xffff and a final inversion.
/// Keep the bounds checks independent of the checksum.
fn crc(mut state: u16, bytes: &[u8]) -> u16 {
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
    let first = header.u32(65)? as usize;
    for (i, range) in image.levels.iter().enumerate() {
        if header.word(first + i * SLICE + 21)? != checksum(&header.bytes[range.clone()], ctx).await
        {
            return Err(header.invalid(format!("incorrect slice checksum at mipmap level {i}")));
        }
    }
    Ok(())
}
