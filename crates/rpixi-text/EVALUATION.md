# Text evaluation

Question: can rpixi lay out text with `cosmic-text` 0.19.0, using only fonts loaded from bytes, with the
same result on desktop and in WASM, and what does that mean for the shared interfaces?

## Conclusions

1. It works. Layout and glyph masks are bit-identical between the native and the WASM build in Chrome
   for Testing 159. Only stroked glyphs differ, by at most 20/255 in a few pixels at round joins.
2. Widths, ascent and descent match `measureText` of the same font bytes, with one exception: where
   full-width punctuation marks meet, Chrome sets them closer. rpixi does not. See "Against the browser".
3. `cosmic-text` is useful here as a shaper with bidirectional reordering and nothing more. Line
   breaking, letter spacing, alignment, line height and font matching follow PixiJS rules that it cannot
   express, so this crate implements them.
4. PixiJS never wraps Chinese text unless `breakWords` is on, and then lets lines start with "，" or "」".
   `LineBreak::Unicode` wraps Traditional Chinese like CSS, except at hyphens next to digits. Decided:
   `LineBreak::Pixi` is the default, the other an option.
5. Rasterize glyphs directly into an atlas and draw them as quads. Two cases need something else: text whose
   parts overlap while it is translucent has to be composited first, and very large text suits the vector
   pipeline better.
6. Text adds about 498 KB to a gzipped WASM build, bitmap font parsing alone about 26 KB. Each has a Cargo
   feature, `text` and `bitmap-text`.
7. A real Traditional Chinese font confirms these results. Its glyphs are complete, correct and not clipped,
   and loading it takes no noticeable time, even with all 20,950 glyphs.

## How to run it

```sh
cargo test -p rpixi-text                             # unit, layout, raster and damaged font tests
DAMAGED_FONT_ROUNDS=1000 cargo test -p rpixi-text --test damaged_fonts -- --nocapture
node crates/rpixi-text/eval/web.mjs [output dir]     # native against Chrome, and against canvas and CSS
crates/rpixi-text/eval/size.sh                       # WASM size of each part
cargo run --release -p rpixi-text --example text_eval -- bench
cargo run --release -p rpixi-text --example text_eval -- bench-font FONT
cargo run --release -p rpixi-text --example text_eval -- atlas
cargo run --release -p rpixi-text --example text_eval -- vector FONT TEXT
```

The web run starts Chrome for Testing without a window, with a new temporary profile that it deletes
afterwards. `CHROME`, `WASM_BINDGEN` and `WASM_OPT` name the tools if they are not in `.tools`. It also
writes `comparison.png`, with rpixi on the left and Chrome on the right. `EXTRA_FONT` names another font
file to time.

Measured on an Apple M4 Pro with macOS 26.4 and Rust 1.101.0.

## Native against WASM

`eval/cases.rs` runs in both builds: 42 cases, 150 lines, 1,844 glyphs and 3,279 glyph images, covering
Latin, Traditional Chinese, Hebrew, emoji sequences, both line breaking modes, all whitespace modes,
alignment, strokes, a variable font and synthetic styles.

| Compared | Result |
| --- | --- |
| Line count, line text, line positions and widths | identical |
| Glyph ids, positions, advances, clusters | identical, compared as exact `f32` values |
| Fill masks and color images | identical bytes |
| Stroke masks | 59 of 66 identical, the rest differ by at most 20/255 |

The stroke difference is in the round joins of `zeno`, which use trigonometric functions. Reference images
of stroked text need a small tolerance across platforms.

System fonts are never read. A library without fonts returns `TextError::NoFonts`, and a character that no
loaded font has becomes glyph 0.

## Against the browser

Same font bytes in Chrome, 16 strings at three sizes for widths:

- Advance width, line width, ascent and descent agree to two decimals, including kerning, for Latin,
  Chinese, mixed text and emoji. The exceptions are full-width punctuation, described below, and kerning
  across hyphens: "Pre-Tokyo A-V Y-Y" is 1.04 px wider at 26 px, because `cosmic-text` shapes both sides on
  their own.
