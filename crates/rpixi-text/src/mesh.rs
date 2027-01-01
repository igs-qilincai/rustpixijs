//! Turns glyphs into as few elements as possible, which hardly ever change their structure.

use std::cell::Cell;
use std::ops::Range;

use rpixi_core::interface::{
    ElementColor, ElementDesc, ElementKey, EmitContext, GeometryRef, MaterialId, Structure,
    TextureId, UpdateContext,
};
use rpixi_core::shapes::Rectangle;

/// A part of a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Glyph {
    /// What covers each other has to be drawn in this order. Glyphs in the same layer can be in any order.
    pub layer: u32,
    pub texture: TextureId,
    pub rect: Rectangle,
    /// Clockwise from the upper left corner.
    pub uvs: [[f32; 2]; 4],
    pub color: [f32; 4],
}

/// Glyphs in the same texture that are drawn together.
#[derive(Debug, Clone, Copy)]
struct Run {
    texture: TextureId,
    /// Of its first glyph.
    layer: u32,
    count: u32,
    color: [f32; 4],
    is_uniform: bool,
    /// The number of its next vertex.
    next: u32,
}

/// An element. A text that changes may need fewer glyphs than it has room for, and only a larger one makes the whole
/// render group be emitted again.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slot {
    first: u32,
    room: u32,
    has_colors: bool,
}

/// The vertices of a text. Keeps its memory.
#[derive(Debug, Default)]
pub(crate) struct GlyphMesh {
    glyphs: Vec<(u32, Glyph)>,
    runs: Vec<Run>,
    slots: Vec<Slot>,
    /// One for each slot.
    looks: Vec<(Option<TextureId>, [f32; 4])>,
    positions: Vec<[f32; 2]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    material: MaterialId,
    /// The distance for each vertex.
    extras: Vec<f32>,
    /// Whether it changed since it was last handed over.
    is_new: Cell<bool>,
}

/// Room for this many glyphs is not worth freeing.
const SMALL: u32 = 64;

const VERTICES: u32 = 4;
const INDICES: [u32; 6] = [0, 1, 2, 0, 2, 3];

impl GlyphMesh {
    /// Replaces everything. Glyphs have to be sorted by layer. `distance` is for those that are distance fields, see
    /// [`MaterialId::DISTANCE_FIELD`].
    pub fn set(
        &mut self,
        distance: Option<f32>,
        glyphs: impl IntoIterator<Item = Glyph>,
    ) -> Structure {
        self.glyphs.clear();
        self.runs.clear();
        for glyph in glyphs {
            let run = self.run_for(&glyph);
            self.glyphs.push((run, glyph));
        }
        self.is_new.set(true);

        let mut result = self.make_room();
        let material = match distance {
            Some(_) => MaterialId::DISTANCE_FIELD,
            None => MaterialId::DEFAULT,
        };
        if self.material != material {
            self.material = material;
            result = Structure::Changed;
        }
        self.fill();
        self.extras.clear();
        if let Some(distance) = distance {
            self.extras.resize(self.positions.len(), distance);
        }
        result
    }

    fn run_for(&mut self, glyph: &Glyph) -> u32 {
        for (index, run) in self.runs.iter_mut().enumerate().rev() {
            if run.texture == glyph.texture {
                run.count += 1;
                run.is_uniform &= run.color == glyph.color;
                return index as u32;
            }
            if run.layer != glyph.layer {
                break;
            }
        }
        self.runs.push(Run {
            texture: glyph.texture,
            layer: glyph.layer,
            count: 1,
            color: glyph.color,
            is_uniform: true,
            next: 0,
        });
        self.runs.len() as u32 - 1
    }

