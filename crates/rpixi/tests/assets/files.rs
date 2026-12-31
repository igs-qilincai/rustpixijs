//! Images and color profiles that are put together from parts, so that they need no files of their own.

/// A chunk of a PNG file.
pub fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let length = data.len() as u32;
    let mut chunk = [&length.to_be_bytes()[..], kind, data].concat();
    chunk.extend(crc32(&chunk[4..]).to_be_bytes());
    chunk
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 * (crc & 1));
        }
    }
    !crc
}

/// Data of less than 64 KB for a PNG file, without compression.
pub fn zlib(data: &[u8]) -> Vec<u8> {
    let (mut a, mut b) = (1, 0);
    for byte in data {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    let length = data.len() as u16;
    let mut stream = vec![0x78, 0x01, 1];
    stream.extend(length.to_le_bytes());
    stream.extend((!length).to_le_bytes());
    stream.extend(data);
    stream.extend((b << 16 | a).to_be_bytes());
    stream
}

/// A PNG file from rows without padding.
pub fn png(width: u32, depth: u8, color: u8, chunks: &[Vec<u8>], rows: &[Vec<u8>]) -> Vec<u8> {
    let mut header = [width.to_be_bytes(), (rows.len() as u32).to_be_bytes()].concat();
    header.extend([depth, color, 0, 0, 0]);
    let rows: Vec<_> = rows
        .iter()
        .flat_map(|row| [&[0], &row[..]].concat())
        .collect();
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    file.extend(chunk(b"IHDR", &header));
    file.extend(chunks.concat());
    file.extend(chunk(b"IDAT", &zlib(&rows)));
    file.extend(chunk(b"IEND", b""));
    file
}

/// Adds chunks after the header.
pub fn png_with(png: &[u8], chunks: &[Vec<u8>]) -> Vec<u8> {
    let (header, rest) = png.split_at(8 + 25);
    [header, &chunks.concat(), rest].concat()
}

pub fn icc_chunk(profile: &[u8]) -> Vec<u8> {
    chunk(b"iCCP", &[b"profile\0\0", &zlib(profile)[..]].concat())
}

/// A segment of a JPEG file.
pub fn segment(marker: u8, data: &[u8]) -> Vec<u8> {
    let length = (data.len() + 2) as u16;
    [&[0xff, marker], &length.to_be_bytes()[..], data].concat()
}

/// The tag that says what the components of a JPEG file are: 0 for RGB or CMYK, 2 for YCCK.
pub fn adobe_segment(transform: u8) -> Vec<u8> {
    segment(0xee, &[b"Adobe\0\x64\0\0\0\0", &[transform][..]].concat())
}

pub fn icc_segment(profile: &[u8]) -> Vec<u8> {
    segment(0xe2, &[b"ICC_PROFILE\0\x01\x01", profile].concat())
}

/// Adds segments after the first one, which is APP0 or the one from Adobe.
pub fn jpeg_with(jpeg: &[u8], segments: &[Vec<u8>]) -> Vec<u8> {
    let (first, rest) = jpeg.split_at(first_segment_end(jpeg));
    [first, &segments.concat(), rest].concat()
}

/// Puts a segment in the place of the first one.
pub fn jpeg_with_first(jpeg: &[u8], segment: &[u8]) -> Vec<u8> {
    [&jpeg[..2], segment, &jpeg[first_segment_end(jpeg)..]].concat()
}

/// A JPEG file with 8 x 8 pixels that have the same amounts of cyan, magenta, yellow and black ink.
pub fn cmyk_jpeg(inks: [u8; 4], segments: &[Vec<u8>]) -> Vec<u8> {
    let components = [1, 2, 3, 4].map(|id| [id, 0x11, 0]).concat();
    // Differences have 0 to 8 bits, whose number takes 4 bits. All else is the end of the block, a zero.
    let [mut differences, mut rest] = [[0; 17]; 2];
    [differences[4], rest[0], rest[1]] = [9, 0x10, 1];
    let mut bits = String::new();
    for ink in inks {
        // The files say how much ink is missing.
        let value = 127 - i32::from(ink);
        let size = (32 - value.abs().leading_zeros()) as usize;
        let code = if value < 0 {
            value + (1 << size) - 1
        } else {
            value
        };
        bits += &format!("{size:04b}");
        if size > 0 {
            bits += &format!("{code:0size$b}");
        }
        bits += "0";
    }
    let mut file = [&[0xff, 0xd8][..], &adobe_segment(0), &segments.concat()].concat();
    file.extend(segment(0xdb, &[&[0][..], &[8; 64]].concat()));
    file.extend(segment(
        0xc0,
        &[&[8, 0, 8, 0, 8, 4], &components[..]].concat(),
    ));
    file.extend(segment(
        0xc4,
        &[&differences[..], &[0, 1, 2, 3, 4, 5, 6, 7, 8]].concat(),
    ));
    file.extend(segment(0xc4, &[&rest[..], &[0]].concat()));
    file.extend(segment(0xda, &[4, 1, 0, 2, 0, 3, 0, 4, 0, 0, 63, 0]));
    for byte in bits.as_bytes().chunks(8) {
        let byte = format!("{:1<8}", str::from_utf8(byte).unwrap());
        let byte = u8::from_str_radix(&byte, 2).unwrap();
        file.push(byte);
        if byte == 0xff {
            file.push(0);
        }
    }
    file.extend([0xff, 0xd9]);
    file
}

fn first_segment_end(jpeg: &[u8]) -> usize {
    assert!(matches!(jpeg[..4], [0xff, 0xd8, 0xff, 0xe0 | 0xee]));
    4 + usize::from(u16::from_be_bytes([jpeg[4], jpeg[5]]))
}

/// Adds a profile to a lossy WebP file without other features.
pub fn webp_with_icc(webp: &[u8], width: u32, height: u32, profile: &[u8]) -> Vec<u8> {
    let mut features = vec![0x20, 0, 0, 0];
    features.extend(&(width - 1).to_le_bytes()[..3]);
    features.extend(&(height - 1).to_le_bytes()[..3]);
    let mut content = b"WEBP".to_vec();
    for (kind, data) in [(b"VP8X", &features[..]), (b"ICCP", profile)] {
        content.extend(kind);
        content.extend((data.len() as u32).to_le_bytes());
        content.extend(data);
        content.resize(content.len().next_multiple_of(2), 0);
    }
    content.extend(&webp[12..]);
    let size = content.len() as u32;
    [b"RIFF", &size.to_le_bytes()[..], &content].concat()
}

/// EXIF data with nothing but the orientation.
pub fn exif(orientation: u8) -> Vec<u8> {
    let entry = [1, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0];
    [b"MM\0\x2a\0\0\0\x08\0\x01", &entry[..], &[0; 4]].concat()
}

type Tag<'a> = (&'a [u8; 4], Vec<u8>);

