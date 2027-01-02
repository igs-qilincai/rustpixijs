//! Runs the filters of a section one after the other.

use rpixi_core::interface::{
    Filter, FilterProgram, Payload, RenderError, RenderFrame, SectionKind,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;

use super::{FilterUniforms, Recording, blend_filters, usable};
use crate::gpu::PassTimes;
use crate::mask::alpha::{self, AlphaMask, MaskImage};
use crate::mask::scissor::intersect;
use crate::registry::{
    Extensions, FilterPass, PipeContext, ScratchTexture, TargetInfo, TextureBinding,
};
use crate::render_group::{FilterJob, FilterSource, PlanTarget};
use crate::shader::ShaderInput;
use crate::target::Attachments;
use crate::texture::ScratchPool;

/// Runs the filters of a job. The last one draws into the target around the section, which keeps its content, or leaves
/// draw calls for it in `recording`. They are all that the next pass on this target has to begin with.
///
/// The other result says whether that pass has to clear the target.
pub(crate) fn run(
    ctx: &mut PipeContext<'_>,
    extensions: &mut Extensions,
    encoder: &mut wgpu::CommandEncoder,
    frame: &RenderFrame<'_>,
    job: &FilterJob,
    targets: &mut [PlanTarget],
    recording: &Recording,
) -> (bool, Result<(), RenderError>) {
    let nothing = (false, Ok(()));
    // Earlier draws of a batch wait here until the last input is ready.
    recording.held.set(false);
    recording.begun.set(false);
    let image_of = |target: usize| targets.get(target).and_then(PlanTarget::color).cloned();
    let input = image_of(job.input);
    let drawn_mask = match job.source {
        FilterSource::Mask(AlphaMask {
            image: MaskImage::Target(target),
            ..
        }) => image_of(target),
        _ => None,
    };
    let output = targets
        .get_mut(job.output)
        .and_then(|target| target.attach(ctx.gpu, ctx.resources, &mut ctx.store.scratch));
    let (Some(input), Some(output)) = (input, output) else {
        return nothing;
    };
    let shared;
    let mut mask = None;
    let (filters, followed): (&[Filter], &[Option<Matrix>]) = match job.source {
        FilterSource::Section(group, section) => {
            let group = frame.groups.get(group);
            let section = group.and_then(|group| group.instructions.section(section));
            match section.map(|section| (&section.kind, &section.followed)) {
                Some((SectionKind::Filter { filters }, followed)) => (filters, followed),
                _ => return nothing,
            }
        }
        FilterSource::Blend(mode) => {
            shared = blend_filters(mode).unwrap_or_default();
            (&shared, &[])
        }
        FilterSource::Mask(source) => {
            mask = Some((source.uniforms, mask_image(ctx, source.image, drawn_mask)));
            shared = alpha::filters();
            (&shared, &[])
        }
    };
    let mask = mask.as_ref().map(|(uniforms, (view, sampler))| {
        [
            (
                "maskUniforms",
                ShaderInput::Uniforms(bytemuck::bytes_of(uniforms)),
            ),
            ("uMaskTexture", ShaderInput::Texture(view)),
            ("uMaskSampler", ShaderInput::Sampler(sampler)),
        ]
    });
    let inputs = mask.as_ref().map_or(&[][..], |inputs| inputs);
    let Some(last) = usable(extensions, filters)
        .map(|(position, ..)| position)
        .last()
    else {
        return nothing;
    };

    let backdrop = if job.area.backdrop {
        backdrop(ctx, encoder, output, job, &input)
    } else {
        None
    };
    let depth_stencil = job.target.depth_stencil.is_some();
    let clear = output.open(
        ctx.gpu,
        ctx.resources,
        &mut ctx.store.scratch,
        &mut ctx.store.blitter,
        encoder,
        depth_stencil,
    );
    let [width, height] = job.size;
    let no_parameters = Payload::new(());
    // Filters composite onto the first color. Finish their queued draws in
    // that single-color pass before a subsequent pass can bind all outputs.
    let mut target = job.target;
    let multiple = target.color_formats[1].is_some();
    target.color_formats[1..].fill(None);
    let final_pass = FilterPass {
        filter: &filters[last],
        parameters: &no_parameters,
        input: &input,
        input_area: [0, 0, width, height],
        resolution: job.area.resolution,
        uniforms: uniforms(job, input.texture()),
        area: job.area.rect,
        frame_size: job.frame_size,
        followed: None,
        backdrop: backdrop.as_ref().map(|texture| &texture.view),
        output: output.output(),
        depth_slice: output.depth_slice(),
        target,
        depth_stencil: output.depth_stencil().filter(|_| depth_stencil),
        scissor: {
            let covered = pixels(&job.area.rect, &job.target);
            Some(
                job.scissor
                    .map_or(covered, |scissor| intersect(scissor, covered)),
            )
        },
        clear,
        gpu: ctx.gpu,
        recording: Some(recording),
    };

    // At most two textures are needed, no matter how many filters there are.
    let mut current: Option<ScratchTexture> = None;
    let mut spare: Option<ScratchTexture> = None;
    let mut result = Ok(());
    for (position, filter) in filters.iter().enumerate().take(last + 1) {
        let is_usable = usable(extensions, std::slice::from_ref(filter))
            .next()
            .is_some();
        if !is_usable {
            continue;
        }
        ctx.parts.divide(ctx.gpu, encoder);
        let input = current.as_ref().map_or(&input, |texture| &texture.view);
        let followed = followed.get(position).copied().flatten();
        let pass = FilterPass {
            filter,
            followed: followed.map(|followed| {
                let mut transform = job.transform;
                transform.append(&followed);
                transform
            }),
            ..final_pass.with_input(input)
        };
        if position == last {
            result = apply(ctx, extensions, encoder, &pass, inputs);
            if multiple && !recording.draws.borrow().is_empty() {
                drop(pass.begin(encoder));
            }
            break;
        }
        let next = match spare.take() {
            Some(texture) => texture,
            None => ctx.filter_texture(&pass),
        };
        result = apply(
            ctx,
            extensions,
            encoder,
            &pass.between(input, &next),
            inputs,
        );
        if result.is_err() {
            spare = Some(next);
            break;
        }
        spare = current.replace(next);
    }
    for texture in [current, spare, backdrop].into_iter().flatten() {
        ctx.recycle(texture);
    }
    if recording.begun.get() {
        ctx.stats.passes += 1;
    }
    (clear && !recording.begun.get(), result)
}

/// The texture of an alpha mask. It is transparent if it cannot be used, or if nothing was `drawn`.
fn mask_image(
    ctx: &mut PipeContext<'_>,
    image: MaskImage,
    drawn: Option<wgpu::TextureView>,
) -> (wgpu::TextureView, wgpu::Sampler) {
    if let MaskImage::Texture(id) = image
        && let Ok(Some(TextureBinding { view, sampler })) = ctx.texture(id)
    {
        return (view, sampler);
    }
    let (nothing, sampler) = ctx.filter_placeholder();
    (drawn.unwrap_or(nothing), sampler)
}

/// Runs a single filter. `inputs` are for its shader, if it is just one.
fn apply(
    ctx: &mut PipeContext<'_>,
    extensions: &mut Extensions,
    encoder: &mut wgpu::CommandEncoder,
    pass: &FilterPass<'_>,
    inputs: &[(&str, ShaderInput<'_>)],
) -> Result<(), RenderError> {
    let Filter { program, blend, .. } = pass.filter;
    match program {
        FilterProgram::Shader(shader) => ctx.draw_filter(encoder, pass, shader, *blend, inputs),
        FilterProgram::Pipe { pipe, parameters } => match extensions.filter(*pipe) {
            Some(filter) => {
                let pass = FilterPass {
                    parameters,
                    ..pass.clone()
                };
                filter.apply(ctx, encoder, &pass)
            }
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

fn uniforms(job: &FilterJob, input: &wgpu::Texture) -> FilterUniforms {
    let Rectangle {
        x,
        y,
        width,
        height,
    } = job.area.rect;
    let [across, down] = [input.width() as f32, input.height() as f32];
    let resolution = job.area.resolution;
    let (input_width, input_height) = (across / resolution, down / resolution);
    let length = |pixels: u32| pixels as f32 / job.target.resolution;
    FilterUniforms {
        input_size: [
            input_width,
            input_height,
            1.0 / input_width,
            1.0 / input_height,
        ],
        input_pixel: [across, down, 1.0 / across, 1.0 / down],
        input_clamp: [
            0.5 / across,
            0.5 / down,
            width / input_width - 0.5 / across,
            height / input_height - 0.5 / down,
        ],
        output_frame: [x - job.origin.x, y - job.origin.y, width, height],
        global_frame: job.global_frame,
        output_texture: [
            length(job.target.width),
            length(job.target.height),
            if job.target.flip_y() { 1.0 } else { -1.0 },
            0.0,
        ],
    }
}

/// Where `area` is in a target, in pixels: left, top, width and height.
fn pixels(area: &Rectangle, target: &TargetInfo) -> [u32; 4] {
    let Matrix { a, d, tx, ty, .. } = target.projection;
    // The scissor stays in logical order until the physical pass begins.
    let (d, ty) = if target.flip_y() { (-d, -ty) } else { (d, ty) };
    let left = ((area.x * a + tx + 1.0) / 2.0 * target.width as f32).round();
    let top = ((1.0 - area.y * d - ty) / 2.0 * target.height as f32).round();
    let (right, bottom) = (
        left + (area.width * target.resolution).round(),
        top + (area.height * target.resolution).round(),
    );
    // Casting turns negative numbers into 0.
    let side = |start: f32, end: f32, length: u32| {
        let start = (start as u32).min(length);
        (start, (end as u32).clamp(start, length) - start)
    };
    let (left, width) = side(left, right, target.width);
    let (top, height) = side(top, bottom, target.height);
    let [x, y] = target.origin;
    [x + left, y + top, width, height]
}

/// Which pixels to copy in one direction: where they begin in the target and in the copy, how many there are, and how
/// many there should be. These are all that the area touches, even if it starts and ends between two of them: with
/// antialiasing, the shader also runs for the last one. `margin` are more behind them.
fn overlap(
    start: f32,
    length: f32,
    resolution: f32,
    margin: u32,
    available: u32,
    max: u32,
) -> [u32; 4] {
    // What is snapped to the pixels of a fractional resolution can end a little before or after a whole one.
    // Casting to 32 bits first leaves room for what comes after it.
    let end = i64::from(((start + length) * resolution - 1e-3).ceil() as i32);
    let start = i64::from((start * resolution + 1e-3).floor() as i32);
    let wanted = (end - start + i64::from(margin)).clamp(0, i64::from(max));
    let skipped = (-start).clamp(0, wanted);
    let end = (start + wanted).min(i64::from(available));
    let count = (end - start - skipped).max(0);
    [start.max(0), skipped, count, wanted].map(|pixels| pixels as u32)
}

/// Copies what is behind the section, so that the texture coordinates of the input lead to the same place in the copy.
/// `None` if the target cannot be read, as some windows cannot.
fn backdrop(
    ctx: &mut PipeContext<'_>,
    encoder: &mut wgpu::CommandEncoder,
    output: &Attachments,
    job: &FilterJob,
    input: &wgpu::TextureView,
) -> Option<ScratchTexture> {
    let source = output.copy_source();
    if !source
        .texture
        .usage()
        .contains(wgpu::TextureUsages::COPY_SRC)
    {
        return None;
    }
    let (target, area) = (&job.target, &job.area);
    let input = input.texture();
    let factor = target.resolution / area.resolution;
    let (width, height) =
        ScratchPool::aligned_size(ctx.gpu, (input.width(), input.height()), factor);
    let format = source.texture.format();
    let scratch = &mut ctx.store.scratch;
    let copy = scratch.exact(ctx.gpu, ctx.resources, width, height, format, 1);

    let Rectangle { x, y, .. } = area.rect;
    let resolution = target.resolution;
    // A copy with fewer pixels than the input is magnified, which mixes the next pixel into the last one.
    let margin = u32::from(factor < 1.0);
    let [left, to_x, columns, all_columns] = overlap(
        x - job.origin.x,
        area.rect.width,
        resolution,
        margin,
        target.width,
        width,
    );
    let [top, to_y, rows, all_rows] = overlap(
        y - job.origin.y,
        area.rect.height,
        resolution,
        margin,
        target.height,
        height,
    );
    let is_complete = columns == all_columns && rows == all_rows;
    let has_content = output.has_content() && columns > 0 && rows > 0;
    if !is_complete || !has_content {
        // Otherwise something else would be left in the rest.
        let attachment = wgpu::RenderPassColorAttachment {
            view: &copy.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        };
        let times = ctx.gpu.time_next_pass();
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear backdrop"),
            color_attachments: &[Some(attachment)],
            timestamp_writes: times.as_ref().map(PassTimes::writes),
            ..Default::default()
        });
        ctx.stats.passes += 1;
    }
    if has_content {
        let [origin_x, origin_y] = target.origin;
        let mut copy_rows = |from, to, count| {
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d {
                        x: origin_x + left,
                        y: origin_y + from,
                        ..source.origin
                    },
                    ..source
                },
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d {
                        x: to_x,
                        y: to,
                        z: 0,
                    },
                    ..copy.view.texture().as_image_copy()
                },
                wgpu::Extent3d {
                    width: columns,
                    height: count,
                    depth_or_array_layers: 1,
                },
            )
        };
        // A filter reads the backdrop in the same order as its input. Texture copies
        // have no negative stride, so reverse the selected rows on a flipped target.
        if target.flip_y() {
            for row in 0..rows {
                copy_rows(target.height - 1 - top - row, to_y + row, 1);
            }
        } else {
            copy_rows(top, to_y, rows);
        }
    }
    Some(copy)
}

#[cfg(test)]
mod tests {
    use rpixi_core::math::Point;

    use super::*;
    use crate::mask::StencilUse;

    #[test]
    fn backdrops_start_and_end_at_whole_pixels() {
        assert_eq!(overlap(10.0, 20.0, 2.0, 0, 100, 64), [20, 0, 40, 40]);
        // A hair under and over a whole pixel.
        assert_eq!(overlap(5.714_285_4, 100.0, 2.625, 0, 999, 512)[0], 15);
        assert_eq!(overlap(28.8, 102.4, 1.25, 0, 999, 128), [36, 0, 128, 128]);
        assert_eq!(overlap(28.8, 51.2, 1.25, 0, 999, 128), [36, 0, 64, 64]);
        // All that are touched.
        assert_eq!(overlap(5.0, 10.0, 0.5, 0, 99, 16), [2, 0, 6, 6]);
        assert_eq!(overlap(5.0, 9.0, 0.5, 0, 99, 16), [2, 0, 5, 5]);
        assert_eq!(overlap(5.0, 10.0, 0.5, 0, 99, 4), [2, 0, 4, 4]);
        // One more, if the target and the copy have it.
        assert_eq!(overlap(2.0, 8.0, 0.5, 1, 50, 16), [1, 0, 5, 5]);
        assert_eq!(overlap(2.0, 8.0, 0.5, 1, 5, 16), [1, 0, 4, 5]);
        assert_eq!(overlap(2.0, 8.0, 0.5, 1, 50, 4), [1, 0, 4, 4]);
        // Parts outside of the target are left out.
        assert_eq!(overlap(-3.0, 10.0, 1.0, 0, 5, 16), [0, 3, 5, 10]);
        assert_eq!(overlap(2.0, 10.0, 1.0, 0, 5, 16), [2, 0, 3, 10]);
        assert_eq!(overlap(-30.0, 10.0, 1.0, 0, 5, 16)[2], 0);
        assert_eq!(overlap(30.0, 10.0, 1.0, 0, 5, 16)[2], 0);
        assert_eq!(overlap(-1e30, 10.0, 1.0, 0, 5, 16)[2], 0);
        assert_eq!(overlap(1e30, 10.0, 1.0, 0, 5, 16)[2], 0);
    }

    #[test]
    fn scissors_stay_inside_of_the_target() {
        let target = TargetInfo {
            origin: [100, 200],
            width: 20,
            height: 10,
            resolution: 2.0,
            projection: TargetInfo::projection_at(Point::new(5.0, 5.0), 20, 10, 2.0),
            format: wgpu::TextureFormat::Rgba8Unorm,
            color_formats: [Some(wgpu::TextureFormat::Rgba8Unorm), None, None, None],
            depth_stencil: None,
            depth_read_only: false,
            stencil_read_only: false,
            sample_count: 1,
            stencil_reference: 0,
            stencil: StencilUse::TEST,
            write_mask: wgpu::ColorWrites::ALL,
        };
        let of = |x, y, width, height| pixels(&Rectangle::new(x, y, width, height), &target);
        assert_eq!(of(6.0, 7.0, 3.0, 2.0), [102, 204, 6, 4]);
        assert_eq!(of(0.0, 0.0, 8.0, 8.0), [100, 200, 6, 6]);
        assert_eq!(of(0.0, 0.0, 99.0, 99.0), [100, 200, 20, 10]);
        assert_eq!(of(50.0, 50.0, 5.0, 5.0)[2..], [0, 0]);
    }
}
