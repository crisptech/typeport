# Changelog

## Unreleased

- New library: typeport, a Rust core with no third-party crates, `typeport.dll` with a plain C interface, and a Python package over it.
- Opens TrueType and OpenType fonts and collections: character maps (formats 0, 4, 6, 12, symbol fonts), metrics from head, hhea, OS/2 and post, names, advances, and kerning from the kern table.
- Finds an installed font by family name, weight and style.
- Shapes left-to-right text: glyphs, advances and clusters, with kerning from GPOS pair adjustment (or the kern table) and standard ligatures from GSUB when asked for.
- Finds line breaking opportunities by the Unicode Line Breaking Algorithm (UAX #14, Unicode 18.0): 19346 of the 19346 lines of Unicode's LineBreakTest.txt pass.
- Damaged fonts give an error, never a crash: 4500 damaged fonts through the library in the tests, 0 panics.