- Ascent and descent come from the first font of the list. At 26 px they are 24.54 and 6.27 with the Latin
  font first, 25.56 and 7.25 with the Chinese font first. Every full-width glyph of the test font fits into
  the latter. When Chrome has to embolden a font that has no bold face, both grow by 1/64 em. rpixi does not
  count that.
- Fill masks have the same position and shape, but cover less than Chrome's: 12% less for Latin, 14% to 19%
  less for Chinese. Stems in Chrome are about a quarter pixel thicker in both directions, which matters more
  for dense characters. That is consistent with font smoothing on macOS and was not examined further. Text
  will look slightly lighter than PixiJS on macOS.
- Each of the 1,738 characters of the list that have pixels was also drawn alone at 40 px. The difference is
  16% of the coverage in the median and 23% for the worst, "灣". Without outliers, no glyph is wrong,
  missing or clipped. The pictures were also checked by eye.
- Strokes are as wide as the geometry says (a 2.35 px stem with a 4 px stroke covers 6.34 px). Chrome's
  are softer and about 0.55 px narrower at that size. The reason is unknown. Chinese strokes cover 2% to 4%
  more than Chrome's. A stroke of 4 px at 26 px leaves almost no gaps in dense characters, in Chrome as well.

**Punctuation.** Chrome halves the empty side of full-width punctuation next to other punctuation, in CSS
(`text-spacing-trim`) and also in `measureText` and `fillText`, if the font has the `halt` feature:

| Text at 26 px | rpixi | Chrome |
| --- | --- | --- |
| 繁體中文，測試「標點」。 | 312 | 299 |
| 他說：「『你好』嗎？」（真的……）《好》、【對】 | 624 | 546 |

PixiJS in Chrome therefore draws such text up to half an em narrower for each pair. The sum of the characters
measured one by one equals the width in rpixi. The earlier generated font had no `halt` feature and hid this.
Matching it needs a table of the affected pairs and shaping those characters with `halt`. It is not
implemented; the recommendation is an option in the text line, off by default. Other browsers were not tested.

Pixel comparison with upstream text scenes therefore cannot work even with identical fonts.

## Mapping PixiJS text to cosmic-text

"Own code" means implemented and tested in this crate unless noted.

| Feature | cosmic-text | What rpixi does |
| --- | --- | --- |
| Shaping, ligatures, kerning, bidi | direct | uses it for one line at a time, without a width |
| Font matching | exact weights only; a missing bold silently picks another family | own code: CSS matching, fallback per grapheme, synthetic bold and italic |
| `wordWrap` | UAX #14 only | own code: port of the PixiJS algorithm |
| `breakWords` | similar mode, other results | own code: breaks between graphemes |
| `whiteSpace` normal, pre, pre-line | none | own code. As upstream, it only acts while `wordWrap` is on |
| `fontVariant` small-caps | none | not written. Needs the `smcp` feature or capitals of a smaller size, so glyphs of one line differ in size |
| `letterSpacing` | in ems, after every glyph, also the last | own code: pixels, between graphemes, ligatures off |
| `lineHeight`, `leading` | line height only | own code: PixiJS formulas |
| `align` left, center, right | relative to the given width | own code: relative to the widest line |
| `align` justify | relative to the given width, any whitespace | own code: U+0020 only, not on the last line |
| Ascent and descent | from font tables | own code: from the outlines of `\|ÉqÅM` |
| `stroke` | none | layout adds the width; `raster` draws it with `zeno` |
| `padding` | none | render line: enlarges the texture only |
| `dropShadow` | none | render line: same masks with an offset; blur needs a filter or a CPU pass |
| `trim` | none | render line: bounds of non-zero coverage, computable from the masks |
| Tagged styles | attribute spans, but with cosmic-text's own line rules | not written. Parse tags into runs, then shape every run with the function used here |
| `textBaseline` | none | not written. A constant offset per variant |

Not possible with these libraries:

