// Ported from PixiJS v8.24.0 src/scene/graphics/shared/fill/FillGradient.ts (MIT, see THIRD_PARTY_NOTICES.md). The pixels
// are computed as the HTML standard defines the gradients of a 2D canvas.

//! Textures of gradients.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use super::affine::{Affine, Vertex};
use crate::interface::{
    ColorStop, ContentId, Gradient, GradientKind, MaintainContext, SamplerStyle, ScaleMode,
    SharedResource, TextureDescriptor, TextureError, TextureId, TextureLibrary, TextureSpace,
    WrapMode,
};
use crate::math::Point;

/// Larger textures would only use up memory.
const LARGEST_SIZE: u32 = 4096;

const DEFAULT_STOPS: [ColorStop; 2] = [
    ColorStop {
        offset: 0.0,
        color: [1.0; 4],
    },
    ColorStop {
        offset: 1.0,
        color: [0.0, 0.0, 0.0, 1.0],
    },
];

struct Entry {
    gradient: Weak<Gradient>,
    texture: TextureId,
}

/// The textures of the gradients in a scene.
///
/// It has to be in the [`Resources`](crate::interface::Resources) of every scene that uses gradients. A texture is
/// made when it is first needed, and destroyed after its gradient was dropped.
#[derive(Default)]
pub struct GradientTextures {
    entries: HashMap<ContentId, Entry>,
}

impl GradientTextures {
    pub fn new() -> Self {
        Self::default()
    }

    /// The texture of a gradient. [`gradient_matrix`] tells where it belongs.
    pub fn texture(
        &mut self,
        gradient: &Rc<Gradient>,
        library: &mut TextureLibrary,
    ) -> Result<TextureId, TextureError> {
        if let Some(entry) = self.entries.get(&gradient.id())
            && library.contains(entry.texture)
        {
            return Ok(entry.texture);
        }
        let Point { x, y } = size(gradient);
        let descriptor = TextureDescriptor {
            label: "gradient".to_owned(),
            style: SamplerStyle::new(gradient.options().wrap, ScaleMode::Linear),
            ..TextureDescriptor::new(x as u32, y as u32)
        };
        let texture = library.create(descriptor, pixels(gradient))?;
        let entry = Entry {
            gradient: Rc::downgrade(gradient),
            texture,
        };
        self.entries.insert(gradient.id(), entry);
        Ok(texture)
    }
}

impl SharedResource for GradientTextures {
    fn maintain(&mut self, ctx: &mut MaintainContext<'_>) {
        self.entries.retain(|_, entry| {
            let is_used = entry.gradient.strong_count() > 0;
            if !is_used {
                ctx.textures.destroy(entry.texture);
            }
            is_used
        });
    }
}

fn texture_size(gradient: &Gradient) -> u32 {
    gradient.options().texture_size.clamp(1, LARGEST_SIZE)
}

/// Size of the texture in pixels.
pub(super) fn size(gradient: &Gradient) -> Point {
    let size = texture_size(gradient) as f32;
    match gradient.kind() {
        GradientKind::Linear { .. } => Point::new(size, 1.0),
        GradientKind::Radial { .. } => Point::splat(size),
    }
}

/// Where the texture is in the space of the gradient, in local space with the size of 1.
pub fn gradient_matrix(gradient: &Gradient) -> crate::math::Matrix {
    (&matrix(gradient)).into()
}

pub(super) fn matrix(gradient: &Gradient) -> Affine {
    let size = f64::from(texture_size(gradient));
    let is_local = gradient.options().space == TextureSpace::Local;
    match *gradient.kind() {
        GradientKind::Linear { start, end } => {
            let [mut x, mut y] = [start.x, start.y].map(f64::from);
            let mut dx = f64::from(end.x) - x;
            let mut dy = f64::from(end.y) - y;
            // The texture is mirrored instead, see `linear_pixels`.
            if gradient.options().wrap == WrapMode::ClampToEdge {
                if dx < 0.0 {
                    x = f64::from(end.x);
                    dx = -dx;
                }
                if dy < 0.0 {
                    y = f64::from(end.y);
                    dy = -dy;
                }
            }
            let length = ((dx * dx) + (dy * dy)).sqrt();
            let matrix = Affine::scaling(length / size, 1.0)
                .then(&Affine::rotation(dy.atan2(dx)))
                .then(&Affine::translation(x, y));
            if is_local {
                matrix.then(&Affine::scaling(size, size))
            } else {
                matrix
            }
        }
        GradientKind::Radial {
            outer_center,
            outer_radius,
            ..
        } => {
            let radius = f64::from(outer_radius);
            let scale = if is_local {
                2.0 * radius
            } else {
                2.0 * radius / size
            };
            Affine::scaling(scale, scale).then(&Affine::translation(
                f64::from(outer_center.x) - radius,
                f64::from(outer_center.y) - radius,
            ))
        }
    }
}

/// Straight RGBA pixels.
pub(super) fn pixels(gradient: &Gradient) -> Vec<u8> {
    let stops = Stops::new(gradient.stops());
    let size = texture_size(gradient);
    match gradient.kind() {
        GradientKind::Linear { start, end } => {
            linear_pixels(&stops, size, end.x < start.x || end.y < start.y)
        }
        kind => radial_pixels(&stops, size, kind),
    }
}

fn linear_pixels(stops: &Stops, size: u32, is_mirrored: bool) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(size as usize * 4);
    for x in 0..size {
        let position = (f64::from(x) + 0.5) / f64::from(size);
        let position = if is_mirrored {
            1.0 - position
        } else {
            position
        };
        pixels.extend(to_bytes(stops.at(position)));
    }
    pixels
}

