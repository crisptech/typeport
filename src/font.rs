//! Reading TrueType and OpenType font files: the table directory (and collections), and the
//! tables head, hhea, maxp, hmtx, OS/2, post, name, cmap and kern. Written from Microsoft's
//! OpenType specification 1.9.1 (the chapters "The OpenType Font File", "cmap", "head", "hhea",
//! "hmtx", "maxp", "name", "OS/2", "post" and "kern").

use std::sync::OnceLock;

use crate::bytes::Bytes;
use crate::layout::{self, Layout};
use crate::Error;

pub const fn tag(t: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*t)
}

const TTCF: u32 = tag(b"ttcf");
const TRUETYPE: u32 = 0x0001_0000;
const TRUE: u32 = tag(b"true");
const OTTO: u32 = tag(b"OTTO");
/// A font file may not hold more tables than this (the specification has about 50).
const MAX_TABLES: usize = 512;

/// The numbers of a font that layout needs, in font design units unless noted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Metrics {
    pub units_per_em: i32,
    pub num_glyphs: i32,
    /// hhea ascender, descender (negative below the baseline) and line gap.
    pub ascender: i32,
    pub descender: i32,
    pub line_gap: i32,
    /// OS/2 sTypoAscender, sTypoDescender, sTypoLineGap (0 without an OS/2 table).
    pub typo_ascender: i32,
    pub typo_descender: i32,
    pub typo_line_gap: i32,
    /// OS/2 usWinAscent and usWinDescent (both positive).
    pub win_ascent: i32,
    pub win_descent: i32,
    pub x_height: i32,
    pub cap_height: i32,
    /// OS/2 usWeightClass (400 regular, 700 bold) and usWidthClass (5 normal).
    pub weight: i32,
    pub width: i32,
    pub fs_selection: i32,
    pub fs_type: i32,
    pub mac_style: i32,
    pub underline_position: i32,
    pub underline_thickness: i32,
    pub strikeout_position: i32,
    pub strikeout_size: i32,
    pub subscript_y_size: i32,
    pub subscript_y_offset: i32,
    pub superscript_y_size: i32,
    pub superscript_y_offset: i32,
    /// post italicAngle as 16.16 fixed point, in degrees counter-clockwise.
    pub italic_angle: i32,
    pub fixed_pitch: i32,
    pub x_min: i32,
    pub y_min: i32,
    pub x_max: i32,
    pub y_max: i32,
    /// 1 when the font has an OS/2 table.
    pub has_os2: i32,
    /// 1 for TrueType outlines (a glyf table), 2 for CFF outlines, 0 for neither.
    pub outlines: i32,
    /// 1 when the character map is a symbol map (platform 3, encoding 0).
    pub symbol: i32,
    /// xAvgCharWidth from OS/2.
    pub avg_char_width: i32,
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cmap {
    None,
    /// Offset of the subtable in the file.
    Format0(usize),
    Format4(usize),
    Format6(usize),
    Format12(usize),
}

/// Names from the name table (empty when the font has none).
#[derive(Debug, Clone, Default)]
pub struct Names {
    pub family: String,
    pub subfamily: String,
    pub full: String,
    pub postscript: String,
    pub typographic_family: String,
    pub typographic_subfamily: String,
}

/// One face of a font file, opened and checked.
pub struct Font {
    data: Vec<u8>,
    tables: Vec<(u32, usize, usize)>,
    pub metrics: Metrics,
    pub names: Names,
    num_h_metrics: usize,
    hmtx: (usize, usize),
    cmap: Cmap,
    symbol: bool,
    kern: Vec<(usize, usize)>,
    gpos: OnceLock<Layout>,
    gsub: OnceLock<Layout>,
    cff: OnceLock<Result<crate::cff::Prepared, Error>>,
    /// The face's place in its file.
    pub index: u32,
    system: OnceLock<Option<crate::scripts::Face>>,
}

/// How many faces a font file holds (1 for a single font, more for a collection).
pub fn face_count(data: &[u8]) -> Result<u32, Error> {
    let b = Bytes(data);
    match b.u32(0)? {
        TTCF => {
            let n = b.u32(8)?;
            if n == 0 || n as usize > data.len() / 4 {
                return Err(Error::NotAFont);
            }
            Ok(n)
        }
        TRUETYPE | TRUE | OTTO => Ok(1),
        _ => Err(Error::NotAFont),
    }
}

