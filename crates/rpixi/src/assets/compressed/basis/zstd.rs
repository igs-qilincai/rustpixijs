//! Decode a single, independent Zstandard frame per KTX2 UASTC level.
//! The outer index gives the exact output size. The frame can omit it.

use std::io::Read;

use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};

use super::{MAX_BLOCKS, pause};
use crate::assets::{AssetError, LoadContext};

const WINDOW: u64 = 8 << 20;

fn bad(reason: &str) -> AssetError {
    AssetError::invalid("KTX2 Zstandard level", reason)
}

pub(super) async fn decode(
    mut input: &[u8],
    expected: usize,
    ctx: &LoadContext,
) -> Result<Vec<u8>, AssetError> {
    // The number of *uncompressed* UASTC blocks was checked before entering
    // this decoder. Also cap the compressed input and the number of Zstd
    // blocks so that empty blocks cannot consume unbounded time.
    if expected == 0
        || expected > MAX_BLOCKS as usize * 16
        || input.len() > expected + expected / 8 + 256
    {
        return Err(bad("invalid compressed or expanded length"));
    }
    let max_blocks = expected.div_ceil(16 << 10) + 16;
    let flags = *input.get(4).ok_or_else(|| bad("missing frame header"))?;
    // RFC 8878 section 3.1.1.1.1. The reserved bit must be zero. No dictionaries.
    if flags & 0x0b != 0 {
        return Err(bad("unsupported frame flags"));
    }
    let mut decoder = FrameDecoder::new();
    decoder.set_max_window_size(WINDOW);
    decoder
        .init(&mut input)
        .map_err(|_| bad("invalid header or excessive window"))?;
    // A single-segment frame always has a content size, even for the smallest encoding.
    if flags & 0xe0 != 0 && decoder.content_size() != expected as u64 {
        return Err(bad("wrong frame content size"));
    }
    let mut out = Vec::new();
    while !decoder.is_finished() {
        let count = decoder.blocks_decoded();
        if count >= max_blocks {
            return Err(bad("too many blocks"));
        }
        if count > 0 && count.is_multiple_of(4) {
            pause(ctx).await;
        }
        // One block is at most 128 KiB. The decoder also keeps a bounded
        // history window until the last block. Drain after each step.
        let start = input.len();
        decoder
            .decode_blocks(&mut input, BlockDecodingStrategy::UptoBlocks(1))
            .map_err(|_| bad("invalid or truncated block"))?;
        let n = decoder.can_collect();
        let pos = out.len();
        if input.len() >= start || n > expected - pos {
            return Err(bad("invalid output length"));
        }
        if n != 0 {
            let end = pos + n;
            if end > out.capacity() {
                let target = end.next_power_of_two().min(expected);
                out.try_reserve_exact(target - pos)
                    .map_err(|_| bad("cannot allocate output"))?;
            }
            out.resize(end, 0);
            decoder
                .read_exact(&mut out[pos..])
                .map_err(|_| bad("missing output"))?;
        }
    }
    if !input.is_empty() || out.len() != expected {
        return Err(bad("expected one complete frame of the declared length"));
    }
    if let Some(checksum) = decoder.get_checksum_from_data()
        && decoder.get_calculated_checksum() != Some(checksum)
    {
        return Err(bad("incorrect checksum"));
    }
    Ok(out)
}