- Fonts of the operating system and the exact pixels of a browser.
- Color fonts in COLR version 1, which includes current builds of Noto Color Emoji. `swash` draws their
  fallback outline as a solid shape. COLR version 0, sbix and CBDT work. The first two are part of the tests,
  CBDT was checked once by converting the sbix font, which gave the same pixels.
- Line breaks inside Thai, Lao or Khmer sentences, which need a dictionary.

### Traps in cosmic-text and swash

- `cosmic-text` panics on an empty font database, on paragraph separators (U+2029, U+0085, U+001C to U+001E)
  between text of different direction, and on fonts that map characters to glyph ids above 65,535.
  `FontLibrary` prevents all three.
- It asks for a font by family name, so every face is registered under a unique name.
- It splits a line at every line break opportunity before shaping, which loses the kerning across hyphens.
- `swash` allocates whatever size an embedded color image claims to have, up to hundreds of gigabytes, and
  panics when it scales such an image very far. `color_bitmap.rs` reads these images with `read-fonts` and the
  `png` crate instead, and refuses them when their stored or their scaled size exceeds the glyph limit.
- `zeno` can return NaN when it strokes a damaged curve. It ignores NaN when it measures the path, and then
  fills memory for minutes when it draws. Long miters can also make a stroke much larger than its glyph. So
  this crate builds the stroked path first, checks all its points and then draws it.
- `Command::verb` in `zeno` 0.3.3 returns `CurveTo` for `Close`, which draws wrong strokes. It is not used.
- A color glyph can have 65,535 layers. `swash` scales all of them into one outline before it returns, which
  took 3.4 GB for layers of 3,000 points. `color_layers.rs` scales them one by one and stops at 262,144 points
  together. Their total area is limited as well.

`tests/damaged_fonts.rs` feeds 600 damaged fonts to the library in every test run, in debug builds too, and
fails when one takes more than 10 seconds or 128 MB. More rounds with other seeds passed as well: 24,000 fonts in
debug builds (seeds 201 and 202, 2,000 rounds each), of which the slowest took 1.8 seconds, and 3 million in
release builds (seeds 3000 to 3024 and 4000 to 4024, 10,000 rounds each).

## Line breaking

Example: "今天天氣很好，我們去公園玩。" at 6 em.

| Mode | Lines |
| --- | --- |
| PixiJS, `breakWords: false` | 今天天氣很好，我們去公園玩。 (one line, too wide) |
| PixiJS, `breakWords: true` | 今天天氣很好 / ，我們去公園 / 玩。 |
| Unicode, and CSS | 今天天氣很 / 好，我們去公 / 園玩。 |

PixiJS breaks at spaces and after hyphens and dashes. It uses neither the browser's line breaking nor any
rule for Chinese. With `breakWords` it also cuts English words when the whole mixed run is too wide:
"價格為NT$ / 1,234.50元".

`LineBreak::Unicode` follows UAX #14 as implemented by `unicode-linebreak`, with these changes:

- No break after "/" before ASCII, which keeps addresses whole as Chrome does.
- A break between a letter, digit or sign and a full-width opening bracket: "Lv.99 / （MAX）". The crate lacks
  this part of rule LB30.
- A break between full-width closing punctuation and a currency or percent sign, unless a number comes before:
  "運費， / ¥500". The crate always applies rule LB25 here.

It was compared with CSS `white-space: pre-wrap` in Chrome with `lang="zh-Hant"`: 18 texts at one width, and 2
paragraphs and 20 texts of the kind games show, with levels, prices, dates and brackets, at 53 widths each.

| CSS | Same lines |
| --- | --- |
| `text-spacing-trim: space-all`, with `overflow-wrap: normal` and, for `breakWords`, `anywhere` | 1,143 of 1,184 |
| default trimming of punctuation, `overflow-wrap: normal` | 911 of 1,184 |

The narrower punctuation of the second row lets some lines take another character. Known differences between
the rules themselves:

