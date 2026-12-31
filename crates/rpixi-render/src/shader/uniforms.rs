//! Lays uniforms out as WGSL demands.

use rpixi_core::interface::UniformValue;

/// Where a uniform is, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    offset: usize,
    size: usize,
}

/// Components as words, how many of them follow each other without a gap, and the bytes from one such part to the next.
struct Parts<'a> {
    words: &'a [u32],
    per_part: usize,
    stride: usize,
    align: usize,
}

fn vector<T: bytemuck::NoUninit>(value: &T) -> Parts<'_> {
    let words: &[u32] = bytemuck::cast_slice(std::slice::from_ref(value));
    Parts {
        words,
        per_part: words.len(),
        stride: size_of::<T>(),
        // Three components are aligned like four.
        align: size_of::<T>().next_power_of_two(),
    }
}

/// Columns of matrices and elements of arrays. Each part starts at a multiple of its alignment.
fn columns<T: bytemuck::NoUninit>(values: &[T], rows: usize) -> Parts<'_> {
    let align = (rows * 4).next_power_of_two();
    Parts {
        words: bytemuck::cast_slice(values),
        per_part: rows,
        stride: align,
        align,
    }
}

/// `None` for types that this renderer does not know.
fn parts(value: &UniformValue) -> Option<Parts<'_>> {
    use UniformValue as U;

    Some(match value {
        U::F32(value) => vector(value),
        U::Vec2(value) => vector(value),
        U::Vec3(value) => vector(value),
        U::Vec4(value) => vector(value),
        U::I32(value) => vector(value),
        U::IVec2(value) => vector(value),
        U::IVec3(value) => vector(value),
        U::IVec4(value) => vector(value),
        U::U32(value) => vector(value),
        U::UVec2(value) => vector(value),
        U::UVec3(value) => vector(value),
        U::UVec4(value) => vector(value),
        U::Mat2x2(value) => columns(value, 2),
        U::Mat2x3(value) => columns(value, 3),
        U::Mat2x4(value) => columns(value, 4),
        U::Mat3x2(value) => columns(value, 2),
        U::Mat3x3(value) => columns(value, 3),
        U::Mat3x4(value) => columns(value, 4),
        U::Mat4x2(value) => columns(value, 2),
        U::Mat4x3(value) => columns(value, 3),
        U::Mat4x4(value) => columns(value, 4),
        U::F32Array(values) => columns(values, 1),
        U::Vec2Array(values) => columns(values, 2),
        U::Vec3Array(values) => columns(values, 3),
        U::Vec4Array(values) => columns(values, 4),
        U::I32Array(values) => columns(values, 1),
        U::U32Array(values) => columns(values, 1),
        U::Mat3x3Array(values) => columns(values.as_flattened(), 3),
        U::Mat4x4Array(values) => columns(values.as_flattened(), 4),
        _ => return None,
    })
}

impl Parts<'_> {
    fn size(&self) -> usize {
        if self.words.len() == self.per_part {
            self.per_part * 4
        } else {
            self.words.len() / self.per_part * self.stride
        }
    }
}

/// Where each value is in a struct that has them as members, and the size of the struct. `None` if a type is unknown.
///
/// Ported from PixiJS v8.24.0 src/rendering/renderers/gpu/shader/utils/createUboElementsWGSL.ts (MIT, see
/// THIRD_PARTY_NOTICES.md).
fn layout<'a>(values: impl IntoIterator<Item = &'a UniformValue>) -> Option<(Vec<Place>, usize)> {
    let mut places = Vec::new();
    let mut end: usize = 0;
    for value in values {
        let parts = parts(value)?;
        let place = Place {
            offset: end.next_multiple_of(parts.align),
            size: parts.size(),
        };
        end = place.offset + place.size;
        places.push(place);
    }
    Some((places, end.next_multiple_of(16)))
}

