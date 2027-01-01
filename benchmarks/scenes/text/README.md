# Text

Labels of two lines in one style, such as `Label 17` and `frame 12345`, with the letters of the same font file.

- **static**: nothing changes. What is left is drawing.
- **changed**: each label shows another number in every frame, so its text has to be laid out again. The performance tips
  of PixiJS say that such texts belong in `BitmapText`. This is for those that cannot.

| | PixiJS | rpixi |
| --- | --- | --- |
| Font | `FontFace`, as its loader does | `FontLibrary::add` |
| Each label | `new Text({ text, style })` with the same `TextStyle` | `Text::new` with a copy of the same `TextStyle` |
| Each frame | `text` | `set_text` |

- PixiJS lets the browser draw each text into a picture with a texture of its own, 16 of which fit into a draw call.
  rpixi draws every letter once into a shared atlas, so all labels fit into one.
- All labels have different texts. PixiJS would draw equal ones only once. The numbers that change are different as well,
  because Chrome and rpixi remember words: with one number for all labels, rpixi would only lay out a single new word per
  frame. They always have five digits, or the side that has drawn more frames would have more letters.
- Browsers draw letters in their own way, so pixels are not compared. Strings, font sizes and numbers of lines have to
  be the same, and width and height may differ by 5 %. Squares of 16 pixels have to be about as bright, so that no text
  is missing or somewhere else.
- The font is one for the tests of `rpixi-text`, whose README tells where it comes from. Texts here have no full-width
  punctuation side by side, which Chrome would make narrower.