| Text | rpixi | Chrome |
| --- | --- | --- |
| Hyphen before a digit, the cause of all 41 cases above | 0800-123-456 | 0800- / 123- / 456 |
| Curly quotation marks, as in Simplified Chinese | 说：“你 / 好。”然 / 后 | 说： / “你 / 好。” / 然 / 后 |
| Japanese small kana and long vowels | ちょっ / と / ラー | ち / ょ / っ / と / ラ / ー |
| Half-width "!", "}" or "\|" directly before a letter or digit | GO! / GO! | GO!GO! |

Chrome allows the break after such a hyphen by a rule of its own. The next two follow from UAX #14: quotation
marks that can open or close never break, and small kana count as in strict line breaking. So does the last,
which Chrome leaves out between two ASCII characters. "GO! GO!", "GO?GO?", "GO！GO！" and "GO!中" break in the same
places. CSS options such as `line-break: strict` or hanging punctuation do not exist here.

A line may exceed the wrap width a little. Without that, rounding errors wrapped lines that fill the width
exactly, which is common when every character is one em wide. With `LineBreak::Unicode` it is 1/64 px, the unit
browsers lay out in. With `LineBreak::Pixi` it is 1/512 px, because upstream has no tolerance. Compared with
the wrapping code of upstream in Chrome, 20,000 random texts and 5,200 Chinese texts in boxes that a whole
number of characters fills exactly:

| Tolerance | Random texts with other lines | Exact boxes with other lines |
| --- | --- | --- |
| none | 13 | 2,082 |
| 1/100,000 px | 12 | 514 |
| 1/10,000 to 1/500 px | 12 | 0 |
| 1/64 px | 20 | 0 |

Both modes keep emoji sequences, flags and combining marks whole.

## Glyph images

- Fill: 8-bit coverage without hinting, tinted when drawn. Glyphs above 2,048 px are refused.
- Color glyphs: premultiplied RGBA, no stroke. They ignore the fill of the text but not the tint of the node.
  Layers are composited here, because `swash` never reaches full opacity and can cut off the last column.
- Stroke: a separate mask for each width, join and miter limit, drawn below the fill.
- Subpixel position: four horizontal steps, the baseline on a whole pixel. The position error is at most
  1/8 px, for up to four images per glyph. One step would allow 1/2 px, which shows as uneven spacing.

### Direct masks or vector outlines

Averages per glyph for the letters a to z and A to Z of `RpixiTestSans.ttf`, and for these 62 characters of
`RpixiTestTC.otf`: 玩家完成每日任務後即可獲得黃金寶箱一個每日限領三次活動期間登入再送若遇到問題請聯絡客服中心我們將於小時內回覆繁體中文鑰匙龍鬱.
Times are the fastest of eight runs on a busy machine and only show the order of magnitude.

| | Size | Mask | Mask time | Vertices | Triangles | Triangulation time |
| --- | --- | --- | --- | --- | --- | --- |
| Latin | 14 px | 79 B | 0.8 µs | 24 | 23 | 1.1 µs |
| | 26 px | 250 B | 1.1 µs | 28 | 27 | 1.3 µs |
| | 120 px | 4,924 B | 3.2 µs | 46 | 45 | 2.2 µs |
| Chinese | 14 px | 185 B | 2.5 µs | 69 | 66 | 4.2 µs |
| | 26 px | 596 B | 2.4 µs | 78 | 75 | 4.7 µs |
| | 120 px | 11,719 B | 15.8 µs | 120 | 116 | 7.5 µs |

- A mask is drawn as 4 vertices. A Chinese glyph as triangles needs about 20 times as many, every frame.
- With 4x MSAA, edge pixels are off by 0.07 on average and up to 0.40 of full coverage. Small Chinese text
  consists mostly of edge pixels.
- For large text, triangles are cheaper to make than masks and need less memory.
- Triangulating overlapping contours, common in variable fonts, needs a step that resolves the overlaps.
  The measurement did not include one.

