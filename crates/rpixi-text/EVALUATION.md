# Text evaluation

Question: can rpixi lay out text with `cosmic-text` 0.19.0, using only fonts loaded from bytes, with the
same result on desktop and in WASM, and what does that mean for the shared interfaces?

## Conclusions

1. It works. Layout and glyph masks are bit-identical between the native and the WASM build in Chrome
   for Testing 159. Only stroked glyphs differ, by at most 2/255 in a few pixels at round joins.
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
6. Text adds about 579 KB to a gzipped WASM build, bitmap text alone about 44 KB. Each has a Cargo feature, `text`
   and `bitmap-text`. Making distance fields has another one, `distance-fields`, which is off by default.
7. A real Traditional Chinese font confirms these results. Its glyphs are complete, correct and not clipped,
   and loading it takes no noticeable time, even with all 20,950 glyphs.

## How to run it

```sh
cargo test -p rpixi-text                             # with a recording of PixiJS
cargo test -p rpixi-text --features distance-fields  # all tests
node crates/rpixi-text/eval/pixi.mjs FILE 600 7      # records PixiJS with 600 cases of each kind, seed 7
PIXI_CASES=FILE cargo test -p rpixi-text --test pixi -- --nocapture
DAMAGED_FONT_ROUNDS=1000 cargo test -p rpixi-text --test damaged_fonts -- --nocapture
node crates/rpixi-text/eval/web.mjs [output dir]     # native against Chrome, and against canvas and CSS
crates/rpixi-text/eval/size.sh                       # WASM size of each part
# Time and allocations of changing texts. With the feature `distance-fields`, also the time of making those.
cargo run --release -p rpixi-text --example update_bench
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

`eval/cases.rs` runs in both builds: 45 cases, 153 lines, 1,904 glyphs and 3,387 glyph images, covering
Latin, Traditional Chinese, Hebrew, emoji sequences, both line breaking modes, all whitespace modes,
alignment, strokes, variable fonts and synthetic styles.

| Compared | Result |
| --- | --- |
| Line count, line text, line positions and widths | identical |
| Glyph ids, positions, advances, clusters | identical, compared as exact `f32` values |
| Fill masks and color images | identical bytes |
| Stroke masks | 51 of 66 identical, the rest differ by at most 2/255 |

The stroke difference is in the round joins of `zeno`, which use trigonometric functions. Reference images
of stroked text need a small tolerance across platforms.

System fonts are never read. A library without fonts returns `TextError::NoFonts`, and a character that no
loaded font has becomes glyph 0.

## Against the browser

Same font bytes in Chrome, 18 strings at three sizes for widths:

- Advance width, line width, ascent and descent agree to two decimals, including kerning, for Latin,
  Chinese, mixed text and emoji. The exception is full-width punctuation, described below.
- Ascent and descent come from the first font of the list. At 26 px they are 24.54 and 6.27 with the Latin
  font first, 25.56 and 7.25 with the Chinese font first. Every full-width glyph of the test font fits into
  the latter.
- Fill masks have the same position and shape, but cover less than Chrome's: 11% to 16% less for Latin, 14% to 19%
  less for Chinese. Stems in Chrome are about a quarter pixel thicker in both directions, which matters more
  for dense characters. That is consistent with font smoothing on macOS and was not examined further. Text
  will look slightly lighter than PixiJS on macOS.
- Each of the 1,738 characters of the list that have pixels was also drawn alone at 40 px. The difference is
  16% of the coverage in the median and 23% for the worst, "灣". Without outliers, no glyph is wrong,
  missing or clipped. The pictures were also checked by eye.
- Strokes are as wide as the geometry says (a 2.35 px stem with a 4 px stroke covers 6.34 px). Chrome's
  are softer and about 0.55 px narrower at that size. The reason is unknown. Chinese strokes cover 2% to 5%
  more than Chrome's. A stroke of 4 px at 26 px leaves almost no gaps in dense characters, in Chrome as well.

**Punctuation.** Chrome halves the empty side of full-width punctuation next to other punctuation, in CSS
(`text-spacing-trim`) and also in `measureText` and `fillText`, if the font has the `halt` feature:

| Text at 26 px | rpixi | Chrome |
| --- | --- | --- |
| 繁體中文，測試「標點」。 | 312 | 299 |
| 他說：「『你好』嗎？」（真的……）《好》、【對】 | 624 | 546 |

PixiJS in Chrome therefore draws such text up to half an em narrower for each pair. The sum of the characters
measured one by one equals the width in rpixi. The earlier generated font had no `halt` feature and hid this.
Matching it needs a table of the affected pairs and shaping those characters with `halt`. Decided: it is not
implemented. Other browsers were not tested.

Pixel comparison with upstream text scenes therefore cannot work even with identical fonts.

**Imitated styles.** For a font without a bold or italic face, rpixi does what Chrome 159 does on macOS:

- Bold moves every edge outwards by 1/64 em at every size, which also counts for widths, ascent and descent. A stroke
  gets wider by the same amount on both sides; the bold outline itself is not stroked.
- Italic moves points to the right by a quarter of their height. The measured width includes the control points of the
  outline, not only what is drawn.
- Small capitals are capitals at 0.7 times the size, rounded to whole pixels. The height of the font is that of capitals,
  too, because PixiJS measures it with a "q" among the letters.

**Optical sizes.** If a font has the axis `opsz`, Chrome sets it to the font size (`font-optical-sizing: auto`), also for
canvas text. Measured with Inter, Roboto Flex, Source Serif 4, Fraunces and Literata, and done alike in rpixi:

- The font size in CSS pixels counts. It makes no difference whether the device has one or two pixels for each of them,
  or whether the canvas is scaled. So neither the resolution of PixiJS nor the scale of a node changes the letters.
- Sizes outside of the axis have the letters of its nearest end. The weight is independent of it.
- Small capitals have the letters of the full font size, scaled down.
- The axis gets sizes such as 17.3 px as they are, but the letters are scaled to the size cut off to 1/100 px. That also
  counts for fonts without the axis. 17.3 has no exact `f32` and becomes 17.29.
- Fonts that `DynamicBitmapFont` makes have the height of letters of 100 px. Advances, kerning and pictures are those of
  the size that is drawn, which is 100 px as well for the fonts that `BitmapText` shares between sizes.
- The coordinate of the font is the one of Chrome for 97 % to 99.7 % of 750 to 1,140 sizes, and one step of 1/16384 off
  for the others.

What depends on the size is kept for 16 sizes of each font, with no more than about 4,096 words together, and for the
last 4,096 to 8,192 outlines. So a text that grows with every frame does not fill the memory. Fonts without the axis use
the same words and outlines at every size.

The ideographic baseline comes from the table `BASE` of the font, if it has one.

## Against PixiJS

`eval/pixi.mjs` lets PixiJS 8.24.0 process random texts with random styles in Chrome and records the results.
`tests/pixi.rs` compares them with rpixi. A small recording is part of the tests. With 600 cases of each kind for the
seeds 111 to 130, outside of the tests:

| Compared | Cases | Different |
| --- | --- | --- |
| Lines, widths, heights and font metrics of plain text in all white space modes | 33,111 | 0 |
| The same for tagged text, with its runs | 21,510 | 0 |
| Order, position, color and gradient of everything drawn to the canvas | 11,378 | 2 |
| Position and size of trimmed text | 4,561 | 0 |
| Position of every line, word and character of split text | 7,882 | 0 |
| Bitmap fonts made from vector fonts: glyphs, kerning, pages, and texts set in them | 21,360 | 2 |

- The texts mix Latin and Chinese words, numbers, combining marks, Hebrew, emoji, all kinds of spaces, soft hyphens and
  newlines, in regular, variable and color fonts. Two of the variable ones have optical sizes.
- Two lines break upstream, but not in rpixi: one is 0.0017 px wider than allowed, see "Line breaking", and an emoji fills
  the other one exactly. In the other two cases, PixiJS loses the kerning of a pair, because that of the reverse order is
  tiny, but not 0. rpixi takes it for a rounding error, see `docs/DEVIATIONS.md`.
- Before there were fonts with optical sizes, one of 73,317 cases differed: a word of bitmap text that fills its line
  exactly. Rounding errors decide whether it does, and they are not the same.
- Rarer things can be asked for, such as sizes of 0.5 and 400 px. There, widths can be off by 1/10,000, PixiJS loses
  kerning in bitmap fonts, and trimmed texts with another `textBaseline` are cut off by its canvas.
- Numbers may differ by 0.005, and by 2 px for the edges of trimmed text, which depend on the rasterizer. The recording
  has three decimals.
- The libraries below are less exact than Chrome. What makes up for it was found with single cases, which are tests now:
  - `harfrust` rounds the advances and the kerning of variable fonts to whole units of the font. `src/variations.rs`
    adds what is missing. Without it, 1 of 15,000 texts breaks at another place (seeds 2 to 6), and widths differ by up
    to 0.08 %.
  - `skrifa` and `swash` round where Chrome cuts off when they turn a weight into a coordinate of the font. That is one
    step of 1/16384 at most, but it made a cell of a bitmap font a pixel wider in 28 cases. The rule comes from the
    widths of 18 letters at every weight from 400 to 900, above and below the default of a font. For kerning, Chrome
    rounds halfway: at a weight of 700 between 400 and 900, it uses the next coordinate.
  - `cosmic-text` only sets the weight of a font. `src/optical.rs` shapes its words again at the font size.
  - Without a size, `swash` rounds the points of variable fonts to whole units. Chrome only does that in composite
    glyphs such as "É".
  - `swash` rounds the points of outlines to 1/64 pixel. That turns the short edges of a "W" at 8 px so far that the
    miter between them exceeds the limit, and the stroke ends 18 px too low. rpixi scales outlines itself.
  - Chrome rounds advances to 1/65536 pixel, but not the extent of what is drawn. A "V" that is exactly 60 px wide
    gets a cell of 61 px in a bitmap font, and the glyphs after it move. `DynamicBitmapFont` computes sizes alike.
- Chrome rounds about 1 in 250 font heights to the next 1/64 unit of the font. That adds up in texts of many lines, so the
  tolerance grows by 0.0005 px with each.
- The texts have no full-width punctuation side by side. Where rpixi deviates on purpose, cases are left out: splits in
  which PixiJS loses or moves characters, bitmap text with `\r\n`, the places of Hebrew letters with letter spacing,
  texts that break elsewhere because an emoji fills a line exactly, emoji of a size that Chrome cuts off, and "office" with
  letter spacing in a font whose ligatures are not as wide as their letters, see `docs/DEVIATIONS.md`. So are shadows that
  PixiJS cuts off.

## Mapping PixiJS text to cosmic-text

"Own code" means implemented and tested in this crate unless noted.

| Feature | cosmic-text | What rpixi does |
| --- | --- | --- |
| Shaping, ligatures, kerning, bidi | direct | uses it for one line at a time, without a width |
| Font matching | exact weights only; a missing bold silently picks another family | own code: CSS matching, fallback per grapheme, synthetic bold and italic |
| `wordWrap` | UAX #14 only | own code: port of the PixiJS algorithm |
| `breakWords` | similar mode, other results | own code: breaks between graphemes |
| `whiteSpace` normal, pre, pre-line | none | own code. As upstream, it only acts while `wordWrap` is on |
| `fontVariant` small-caps | none | own code: capitals of a smaller size, as Chrome makes them for fonts without the feature `smcp`, which is not used |
| `letterSpacing` | in ems, after every glyph, also the last | own code: pixels, between graphemes, ligatures off |
| `lineHeight`, `leading` | line height only | own code: PixiJS formulas |
| `align` left, center, right | relative to the given width | own code: relative to the widest line |
| `align` justify | relative to the given width, any whitespace | own code: U+0020 only, not on the last line |
| Ascent and descent | from font tables | own code: from the outlines of `\|ÉqÅM` |
| `stroke` | none | layout adds the width; `raster` draws it with `zeno` |
| `padding` | none | part of the style and of gradients; the render line enlarges the texture |
| `dropShadow` | none | `paint` lists the same masks again with an offset; blur needs a filter or a CPU pass in the render line |
| `trim` | none | `TextLayout::drawn_bounds`, from the size and position of the masks |
| Tagged styles | attribute spans, but with cosmic-text's own line rules | own code: every run is shaped with the same function as plain text |
| `textBaseline` | none | own code: lines from the tables `OS/2`, `hhea` and `BASE` |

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
- It splits a line at every line break opportunity before shaping, which loses the kerning across hyphens, slashes and
  no-break spaces. `src/variations.rs` reads it from the font and adds it.
- Its time grows with the square of the length of a text that changes fonts at each line break opportunity, such as
  "中T中T…". 32,000 characters took 0.5 s, and 100,000 of "א中" 26 s. `FontLibrary` shapes long texts in pieces, if there
  are places where nothing connects and nothing is reordered across. That makes it 0.2 s. Random texts look the same in
  pieces and as a whole. Right-to-left text has no such places without Latin letters or ideographs: 100,000 characters of
  Hebrew words with commas take 0.6 s. `docs/DEVIATIONS.md` has the slowest cases.
- Parts of a word from different fonts are set side by side from left to right, also in right-to-left text: the comma in
  "עולם, 100" stood on the far right. `FontLibrary` puts them in order.
- `cosmic-text` has no way to set an axis other than `wght`. Its `ShapeLine` is public, though, so that the glyphs can be
  replaced before it puts them in order.
- `harfrust` applies the table `trak` of Apple's fonts, which makes single letters about 4 % wider or narrower. Chrome
  does not. Turning the feature off changes nothing.
- A font made for it can exhaust the memory inside `harfrust`, which ends the process: 32 KB are enough for
  3,000 lookups that share 10,000 subtables. Nothing in this crate limits that, so fonts that
  strangers can supply have to be checked before, or loaded in a process of their own.
- `swash` allocates whatever size an embedded color image claims to have, up to hundreds of gigabytes, and
  panics when it scales such an image very far. `color_bitmap.rs` reads these images with `read-fonts` and the
  `png` crate instead, and refuses them when their stored or their scaled size exceeds the glyph limit.
- `zeno` can return NaN when it strokes a damaged curve. It ignores NaN when it measures the path, and then
  fills memory for minutes when it draws. Long miters can also make a stroke much larger than its glyph. So
  this crate builds the stroked path first, checks all its points and then draws it.
- `Command::verb` in `zeno` 0.3.3 returns `CurveTo` for `Close`, which draws wrong strokes. It is not used.
- `zeno` cuts off every corner below 90 degrees, whatever the miter limit is. `raster.rs` adds the missing tips.
- `Outline::embolden` of `swash` moves the glyph, so that its left and lower edges stay, and makes it wider by twice the
  given strength.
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
| Layout of a 13 character label with a number that is always new | 2.6 µs | 3.0 µs |
| Layout of a 108 character mixed paragraph, PixiJS breaks | 6.2 µs | 8.4 µs |
| The same with Unicode breaks | 6.3 µs | 8.2 µs |
| Fill masks of 52 Latin letters, 26 px | 97 µs | 141 µs |
| Fill masks of 52 Latin letters, 100 px | 177 µs | 241 µs |
| Stroke masks of 52 Latin letters, 26 px | 387 µs | 521 µs |
| Fill masks of 46 Chinese characters, 26 px | 204 µs | 269 µs |
| Fill masks of 46 Chinese characters, 100 px | 473 µs | 565 µs |
| Stroke masks of 46 Chinese characters, 26 px | 1,573 µs | 1,851 µs |

The library keeps the glyphs of the last 2,048 words, so that only new words are shaped. The first layout of the
paragraph takes 0.3 to 0.5 ms.

Loading a Chinese font and laying out the same paragraph with it:

| | Native, test font | Chrome, test font | Native, original | Chrome, original |
| --- | --- | --- | --- | --- |
| File size | 407 KB | | 5,683 KB | |
| Load | 0.01 ms | 0.01 ms | 0.08 ms | 0.09 ms |
| Load and lay out | 0.32 ms | 0.39 ms | 0.43 ms | 0.50 ms |
| Fill masks of its 96 images, 26 px | 0.43 ms | 0.40 ms | 0.33 ms | 0.42 ms |

- Loading does not go through the outlines, so the size of the font hardly matters for it. It does for the
  download and for memory, where the whole file stays. Both fonts give identical positions and masks for all
  listed characters.
- Stroked Chinese is the expensive case: 32 to 40 µs per character. A screen with 200 new stroked characters
  takes about 7 ms, so long texts should be spread over frames or prepared before they are shown.

Fastest of ten batches, and of at least three runs, on a machine that was also doing other work (load average 10 to 13
in the first table). The first run of each operation took up to 2.5 times as long, and more for the very first layout.

### Changing texts

One update of a text that is kept, on the desktop. Memory is reused, but words that were not used lately have to be shaped,
which allocates: a label with a number that is always new takes 23 allocations for each update. Measured by
`examples/update_bench.rs` with an allocator that counts.

| Update | Time | Allocations |
| --- | --- | --- |
| `Text`, nothing changed, 172 characters | 0.02 µs | 0 |
| only the color changed | 0.02 µs | 0 |
| reading the key and place of every image | 1.4 µs | 0 |
| "Score: 12345" with a number that is always new | 2.0 µs | 23 |
| "Score: 42" with one of 100 numbers | 0.17 µs | 0 |
| one of 100 numbers in front of 172 characters, wrapped and centered | 5.8 µs | 0 |
| the same with two tags | 6.8 µs | 7 |
| one of 100 numbers in front of 47 Chinese characters, Unicode breaks | 2.4 µs | 5 |
| cutting 172 characters into lines, words and characters | 4.6 µs | 19 |
| 172 characters in another size each time | 5.5 µs | 2 |
| the same in a font with optical sizes from 14 to 32 | 27 µs | 163 |
| the same in a font with optical sizes from 8 to 144 | 199 µs | 1,423 |
| "Score: 12345" in these fonts at 20 px, with a number that is always new | 4.4 to 5.1 µs | 37 |
| `BitmapText`, "Score: 12345" with a new number, layout and reading every image | 0.21 µs | 0 |
| the same, and looking for characters that the font lacks | 0.26 µs | 0 |
| one of 100 numbers in front of 172 characters | 3.0 µs | 0 |
| 1,000 `BitmapText` views in a scene, nothing changed, time of `Scene::update` for each | less than 0.005 µs | 0 |
| all of them with a new number, "Score: 12345" | 0.69 µs | 2 |
| all of them with another font size | 0.67 µs | 2 |

Fastest of three runs at a load average of 6. The time of `Text` does not include masks for digits in a new size or place. What allocates is shaping new words, tags, and Unicode breaks. In a scene, the two allocations are the lists of the
resources that a view reads, one for `prepare` and one for `validate`.
Words of fonts with optical sizes are new at every size that is inside of the axis, and are shaped twice.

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

`bitmap_layout` is a port of `getBitmapTextLayout.ts`. It shares nothing with `wrap.rs`, because its rules for whitespace
differ:

- `whiteSpace` also applies without `wordWrap`. It collapses only spaces and tabs, while other text also
  collapses the wider Unicode spaces.
- Every whitespace character separates words, even U+00A0.
- Characters that the font lacks are left out.

Unlike upstream, `\r\n` starts a line, see `docs/DEVIATIONS.md`.

### Made from vector fonts

`DynamicBitmapFont` is the counterpart of `DynamicBitmapFont` and `BitmapFontManager`: it measures the characters that a
text needs, gives each a cell on a page and returns what has to be drawn there. Drawing into the pages is up to the
renderer, with the same code as for `Text`. `DynamicFontKey` decides which texts share a font.

Measuring 62 Latin letters takes 0.05 ms, and 4.8 ms with the kerning between all of them. Pairs of ideographs are not
measured: for 200 of them that took 76 ms on a Linux machine and found nothing.

### Distance fields

The parser reports `Sdf` or `Msdf` and the range. Drawing them needs:

1. A batch shader variant that takes the distance from alpha (SDF) or the median of RGB (MSDF) and turns it
   into coverage using the range in screen pixels, which depends on font size, world scale and resolution.
2. Pages uploaded without premultiplying, with linear filtering and without mipmaps.
3. A break in the batch, or a per-vertex flag, between distance field text and sprites.

PixiJS only loads distance fields. With the Cargo feature `distance-fields`, which is off by default,
`GlyphCell::distance_field` can also make them: for the fill of fonts with outlines, without strokes, shadows and emoji.
The code is not taken from another project. At 100 px, a glyph takes
0.6 ms (SDF) or 1.1 ms (MSDF) for Latin and 1.5 or 2.5 ms for Chinese, 4.5 ms at most. Enlarged four times, fields of
42 px differ from drawn glyphs by 2.6 % to 4.3 % of their coverage, in `tests/distance_field.rs`.

## WASM size

`wasm-size` profile, `wasm-opt -Oz`. The views are what a game uses: bytes added to a module with a scene, which has 334,206
bytes (160,281 gzipped).

| Features | Used | WASM | gzip -9 | brotli |
| --- | --- | --- | --- | --- |
| `bitmap-text` | `BitmapText` and its fonts | 102,654 | 43,579 | 33,636 |
| `text` | `Text` | 1,385,898 | 578,829 | 453,548 |
| both | both | 1,459,992 | 613,360 | 479,921 |

Parts of the crate without a scene, added to a minimal module of 65,933 bytes (37,838 gzipped):

| Features | Used | WASM | gzip -9 | brotli |
| --- | --- | --- | --- | --- |
| `bitmap-text` | Parser of bitmap fonts | 59,209 | 25,497 | 21,474 |
| | Everything but the view | 101,869 | 42,264 | 34,097 |
| `text` | Layout | 1,090,093 | 449,485 | 354,746 |
| | Everything but the view | 1,347,950 | 558,878 | 441,841 |
| both | Everything but the views | 1,416,491 | 589,571 | 467,784 |
| `distance-fields` | Everything | 1,451,613 | 604,654 | 480,070 |

Optical sizes and what was corrected with them take about 11 KB of that, gzipped.

About 10 KB of `bitmap-text`, gzipped, are the tables of `unicode-segmentation`, which are needed to split emoji and
letters with accents as PixiJS does.

Largest contributors to the code, 1,109 KB when this was measured, before tagged text and bitmap text existed and with
`skrifa` still there twice: `harfrust` 253 KB, `skrifa` 175 KB, `read-fonts` 155 KB,
`zeno` 97 KB, `cosmic-text` 63 KB, this crate 59 KB, `png` 46 KB with its decompressor, `roxmltree` 22 KB,
`unicode-bidi` 17 KB, `swash` 16 KB, `fontdb` 15 KB. Another 326 KB is data, which was not attributed.

What can be removed:

- **The second `skrifa`**, which is done. `cosmic-text` and `harfrust` need 0.40. `swash` accepts 0.31.1 to
  0.50, and Cargo picks the newest. `cargo update -p skrifa@0.50.0 --precise 0.40.0` left one version, removed
  nine packages and saved 19 KB gzipped. The evaluation report stayed byte-identical. Only the lock file records
  this, so a later `cargo update` undoes it, and `scripts/check.sh` fails when a second version appears.
- **Text itself**, for games that only use bitmap fonts. Without the feature `text` a build is about 570 KB
  smaller after gzip.
- **cosmic-text.** Calling `harfrust` and `unicode-bidi` directly would remove roughly 80 KB of code before
  compression and the `cosmic-text` traps above, at the cost of owning run splitting and reordering. Estimated from
  the list, not built.
- **Color images.** Reading `sbix` and `CBDT` with `png` costs roughly 35 KB gzipped. If no game uses such emoji
  fonts, this can become a feature as well. Color layers (COLR) do not need it.
- Hinting in `skrifa` and the complex scripts in `harfrust` are unused or rarely used, but neither crate has
  a feature to leave them out.

## Test fonts

`tests/fonts/README.md` lists them; all together they take 611 KB. The Latin, Chinese, Hebrew and variable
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

## Interface

What this crate offers to text nodes is listed in `docs/INTERFACES.md`, "Requirements of text". The renderer still
needs an atlas. `TextureLibrary` stands for the texture library of `rpixi-core`:

```rust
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

Atlas packing and eviction, GPU upload, blurred shadows, vertical text, the narrower full-width punctuation of Chrome, the
font features `smcp` and `halt`, axes of variable fonts other than `wght` and `opsz`, which stay at their default, CBDT fonts in committed tests, Chinese weights other than Regular, browsers other than
Chrome, imitated bold and italic in Chrome on other systems, and measurements on platforms other than macOS on Apple
silicon.