/// The table directory of face `index`: (tag, offset, length), every range inside the file.
pub fn directory(data: &[u8], index: u32) -> Result<Vec<(u32, usize, usize)>, Error> {
    let b = Bytes(data);
    let count = face_count(data)?;
    if index >= count {
        return Err(Error::BadFaceIndex);
    }
    let start = if b.u32(0)? == TTCF { b.u32(12 + 4 * index as usize)? as usize } else { 0 };
    let head = b.from(start)?;
    if !matches!(head.u32(0)?, TRUETYPE | TRUE | OTTO) {
        return Err(Error::NotAFont);
    }
    let n = head.u16(4)? as usize;
    if n > MAX_TABLES {
        return Err(Error::NotAFont);
    }
    let mut tables = Vec::with_capacity(n);
    for i in 0..n {
        let rec = 12 + 16 * i;
        let (t, off, len) = (head.u32(rec)?, head.u32(rec + 8)? as usize, head.u32(rec + 12)? as usize);
        // A table that runs past the end of the file is left out: reads of it then fail cleanly.
        if off.checked_add(len).is_some_and(|end| end <= data.len()) {
            tables.push((t, off, len));
        }
    }
    Ok(tables)
}

impl Font {
    /// Opens face `index` of the font file in `data`.
    pub fn from_bytes(data: Vec<u8>, index: u32) -> Result<Font, Error> {
        let tables = directory(&data, index)?;
        let mut font = Font {
            data,
            tables,
            metrics: Metrics::default(),
            names: Names::default(),
            num_h_metrics: 0,
            hmtx: (0, 0),
            cmap: Cmap::None,
            symbol: false,
            kern: Vec::new(),
            gpos: OnceLock::new(),
            gsub: OnceLock::new(),
            cff: OnceLock::new(),
            index,
            system: OnceLock::new(),
        };
        font.read_metrics()?;
        font.read_cmap()?;
        font.names = read_names(font.table(tag(b"name")).unwrap_or(Bytes(&[])));
        font.kern = read_kern(&font);
        Ok(font)
    }

    /// A CFF table's header, read once.
    pub(crate) fn cff_prepared(&self, cff: Bytes) -> Result<&crate::cff::Prepared, Error> {
        self.cff.get_or_init(|| crate::cff::prepare(cff)).as_ref().map_err(|e| *e)
    }

    pub fn open(path: &std::path::Path, index: u32) -> Result<Font, Error> {
        let data = std::fs::read(path).map_err(|_| Error::Io)?;
        Font::from_bytes(data, index)
    }

    /// The font as the system's shaping engine holds it, made by `make` when first asked for (None: it can't).
    pub(crate) fn system_face(&self, make: impl FnOnce() -> Option<crate::scripts::Face>) -> Option<&crate::scripts::Face> {
        self.system.get_or_init(make).as_ref()
    }

