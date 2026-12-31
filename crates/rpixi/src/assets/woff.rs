//! Fonts for the web: WOFF, which compresses each table of a TTF or OTF file, and WOFF2.

#[cfg(feature = "woff")]
pub(super) use decoder::decompress;

/// The format by the first bytes. Names do not matter, as in browsers.
pub(super) fn format(bytes: &[u8]) -> Option<&'static str> {
    match bytes.get(..4)? {
        b"wOFF" => Some("WOFF"),
        b"wOF2" => Some("WOFF2"),
        _ => None,
    }
}

#[cfg(not(feature = "woff"))]
pub(super) fn decompress(bytes: &[u8]) -> Result<Vec<u8>, super::AssetError> {
    let format = format(bytes).unwrap_or("compressed");
    Err(super::AssetError::Unsupported(format!(
        "this build cannot read {format} fonts, it needs the feature `woff`"
    )))
}

#[cfg(feature = "woff")]
mod decoder {
    use std::error::Error;

    use flate2::{Decompress, FlushDecompress, Status};

    use crate::assets::AssetError;

    /// The limit that wuff has for WOFF2.
    const MAX_BYTES: u64 = 128 << 20;
    /// Deflate turns two bits into 258 bytes at best.
    const MAX_RATIO: u64 = 1032;

    fn damaged() -> AssetError {
        AssetError::invalid("font", "the compressed data is damaged")
    }

    fn number(bytes: &[u8], at: usize) -> Result<u32, AssetError> {
        let bytes = bytes.get(at..).and_then(<[u8]>::first_chunk);
        bytes.copied().map(u32::from_be_bytes).ok_or_else(damaged)
    }

    /// The TTF, OTF or TTC file inside.
    ///
    /// Before it is refused, a malicious WOFF2 file can take more than a thousand times its size in memory,
    /// see `docs/DEVIATIONS.md`.
    pub fn decompress(bytes: &[u8]) -> Result<Vec<u8>, AssetError> {
        let font = if super::format(bytes) == Some("WOFF") {
            check_directory(bytes)?;
            wuff::decompress_woff1_with_custom_z(bytes, &mut inflate)
        } else {
            // wuff adds a position to this size, which can overflow with 32 bits.
            if number(bytes, 20)? as usize > bytes.len() {
                return Err(damaged());
            }
            wuff::decompress_woff2(bytes)
        };
        font.map_err(|_| damaged())
    }

    /// Unlike the function of wuff, this refuses tables that go on after `size` bytes, as browsers do.
    fn inflate(bytes: &[u8], size: usize) -> Result<Vec<u8>, Box<dyn Error>> {
        let mut table = Vec::with_capacity(size);
        let mut stream = Decompress::new(true);
        match stream.decompress_vec(bytes, &mut table, FlushDecompress::Finish)? {
            Status::StreamEnd => Ok(table),
            _ => Err("the size is wrong".into()),
        }
    }

    /// wuff allocates whatever the table directory of a WOFF file asks for.
    fn check_directory(bytes: &[u8]) -> Result<(), AssetError> {
        let count = number(bytes, 12)? >> 16;
        let end = 44 + 20 * count as usize;
        let directory = bytes.get(44..end).ok_or_else(damaged)?;
        let mut total = u64::from(12 + 16 * count);
        let mut tables = Vec::new();
        for entry in directory.as_chunks::<20>().0 {
            let start = u64::from(number(entry, 4)?);
            let length = u64::from(number(entry, 8)?);
            let original = u64::from(number(entry, 12)?);
            if length > original || original > length * MAX_RATIO {
                return Err(damaged());
            }
            total += original.next_multiple_of(4);
            tables.push(start..start + length);
        }
        if total > MAX_BYTES {
            return Err(AssetError::TooLarge {
                what: "the decompressed font".to_owned(),
                limit: MAX_BYTES,
            });
        }
        tables.sort_unstable_by_key(|table| (table.start, table.end));
        let mut free = end as u64;
        for table in tables {
            if table.start < free || table.end > bytes.len() as u64 {
                return Err(damaged());
            }
            free = table.end;
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "woff"))]
mod tests {
    use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::*;
    use crate::assets::AssetError;

    const FONT: &[u8] = include_bytes!("../../../rpixi-text/tests/fonts/RpixiTestSans.ttf");
    const WOFF: &[u8] = include_bytes!("../../tests/fixtures/RpixiTestSans.woff");
    const WOFF2: &[u8] = include_bytes!("../../tests/fixtures/RpixiTestSans.woff2");

    #[derive(Debug, Default, PartialEq)]
    struct Outline(Vec<(char, [f32; 6])>);

