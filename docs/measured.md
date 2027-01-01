# Measured

| check | result |
|---|---|
| Unicode's `LineBreakTest.txt` 18.0.0 (every line is a test) | 19346 of 19346 pass |
| A font assembled by hand from the specification (metrics, names, character map, advances, kern, GPOS, GSUB) | 9 of 9 tests pass |
| Damaged fonts (mutated copies of the fixture, an installed TrueType and an installed CFF font, outlines drawn) | at least 4,000 cases, 0 panics, slowest 1 ms |
| Glyph bitmaps against FreeType 2.14.3 (7 TrueType and 5 CFF Windows fonts, 28 glyphs, 12 to 96 px) | SSIM median 0.991, 0.985 or more from 24 px; ink 0.997 of FreeType's |
| Glyph bitmaps against exact area coverage (the same outline drawn 8x and averaged) | PSNR median 48.1 dB, 42.4 dB or more everywhere |
| Drawing speed per glyph (from Python, same glyphs, medians of 5) | 16.0 us, FreeType 19.8 us |
| Times New Roman at 12 px, ink (no hinting) | 0.77 of FreeType's |
| Complex scripts: DirectWrite against HarfBuzz | the same glyphs and places, to the font unit, for 75 of 76 test words |
| `grow` against the exact area | within 2 % |
| Size of `typeport.dll` (release build) | 367 KB |

The damaged-font test runs more cases when the optional font Miriam Libre is installed, and uses the installed fonts it finds. The line breaking test needs Unicode's data file, which is not in the repository: see [CONTRIBUTING.md](../CONTRIBUTING.md).