Recommendation: masks in an atlas for everything up to the size limit. Outlines through the vector pipeline
are worth adding only for text above that limit or text that is scaled continuously.

### Quads or a composited texture

PixiJS draws stroke and fill of a text into one texture and applies alpha and blend mode to the result. Quads
that are drawn one after the other cannot do that: with an alpha below 1 the stroke shows through the fill, and
overlapping glyphs get darker. The alpha that counts is the inherited one. A text has to be composited into a
texture of its own when

- it has a gradient, a pattern, a blurred shadow or a filter, or
- its inherited alpha is below 1 or its inherited blend mode is not normal, and it has a stroke or a shadow, or
  its glyph images overlap.

Everything else, which is most text in a game, can use quads. Both start from the same layout.

PixiJS keeps its texture until the text changes. The section instructions that the plan has for separate
compositing give the same picture without one: the text puts the same quads between them, at the cost of
drawing them into the section every frame. Gradients, patterns and blurred shadows need more than quads.

### Atlas space

Traditional Chinese at a resolution of 1, on pages of 1,024 x 1,024 pixels, filled in rows sorted by height
with one pixel between images. The stroke is an eighth of the font size wide.

| | Size | Images | Pixels per image | Pages, fill | Pages, stroke |
| --- | --- | --- | --- | --- | --- |
| All 1,670 Chinese characters | 14 px | 1,670 | 191 | 0.36 | 0.45 |
| | 26 px | 1,670 | 612 | 1.10 | 1.36 |
| | 52 px | 1,670 | 2,343 | 4.09 | 5.26 |
| 108 character mixed paragraph | 14 px | 96 | 134 | 0.02 | 0.03 |
| | 26 px | 90 | 443 | 0.05 | 0.08 |
| | 52 px | 93 | 1,654 | 0.18 | 0.25 |

- A page takes 4 MB as RGBA and 1 MB as R8. All characters at 26 px and a resolution of 2 are the 52 px row:
  about 16 MB as RGBA for the fill and 21 MB more with a stroke.
- A game shows far fewer characters at a time, so pages that can be reused matter more than their format.
- Chinese text on whole pixels needs one of the four subpixel positions. After Latin text or with a centered
  line it can need others, up to four images per character. The first three rows count one.

### Speed

| Operation | Native | Chrome |
| --- | --- | --- |
| Layout of a changing 13 character label | 6.0 µs | 6.7 µs |
| Layout of a 108 character mixed paragraph, PixiJS breaks | 210 µs | 239 µs |
| The same with Unicode breaks | 173 µs | 196 µs |
| Fill masks of 52 Latin letters, 26 px | 87 µs | 119 µs |
| Fill masks of 52 Latin letters, 100 px | 167 µs | 222 µs |
| Stroke masks of 52 Latin letters, 26 px | 356 µs | 520 µs |
| Fill masks of 46 Chinese characters, 26 px | 182 µs | 238 µs |
| Fill masks of 46 Chinese characters, 100 px | 423 µs | 542 µs |
| Stroke masks of 46 Chinese characters, 26 px | 1,511 µs | 1,747 µs |

Loading a Chinese font and laying out the same paragraph with it:

| | Native, test font | Chrome, test font | Native, original | Chrome, original |
| --- | --- | --- | --- | --- |
| File size | 407 KB | | 5,683 KB | |
| Load | 0.01 ms | 0.01 ms | 0.08 ms | 0.09 ms |
| Load and lay out | 0.32 ms | 0.39 ms | 0.43 ms | 0.50 ms |
| Lay out again | 0.17 ms | 0.18 ms | 0.18 ms | 0.19 ms |
| Fill masks of its 96 images, 26 px | 0.43 ms | 0.40 ms | 0.33 ms | 0.42 ms |

- Loading does not go through the outlines, so the size of the font hardly matters for it. It does for the
  download and for memory, where the whole file stays. Both fonts give identical positions and masks for all
  listed characters.
- Stroked Chinese is the expensive case: 33 to 38 µs per character. A screen with 200 new stroked characters
  takes about 7 ms, so long texts should be spread over frames or prepared before they are shown.

