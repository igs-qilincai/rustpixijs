# BitmapText

Labels of two lines in one style, such as `Label 17` and `frame 12345`, with the letters of a prepared font.

- **static**: nothing changes. What is left is drawing.
- **changed**: each label shows another number in every frame, so its text has to be laid out again. It always has five
  digits, as in [../text](../text/README.md).

| | PixiJS | rpixi |
| --- | --- | --- |
| Font | `bitmapFontTextParser`, `new BitmapFont`, `Cache.set`, as its loader does | `BitmapFontData::parse`, `BitmapFontLibrary::add` |
| Each label | `new BitmapText({ text, style })` with the same `TextStyle` | `BitmapText::new` with a copy of the same `TextStyle` |
| Each frame | `text` | `set_text` |

- `font.fnt` has the usual format, with two pairs of letters that move together. `page.txt` has a character for each
  pixel, so both sides start with the same bytes and no decoder is part of the first frame. Both were made for this.
- The letters are drawn twice as large as they are, and smoothed.
- All labels have different texts, because PixiJS keeps the layouts of the last 1000.
- The letters are pictures, so pixels are compared as in other scenes.
