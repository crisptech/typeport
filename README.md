# typeport

Fonts and text for Latheport 2.0: read font files, find installed fonts, measure and shape text, and
break lines. The core is Rust with **no third-party crates** (standard library only), with a plain C
interface (`typeport.dll`) and a small Python package over it with `ctypes`.

**Status: first milestone, Latin text.** It is the text layer under officeport (Office documents with fixed
page layout) and will later draw subtitles for a media library.

## What works today

- **Font files**: TrueType and OpenType (`.ttf`, `.otf`) and collections (`.ttc`); the tables cmap (formats 0,
  4, 6 and 12, symbol fonts included), head, hhea, hmtx, maxp, OS/2, name, post and kern (format 0).
- **Finding a font** among the installed fonts by family name (in any language the font names itself in),
  weight and style. The font folders are listed once per process with seeks only.
- **Measuring and shaping** left-to-right text in one font: glyph ids, advances and clusters; kerning from GPOS
  pair adjustment (formats 1 and 2, also behind extension lookups) or from the kern table; standard ligatures
  from GSUB (`liga`).
- **Line breaking** by the Unicode Line Breaking Algorithm (UAX #14 revision 57, Unicode 18.0), default rules,
  no tailoring.
- Every read of font data is bounds-checked: a damaged font gives an error, never a panic.

## Measured

| check | result |
|---|---|
| Unicode's `LineBreakTest.txt` 18.0.0 (every line is a test) | 19346 of 19346 pass |
| A font assembled by hand from the specification (metrics, names, character map, advances, kern, GPOS, GSUB) | 9 of 9 tests pass |
| Damaged fonts (mutated copies of the fixture and of an installed font) | 4500 cases, 0 panics, slowest under 1 ms |
| Size of `typeport.dll` (release build) | 263 KB |

## What does not work yet

- Complex scripts: no Arabic joining, no Indic reordering, no bidirectional ordering, no mark positioning.
- GPOS beyond pair adjustment (contextual kerning, cursive and mark attachment); GSUB beyond `liga`.
- Glyph outlines are not read (no drawing), CFF data is not read, variable fonts are used at their default.
- No hyphenation.

## Build and test

```
python tools/build.py          # cargo build --release, and the library copied beside the Python package
cargo test --release           # put the Unicode data files in work/unicode to run the conformance test
python -m pytest -q
python tools/gen_unicode.py    # rewrites src/unicode_data.rs from work/unicode
```

## Use

```python
import typeport

found = typeport.find_font("Arial", bold=True)
font = typeport.Font(found.path, found.index)
glyphs, advances, clusters = font.shape("AVATAR", kern=True)
print(sum(advances) * 12 / font.units_per_em, "points wide at 12 points")
print(typeport.line_breaks("to be, or not"))
```

## Licence

MIT, copyright Pure Tech. `src/unicode_data.rs` is generated from the Unicode Character Database; see
`NOTICE-UNICODE.txt`.
