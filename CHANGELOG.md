# Changelog

## Unreleased

- `render_glyph` raises `TypeportError` for a glyph id outside 0 to 65535, a size that isn't a positive number and a glyph too large to draw, instead of drawing the wrong glyph or nothing. Contributed by [@haseemajaz](https://github.com/haseemajaz) in [#9](https://github.com/crisptech/typeport/pull/9).

## 2026-12-26: typeport 0.1.0, the first release: fonts, shaping, line breaking and drawing of text

- A Rust core with no third-party crates, `typeport.dll` with a C interface, and a Python package over it.
- Opens TrueType and OpenType fonts and collections: character maps (formats 0, 4, 6, 12, symbol fonts), metrics, names, advances and kerning from the kern table.
- Finds an installed font by family name, weight and style, including fonts in `~/.local/share/fonts`.
- Shapes left-to-right text into glyphs, advances and clusters, with kerning from GPOS pair adjustment or the kern table, and standard ligatures from GSUB when asked for.
- Draws TrueType and CFF glyph outlines as anti-aliased coverage bitmaps at any size and sub-pixel position: `Font.render_glyph()` in Python, `tp_render_glyph` in C.
- Against FreeType 2.14.3: SSIM 0.991 (median over 12 fonts and 4 sizes) and 16.0 us per glyph against 19.8 us. Against exact area coverage: 48.1 dB.
- `grow` and `blur` effects on coverage bitmaps, for borders and soft shadows: `typeport.grow`, `typeport.blur`, `tp_bitmap_effect`. `effects::grow_xy` (Rust) grows by different amounts sideways and up and down.
- Shapes Hindi, Bengali, Tamil, Telugu, Thai, Lao, Khmer, Burmese, Tibetan and other left-to-right complex scripts with the system's engine (DirectWrite or HarfBuzz): `Font.shape_script()`, `tp_shape_script`.
- Line breaking by the Unicode Line Breaking Algorithm (UAX #14, Unicode 18.0): 19346 of the 19346 lines of `LineBreakTest.txt` pass.
- Thai, Lao, Khmer and Burmese lines can end between words, using the system's ICU dictionaries: `line_breaks(text, words=True)`, `tp_word_breaks`.
- Font fallback by script (`system::fallback`) and a stand-in of the same widths when a font isn't installed (`system::stand_in`), in Rust.
- Damaged fonts give an error, never a crash.