    /// The whole font file.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The bytes of a table, when the font has it.
    pub fn table(&self, t: u32) -> Option<Bytes<'_>> {
        self.tables.iter().find(|x| x.0 == t).and_then(|&(_, off, len)| Bytes(&self.data).sub(off, len).ok())
    }

    fn need(&self, t: u32) -> Result<Bytes<'_>, Error> {
        self.table(t).ok_or(Error::MissingTable)
    }

    fn read_metrics(&mut self) -> Result<(), Error> {
        let mut m = Metrics::default();
        let head = self.need(tag(b"head"))?;
        m.units_per_em = head.u16(18)? as i32;
        if m.units_per_em == 0 {
            return Err(Error::BadValue);
        }
        m.x_min = head.i16(36)? as i32;
        m.y_min = head.i16(38)? as i32;
        m.x_max = head.i16(40)? as i32;
        m.y_max = head.i16(42)? as i32;
        m.mac_style = head.u16(44)? as i32;
        let hhea = self.need(tag(b"hhea"))?;
        m.ascender = hhea.i16(4)? as i32;
        m.descender = hhea.i16(6)? as i32;
        m.line_gap = hhea.i16(8)? as i32;
        let num_h_metrics = hhea.u16(34)? as usize;
        m.num_glyphs = self.need(tag(b"maxp"))?.u16(4)? as i32;
        let hmtx = self.tables.iter().find(|x| x.0 == tag(b"hmtx")).ok_or(Error::MissingTable)?;
        self.hmtx = (hmtx.1, hmtx.2);
        // The advances that are really there: a short hmtx table gives fewer, never a bad read.
        self.num_h_metrics = num_h_metrics.min(hmtx.2 / 4);
        if let Some(os2) = self.table(tag(b"OS/2")) {
            if os2.len() >= 78 {
                m.has_os2 = 1;
                m.avg_char_width = os2.i16(2)? as i32;
                m.weight = os2.u16(4)? as i32;
                m.width = os2.u16(6)? as i32;
                m.fs_type = os2.u16(8)? as i32;
                m.subscript_y_size = os2.i16(12)? as i32;
                m.subscript_y_offset = os2.i16(16)? as i32;
                m.superscript_y_size = os2.i16(20)? as i32;
                m.superscript_y_offset = os2.i16(24)? as i32;
                m.strikeout_size = os2.i16(26)? as i32;
                m.strikeout_position = os2.i16(28)? as i32;
                m.fs_selection = os2.u16(62)? as i32;
                m.typo_ascender = os2.i16(68)? as i32;
                m.typo_descender = os2.i16(70)? as i32;
                m.typo_line_gap = os2.i16(72)? as i32;
                m.win_ascent = os2.u16(74)? as i32;
                m.win_descent = os2.u16(76)? as i32;
                if os2.len() >= 90 {
                    m.x_height = os2.i16(86)? as i32;
                    m.cap_height = os2.i16(88)? as i32;
                }
            }
        }
        if let Some(post) = self.table(tag(b"post")) {
            if post.len() >= 16 {
                m.italic_angle = post.u32(4)? as i32;
                m.underline_position = post.i16(8)? as i32;
                m.underline_thickness = post.i16(10)? as i32;
                m.fixed_pitch = (post.u32(12)? != 0) as i32;
            }
        }
        m.outlines = if self.table(tag(b"glyf")).is_some() && self.table(tag(b"loca")).is_some() {
            1
        } else if self.table(tag(b"CFF ")).is_some() || self.table(tag(b"CFF2")).is_some() {
            2
        } else {
            0
        };
        self.metrics = m;
        Ok(())
    }

    fn read_cmap(&mut self) -> Result<(), Error> {
        let Some(&(_, base, len)) = self.tables.iter().find(|x| x.0 == tag(b"cmap")) else {
            return Ok(()); // a font without a character map has no characters; it still opens
        };
        let cmap = Bytes(&self.data).sub(base, len)?;
        let n = cmap.u16(2)? as usize;
        let mut best: Option<(u32, Cmap, bool)> = None;
        for i in 0..n.min(len / 8) {
            let rec = 4 + 8 * i;
            let (platform, encoding, off) = (cmap.u16(rec)?, cmap.u16(rec + 2)?, cmap.u32(rec + 4)? as usize);
            let Ok(format) = cmap.u16(off) else { continue };
            let at = base + off;
            let (kind, rank) = match (format, platform, encoding) {
                (12, 3, 10) => (Cmap::Format12(at), 0),
                (12, 0, _) => (Cmap::Format12(at), 1),
                (4, 3, 1) => (Cmap::Format4(at), 2),
                (4, 0, _) => (Cmap::Format4(at), 3),
                (4, 3, 0) => (Cmap::Format4(at), 4),
                (6, 0, _) | (6, 3, _) => (Cmap::Format6(at), 5),
                (6, 1, 0) => (Cmap::Format6(at), 6),
                (0, 1, 0) => (Cmap::Format0(at), 7),
                _ => continue,
            };
            if best.is_none_or(|b| rank < b.0) {
                best = Some((rank, kind, platform == 3 && encoding == 0));
            }
        }
        if let Some((_, kind, symbol)) = best {
            self.cmap = kind;
            self.symbol = symbol;
            self.metrics.symbol = symbol as i32;
        }
        Ok(())
    }

    fn lookup(&self, cp: u32) -> u16 {
        let d = Bytes(&self.data);
        let found = match self.cmap {
            Cmap::None => Ok(0),
            Cmap::Format0(at) => {
                if cp < 256 {
                    d.u8(at + 6 + cp as usize).map(u16::from)
                } else {
                    Ok(0)
                }
            }
            Cmap::Format6(at) => (|| {
                let (first, count) = (d.u16(at + 6)? as u32, d.u16(at + 8)? as u32);
                if cp < first || cp - first >= count {
                    return Ok(0);
                }
                d.u16(at + 10 + 2 * (cp - first) as usize)
            })(),
            Cmap::Format4(at) => format4(d, at, cp),
            Cmap::Format12(at) => format12(d, at, cp),
        };
        match found {
            Ok(g) if (g as i32) < self.metrics.num_glyphs => g,
            _ => 0,
        }
    }

    /// The glyph for a code point, 0 (the missing glyph) when the font has none. Symbol fonts
    /// answer for U+0020..U+00FF with their glyphs at U+F020..U+F0FF, and the other way round.
    pub fn glyph(&self, cp: u32) -> u16 {
        let g = self.lookup(cp);
        if g != 0 {
            return g;
        }
        if self.symbol && (0x20..0x100).contains(&cp) {
            return self.lookup(0xF000 + cp);
        }
        if (0xF020..0xF100).contains(&cp) {
            return self.lookup(cp - 0xF000);
        }
        0
    }

    /// The advance width of a glyph in font units (hmtx; glyphs past the last full record share
    /// its advance).
    pub fn advance(&self, glyph: u16) -> i32 {
        if self.num_h_metrics == 0 {
            return 0;
        }
        let i = (glyph as usize).min(self.num_h_metrics - 1);
        Bytes(&self.data).u16(self.hmtx.0 + 4 * i).map(i32::from).unwrap_or(0)
    }

    /// The adjustment between two glyphs from the kern table (format 0, horizontal), 0 when the
    /// pair is not listed.
    pub fn kern_pair(&self, left: u16, right: u16) -> i32 {
        let d = Bytes(&self.data);
        let key = (left as u32) << 16 | right as u32;
        let mut total = 0;
        for &(pairs, count) in &self.kern {
            let (mut lo, mut hi) = (0usize, count);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let Ok(k) = d.u32(pairs + 6 * mid) else { break };
                if k < key {
                    lo = mid + 1;
                } else if k > key {
                    hi = mid;
                } else {
                    total += d.i16(pairs + 6 * mid + 4).map(i32::from).unwrap_or(0);
                    break;
                }
            }
        }
        total
    }

    /// The pair positioning lookups of the GPOS 'kern' feature, read at first use.
    pub fn gpos(&self) -> &Layout {
        self.gpos.get_or_init(|| Layout::read(self.table(tag(b"GPOS")), layout::Kind::Position))
    }

    /// The ligature lookups of the GSUB 'liga' feature, read at first use.
    pub fn gsub(&self) -> &Layout {
        self.gsub.get_or_init(|| Layout::read(self.table(tag(b"GSUB")), layout::Kind::Substitution))
    }

    /// Whether the font has kerning from the kern table (as opposed to GPOS).
    pub fn has_kern_table(&self) -> bool {
        !self.kern.is_empty()
    }
}