Fastest of ten batches on a machine that was also doing other work. The first run of each operation took
up to 2.5 times as long, and more for the very first layout.

## Bitmap fonts

`BitmapFontData` reads the text and XML flavors. The upstream parser tests are ported, and all 17 bitmap
font files in the upstream test directories parse (checked once, the files are not included here).
Deliberate differences from upstream:

| Input | Upstream | rpixi |
| --- | --- | --- |
| Text flavor: values with "=" or a quotation mark, such as `letter="="` | cut off at that character | complete |
| Text flavor: names and letters that start like a number, such as `letter="1a"` | the number | text |
| Character ids above 0xFFFF | wrong character | correct |
| `id=-1`, the glyph for missing characters | stored as U+FFFF | skipped |
| `fieldType="none"` | a distance field of type "none" | no distance field |
| Unknown `fieldType` | passed on | no distance field, with a warning |
| Missing or damaged numbers | `NaN` | 0, or an error for the font size and line height |
| Kerning | keyed by the letter before | keyed by the id of the letter before |

- The last row matters for hostile files: with letters as keys, a file of 1 MB could copy long letters until
  they took 5 GB.
- A character refers to its page by position in the page list, not by page id. An upstream test relies on it.
- The binary flavor is not supported, as upstream.
- Bitmap text layout, page textures and dynamic bitmap fonts belong to the rendering line.

The layout must be ported from `getBitmapTextLayout.ts` and cannot share `wrap.rs`, because its rules for
whitespace differ. According to the source:

- `whiteSpace` also applies without `wordWrap`. It collapses only spaces and tabs, while other text also
  collapses the wider Unicode spaces.
- Every whitespace character separates words, even U+00A0.
- Characters that the font lacks are left out. That includes `\r\n`, which is one grapheme cluster and
  therefore does not start a line, unlike `\n`.

### Distance fields

The parser reports `Sdf` or `Msdf` and the range. Drawing them needs:

1. A batch shader variant that takes the distance from alpha (SDF) or the median of RGB (MSDF) and turns it
   into coverage using the range in screen pixels, which depends on font size, world scale and resolution.
2. Pages uploaded without premultiplying, with linear filtering and without mipmaps.
3. A break in the batch, or a per-vertex flag, between distance field text and sprites.

Generating distance fields at run time is not needed for upstream parity and was not evaluated.

## WASM size

`wasm-size` profile, `wasm-opt -Oz`, bytes added to a minimal module of 63,865 bytes (37,122 gzipped).

| Part | WASM | gzip -9 | brotli |
| --- | --- | --- | --- |
| Bitmap font parser | 60,615 | 25,887 | 21,972 |
| Layout | 978,413 | 397,809 | 314,057 |
| Layout and rasterizer | 1,217,581 | 497,551 | 395,145 |
| Everything | 1,262,580 | 516,390 | 409,221 |

Largest contributors to the 1,109 KB of code, measured when `skrifa` was still there twice: `harfrust` 253 KB, `skrifa` 175 KB, `read-fonts` 155 KB,
`zeno` 97 KB, `cosmic-text` 63 KB, this crate 59 KB, `png` 46 KB with its decompressor, `roxmltree` 22 KB,
`unicode-bidi` 17 KB, `swash` 16 KB, `fontdb` 15 KB. Another 326 KB is data, which was not attributed.

What can be removed:

- **The second `skrifa`**, which is done. `cosmic-text` and `harfrust` need 0.40. `swash` accepts 0.31.1 to
  0.50, and Cargo picks the newest. `cargo update -p skrifa@0.50.0 --precise 0.40.0` left one version, removed
  nine packages and saved 19 KB gzipped. The evaluation report stayed byte-identical. Only the lock file records
  this, so a later `cargo update` undoes it, and `scripts/check.sh` fails when a second version appears.
- **Text itself**, for games that only use bitmap fonts. Without the feature `text` a build is about 490 KB
  smaller after gzip.
