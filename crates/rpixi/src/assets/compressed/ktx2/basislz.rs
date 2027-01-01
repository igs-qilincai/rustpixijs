//! KTX 2.0, Basis Universal ETC1S format and Appendix C (BasisLZ).
//! https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html

use super::super::basis::{self, Source, etc1s};
use super::{Container, Header, KIND, LEVEL_ENTRY_SIZE, LEVEL_INDEX, metadata, unsupported};
use crate::assets::{AssetError, LoadContext};

/// Number of slices is determined by the sample descriptors. Earlier
/// writers left bytesPlane zero when using supercompression.
fn second_plane(header: Header<'_>, start: usize) -> Result<bool, AssetError> {
    let size = header.u32(52)? as usize;
    if !matches!(size, 44 | 60) || header.bytes[start + 12] != 163 {
        return Err(unsupported(
            KIND,
            "a Basis Universal format other than ETC1S with BasisLZ",
        ));
    }
    // metadata has already checked the entire descriptor's range.
    let dfd = &header.bytes[start..start + size];
    let two = size == 60;
    let planes = header.u64(start + 20)?;
    if header.u32(start)? as usize != size
        || header.u32(start + 4)? != 0
        || dfd[8..12] != [2, 0, (size - 4) as u8, 0]
        || !matches!(dfd[14], 1 | 2)
        || dfd[15] > 1
        || dfd[16..20] != [3, 3, 0, 0]
        || planes != 0 && planes != if two { 0x0808 } else { 8 }
        || !matches!(dfd[31], 0 | 3)
        || two && !matches!((dfd[31], dfd[47]), (0, 15) | (3, 4))
    {
        return Err(header.invalid("inconsistent ETC1S data format descriptor"));
    }
    for (i, sample) in dfd[28..].as_chunks::<16>().0.iter().enumerate() {
        if sample[..3] != [(i * 64) as u8, 0, 63]
            || sample[4..12] != [0; 8]
            || sample[12..] != [255; 4]
        {
            return Err(header.invalid("invalid ETC1S sample descriptor"));
        }
    }
    Ok(two)
}

pub(super) fn parse<'a>(
    header: Header<'a>,
    width: u32,
    height: u32,
    count: u32,
    ctx: &LoadContext,
) -> Result<(Container, Source<'a>), AssetError> {
    let count = count as usize;
    let index_end = LEVEL_INDEX + count * LEVEL_ENTRY_SIZE;
    let (alpha_mode, metadata_end) = metadata(&header, index_end)?;
    let two = second_plane(header, index_end)?;
    let data = header.level(
        usize::try_from(header.u64(64)?).ok(),
        usize::try_from(header.u64(72)?).ok(),
    )?;
    // This loader accepts a single 2D image per level. The fixed
    // 20-byte header therefore precedes exactly count image records.
    let directory = 20 + 20 * count;
    if metadata_end.checked_next_multiple_of(8) != Some(data.start) || data.len() < directory {
        return Err(header.invalid("invalid BasisLZ global data range"));
    }
    let global = Header::new(KIND, &header.bytes[data.clone()]);
    if global.u32(16)? != 0 {
        return Err(unsupported(KIND, "extended BasisLZ data"));
    }
    let mut offset = directory;
    let mut take = |at| {
        let range = global.level(Some(offset), Some(global.u32(at)? as usize))?;
        offset = range.end;
        Ok::<_, AssetError>(&global.bytes[range])
    };
    let mut source = etc1s::Source {
        endpoints: (u16::from_le_bytes(global.array(0)?) as usize, take(4)?),
        selectors: (u16::from_le_bytes(global.array(2)?) as usize, take(8)?),
        models: take(12)?,
        levels: Vec::with_capacity(count),
    };
    if offset != data.len() {
        return Err(header.invalid("unexpected bytes after the BasisLZ tables"));
    }
    let mut levels = Vec::with_capacity(count);
    let mut end = header.bytes.len();
    for i in 0..count {
        let record = 20 + i * 20;
        let color = global.u32(record + 8)? as usize;
        let alpha = global.u32(record + 16)? as usize;
        let entry = LEVEL_INDEX + i * LEVEL_ENTRY_SIZE;
        let length = color.checked_add(alpha).ok_or_else(|| header.truncated())?;
        if global.u32(record)? != 0
            || global.u32(record + 4)? != 0
            || color == 0
            || two != (alpha != 0)
            || global.u32(record + 12)? as usize != if two { color } else { 0 }
            || header.u64(entry + 8)? != length as u64
            || header.u64(entry + 16)? != 0
        {
            return Err(header.invalid(format!("invalid BasisLZ slices at mipmap level {i}")));
        }
        let range = header.level(usize::try_from(header.u64(entry)?).ok(), Some(length))?;
        if range.start < data.end || range.end != end {
            return Err(header.invalid(format!("mipmap level {i} is misplaced")));
        }
        end = range.start;
        // The checked range covers both planes.
        let split = range.start + color;
        levels.push(range.start..split);
        source.levels.push(etc1s::Level {
            alpha: two.then(|| &header.bytes[split..range.end]),
            checksums: None,
        });
    }
    // Supercompressed levels have no mip padding.
    if end != data.end {
        return Err(header.invalid("unexpected bytes before BasisLZ levels"));
    }
    Ok((
        Container {
            format: basis::target(ctx),
            alpha_mode,
            width,
            height,
            levels,
            lacks_alpha: false,
        },
        Source::Etc1s(source),
    ))
}
