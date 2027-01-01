# typeport

Fonts and text for programs that draw their own: read font files, find installed fonts, measure and shape text, draw glyphs and break lines. The core is Rust with no third-party crates, with a C interface and a Python package over it. It is the text layer of [Latheport](https://github.com/crisptech/Latheport) 2.0's office documents and video subtitles.

## Install

On Windows, for Python 3.10 or newer:

```
pip install https://github.com/crisptech/typeport/releases/download/v0.1.0/typeport-0.1.0-py3-none-win_amd64.whl
```

On Linux, build it from a clone (needs Rust):

```
python tools/build.py
pip install .
```

## Use

```python
import typeport

found = typeport.find_font("Arial", bold=True)  # None if no font answers
font = typeport.Font(found.path, found.index)
glyphs, advances, clusters = font.shape("AVATAR", kern=True)
print(sum(advances) * 12 / font.units_per_em, "points wide at 12 points")
print(typeport.line_breaks("to be, or not"))
g = font.render_glyph(font.glyphs("g")[0], 48)  # width, height, left, top, 8-bit coverage rows
```

## What it does

| area | what |
|---|---|
| Font files | TrueType and OpenType (`.ttf`, `.otf`) and collections (`.ttc`): cmap (formats 0, 4, 6 and 12, symbol fonts included), head, hhea, hmtx, maxp, OS/2, name, post, kern (format 0) |
| Finding a font | installed fonts by family name (in any language the font names itself in), weight and style |
| Measuring and shaping | left-to-right text in one font: glyph ids, advances, clusters; kerning from GPOS pair adjustment or the kern table; standard ligatures (`liga`) |
| Complex scripts | `Font.shape_script()` shapes Hindi, Bengali, Tamil, Telugu, Thai, Lao, Khmer, Burmese, Tibetan and other left-to-right scripts with the system's engine (DirectWrite on Windows, HarfBuzz elsewhere). Returns `None` where there is none |
| Drawing | TrueType and CFF outlines as anti-aliased 8-bit coverage bitmaps at any size and sub-pixel position |
| Effects | `grow` (a rounded edge or border) and `blur` (Gaussian) for text over pictures |
| Line breaking | Unicode Line Breaking Algorithm (UAX #14, Unicode 18.0), default rules. `line_breaks(text, words=True)` also breaks between Thai, Lao, Khmer and Burmese words, using the system's ICU |
| Damaged fonts | every read is bounds-checked: an error, not a panic |

The Rust crate also has font fallback by script (`system::fallback`, `system::stand_in`) and `grow_xy`.

## What it does not do

- Right-to-left scripts: no Arabic joining, no bidirectional ordering.
- Accents are not placed over Latin, Greek and Cyrillic letters when the font has no accented letter.
- GPOS beyond pair adjustment; GSUB beyond `liga`.
- CFF2 outlines (variable `.otf` fonts) are not read; variable fonts are used at their default. The old `seac` accent form in CFF is not supported.
- Colour fonts (COLR, SVG, bitmap emoji) are drawn as one-colour outlines.
- No hinting: below about 16 px thin strokes come out lighter than in hinted renderers.
- No hyphenation.

## Results

| check | typeport | against |
|---|---|---|
| Unicode's `LineBreakTest.txt` 18.0.0 | 19346 of 19346 lines | |
| Glyph shape (SSIM median, 12 Windows fonts, 28 glyphs, 12 to 96 px) | 0.991 | FreeType 2.14.3 |
| Drawing time per glyph, from Python | 16.0 us | FreeType 2.14.3: 19.8 us |
| Ink of Times New Roman at 12 px (no hinting) | 0.77 | FreeType 2.14.3: 1.00 |

More, and how each was measured: [docs/measured.md](docs/measured.md).

## Requirements

- Python 3.10 or newer. The Python package has no dependencies.
- Windows (the wheel) or Linux (built from source). macOS is not tested.
- To build: Rust (stable).
- Optional on Linux: HarfBuzz for complex scripts, ICU for Thai, Lao, Khmer and Burmese word breaks.

Building and testing: [CONTRIBUTING.md](CONTRIBUTING.md). Changes: [CHANGELOG.md](CHANGELOG.md).

## License

MIT, copyright Crisp Tech. See [LICENSE](LICENSE). `src/unicode_data.rs` is generated from the Unicode Character Database; see [NOTICE-UNICODE.txt](NOTICE-UNICODE.txt).