/// Writes the values one after the other as the members of a struct. Returns `false` if a type is unknown.
pub(crate) fn pack(values: &[(String, UniformValue)], out: &mut Vec<u32>) -> bool {
    out.clear();
    let Some((places, size)) = layout(values.iter().map(|(_, value)| value)) else {
        return false;
    };
    out.resize(size / 4, 0);
    for ((_, value), place) in values.iter().zip(places) {
        if let Some(parts) = parts(value) {
            let from = parts.words.chunks_exact(parts.per_part);
            for (index, part) in from.enumerate() {
                let start = (place.offset + index * parts.stride) / 4;
                out[start..start + parts.per_part].copy_from_slice(part);
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn packed(value: UniformValue) -> Vec<u32> {
        let mut words = vec![7; 100];
        assert!(pack(&[("list".to_owned(), value)], &mut words));
        words
    }

    fn floats(words: &[u32]) -> Vec<f32> {
        words.iter().map(|word| f32::from_bits(*word)).collect()
    }

    /// Ported from PixiJS v8.24.0
    /// src/rendering/renderers/gpu/shader/utils/__tests__/createUboElementsWGSL.test.ts (MIT, see THIRD_PARTY_NOTICES.md).
    #[test]
    fn members_are_where_wgsl_expects_them() {
        let f32 = || UniformValue::F32(0.0);
        let vec2 = || UniformValue::Vec2([0.0; 2]);
        let vec3 = || UniformValue::Vec3([0.0; 3]);
        let vec4 = || UniformValue::Vec4([0.0; 4]);
        let mat2 = || UniformValue::Mat2x2([[0.0; 2]; 2]);
        let mat3 = || UniformValue::Mat3x3([[0.0; 3]; 3]);
        let mat4 = || UniformValue::Mat4x4([[0.0; 4]; 4]);
        type Case<'a> = (Vec<UniformValue>, &'a [usize], &'a [usize], usize);
        let cases: [Case<'_>; 10] = [
            (vec![mat3(), vec3()], &[48, 12], &[0, 48], 64),
            (vec![f32(), vec3(), vec3()], &[4, 12, 12], &[0, 16, 32], 48),
            (
                vec![f32(), f32(), f32(), f32()],
                &[4; 4],
                &[0, 4, 8, 12],
                16,
            ),
            (vec![f32(), mat2(), f32()], &[4, 16, 4], &[0, 8, 24], 32),
            (vec![vec2(), vec4(), f32()], &[8, 16, 4], &[0, 16, 32], 48),
            (
                vec![vec4(), f32(), mat2(), vec3()],
                &[16, 4, 16, 12],
                &[0, 16, 24, 48],
                64,
            ),
            (vec![mat4(), f32()], &[64, 4], &[0, 64], 80),
            (vec![f32(), vec2(), mat4()], &[4, 8, 64], &[0, 8, 16], 80),
            (vec![vec3(), mat3(), vec2()], &[12, 48, 8], &[0, 16, 64], 80),
            (
                vec![UniformValue::Vec3Array(vec![[0.0; 3]; 3]), mat3(), vec2()],
                &[48, 48, 8],
                &[0, 48, 96],
                112,
            ),
        ];
        for (values, sizes, offsets, total) in cases {
            let (places, size) = layout(&values).unwrap();
            let expected: Vec<_> = sizes
                .iter()
                .zip(offsets)
                .map(|(size, offset)| Place {
                    offset: *offset,
                    size: *size,
                })
                .collect();
            assert_eq!((places, size), (expected, total), "{values:?}");
        }
    }

    /// The tests of arrays are ported from PixiJS v8.24.0
    /// src/rendering/renderers/gpu/shader/utils/__tests__/createUboSyncFunctionWGSL.test.ts (MIT, see
    /// THIRD_PARTY_NOTICES.md).
    #[test]
    fn arrays_take_no_more_than_their_block() {
        let numbers = |count: usize| (1..=count).map(|number| number as f32);
        let list: Vec<f32> = numbers(8).collect();
        assert_eq!(floats(&packed(list.clone().into())), list);
        let list: Vec<f32> = numbers(16).collect();
        let pairs = list.as_chunks::<2>().0.to_vec();
        assert_eq!(floats(&packed(pairs.into())), list);
        let list: Vec<f32> = numbers(24).collect();
        let triples = packed(list.as_chunks::<3>().0.to_vec().into());
        assert_eq!(triples.len(), 32);
        let list: Vec<f32> = numbers(32).collect();
        let fours = list.as_chunks::<4>().0.to_vec();
        assert_eq!(floats(&packed(fours.into())), list);
    }

    #[test]
    fn vec4_arrays_are_consecutive() {
        let list = vec![
            [1.0, 2.0, 3.0, 4.0],
            [5.0, 6.0, 7.0, 8.0],
            [9.0, 10.0, 11.0, 12.0],
        ];
        assert_eq!(floats(&packed(list.clone().into())), list.as_flattened());
    }

    #[test]
    fn mat4_arrays_are_consecutive() {
        let numbers: Vec<f32> = (1..=32).map(|number: u8| number.into()).collect();
        let columns = numbers.as_chunks::<4>().0;
        let list = columns.as_chunks::<4>().0.to_vec();
        assert_eq!(floats(&packed(list.into())), numbers);
    }

    #[test]
    fn vec3_arrays_leave_a_gap() {
        let list = vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]];
        let expected = [1.0, 2.0, 3.0, 0.0, 4.0, 5.0, 6.0, 0.0, 7.0, 8.0, 9.0, 0.0];
        assert_eq!(floats(&packed(list.into())), expected);
    }

    #[test]
    fn matrices_with_three_rows_leave_a_gap() {
        let matrix = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]];
        let expected = [1.0, 2.0, 3.0, 0.0, 4.0, 5.0, 6.0, 0.0];
        assert_eq!(floats(&packed(matrix.into())), expected);
        let matrix = [[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]];
        let expected = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 0.0, 0.0];
        assert_eq!(floats(&packed(matrix.into())), expected);
    }

    /// Ported from PixiJS v8.24.0
    /// src/rendering/renderers/gl/shader/utils/__tests__/createUboSyncSTD40.test.ts (MIT, see THIRD_PARTY_NOTICES.md).
    #[test]
    fn large_integers_keep_their_bits() {
        let values = [
            ("idx".to_owned(), UniformValue::U32(0xdead_beef)),
            ("pair".to_owned(), [0x8000_0000_u32, 0xffff_ffff].into()),
        ];
        let mut words = Vec::new();
        assert!(pack(&values, &mut words));
        assert_eq!(words, [0xdead_beef, 0, 0x8000_0000, 0xffff_ffff]);
    }
}
