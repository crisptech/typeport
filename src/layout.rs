//! The parts of the OpenType layout tables that Latin text needs: pair adjustment from GPOS
//! (lookup type 2, formats 1 and 2, the 'kern' feature) and ligatures from GSUB (lookup type 4,
//! the 'liga' feature), both also behind extension lookups. Written from Microsoft's OpenType
//! specification 1.9.1 (the chapters "OpenType Layout Common Table Formats", "GPOS" and "GSUB").
//!
//! Nothing is copied out of the font: a [`Layout`] holds offsets, and every use reads the table
//! again through bounds-checked reads.

use crate::bytes::Bytes;
use crate::font::tag;
use crate::Error;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Position,
    Substitution,
}

/// The lookups of one feature: for each lookup, in lookup list order, the offsets of its
/// subtables from the start of the table.
#[derive(Default)]
pub struct Layout {
    pub lookups: Vec<Vec<usize>>,
}

/// A lookup may not list more subtables than this, nor a feature more lookups.
const MAX_ITEMS: usize = 4096;

impl Layout {
    pub fn read(table: Option<Bytes>, kind: Kind) -> Layout {
        match table {
            Some(t) => read(t, kind).unwrap_or_default(),
            None => Layout::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lookups.is_empty()
    }
}

/// The features that the default language system of every script turns on.
fn default_features(t: Bytes, scripts: usize) -> Result<Vec<u16>, Error> {
    let mut out = Vec::new();
    let list = t.from(scripts)?;
    for i in 0..(list.u16(0)? as usize).min(MAX_ITEMS) {
        let script = list.from(list.u16(2 + 6 * i + 4)? as usize)?;
        let default = script.u16(0)? as usize;
        if default == 0 {
            continue;
        }
        let sys = script.from(default)?;
        let required = sys.u16(2)?;
        if required != 0xFFFF {
            out.push(required);
        }
        for k in 0..(sys.u16(4)? as usize).min(MAX_ITEMS) {
            out.push(sys.u16(6 + 2 * k)?);
        }
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

fn read(t: Bytes, kind: Kind) -> Result<Layout, Error> {
    if t.u16(0)? != 1 {
        return Ok(Layout::default());
    }
    let (scripts, features, lookups) = (t.u16(4)? as usize, t.u16(6)? as usize, t.u16(8)? as usize);
    let (wanted_tag, wanted_type, extension) = match kind {
        Kind::Position => (tag(b"kern"), 2, 9),
        Kind::Substitution => (tag(b"liga"), 4, 7),
    };
    let flist = t.from(features)?;
    let count = (flist.u16(0)? as usize).min(MAX_ITEMS);
    let enabled = default_features(t, scripts).unwrap_or_default();
    let mut indices: Vec<u16> = Vec::new();
    for pass in 0..2 {
        for i in 0..count {
            if flist.u32(2 + 6 * i)? != wanted_tag {
                continue;
            }
            // First the features a script turns on; when no script names the feature, all of them.
            if pass == 0 && !enabled.contains(&(i as u16)) {
                continue;
            }
            let feature = flist.from(flist.u16(2 + 6 * i + 4)? as usize)?;
            for k in 0..(feature.u16(2)? as usize).min(MAX_ITEMS) {
                indices.push(feature.u16(4 + 2 * k)?);
            }
        }
        if !indices.is_empty() {
            break;
        }
    }
    indices.sort_unstable();
    indices.dedup();
    let llist = t.from(lookups)?;
    let lookup_count = llist.u16(0)?;
    let mut out = Layout::default();
    for index in indices {
        if index >= lookup_count {
            continue;
        }
        let at = lookups + llist.u16(2 + 2 * index as usize)? as usize;
        let lookup = t.from(at)?;
        let kind_here = lookup.u16(0)?;
        let mut subs = Vec::new();
        for k in 0..(lookup.u16(4)? as usize).min(MAX_ITEMS) {
            let mut sub = at + lookup.u16(6 + 2 * k)? as usize;
            let mut sub_kind = kind_here;
            if kind_here == extension {
                sub_kind = t.u16(sub + 2)?;
                sub += t.u32(sub + 4)? as usize;
            }
            if sub_kind == wanted_type && sub < t.len() {
                subs.push(sub);
            }
        }
        if !subs.is_empty() {
            out.lookups.push(subs);
        }
    }
    Ok(out)
}

/// The coverage index of a glyph, or None when the coverage table does not list it.
pub fn coverage(t: Bytes, at: usize, glyph: u16) -> Result<Option<u16>, Error> {
    let (format, count) = (t.u16(at)?, t.u16(at + 2)? as usize);
    let (mut lo, mut hi) = (0usize, count);
    match format {
        1 => {
            while lo < hi {
                let mid = (lo + hi) / 2;
                let g = t.u16(at + 4 + 2 * mid)?;
                if g < glyph {
                    lo = mid + 1;
                } else if g > glyph {
                    hi = mid;
                } else {
                    return Ok(Some(mid as u16));
                }
            }
            Ok(None)
        }
        2 => {
            while lo < hi {
                let mid = (lo + hi) / 2;
                let rec = at + 4 + 6 * mid;
                let (start, end) = (t.u16(rec)?, t.u16(rec + 2)?);
                if glyph < start {
                    hi = mid;
                } else if glyph > end {
                    lo = mid + 1;
                } else {
                    return Ok(Some(t.u16(rec + 4)?.wrapping_add(glyph - start)));
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// The class of a glyph in a class definition table (0 when it is not listed).
pub fn class_of(t: Bytes, at: usize, glyph: u16) -> Result<u16, Error> {
    match t.u16(at)? {
        1 => {
            let (start, count) = (t.u16(at + 2)?, t.u16(at + 4)?);
            if glyph >= start && glyph - start < count {
                t.u16(at + 6 + 2 * (glyph - start) as usize)
            } else {
                Ok(0)
            }
        }
        2 => {
            let (mut lo, mut hi) = (0usize, t.u16(at + 2)? as usize);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let rec = at + 4 + 6 * mid;
                let (start, end) = (t.u16(rec)?, t.u16(rec + 2)?);
                if glyph < start {
                    hi = mid;
                } else if glyph > end {
                    lo = mid + 1;
                } else {
                    return t.u16(rec + 4);
                }
            }
            Ok(0)
        }
        _ => Ok(0),
    }
}

fn value_size(format: u16) -> usize {
    2 * (format & 0xFF).count_ones() as usize
}

/// The xAdvance of a value record (0 when the record has none).
fn x_advance(t: Bytes, at: usize, format: u16) -> Result<i32, Error> {
    if format & 4 == 0 {
        return Ok(0);
    }
    t.i16(at + 2 * (format & 3).count_ones() as usize).map(i32::from)
}

/// What a pair adjustment subtable says about two glyphs set side by side: the changes to the
/// advances of the first and of the second glyph, and whether the second glyph has a value
/// record of its own (the next pair then starts after it). None when the subtable does not
/// apply to the pair.
pub fn pair_adjustment(t: Bytes, sub: usize, first: u16, second: u16) -> Result<Option<(i32, i32, bool)>, Error> {
    let format = t.u16(sub)?;
    let Some(index) = coverage(t, sub + t.u16(sub + 2)? as usize, first)? else { return Ok(None) };
    let (vf1, vf2) = (t.u16(sub + 4)?, t.u16(sub + 6)?);
    let (s1, s2) = (value_size(vf1), value_size(vf2));
    match format {
        1 => {
            if index >= t.u16(sub + 8)? {
                return Ok(None);
            }
            let set = sub + t.u16(sub + 10 + 2 * index as usize)? as usize;
            let size = 2 + s1 + s2;
            let (mut lo, mut hi) = (0usize, t.u16(set)? as usize);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let rec = set + 2 + size * mid;
                let g = t.u16(rec)?;
                if g < second {
                    lo = mid + 1;
                } else if g > second {
                    hi = mid;
                } else {
                    return Ok(Some((x_advance(t, rec + 2, vf1)?, x_advance(t, rec + 2 + s1, vf2)?, vf2 != 0)));
                }
            }
            Ok(None)
        }
        2 => {
            let (cd1, cd2) = (sub + t.u16(sub + 8)? as usize, sub + t.u16(sub + 10)? as usize);
            let (n1, n2) = (t.u16(sub + 12)? as usize, t.u16(sub + 14)? as usize);
            let (c1, c2) = (class_of(t, cd1, first)? as usize, class_of(t, cd2, second)? as usize);
            if c1 >= n1 || c2 >= n2 {
                return Ok(None);
            }
            let rec = sub + 16 + (c1 * n2 + c2) * (s1 + s2);
            Ok(Some((x_advance(t, rec, vf1)?, x_advance(t, rec + s1, vf2)?, vf2 != 0)))
        }
        _ => Ok(None),
    }
}

/// The ligature a subtable forms from the glyphs at the start of `glyphs`: (ligature glyph,
/// number of glyphs it replaces). The first ligature listed that matches wins, as the
/// specification orders them by preference.
pub fn ligature(t: Bytes, sub: usize, glyphs: &[u16]) -> Result<Option<(u16, usize)>, Error> {
    if glyphs.is_empty() || t.u16(sub)? != 1 {
        return Ok(None);
    }
    let Some(index) = coverage(t, sub + t.u16(sub + 2)? as usize, glyphs[0])? else { return Ok(None) };
    if index >= t.u16(sub + 4)? {
        return Ok(None);
    }
    let set = sub + t.u16(sub + 6 + 2 * index as usize)? as usize;
    for k in 0..(t.u16(set)? as usize).min(MAX_ITEMS) {
        let lig = set + t.u16(set + 2 + 2 * k)? as usize;
        let count = t.u16(lig + 2)? as usize;
        if count < 2 || count > glyphs.len() {
            continue;
        }
        let mut matches = true;
        for (c, &glyph) in glyphs.iter().enumerate().take(count).skip(1) {
            if t.u16(lig + 4 + 2 * (c - 1))? != glyph {
                matches = false;
                break;
            }
        }
        if matches {
            return Ok(Some((t.u16(lig)?, count)));
        }
    }
    Ok(None)
}
