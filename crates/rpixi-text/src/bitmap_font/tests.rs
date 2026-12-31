// Ported from PixiJS v8.24.0: src/scene/text-bitmap/asset/__tests__/bitmapFontTextParser.test.ts,
// src/scene/text-bitmap/asset/__tests__/bitmapFontXMLStringParser.test.ts and the parts of
// src/scene/text-bitmap/__tests__/BitmapFontLoader.test.ts that concern parsing. The fixtures of the
// last one are written out here with the same expected values.

use super::*;

const TEXT: &str = r#"
info face="sans-serif" size=36 bold=0 italic=0 charset="" unicode=1 stretchH=100 smooth=1 aa=1 padding=1,1,1,1 spacing=1,1
common lineHeight=36 base=27 scaleW=256 scaleH=256 pages=1 packed=0
page id=0 file="sans-serif.png"
chars count=2
char id=32 x=0 y=0 width=0 height=0 xoffset=0 yoffset=0 xadvance=12 page=0 chnl=15
char id=33 x=244 y=107 width=8 height=30 xoffset=4 yoffset=0 xadvance=15 page=0 chnl=15
"#;

const XML: &str = r#"<?xml version="1.0"?>
<font>
  <info face="ERAMv1_1" size="12" bold="0" italic="0" charset="" unicode="1" stretchH="100" smooth="0" aa="0" padding="0,0,0,0" spacing="0,0" outline="0"/>
  <common lineHeight="12" base="11" scaleW="1010" scaleH="12" pages="1" packed="0" alphaChnl="0" redChnl="4" greenChnl="4" blueChnl="4"/>
  <pages>
    <page id="0" file="eram-text-1.png" />
  </pages>
  <chars count="75">
    <char id="32" x="0" y="0" width="10" height="12" xoffset="0" yoffset="0" xadvance="9" page="0" chnl="15" />
    <char id="33" x="10" y="0" width="10" height="12" xoffset="0" yoffset="0" xadvance="9" page="0" chnl="15" />
  </chars>
</font>"#;

fn parse(data: &str) -> BitmapFontData {
    BitmapFontData::parse(data).unwrap()
}

fn page(id: u32, file: &str) -> BitmapFontPage {
    BitmapFontPage {
        id,
        file: file.to_owned(),
    }
}

fn frame(font: &BitmapFontData, letter: &str) -> [f32; 4] {
    let char = &font.chars[letter];
    [char.x, char.y, char.width, char.height]
}

#[test]
fn text_chars_without_letter() {
    let font = parse(TEXT);
    let expected = BitmapChar {
        id: 33,
        page: 0,
        x: 244.0,
        y: 107.0,
        width: 8.0,
        height: 30.0,
        x_offset: 4.0,
        y_offset: 0.0,
        x_advance: 15.0,
        kerning: HashMap::new(),
    };
    assert_eq!(font.chars["!"], expected);
    assert_eq!(font.pages, [page(0, "sans-serif.png")]);
    assert_eq!(
        (font.font_family.as_str(), font.font_size),
        ("sans-serif", 36.0)
    );
    assert_eq!((font.line_height, font.distance_field), (36.0, None));
}

#[test]
fn xml_chars_without_letter() {
    let expected = BitmapChar {
        id: 33,
        page: 0,
        x: 10.0,
        y: 0.0,
        width: 10.0,
        height: 12.0,
        x_offset: 0.0,
        y_offset: 0.0,
        x_advance: 9.0,
        kerning: HashMap::new(),
    };
    assert_eq!(parse(XML).chars["!"], expected);
}

#[test]
fn base_line_offset() {
    assert_eq!(parse(TEXT).base_line_offset, 9.0);
    assert_eq!(parse(XML).base_line_offset, 1.0);
    assert_eq!(parse(&TEXT.replace("base=27 ", "")).base_line_offset, 0.0);
    assert_eq!(
        parse(&XML.replace("base=\"11\" ", "")).base_line_offset,
        0.0
    );
}

#[test]
fn ignores_a_line_without_pairs() {
    let font = parse(&format!("{TEXT}kernings none\n"));
    let mut letters: Vec<_> = font.chars.keys().collect();
    letters.sort();
    assert_eq!(letters, [" ", "!"]);
}

const LETTERS_TEXT: &str = r#"info face="font" size=24
common lineHeight=27 base=18 scaleW=46 scaleH=201 pages=1 packed=0
page id=0 file="font.png"
chars count=5
char id=65 x=2 y=2 width=19 height=20 xoffset=0 yoffset=0 xadvance=16 page=0 chnl=15
char id=66 x=2 y=24 width=15 height=20 xoffset=2 yoffset=0 xadvance=16 page=0 chnl=15
char id=67 x=23 y=2 width=18 height=20 xoffset=1 yoffset=0 xadvance=17 page=0 chnl=15
char id=68 x=19 y=24 width=17 height=20 xoffset=2 yoffset=0 xadvance=17 page=0 chnl=15
kerning first=65 second=67 amount=-1
kerning first=65 second=999 amount=-1
"#;

