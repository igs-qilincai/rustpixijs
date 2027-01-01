# Test fonts

Small fonts for tests, built by `build_fonts.py` with fontTools 4.63.0. Building again gives the same
bytes.

| File | Contents | Origin | License |
| --- | --- | --- | --- |
| `RpixiTestSans.ttf` | Latin letters, kerning, ligatures, accents | Noto Sans Regular 2.007 | OFL 1.1 |
| `RpixiTestHebrew.ttf` | Hebrew, for right-to-left text | Noto Sans Hebrew 2.003 | OFL 1.1 |
| `RpixiTestVariable.ttf` | Printable ASCII with a weight axis from 400 to 900 | Inter Variable 4.001 | OFL 1.1 |
| `RpixiTestSized.ttf` | The same with optical sizes from 14 to 32 as well | Inter Variable 4.001 | OFL 1.1 |
| `RpixiTestOptical.ttf` | The same with optical sizes from 8 to 144, which are mapped unevenly and change some glyphs, and combining marks | Roboto Flex 3.200 | OFL 1.1 |
| `RpixiTestTC.otf` | 1,670 Traditional Chinese characters, Bopomofo, full-width punctuation, printable ASCII; CFF outlines | Noto Sans TC Regular 2.004 | OFL 1.1 |
| `RpixiTestEmoji.ttf` | Color layers (COLR version 0), with joined, skin tone and flag sequences | drawn by the script | that of the project |
| `RpixiTestEmojiBitmap.ttf` | Color bitmaps (sbix) at 32 and 96 pixels, partly translucent | drawn by the script | that of the project |

- `OFL.txt` is the license of the six derived fonts. None of the originals declares a reserved font
  name; the copies are renamed anyway, because "Noto", "Inter" and "Roboto" are trademarks.
- `characters-tc.txt` lists the characters of the Chinese font. It is a selection for tests: common
  characters, words of game interfaces and some very dense ones. Texts in tests and reference images may
  only use these. A test fails when the font lacks a listed character.
- The original of the Chinese font is `Sans/SubsetOTF/TC/NotoSansTC-Regular.otf` of
  `https://github.com/notofonts/noto-cjk`, tag `Sans2.004`, 5,683,368 bytes, Git blob
  `63c3422382411b4d132644794fd432c53faa2882`. It is not part of this repository.
- The original of `RpixiTestOptical.ttf` is `ofl/robotoflex/RobotoFlex[GRAD,opsz,slnt,wdth,wght].ttf` of
  `https://github.com/google/fonts`, commit `d50d12f162efc7bde4ce60f64b03949c56c9f317`, 1,787,292 bytes, Git blob
  `2a11e4cd5588a89e0047140b09c912059d1a150f`. It is not part of this repository either.
- The originals of the other derived fonts are in the `fonts` directory of the `cosmic-text` 0.19.0
  crate.

```sh
python3 build_fonts.py generated
python3 build_fonts.py subset --kind sans     path/to/NotoSans-Regular.ttf
python3 build_fonts.py subset --kind hebrew   path/to/NotoSansHebrew.ttf
python3 build_fonts.py subset --kind variable path/to/InterVariable.ttf
python3 build_fonts.py subset --kind sized    path/to/InterVariable.ttf
python3 build_fonts.py subset --kind optical  'path/to/RobotoFlex[GRAD,opsz,slnt,wdth,wght].ttf'
python3 build_fonts.py subset --kind tc       path/to/NotoSansTC-Regular.otf
```