/// A color profile of version 2.4.
fn icc(class: &[u8; 4], from: &[u8; 4], to: &[u8; 4], tags: &[Tag<'_>]) -> Vec<u8> {
    let white = xyz(0.9642, 1.0, 0.8249);
    let name = [b"desc\0\0\0\0\0\0\0\x02x\0", &[0; 78][..]].concat();
    let mut tags = tags.to_vec();
    tags.extend([(b"wtpt", white.clone()), (b"desc", name)]);
    let mut table = (tags.len() as u32).to_be_bytes().to_vec();
    let mut data = Vec::new();
    for (kind, content) in &tags {
        let start = 128 + 4 + 12 * tags.len() + data.len();
        table.extend(*kind);
        table.extend(
            [start as u32, content.len() as u32]
                .map(u32::to_be_bytes)
                .concat(),
        );
        data.extend(content);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    let mut header = vec![0; 128];
    header[..4].copy_from_slice(&((128 + table.len() + data.len()) as u32).to_be_bytes());
    header[8..12].copy_from_slice(&[2, 0x40, 0, 0]);
    header[12..24].copy_from_slice(&[*class, *from, *to].concat());
    header[36..40].copy_from_slice(b"acsp");
    header[68..80].copy_from_slice(&white[8..]);
    [header, table, data].concat()
}

fn xyz(x: f64, y: f64, z: f64) -> Vec<u8> {
    let values = [x, y, z].map(|value| ((value * 65_536.0).round() as i32).to_be_bytes());
    [b"XYZ \0\0\0\0", &values.concat()[..]].concat()
}

fn gamma(value: f64) -> Vec<u8> {
    let value = ((value * 256.0) as u16).to_be_bytes();
    [b"curv\0\0\0\0\0\0\0\x01", &value[..]].concat()
}

/// The primaries of Display P3 with a gamma of 2.2.
pub fn rgb_profile() -> Vec<u8> {
    let tags: [Tag<'_>; 6] = [
        (b"rXYZ", xyz(0.51512, 0.2412, -0.00105)),
        (b"gXYZ", xyz(0.29198, 0.69225, 0.04189)),
        (b"bXYZ", xyz(0.1571, 0.06657, 0.78407)),
        (b"rTRC", gamma(2.2)),
        (b"gTRC", gamma(2.2)),
        (b"bTRC", gamma(2.2)),
    ];
    icc(b"mntr", b"RGB ", b"XYZ ", &tags)
}

/// Lighter than sRGB.
pub fn gray_profile() -> Vec<u8> {
    icc(b"mntr", b"GRAY", b"XYZ ", &[(b"kTRC", gamma(1.5))])
}

/// Inks that are not quite cyan, magenta, yellow and black.
pub fn cmyk_profile() -> Vec<u8> {
    let line: Vec<u8> = (0..=255).collect();
    let mut table = b"mft1\0\0\0\0\x04\x03\x02\0".to_vec();
    for at in 0..9 {
        table.extend(if at % 4 == 0 { 0x1_0000_i32 } else { 0 }.to_be_bytes());
    }
    table.extend(line.repeat(4));
    for inks in 0..16 {
        let [c, m, y, k] = [8, 4, 2, 1].map(|ink| f64::from(u8::from(inks & ink != 0)));
        let paper = 1.0 - 0.8 * k;
        let lightness = 95.0 * paper * (1.0 - 0.4 * c) * (1.0 - 0.45 * m) * (1.0 - 0.1 * y);
        let a = paper * (65.0 * m - 35.0 * c);
        let b = paper * (80.0 * y - 45.0 * c - 5.0 * m);
        table.extend([lightness * 2.55, a + 128.0, b + 128.0].map(|value| value.round() as u8));
    }
    table.extend(line.repeat(3));
    icc(b"prtr", b"CMYK", b"Lab ", &[(b"A2B0", table)])
}