/// The same font as XML, with attributes in another order.
fn letters_xml() -> String {
    let mut xml = String::from("<font>");
    for line in LETTERS_TEXT.lines() {
        let (name, rest) = line.split_once(' ').unwrap();
        let mut pairs: Vec<String> = rest
            .split(' ')
            .map(|pair| {
                let (key, value) = pair.split_once('=').unwrap();
                format!("{key}=\"{}\"", value.trim_matches('"'))
            })
            .collect();
        pairs.reverse();
        xml += &format!("<{name} {}/>", pairs.join(" "));
    }
    xml + "</font>"
}

#[test]
fn both_flavors_agree() {
    let font = parse(LETTERS_TEXT);
    assert_eq!(frame(&font, "A"), [2.0, 2.0, 19.0, 20.0]);
    assert_eq!(frame(&font, "B"), [2.0, 24.0, 15.0, 20.0]);
    assert_eq!(frame(&font, "C"), [23.0, 2.0, 18.0, 20.0]);
    assert_eq!(frame(&font, "D"), [19.0, 24.0, 17.0, 20.0]);
    assert!(!font.chars.contains_key("E"));
    assert_eq!(font.chars["C"].kerning, HashMap::from([(65, -1.0)]));
    assert_eq!(parse(&letters_xml()), font);
}

#[test]
fn kerning_uses_the_id_that_the_letter_kept() {
    let font = parse(&format!("{LETTERS_TEXT}char id=1000 letter=\"A\" page=0\n"));
    assert_eq!(font.chars["A"].id, 1000);
    assert_eq!(font.chars["C"].kerning, HashMap::from([(1000, -1.0)]));
}

#[test]
fn chars_refer_to_pages_by_position() {
    let data = letters_xml()
        .replace(
            "<page file=\"font.png\" id=\"0\"/>",
            "<page id=\"1\" file=\"cd.png\"/><page id=\"0\" file=\"ab.png\"/>",
        )
        .replace("page=\"0\" xadvance=\"17\"", "page=\"1\" xadvance=\"17\"");
    let font = parse(&data);
    assert_eq!(font.pages, [page(1, "cd.png"), page(0, "ab.png")]);
    assert_eq!(font.pages[font.chars["A"].page].file, "cd.png");
    assert_eq!(font.pages[font.chars["C"].page].file, "ab.png");
}

#[test]
fn chars_without_page_use_the_first() {
    assert_eq!(
        parse(&LETTERS_TEXT.replace("page=0 ", "")).chars["A"].page,
        0
    );
}

#[test]
fn distance_fields() {
    let with = |kind| {
        parse(&format!(
            "{TEXT}distanceField fieldType={kind} distanceRange=8\n"
        ))
    };
    let field = |kind| Some(DistanceField { kind, range: 8.0 });
    assert_eq!(with("sdf").distance_field, field(DistanceFieldKind::Sdf));
    assert_eq!(with("msdf").distance_field, field(DistanceFieldKind::Msdf));
    assert_eq!(with("none").distance_field, None);
    assert_eq!(with("other").distance_field, None);

    let xml = XML.replace(
        "<chars",
        "<distanceField fieldType=\"msdf\" distanceRange=\"8\"/><chars",
    );
    assert_eq!(parse(&xml).distance_field, field(DistanceFieldKind::Msdf));
}

#[test]
fn letters_are_text_even_when_they_look_like_numbers_or_syntax() {
    let data = format!(
        "{TEXT}char id=1 letter=\"space\"\nchar id=2 letter=\"\"\"\nchar id=3 letter=\"=\" x=7\n\
         char id=4 letter=\"1\"\nchar id=128512 x=5\nchar id=5 char=\"ab c\" x=6\n"
    )
    .replace("face=\"sans-serif\"", "face=\"007 = Bond\"");
    let font = parse(&data);
    assert_eq!(font.font_family, "007 = Bond");
    assert_eq!(font.chars[" "].id, 1);
    assert_eq!(font.chars["\""].id, 2);
    assert_eq!((font.chars["="].id, font.chars["="].x), (3, 7.0));
    assert_eq!(font.chars["1"].id, 4);
    assert_eq!(font.chars["😀"].x, 5.0);
    assert_eq!(font.chars["ab c"].x, 6.0);
}

#[test]
fn recognizes_the_format() {
    assert!(BitmapFontData::is_bitmap_font(TEXT) && BitmapFontData::is_bitmap_font(XML));
    assert!(BitmapFontData::is_bitmap_font(&format!("\u{FEFF}{XML}")));
    for data in [
        "",
        "abcdefg",
        "information technology",
        "<?xml version=\"1.0\"?><!DOCTYPE WISHES<!ELEMENT WISHES (to, from)><Wishes >Have a good day!!</WISHES >",
    ] {
        assert!(!BitmapFontData::is_bitmap_font(data), "{data}");
        assert!(BitmapFontData::parse(data).is_err(), "{data}");
    }
}

#[test]
fn malformed_files_are_errors_or_partial_fonts_but_never_panics() {
    for data in [TEXT.to_owned(), XML.to_owned(), letters_xml()] {
        for (end, _) in data.char_indices() {
            let _ = BitmapFontData::parse(&data[..end]);
            let _ = BitmapFontData::parse(&format!("{}é\"{}", &data[..end], &data[end..]));
        }
    }
    let extreme = TEXT
        .replace("id=33", "id=-1")
        .replace("id=32", "id=55296")
        .replace("size=36", "size=99999999999");
    assert!(BitmapFontData::parse(&extreme).is_err());
}
