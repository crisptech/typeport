//! From characters to glyphs and advances: the character map, then (when asked) ligatures from
//! GSUB and kerning from GPOS, or from the kern table when GPOS has no kerning.

use crate::font::{tag, Font};
use crate::layout;

/// Apply kerning.
pub const KERN: u32 = 1;
/// Form the standard ligatures (the 'liga' feature).
pub const LIGATURES: u32 = 2;

/// One glyph of shaped text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyph {
    pub id: u16,
    /// Advance in font units, kerning included.
    pub advance: i32,
    /// Index in the text of the first character the glyph stands for.
    pub cluster: u32,
}

/// Shapes left-to-right text set in one font. Characters the font lacks become glyph 0.
pub fn shape(font: &Font, text: &[u32], flags: u32) -> Vec<Glyph> {
    let mut glyphs: Vec<Glyph> =
        text.iter().enumerate().map(|(i, &cp)| Glyph { id: font.glyph(cp), advance: 0, cluster: i as u32 }).collect();
    if flags & LIGATURES != 0 {
        ligatures(font, &mut glyphs);
    }
    for g in &mut glyphs {
        g.advance = font.advance(g.id);
    }
    if flags & KERN != 0 && glyphs.len() > 1 {
        kern(font, &mut glyphs);
    }
    glyphs
}

fn ligatures(font: &Font, glyphs: &mut Vec<Glyph>) {
    let gsub = font.gsub();
    let Some(t) = font.table(tag(b"GSUB")) else { return };
    let mut ids: Vec<u16> = Vec::new();
    for lookup in &gsub.lookups {
        let mut i = 0;
        while i < glyphs.len() {
            ids.clear();
            ids.extend(glyphs[i..glyphs.len().min(i + 8)].iter().map(|g| g.id));
            for &sub in lookup {
                if let Ok(Some((lig, count))) = layout::ligature(t, sub, &ids) {
                    glyphs[i].id = lig;
                    glyphs.drain(i + 1..i + count);
                    break;
                }
            }
            i += 1;
        }
    }
}

fn kern(font: &Font, glyphs: &mut [Glyph]) {
    let gpos = font.gpos();
    if gpos.is_empty() {
        if font.has_kern_table() {
            for i in 0..glyphs.len() - 1 {
                glyphs[i].advance += font.kern_pair(glyphs[i].id, glyphs[i + 1].id);
            }
        }
        return;
    }
    let Some(t) = font.table(tag(b"GPOS")) else { return };
    for lookup in &gpos.lookups {
        let mut i = 0;
        while i + 1 < glyphs.len() {
            let mut step = 1;
            for &sub in lookup {
                if let Ok(Some((first, second, both))) = layout::pair_adjustment(t, sub, glyphs[i].id, glyphs[i + 1].id) {
                    glyphs[i].advance += first;
                    glyphs[i + 1].advance += second;
                    if both {
                        step = 2;
                    }
                    break;
                }
            }
            i += step;
        }
    }
}
