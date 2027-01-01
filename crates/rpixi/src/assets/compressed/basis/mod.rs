//! Decode 2D textures with the block codecs in basisu 0.1.1. Read the
//! container here so that counts and byte ranges are checked before the
//! decoder allocates anything or starts expanding blocks.

use std::time::Duration;

use rpixi_core::interface::{AstcBlock, TextureFormat};

use super::{Container, Header, blocks, extend_blocks, level_length};
use crate::assets::{AssetError, LoadContext};

mod etc1s;
mod file;
mod uastc;
mod zstd;

// Independent of larger limits an application may set. Bound the work
// across all levels, and include the replicated edge blocks in the budget.
const MAX_BLOCKS: u64 = 4 * 1024 * 1024;
const MAX_BYTES: u64 = 256 << 20;

/// PixiJS v8.24.0 src/compressed-textures/basis/worker/basis.worker.ts
/// (MIT, see THIRD_PARTY_NOTICES.md). BC3 is never available without BC7
/// on our devices. The output is unorm even for files marked as sRGB.
pub(super) fn target(ctx: &LoadContext) -> TextureFormat {
    [
        TextureFormat::Bc7RgbaUnorm,
        TextureFormat::Astc {
            block: AstcBlock::B4x4,
            srgb: false,
        },
        TextureFormat::Etc2Rgba8Unorm,
    ]
    .into_iter()
    .find(|format| ctx.supports_format(*format))
    .unwrap_or(TextureFormat::Rgba8Unorm)
}

enum Source<'a> {
    Uastc { zstd: bool },
    Etc1s(etc1s::Source<'a>),
}

pub(super) async fn read(
    bytes: &[u8],
    ctx: &LoadContext,
) -> Result<(Container, Vec<Vec<u8>>), AssetError> {
    let header = Header::new("Basis Universal file", bytes);
    let (container, source) = file::parse(header, target(ctx))?;
    check_budget(&container, ctx)?;
    file::verify(header, &container, ctx).await?;
    transcode(header, container, source, ctx).await
}

pub(super) async fn read_ktx2(
    bytes: &[u8],
    image: Container,
    zstd: bool,
    ctx: &LoadContext,
) -> Result<(Container, Vec<Vec<u8>>), AssetError> {
    check_budget(&image, ctx)?;
    transcode(
        Header::new("KTX2 file", bytes),
        image,
        Source::Uastc { zstd },
        ctx,
    )
    .await
}

fn dimensions(width: u32, height: u32, level: u32) -> (u32, u32) {
    ((width >> level).max(1), (height >> level).max(1))
}

fn check_budget(image: &Container, ctx: &LoadContext) -> Result<(), AssetError> {
    let (w, h) = image.whole_size();
    ctx.limits().check_image(w, h)?;
    let mut count = 0;
    let mut bytes = 0;
    for level in 0..image.levels.len() as u32 {
        let (width, height) = dimensions(w, h, level);
        count += u64::from(width.div_ceil(4)) * u64::from(height.div_ceil(4));
        if count > MAX_BLOCKS {
            return Err(AssetError::TooLarge {
                what: "the number of Basis blocks".into(),
                limit: MAX_BLOCKS,
            });
        }
        bytes += level_length(image.format, (w, h), level).map_or(MAX_BYTES + 1, |n| n as u64);
        if bytes > MAX_BYTES {
            return Err(AssetError::TooLarge {
                what: "the transcoded Basis texture".into(),
                limit: MAX_BYTES,
            });
        }
    }
    Ok(())
}

async fn transcode(
    header: Header<'_>,
    image: Container,
    encoding: Source<'_>,
    ctx: &LoadContext,
) -> Result<(Container, Vec<Vec<u8>>), AssetError> {
    let zstd = matches!(encoding, Source::Uastc { zstd: true });
    let decoder = match encoding {
        Source::Uastc { .. } => None,
        Source::Etc1s(source) => Some(source.prepare()?),
    };
    let (w, h) = image.whole_size();
    let block = image.format.block_size();
    let mut levels = Vec::with_capacity(image.levels.len());
    for (level, range) in (0..).zip(&image.levels) {
        let size = dimensions(image.width, image.height, level);
        let wanted = dimensions(w, h, level);
        let source = header
            .bytes
            .get(range.clone())
            .ok_or_else(|| header.truncated())?;
        let expanded;
        let source = if zstd {
            // check_budget already limited every dimension and the total block count.
            let length = size.0.div_ceil(4) as usize * size.1.div_ceil(4) as usize * 16;
            expanded = zstd::decode(source, length, ctx).await?;
            &expanded[..]
        } else {
            source
        };
        let mut data = if let Some(decoder) = &decoder {
            decoder
                .decode(level as usize, source, size, image.format, ctx)
                .await?
        } else {
            uastc::decode(source, size, image.format, ctx).await?
        };
        if blocks(block, size) != blocks(block, wanted) {
            data = extend_blocks(&data, block, blocks(block, size), blocks(block, wanted));
        }
        levels.push(data);
    }
    Ok((image, levels))
}

// Yield a task on the browser as well as allowing the native loader to
// handle other requests or cancellation while decoding a large image.
async fn pause(ctx: &LoadContext) {
    ctx.sleep(Duration::ZERO).await;
}