- **cosmic-text.** Calling `harfrust` and `unicode-bidi` directly would remove roughly 80 KB of code before
  compression and the `cosmic-text` traps above, at the cost of owning run splitting and reordering. Estimated from
  the list, not built.
- **Color images.** Reading `sbix` and `CBDT` with `png` costs roughly 35 KB gzipped. If no game uses such emoji
  fonts, this can become a feature as well. Color layers (COLR) do not need it.
- Hinting in `skrifa` and the complex scripts in `harfrust` are unused or rarely used, but neither crate has
  a feature to leave them out.

## Test fonts

`tests/fonts/README.md` lists them; all together they take 498 KB. The Latin, Chinese, Hebrew and variable
fonts are renamed subsets of OFL fonts. The emoji fonts are drawn by the build script and look nothing like
real ones, which is enough for layout and caching. A color emoji font with real artwork would have to be COLR
version 0 or CBDT.

The Chinese font has 1,670 Chinese characters in 407 KB, about 240 bytes each. All 5,401 characters of Big5
level 1 would take about 1.3 MB. It replaces a generated font that showed code points in frames. That one had
no use left: the real font covers layout, wrapping and drawing, and the atlas can be filled by using several
sizes.

**WOFF and WOFF2.** This crate takes TTF and OTF files only. It recognizes the compressed formats and returns
`TextError::CompressedFont`. The asset loader of `rpixi` decompresses them first with `wuff` 0.2.10, which is
written in Rust, behind the feature `woff` that is on by default. That adds 110 KB to a gzipped WASM build, half
of it for the dictionary of Brotli. The upstream fonts `outfit.woff2`, `Crosterian.woff2` and
`Dotrice-Regular.woff` get the same outlines and advances as with fontTools, on the desktop and in Chrome. The
Chinese test font takes 3.6 ms in Chrome on an Apple M4 Pro.

## Proposed interface

Implemented in this crate:

```rust
impl FontLibrary {
    fn add(&mut self, data: Vec<u8>, descriptor: &FontDescriptor) -> Result<Vec<FaceId>, TextError>;
    fn remove(&mut self, id: FaceId);
}
struct FontDescriptor { family: Option<String>, weight: Option<u16>, style: Option<FontStyle> }

fn layout_text(&mut FontLibrary, &str, &TextStyle) -> Result<TextLayout, TextError>;
struct TextLayout { width, height, max_line_width, line_height, font_metrics, lines, glyphs }

impl PositionedGlyph {
    fn raster(&self, font_size: f32, resolution: f32, stroke: Option<StrokeShape>) -> (GlyphKey, i32, i32);
}
fn rasterize(&mut FontLibrary, &GlyphKey) -> Option<GlyphImage>;

impl BitmapFontData {
    fn is_bitmap_font(&str) -> bool;
    fn parse(&str) -> Result<BitmapFontData, TextError>;
}
```

Still to be written by the text line. `TextureLibrary` stands for the texture library of `rpixi-core`:

```rust
/// Every glyph carries its own size and the index of its run, which has the fill and stroke. Small caps
/// and tagged text need both. `raster` then takes no font size.
struct PositionedGlyph { font_size: f32, run: usize, .. }

/// Runs with their own style, produced from tagged text.
fn layout_runs(&mut FontLibrary, &[(&str, &TextStyle)], paragraph: &TextStyle) -> Result<TextLayout, TextError>;

impl GlyphAtlas {
    /// On a miss, rasterizes and writes the image into a page. `None` for glyphs without pixels.
    fn get(&mut self, &mut FontLibrary, &mut TextureLibrary, &GlyphKey) -> Option<AtlasEntry>;
    /// Changes when entries were moved or removed, not when some are added.
    fn version(&self) -> u64;
}
struct AtlasEntry { page: TextureId, content: GlyphContent, frame: [u32; 4], left: i32, top: i32 }
```

The pages are ordinary textures of the texture library. It keeps their pixels, uploads changed rectangles and
rebuilds them after a lost device, so the atlas stays free of GPU types.