fn format4(d: Bytes, at: usize, cp: u32) -> Result<u16, Error> {
    if cp > 0xFFFF {
        return Ok(0);
    }
    let seg2 = d.u16(at + 6)? as usize & !1;
    let segs = seg2 / 2;
    let (ends, starts) = (at + 14, at + 16 + seg2);
    let (deltas, offsets) = (starts + seg2, starts + 2 * seg2);
    let (mut lo, mut hi) = (0usize, segs);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if (d.u16(ends + 2 * mid)? as u32) < cp {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo >= segs {
        return Ok(0);
    }
    let start = d.u16(starts + 2 * lo)? as u32;
    if cp < start {
        return Ok(0);
    }
    let delta = d.u16(deltas + 2 * lo)?;
    let range = d.u16(offsets + 2 * lo)? as usize;
    if range == 0 {
        return Ok((cp as u16).wrapping_add(delta));
    }
    let g = d.u16(offsets + 2 * lo + range + 2 * (cp - start) as usize)?;
    Ok(if g == 0 { 0 } else { g.wrapping_add(delta) })
}

fn format12(d: Bytes, at: usize, cp: u32) -> Result<u16, Error> {
    let groups = d.u32(at + 12)? as usize;
    let (mut lo, mut hi) = (0usize, groups.min(d.len() / 12));
    while lo < hi {
        let mid = (lo + hi) / 2;
        let rec = at + 16 + 12 * mid;
        let (start, end) = (d.u32(rec)?, d.u32(rec + 4)?);
        if cp < start {
            hi = mid;
        } else if cp > end {
            lo = mid + 1;
        } else {
            let g = d.u32(rec + 8)?.wrapping_add(cp - start);
            return Ok(if g > 0xFFFF { 0 } else { g as u16 });
        }
    }
    Ok(0)
}

/// The format 0 horizontal subtables of the kern table: (offset of the pairs, pair count).
fn read_kern(font: &Font) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let Some(&(_, base, len)) = font.tables.iter().find(|x| x.0 == tag(b"kern")) else { return out };
    let d = Bytes(&font.data);
    let end = base + len;
    let read = || -> Result<Vec<(usize, usize)>, Error> {
        let mut found = Vec::new();
        if d.u16(base)? != 0 {
            return Ok(found); // Apple's version 1 table is not part of OpenType
        }
        let n = d.u16(base + 2)? as usize;
        let mut at = base + 4;
        for _ in 0..n.min(64) {
            if at + 14 > end {
                break;
            }
            let (length, coverage) = (d.u16(at + 2)? as usize, d.u16(at + 4)?);
            let pairs = d.u16(at + 6)? as usize;
            // Horizontal kerning values, format 0, not cross-stream.
            if coverage >> 8 == 0 && coverage & 1 == 1 && coverage & 6 == 0 {
                // The 16-bit length cannot hold more than 10920 pairs; the pair count is the
                // truth, held to what the table has room for.
                found.push((at + 14, pairs.min((end - at - 14) / 6)));
            }
            let size = length.max(14 + 6 * pairs);
            at = at.saturating_add(size);
        }
        Ok(found)
    };
    if let Ok(found) = read() {
        out = found;
    }
    out
}

