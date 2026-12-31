//! Runs the filters of a section one after the other.

use rpixi_core::interface::{Filter, FilterProgram, RenderError, RenderFrame};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;

use crate::registry::{Extensions, FilterPass, FilterPipe, PipeContext, TargetInfo};
use crate::render_group::FilterJob;
use crate::target::Attachments;

/// The filters that have an effect. Those that consist of a shader only are still missing.
pub(crate) fn usable<'a>(
    extensions: &'a Extensions,
    filters: &'a [Filter],
) -> impl Iterator<Item = &'a Filter> {
    filters.iter().filter(|filter| {
        filter.enabled
            && match &filter.program {
                FilterProgram::Pipe { pipe, .. } => extensions.filters.contains_key(pipe),
                _ => false,
            }
    })
}

/// Runs the filters. The last one draws into the target around the section, which keeps its content.
pub(crate) fn run(
    ctx: &mut PipeContext<'_>,
    extensions: &mut Extensions,
    encoder: &mut wgpu::CommandEncoder,
    frame: &RenderFrame<'_>,
    job: &FilterJob,
    targets: &[Attachments],
) -> Result<(), RenderError> {
    let group = frame.groups.get(job.group);
    let section = group.and_then(|group| group.instructions.section(job.section));
    let (Some(section), Some(input), Some(output)) =
        (section, targets.get(job.input), targets.get(job.output))
    else {
        return Ok(());
    };
    let rpixi_core::interface::SectionKind::Filter { filters } = &section.kind else {
        return Ok(());
    };
    let positions: Vec<_> = usable(extensions, filters)
        .filter_map(|filter| filters.iter().position(|other| std::ptr::eq(other, filter)))
        .collect();

    let [width, height] = job.size;
    let resolution = job.target.resolution;
    let input_size = input.color().texture().size();
    let mut current = input.color().clone();
    let mut scratch = None;
    for (step, &position) in positions.iter().enumerate() {
        let filter = &filters[position];
        let FilterProgram::Pipe { pipe, parameters } = &filter.program else {
            continue;
        };
        let backdrop = if filter.blend_required {
            backdrop(ctx, encoder, output, job)?
        } else {
            None
        };
        let is_last = step + 1 == positions.len();
        let next = if is_last {
            None
        } else {
            let format = job.target.format;
            Some(ctx.scratch(input_size.width, input_size.height, format)?)
        };
        let followed = section.followed.get(position).copied().flatten();
        let pass = FilterPass {
            filter,
            parameters,
            input: &current,
            input_area: [0, 0, width, height],
            area: job.area,
            frame_size: frame_size(&targets[0], frame),
            followed: followed.map(|followed| {
                let mut transform = job.transform;
                transform.append(&followed);
                transform
            }),
            backdrop: backdrop.as_ref().map(|texture| &texture.view),
            output: next.as_ref().map_or(output.output(), |next| &next.view),
            target: match &next {
                None => job.target,
                Some(_) => TargetInfo {
                    origin: [0; 2],
                    width: input_size.width,
                    height: input_size.height,
                    projection: TargetInfo::projection_at(
                        Point::new(job.area.x, job.area.y),
                        input_size.width,
                        input_size.height,
                        resolution,
                    ),
                    depth_stencil: None,
                    sample_count: 1,
                    stencil_reference: 0,
                    write_mask: wgpu::ColorWrites::ALL,
                    ..job.target
                },
            },
            depth_stencil: if is_last {
                output
                    .depth_stencil()
                    .filter(|_| job.target.depth_stencil.is_some())
            } else {
                None
            },
            scissor: is_last.then(|| scissor(&job.area, &job.target)),
            clear: !is_last,
        };
        if let Some(filter) = extensions.filter(*pipe) {
            let filter: &mut dyn FilterPipe = filter;
            filter.apply(ctx, encoder, &pass)?;
        }
        if let Some(backdrop) = backdrop {
            ctx.recycle(backdrop);
        }
        if let Some(next) = next {
            current = next.view.clone();
            if let Some(old) = scratch.replace(next) {
                ctx.recycle(old);
            }
        }
    }
    if let Some(scratch) = scratch {
        ctx.recycle(scratch);
    }
    Ok(())
}

fn frame_size(target: &Attachments, frame: &RenderFrame<'_>) -> Point {
    let [_, _, width, height] = target.viewport();
    Point::new(
        width as f32 / frame.resolution,
        height as f32 / frame.resolution,
    )
}

/// Where `area` is in a target, in pixels: left, top, width and height.
fn pixels(area: &Rectangle, target: &TargetInfo) -> [u32; 4] {
    let Matrix { a, d, tx, ty, .. } = target.projection;
    let left = ((area.x * a + tx + 1.0) / 2.0 * target.width as f32).round();
    let top = ((1.0 - area.y * d - ty) / 2.0 * target.height as f32).round();
    let left = (left.max(0.0) as u32).min(target.width);
    let top = (top.max(0.0) as u32).min(target.height);
    let width = (area.width * target.resolution).round() as u32;
    let height = (area.height * target.resolution).round() as u32;
    let [x, y] = target.origin;
    [
        x + left,
        y + top,
        width.min(target.width - left),
        height.min(target.height - top),
    ]
}

fn scissor(area: &Rectangle, target: &TargetInfo) -> [u32; 4] {
    pixels(area, target)
}

/// Copies what is behind the section. `None` if the target cannot be read, as some windows cannot.
fn backdrop(
    ctx: &mut PipeContext<'_>,
    encoder: &mut wgpu::CommandEncoder,
    output: &Attachments,
    job: &FilterJob,
) -> Result<Option<crate::registry::ScratchTexture>, RenderError> {
    let source = output.color().texture();
    if !source.usage().contains(wgpu::TextureUsages::COPY_SRC) {
        return Ok(None);
    }
    let [x, y, width, height] = pixels(&job.area, &job.target);
    let [input_width, input_height] = job.size;
    let copy = ctx.scratch(input_width, input_height, source.format())?;
    encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x, y, z: 0 },
            ..source.as_image_copy()
        },
        copy.view.texture().as_image_copy(),
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    Ok(Some(copy))
}
