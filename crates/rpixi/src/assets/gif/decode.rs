// Frame composition follows PixiJS v8.24.0 src/gif/GifSource.ts (MIT, see THIRD_PARTY_NOTICES.md).
// The gif crate decodes the image data and handles interlacing.

use std::num::NonZeroU64;

use gif::{ColorOutput, DecodeOptions, DisposalMethod, MemoryLimit};
use rpixi_core::interface::TextureSource;

use super::{AssetData, AssetError, AssetLimits};

pub(super) struct Decoded {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<(Vec<u8>, f64)>,
}

fn invalid(error: impl ToString) -> AssetError {
    AssetError::invalid("GIF", error)
}

// A frame without a graphic control extension has the same delay and
// disposal fields in the decoder as an explicit zero delay with Keep.
// Walk block lengths to distinguish the two, never scanning compressed
// bytes for marker values. Also check the whole budget before inflation.
fn controls(bytes: &[u8], pixels: u64, limits: AssetLimits) -> Result<Vec<bool>, AssetError> {
    fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Result<&'a [u8], AssetError> {
        let (item, rest) = bytes
            .split_at_checked(count)
            .ok_or_else(|| invalid("incomplete block"))?;
        *bytes = rest;
        Ok(item)
    }

    fn palette(data: &mut &[u8], flags: u8) -> Result<(), AssetError> {
        if flags & 128 != 0 {
            take(data, 6 << (flags & 7))?;
        }
        Ok(())
    }

    let mut data = bytes;
    let header = take(&mut data, 13)?;
    palette(&mut data, header[10])?;
    let mut present = Vec::new();
    let mut control = false;
    loop {
        match take(&mut data, 1)?[0] {
            b';' if !present.is_empty() => return Ok(present),
            b';' => return Err(invalid("missing image")),
            b'!' => {
                if take(&mut data, 1)?[0] == 0xf9 {
                    control = true;
                }
            }
            b',' => {
                let descriptor = take(&mut data, 9)?;
                palette(&mut data, descriptor[8])?;
                take(&mut data, 1)?; // Initial code size
                let count = present.len() as u64 + 1;
                if count > limits.image_pixels / pixels {
                    return Err(AssetError::TooLarge {
                        what: "the GIF frames in pixels".to_owned(),
                        limit: limits.image_pixels,
                    });
                }
                // Even a one-pixel frame needs a library entry.
                let metadata = size_of::<TextureSource>() as u64;
                if count > AssetLimits::default().file_bytes / metadata {
                    return Err(AssetError::TooLarge {
                        what: "GIF frame metadata".to_owned(),
                        limit: AssetLimits::default().file_bytes,
                    });
                }
                present.push(std::mem::take(&mut control));
            }
            _ => return Err(invalid("unexpected block")),
        }
        while let length @ 1.. = take(&mut data, 1)?[0] {
            take(&mut data, usize::from(length))?;
        }
    }
}

pub(super) fn decode(
    bytes: &[u8],
    data: &AssetData,
    limits: AssetLimits,
) -> Result<Decoded, AssetError> {
    limits.check_file(bytes.len() as u64)?;
    let fallback = 1000. / data.number("fps").unwrap_or(30.);
    if !fallback.is_finite() || fallback <= 0. {
        return Err(invalid("fps must give a positive, finite frame duration"));
    }
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::Indexed);
    options.check_frame_consistency(true);
    let limit = limits.image_pixels.saturating_mul(4).min(isize::MAX as u64);
    let budget = NonZeroU64::new(limit).ok_or_else(|| invalid("empty pixel budget"))?;
    options.set_memory_limit(MemoryLimit::Bytes(budget));
    let mut reader = options.read_info(bytes).map_err(invalid)?;
    let (width, height) = (u32::from(reader.width()), u32::from(reader.height()));
    limits.check_image(width, height)?;
    let pixels = u64::from(width) * u64::from(height);
    let present = controls(bytes, pixels, limits)?;
    if pixels > limit / 4 {
        return Err(invalid("image exceeds addressable memory"));
    }
    let stride = width as usize * 4;
    let mut base: Option<usize> = None;
    let mut frames: Vec<(Vec<u8>, f64)> = Vec::with_capacity(present.len());
    // PixiJS validateAndFix reuses the last control extension, including its
    // transparent palette index. The index has to be applied before expansion.
    let global = reader.global_palette().map(<[u8]>::to_vec);
    let mut dispose = DisposalMethod::Background;
    let mut delay = fallback;
    let mut transparent = None;
    for has_control in present {
        let frame = reader
            .read_next_frame()
            .map_err(invalid)?
            .ok_or_else(|| invalid("missing frame"))?;
        if has_control {
            dispose = frame.dispose;
            transparent = frame.transparent;
            delay = if frame.delay == 0 {
                100.
            } else {
                f64::from(frame.delay) * 10.
            };
        }
        let palette = frame
            .palette
            .as_deref()
            .or(global.as_deref())
            .ok_or_else(|| invalid("missing color table"))?
            .as_chunks::<3>()
            .0;
        let x = usize::from(frame.left) * 4;
        let y = usize::from(frame.top);
        let row_size = usize::from(frame.width) * 4;
        let rows = usize::from(frame.height);
        if rows == 0
            || row_size == 0
            || x + row_size > stride
            || y + rows > height as usize
            || frame.buffer.len() != row_size / 4 * rows
        {
            return Err(invalid("invalid frame rectangle"));
        }
        let mut shown = base.map_or_else(
            || vec![0_u8; stride * height as usize],
            |i| frames[i].0.clone(),
        );
        for (offset, row) in frame.buffer.chunks_exact(row_size / 4).enumerate() {
            let start = (y + offset) * stride + x;
            for (pixel, &index) in shown[start..start + row_size]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(row)
            {
                if Some(index) != transparent {
                    let &[r, g, b] = palette
                        .get(usize::from(index))
                        .ok_or_else(|| invalid("color outside the palette"))?;
                    *pixel = [r, g, b, 255];
                }
            }
        }
        match dispose {
            // PixiJS clears the whole canvas even when this was only a patch.
            DisposalMethod::Background => base = None,
            DisposalMethod::Previous => {}
            DisposalMethod::Any | DisposalMethod::Keep => base = Some(frames.len()),
        }
        frames.push((shown, delay));
    }
    Ok(Decoded {
        width,
        height,
        frames,
    })
}