    /// Keeps the slots if the runs fit into them, and do not leave most of them empty.
    fn make_room(&mut self) -> Structure {
        let fits = |(index, slot): (usize, &Slot)| {
            let Some(run) = self.runs.get(index) else {
                return slot.room <= SMALL;
            };
            let is_wasteful = slot.room > SMALL && run.count * 8 < slot.room;
            run.count <= slot.room && !is_wasteful && (run.is_uniform || slot.has_colors)
        };
        if self.runs.len() <= self.slots.len() && self.slots.iter().enumerate().all(fits) {
            return Structure::Unchanged;
        }
        // Most texts never change, so the first ones get no room that they do not need.
        let was_empty = self.slots.is_empty();
        self.slots.clear();
        let mut first = 0;
        for run in &self.runs {
            let more = if was_empty { 0 } else { run.count / 2 + 4 };
            let room = run.count + more;
            self.slots.push(Slot {
                first,
                room,
                has_colors: !run.is_uniform,
            });
            first += room;
        }
        Structure::Changed
    }

    fn fill(&mut self) {
        let total = self.slots.last().map_or(0, |slot| slot.first + slot.room);
        let vertices = (total * VERTICES) as usize;
        // What is not needed collapses to a point.
        self.positions.clear();
        self.positions.resize(vertices, [0.0; 2]);
        self.uvs.clear();
        self.uvs.resize(vertices, [0.0; 2]);
        self.colors.clear();
        if self.slots.iter().any(|slot| slot.has_colors) {
            self.colors.resize(vertices, [0.0; 4]);
        }
        let largest = self.slots.iter().map(|slot| slot.room).max().unwrap_or(0);
        let known = self.indices.len() as u32 / INDICES.len() as u32;
        for quad in known..largest {
            self.indices
                .extend(INDICES.map(|index| index + quad * VERTICES));
        }

        self.looks.clear();
        for (index, slot) in self.slots.iter().enumerate() {
            let run = self.runs.get_mut(index).map(|run| {
                run.next = slot.first * VERTICES;
                (Some(run.texture), run.color)
            });
            self.looks.push(run.unwrap_or((None, [1.0; 4])));
        }
        for (run, glyph) in &self.glyphs {
            let run = &mut self.runs[*run as usize];
            let vertices = run.next as usize..(run.next + VERTICES) as usize;
            run.next += VERTICES;
            let rect = &glyph.rect;
            let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
            self.positions[vertices.clone()].copy_from_slice(&[
                [left, top],
                [right, top],
                [right, bottom],
                [left, bottom],
            ]);
            self.uvs[vertices.clone()].copy_from_slice(&glyph.uvs);
            if let Some(colors) = self.colors.get_mut(vertices) {
                colors.fill(glyph.color);
            }
        }
    }

    fn elements(&self) -> impl Iterator<Item = ElementDesc<'_>> {
        let slots = self.slots.iter().zip(&self.looks).enumerate();
        slots.map(|(key, (slot, (texture, color)))| {
            let vertices = slot.vertices();
            ElementDesc {
                texture: *texture,
                color: if slot.has_colors {
                    ElementColor::PerVertex(&self.colors[vertices.clone()])
                } else {
                    ElementColor::Uniform(*color)
                },
                material: self.material,
                extras: if self.extras.is_empty() {
                    &[]
                } else {
                    bytemuck::cast_slice(&self.extras[vertices.clone()])
                },
                ..ElementDesc::new(
                    ElementKey(key as u64),
                    GeometryRef::Mesh {
                        positions: &self.positions[vertices.clone()],
                        uvs: &self.uvs[vertices],
                        indices: &self.indices[..slot.room as usize * INDICES.len()],
                    },
                )
            }
        })
    }

    pub fn emit(&self, ctx: &mut EmitContext<'_>) {
        for element in self.elements() {
            ctx.element(&element);
        }
        self.is_new.set(false);
    }

    /// Only hands over what changed.
    pub fn update(&self, ctx: &mut UpdateContext<'_>) {
        if self.is_new.replace(false) {
            for element in self.elements() {
                ctx.element(&element);
            }
        }
    }
}