fn decode_utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
    String::from_utf16_lossy(&units)
}

/// Every string of the name table with one of the ids in `wanted`: (name id, platform id,
/// language id, text). Windows and Unicode platform strings are UTF-16; Macintosh strings are
/// read as Latin-1.
pub fn name_strings(name: Bytes, wanted: &[u16]) -> Vec<(u16, u16, u16, String)> {
    let mut out = Vec::new();
    let read = |out: &mut Vec<(u16, u16, u16, String)>| -> Result<(), Error> {
        let (count, strings) = (name.u16(2)? as usize, name.u16(4)? as usize);
        for i in 0..count.min(name.len() / 12) {
            let rec = 6 + 12 * i;
            let (platform, language, id) = (name.u16(rec)?, name.u16(rec + 4)?, name.u16(rec + 6)?);
            if !wanted.contains(&id) {
                continue;
            }
            let (len, off) = (name.u16(rec + 8)? as usize, name.u16(rec + 10)? as usize);
            let Ok(raw) = name.sub(strings + off, len) else { continue };
            let text = match platform {
                0 | 3 => decode_utf16(raw.0),
                _ => raw.0.iter().map(|&c| c as char).collect(),
            };
            let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
            if !text.is_empty() {
                out.push((id, platform, language, text));
            }
        }
        Ok(())
    };
    let _ = read(&mut out);
    out
}

/// The best string for a name id: Windows US English first, then any Windows or Unicode
/// string, then Macintosh.
fn pick(all: &[(u16, u16, u16, String)], id: u16) -> String {
    let rank = |platform: u16, language: u16| match (platform, language) {
        (3, 0x409) => 0,
        (3, _) => 1,
        (0, _) => 2,
        (1, 0) => 3,
        _ => 4,
    };
    all.iter().filter(|x| x.0 == id).min_by_key(|x| rank(x.1, x.2)).map(|x| x.3.clone()).unwrap_or_default()
}

fn read_names(name: Bytes) -> Names {
    let all = name_strings(name, &[1, 2, 4, 6, 16, 17]);
    Names {
        family: pick(&all, 1),
        subfamily: pick(&all, 2),
        full: pick(&all, 4),
        postscript: pick(&all, 6),
        typographic_family: pick(&all, 16),
        typographic_subfamily: pick(&all, 17),
    }
}