fn radial_pixels(stops: &Stops, size: u32, kind: &GradientKind) -> Vec<u8> {
    let area = size as usize * size as usize;
    let background = stops.background;
    let GradientKind::Radial {
        center,
        inner_radius,
        outer_center,
        outer_radius,
        scale,
        rotation,
    } = *kind
    else {
        return Vec::new();
    };
    let size = f64::from(size);
    // The outer circle touches the edges of the texture.
    let to_pixels = size / (f64::from(outer_radius) * 2.0);
    let radius0 = f64::from(inner_radius) * to_pixels;
    let radius1 = f64::from(outer_radius) * to_pixels;
    let end = [size / 2.0; 2];
    let start = [
        end[0] + (f64::from(center.x) - f64::from(outer_center.x)) * to_pixels,
        end[1] + (f64::from(center.y) - f64::from(outer_center.y)) * to_pixels,
    ];
    let circles = Circles {
        start,
        offset: [end[0] - start[0], end[1] - start[1]],
        radius: radius0,
        growth: radius1 - radius0,
    };
    // Turns and stretches the gradient around the center of the inner circle.
    let to_gradient = Affine::translation(-start[0], -start[1])
        .then(&Affine::rotation(-f64::from(rotation)))
        .then(&Affine::scaling(1.0, 1.0 / f64::from(scale)))
        .then(&Affine::translation(start[0], start[1]));

    let mut pixels = Vec::with_capacity(area * 4);
    for index in 0..area {
        let x = (index % size as usize) as f64 + 0.5;
        let y = (index / size as usize) as f64 + 0.5;
        let point = to_gradient.apply([x, y]);
        // The gradient fills a square that is turned and stretched like itself, and has smooth edges.
        let covered = |value: f64, scale: f64| {
            let distance = value.min(size - value) * scale;
            (distance + 0.5).clamp(0.0, 1.0)
        };
        let coverage = covered(point[0], 1.0) * covered(point[1], f64::from(scale).abs());
        let color = if coverage > 0.0 {
            circles.position(point).map(|position| stops.at(position))
        } else {
            None
        };
        let color = color.map_or(background, |[red, green, blue, alpha]| {
            over([red, green, blue, alpha * coverage], background)
        });
        pixels.extend(to_bytes(color));
    }
    pixels
}

/// A circle that moves and grows.
pub(super) struct Circles {
    pub start: Vertex,
    pub offset: Vertex,
    pub radius: f64,
    pub growth: f64,
}

impl Circles {
    /// The last time at which the circle goes through a point.
    pub fn position(&self, point: Vertex) -> Option<f64> {
        let [x, y] = [point[0] - self.start[0], point[1] - self.start[1]];
        let [dx, dy] = self.offset;
        // The solutions of |point - time * offset| = radius + time * growth
        let a = (dx * dx) + (dy * dy) - (self.growth * self.growth);
        let b = (x * dx) + (y * dy) + (self.radius * self.growth);
        let c = (x * x) + (y * y) - (self.radius * self.radius);
        let is_visible = |time: &f64| time.is_finite() && self.radius + (time * self.growth) >= 0.0;
        if a == 0.0 {
            return Some(c / (2.0 * b)).filter(is_visible);
        }
        let root = ((b * b) - (a * c)).sqrt();
        let (first, second) = ((b - root) / a, (b + root) / a);
        [first.max(second), first.min(second)]
            .into_iter()
            .find(is_visible)
    }
}

/// Colors in between are not premultiplied, as in a canvas.
struct Stops {
    /// By offset
    sorted: Vec<(f64, [f64; 4])>,
    /// The last one as they were given, whatever its offset is
    background: [f64; 4],
}

impl Stops {
    fn new(stops: &[ColorStop]) -> Self {
        let stops = if stops.is_empty() {
            &DEFAULT_STOPS
        } else {
            stops
        };
        let byte = |value: f32| (f64::from(value) * 255.0).round().clamp(0.0, 255.0) / 255.0;
        let stops = stops.iter().filter(|stop| stop.offset.is_finite());
        let mut sorted: Vec<_> = stops
            .map(|stop| (f64::from(stop.offset), stop.color.map(byte)))
            .collect();
        let background = sorted.last().map_or([0.0; 4], |(_, color)| *color);
        // Stops with the same offset keep their order, as with `addColorStop`.
        sorted.sort_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        Self { sorted, background }
    }

    fn at(&self, position: f64) -> [f64; 4] {
        let next = self
            .sorted
            .partition_point(|(offset, _)| *offset <= position);
        let before = next.checked_sub(1).and_then(|index| self.sorted.get(index));
        let Some((end, color1)) = self.sorted.get(next) else {
            return before.map_or([0.0; 4], |(_, color)| *color);
        };
        let Some((start, color0)) = before else {
            return *color1;
        };
        let part = (position - start) / (end - start);
        std::array::from_fn(|channel| {
            color0[channel] + ((color1[channel] - color0[channel]) * part)
        })
    }
}

fn over([r, g, b, alpha]: [f64; 4], below: [f64; 4]) -> [f64; 4] {
    let [below_r, below_g, below_b, below_alpha] = below;
    let rest = below_alpha * (1.0 - alpha);
    let total = alpha + rest;
    if total == 0.0 {
        return [0.0; 4];
    }
    let mix = |above: f64, below: f64| ((above * alpha) + (below * rest)) / total;
    [mix(r, below_r), mix(g, below_g), mix(b, below_b), total]
}

fn to_bytes(color: [f64; 4]) -> [u8; 4] {
    color.map(|channel| (channel * 255.0).round() as u8)
}

#[cfg(test)]
mod tests;