impl Slot {
    fn vertices(&self) -> Range<usize> {
        (self.first * VERTICES) as usize..((self.first + self.room) * VERTICES) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rpixi_core::interface::{TextureDescriptor, TextureLibrary};

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

    fn pages() -> [TextureId; 2] {
        let mut library = TextureLibrary::default();
        [0, 1].map(|_| {
            library
                .create(TextureDescriptor::new(1, 1), vec![0; 4])
                .unwrap()
        })
    }

    fn glyph(layer: u32, texture: TextureId, x: f32, color: [f32; 4]) -> Glyph {
        Glyph {
            layer,
            texture,
            rect: Rectangle::new(x, 0.0, 1.0, 1.0),
            uvs: [[x, 0.0]; 4],
            color,
        }
    }

    /// The texture of an element, its room, and the left edges and colors of its glyphs.
    type Drawn = (Option<TextureId>, usize, Vec<(f32, [f32; 4])>);

    fn drawn(mesh: &GlyphMesh) -> Vec<Drawn> {
        let elements = mesh.elements().map(|element| {
            let GeometryRef::Mesh {
                positions, indices, ..
            } = element.geometry
            else {
                panic!("not a mesh");
            };
            assert_eq!(indices.len() / 6, positions.len() / 4);
            let quads = positions.as_chunks::<4>().0.iter().enumerate();
            let shown = quads.filter(|(_, quad)| quad[0] != quad[2]);
            let glyphs = shown.map(|(index, quad)| (quad[0][0], element.color.at(index * 4)));
            (element.texture, positions.len() / 4, glyphs.collect())
        });
        elements.collect()
    }

    #[test]
    fn glyphs_of_a_layer_are_sorted_by_page() {
        let [a, b] = pages();
        let mut mesh = GlyphMesh::default();
        let glyphs = [
            glyph(0, a, 1.0, RED),
            glyph(0, b, 2.0, RED),
            glyph(0, a, 3.0, RED),
            // Still fits into the last element, but not into the one before it.
            glyph(1, b, 4.0, BLUE),
            glyph(1, a, 5.0, RED),
        ];
        assert_eq!(mesh.set(None, glyphs), Structure::Changed);
        assert_eq!(
            drawn(&mesh),
            [
                (Some(a), 2, vec![(1.0, RED), (3.0, RED)]),
                (Some(b), 2, vec![(2.0, RED), (4.0, BLUE)]),
                (Some(a), 1, vec![(5.0, RED)]),
            ]
        );
    }

    #[test]
    fn only_growing_changes_the_structure() {
        let [a, b] = pages();
        let mut mesh = GlyphMesh::default();
        let text = |count: u32| (0..count).map(move |x| glyph(0, a, x as f32 + 1.0, RED));
        assert_eq!(mesh.set(None, text(3)), Structure::Changed);
        assert_eq!(drawn(&mesh)[0].1, 3);
        assert_eq!(mesh.set(None, text(4)), Structure::Changed);
        for count in [10, 1, 7, 0, 10] {
            assert_eq!(mesh.set(None, text(count)), Structure::Unchanged, "{count}");
            assert_eq!(drawn(&mesh)[0].2.len(), count as usize);
        }
        assert_eq!(mesh.set(None, text(11)), Structure::Changed);
        // Another page takes the place of the first one.
        assert_eq!(
            mesh.set(None, [glyph(0, b, 1.0, BLUE)]),
            Structure::Unchanged
        );
        assert_eq!(drawn(&mesh), [(Some(b), 20, vec![(1.0, BLUE)])]);
        // Several colors need room for them, which then stays.
        let mixed = || [glyph(0, a, 1.0, RED), glyph(0, a, 2.0, BLUE)];
        assert_eq!(mesh.set(None, mixed()), Structure::Changed);
        assert_eq!(mesh.set(None, text(2)), Structure::Unchanged);
        assert_eq!(drawn(&mesh)[0].2, [(1.0, RED), (2.0, RED)]);
        assert_eq!(mesh.set(None, mixed()), Structure::Unchanged);

        // Much less than before gives the memory back.
        mesh.set(None, text(200));
        assert_eq!(mesh.set(None, text(3)), Structure::Changed);
        assert_eq!(mesh.set(Some(1.5), text(3)), Structure::Changed);
        let element = mesh.elements().next().unwrap();
        assert_eq!(element.material, MaterialId::DISTANCE_FIELD);
        assert_eq!(element.extras.len(), element.geometry.vertex_count() * 4);
    }
}