## Consequences for the frozen interfaces

The order of a frame is fixed in section 3 of the plan: `onRender`, `prepare`, transforms, `validate`, then
`emit` or `update`. A text node uses it like this:

| Call | Text node |
| --- | --- |
| `prepare` | Lays out again if the text, the style or the version of the font library changed. Caches layout and bounds |
| `bounds(&self)`, `contains_point(&self)` | Read what `prepare` cached |
| `validate` | Chooses between quads and compositing from the inherited alpha and blend mode, takes its glyphs from the atlas for the current resolution, and keeps the vertices. The structure changed if the choice or the number of elements, vertices or indices did. A change of page or of texture coordinates alone did not change it |
| `emit`, `update` | Write the quads that `validate` computed, one element for each page and layer. As long as the number of elements stays, `update` also gives an element its new page; the renderer cuts the batches again if it has to |
| Removal from the scene | Gives up its atlas entries |

What that requires:

1. **Bounds are current when they are read.** PixiJS measures again when the width is read right after the text
   was changed, and games rely on that. The plan provides it: before a query, the core calls `prepare` for
   changed nodes. `prepare` therefore needs the font library, and must not depend on anything later in the frame.
2. **Shared resources in `ctx`.** `prepare` needs `&mut FontLibrary`. `validate` needs the font library, the
   atlas and the texture library, all mutable at the same time, because a glyph that is missing is rasterized
   and written at once. The table must be able to lend several resources together.
3. **Versions of shared resources.** Text laid out before its font has loaded must be laid out again, so adding
   or removing a font changes the version of the font library. Borrowing it mutably must not, or every layout
   would mark all other texts as changed. Fonts and atlas need separate versions: a new atlas version requires
   new texture coordinates, but no new layout.
4. **Atlas entries in use must not move during a frame.** `validate` of a later node can fill the atlas, and by
   then earlier nodes have computed their coordinates. New pages can be added at any time. Moving and
   removing entries, which changes the version, belongs before the first `validate`.
5. **Inherited alpha and blend mode** decide how a text is drawn, see "Quads or a composited texture". A node
   must be validated again when one of them changes, even if the node itself did not, and may then report a
   changed structure. A fade causes that when it begins and when it ends, not in every frame.
6. **Partial texture updates.** Writing a glyph changes a rectangle of a page. Its `TextureId` stays the same.
7. **Pixels of pages.** Masks stored as premultiplied white RGBA work with the normal batch shader and share
   pages with color glyphs, but take four times the memory of R8. The copy for a lost device doubles what
   "Atlas space" lists. Keep the texture format a parameter so that R8 pages can come later.
8. **Colors.** Masks are multiplied by the fill or stroke color. Color glyphs ignore that color and take only its
   alpha. The tint and alpha of the node apply to both.
9. **Shared fill and stroke types.** PixiJS text accepts gradients and patterns, so `FillStyle` and
   `StrokeStyle` belong into `rpixi-core`, for Graphics and Text. Join and miter limit are duplicated here
   only because those types do not exist yet.
10. **Resolution** is part of the glyph key, so a change must lead to `validate` for every text. World scale is
    not, as upstream, so scaled text is resampled.
11. **Font assets.** The loader passes family, weight and style from the asset description, since PixiJS takes
    the family from there or from the file name and not from the font.
12. **RenderStats.** `rasterize` is the single place to count glyph rasterizations.

Damaged fonts need no build setting: `swash` keeps its overflow checks. Limits on the size of images, strokes
and layers prevent the overflows, and the damaged font test, which `scripts/check.sh` runs in a debug build,
would fail if one was left.

## Not covered

Tagged text, atlas packing and eviction, GPU upload, bitmap text layout, drop shadows, trimming, vertical text,
the narrower full-width punctuation of Chrome, CBDT fonts in committed tests, Chinese weights other than
Regular, browsers other than Chrome, and measurements on platforms other than macOS on Apple silicon.