    impl OutlineBuilder for Outline {
        fn move_to(&mut self, x: f32, y: f32) {
            self.0.push(('M', [x, y, 0.0, 0.0, 0.0, 0.0]));
        }

        fn line_to(&mut self, x: f32, y: f32) {
            self.0.push(('L', [x, y, 0.0, 0.0, 0.0, 0.0]));
        }

        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            self.0.push(('Q', [x1, y1, x, y, 0.0, 0.0]));
        }

        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            self.0.push(('C', [x1, y1, x2, y2, x, y]));
        }

        fn close(&mut self) {
            self.0.push(('Z', [0.0; 6]));
        }
    }

    fn assert_same_font(bytes: &[u8], index: u32) {
        let (font, expected) = (
            Face::parse(bytes, index).unwrap(),
            Face::parse(FONT, 0).unwrap(),
        );
        assert_eq!(font.number_of_glyphs(), expected.number_of_glyphs());
        let mut points = 0;
        for id in (0..expected.number_of_glyphs()).map(GlyphId) {
            assert_eq!(font.glyph_hor_advance(id), expected.glyph_hor_advance(id));
            assert_eq!(
                font.glyph_hor_side_bearing(id),
                expected.glyph_hor_side_bearing(id)
            );
            let mut outlines = [Outline::default(), Outline::default()];
            let bounds = [&font, &expected]
                .iter()
                .zip(&mut outlines)
                .map(|(face, outline)| face.outline_glyph(id, outline))
                .collect::<Vec<_>>();
            assert_eq!(bounds[0], bounds[1], "{id:?}");
            assert_eq!(outlines[0], outlines[1], "{id:?}");
            points += outlines[0].0.len();
        }
        assert!(points > 5000, "{points}");
        for tag in [
            b"OS/2", b"cmap", b"hhea", b"name", b"GDEF", b"GPOS", b"GSUB",
        ] {
            let tag = Tag::from_bytes(tag);
            let tables = [&font, &expected].map(|face| face.raw_face().table(tag));
            assert!(tables[1].is_some());
            assert_eq!(tables[0], tables[1], "{tag}");
        }
    }

    #[test]
    fn fonts_stay_the_same() {
        assert_same_font(&decompress(WOFF).unwrap(), 0);
        assert_same_font(&decompress(WOFF2).unwrap(), 0);
    }

    fn is_damaged(bytes: &[u8]) -> bool {
        matches!(decompress(bytes), Err(AssetError::Invalid { .. }))
    }

    fn set(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }

    /// Tables are pairs of the original size and the content.
    fn woff(tables: &[(u32, &[u8])]) -> Vec<u8> {
        let mut bytes = b"wOFF\0\x01\0\0".to_vec();
        bytes.resize(44 + 20 * tables.len(), 0);
        bytes[13] = tables.len() as u8;
        for (index, (original, content)) in tables.iter().enumerate() {
            let entry = 44 + 20 * index;
            bytes[entry..entry + 4].copy_from_slice(format!("tab{index}").as_bytes());
            let position = bytes.len() as u32;
            set(&mut bytes, entry + 4, position);
            set(&mut bytes, entry + 8, content.len() as u32);
            set(&mut bytes, entry + 12, *original);
            bytes.extend_from_slice(content);
            bytes.resize(bytes.len().next_multiple_of(4), 0);
        }
        let length = bytes.len() as u32;
        set(&mut bytes, 8, length);
        bytes
    }

    /// 1000 zeros.
    const ZEROS: &[u8] = b"\x78\x9c\x63\x60\x18\x05\xa3\x60\x14\x0c\x77\0\0\x03\xe8\0\x01";

    #[test]
    fn sizes_that_are_not_true_are_errors() {
        assert!(decompress(&woff(&[(4, b"abcd"), (1000, ZEROS)])).is_ok());
        for original in [0, 16, 500, 999, 1001, 1032 * 17, 1032 * 17 + 1, u32::MAX] {
            assert!(is_damaged(&woff(&[(original, ZEROS)])), "{original}");
        }
    }

    #[test]
    fn fonts_that_get_too_large_are_refused() {
        let content = vec![0; 130_100];
        let result = decompress(&woff(&[(1032 * 130_100, &content)]));
        assert!(matches!(result, Err(AssetError::TooLarge { .. })));
        let half = &content[..65_050];
        let result = decompress(&woff(&[(1032 * 65_050, half), (1032 * 65_050, half)]));
        assert!(matches!(result, Err(AssetError::TooLarge { .. })));
    }

    #[test]
    fn tables_cannot_share_data() {
        let font = woff(&[(1000, ZEROS), (1000, ZEROS)]);
        let first = 44 + 40;
        for start in [0, 44, first, first + 1, first + 16] {
            let mut font = font.clone();
            set(&mut font, 64 + 4, start);
            assert!(is_damaged(&font), "{start}");
        }
        let mut font = font.clone();
        set(&mut font, 64 + 4, u32::MAX);
        assert!(is_damaged(&font));
        // Nor with the directory.
        let mut font = woff(&[(4, b"abcd")]);
        set(&mut font, 44 + 4, 44);
        assert!(is_damaged(&font));
    }

    #[test]
    fn no_field_can_crash() {
        for font in [WOFF, WOFF2] {
            for at in 4..600 {
                for value in [0, 1, 0x7fff_ffff, u32::MAX - font.len() as u32, u32::MAX] {
                    let mut font = font.to_vec();
                    set(&mut font, at, value);
                    let _ = decompress(&font);
                }
            }
        }
    }

    #[test]
    fn files_that_are_cut_off_are_errors() {
        for font in [WOFF, WOFF2] {
            for length in (0..200).chain((200..font.len()).step_by(97)) {
                assert!(is_damaged(&font[..length]), "{length}");
                // The same with a header that knows.
                if length >= 12 {
                    let mut font = font[..length].to_vec();
                    set(&mut font, 8, length as u32);
                    assert!(is_damaged(&font), "{length}");
                }
            }
        }
    }

    #[test]
    fn damaged_files_are_errors_or_fonts() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut random = |end: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as usize % end
        };
        for font in [WOFF, WOFF2] {
            for _ in 0..300 {
                let mut font = font.to_vec();
                for _ in 0..=random(8) {
                    let at = random(font.len());
                    font[at] = random(256) as u8;
                }
                let _ = decompress(&font);
            }
        }
    }

    /// The number of type UIntBase128.
    fn push_size(bytes: &mut Vec<u8>, size: usize) {
        for shift in [14, 7] {
            if size >> shift != 0 {
                bytes.push((size >> shift) as u8 | 0x80);
            }
        }
        bytes.push(size as u8 & 0x7f);
    }

    /// A WOFF2 file with two fonts that share all tables. Nothing is compressed.
    fn collection() -> Vec<u8> {
        let mut tables = Vec::from(FONT[12..][..16 * usize::from(FONT[5])].as_chunks::<16>().0);
        // A collection needs these two next to each other.
        tables.sort_by_key(|entry| (entry[..4] == *b"loca", entry[..4] == *b"glyf"));
        let count = tables.len() as u8;
        let mut bytes = b"wOF2ttcf".to_vec();
        bytes.resize(48, 0);
        bytes[13] = count;
        bytes[19] = 1;
        let mut content = Vec::new();
        for entry in &tables {
            let [start, length] = [8, 12].map(|at| {
                let number = entry[at..at + 4].try_into().unwrap();
                u32::from_be_bytes(number) as usize
            });
            // How to say that nothing is transformed.
            let version = if matches!(&entry[..4], b"glyf" | b"loca") {
                3
            } else {
                0
            };
            bytes.push(version << 6 | 63);
            bytes.extend_from_slice(&entry[..4]);
            push_size(&mut bytes, length);
            content.extend_from_slice(&FONT[start..start + length]);
        }
        bytes.extend_from_slice(b"\0\x01\0\0\x02");
        for _ in 0..2 {
            bytes.push(count);
            bytes.extend_from_slice(&FONT[..4]);
            bytes.extend(0..count);
        }
        // Brotli for a block that is stored as it is, and an empty one at the end.
        let start = bytes.len();
        let block = (content.len() - 1) << 4 | 1 << 20;
        bytes.extend_from_slice(&block.to_le_bytes()[..3]);
        bytes.extend_from_slice(&content);
        bytes.push(3);
        let compressed = (bytes.len() - start) as u32;
        set(&mut bytes, 20, compressed);
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        let length = bytes.len() as u32;
        set(&mut bytes, 8, length);
        bytes
    }

    #[test]
    fn collections_keep_all_fonts() {
        let file = collection();
        let fonts = decompress(&file).unwrap();
        assert_eq!(ttf_parser::fonts_in_collection(&fonts), Some(2));
        assert_same_font(&fonts, 0);
        assert_same_font(&fonts, 1);
        for at in 48..300 {
            for value in [0, 1, 0x7f, 0x80, 0xfd, 0xff] {
                let mut file = file.clone();
                file[at] = value;
                let _ = decompress(&file);
            }
        }
    }
}
