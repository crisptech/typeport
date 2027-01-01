//! Glyph outlines from the `CFF ` table (OpenType fonts with PostScript outlines). Written from
//! Adobe Technical Note #5176 "The Compact Font Format Specification" (INDEX, DICT, Top and
//! Private DICTs, CID-keyed fonts with FDArray and FDSelect) and #5177 "The Type 2 Charstring
//! Format" (the charstring operators, subroutines and their bias).
//!
//! Outlines come out as cubic segments in font units, y up, like the glyf reader's.

use crate::bytes::Bytes;
use crate::outline::{Outline, Point, Segment};
use crate::Error;

/// Type 2 limits (TN5177 appendix B), and an operation budget so that a damaged font that jumps
/// between subroutines forever stops.
const MAX_STACK: usize = 48;
const MAX_SUBR_DEPTH: u32 = 10;
const MAX_OPS: u32 = 200_000;

/// An INDEX: `count` objects, object i is `data[offsets[i]..offsets[i+1]]`.
#[derive(Clone, Copy)]
struct Index<'a> {
    count: usize,
    off_size: usize,
    offsets: Bytes<'a>,
    data: Bytes<'a>,
    /// The INDEX's length in bytes (to find what follows it).
    len: usize,
}

impl<'a> Index<'a> {
    fn read(b: Bytes<'a>, at: usize) -> Result<Index<'a>, Error> {
        let count = b.u16(at)? as usize;
        if count == 0 {
            return Ok(Index { count: 0, off_size: 1, offsets: Bytes(&[]), data: Bytes(&[]), len: 2 });
        }
        let off_size = b.u8(at + 2)? as usize;
        if !(1..=4).contains(&off_size) {
            return Err(Error::BadValue);
        }
        let offsets = b.sub(at + 3, (count + 1) * off_size)?;
        let data_start = at + 3 + (count + 1) * off_size;
        let mut idx = Index { count, off_size, offsets, data: Bytes(&[]), len: 0 };
        let last = idx.offset(count)?;
        // offsets are 1-based: data runs from data_start - 1 + 1
        idx.data = b.sub(data_start - 1, last)?;
        idx.len = data_start - 1 + last - at;
        Ok(idx)
    }

    fn offset(&self, i: usize) -> Result<usize, Error> {
        let mut v = 0usize;
        for k in 0..self.off_size {
            v = v << 8 | self.offsets.u8(i * self.off_size + k)? as usize;
        }
        Ok(v)
    }

    fn get(&self, i: usize) -> Result<Bytes<'a>, Error> {
        if i >= self.count {
            return Err(Error::BadValue);
        }
        let (s, e) = (self.offset(i)?, self.offset(i + 1)?);
        if e < s || s == 0 {
            return Err(Error::BadValue);
        }
        self.data.sub(s, e - s)
    }
}

/// The operators of a DICT with their operands: (operator, operands). Two-byte operators are
/// 1200 + the second byte.
fn dict(b: Bytes) -> Result<Vec<(u16, Vec<f64>)>, Error> {
    let mut out = Vec::new();
    let mut stack = Vec::new();
    let mut at = 0;
    while at < b.len() {
        let b0 = b.u8(at)?;
        at += 1;
        match b0 {
            0..=21 => {
                let op = if b0 == 12 {
                    at += 1;
                    1200 + b.u8(at - 1)? as u16
                } else {
                    b0 as u16
                };
                out.push((op, std::mem::take(&mut stack)));
            }
            28 => {
                stack.push(b.i16(at)? as f64);
                at += 2;
            }
            29 => {
                stack.push(b.u32(at)? as i32 as f64);
                at += 4;
            }
            30 => {
                // a real number in nibbles, ended by 0xf
                let mut s = String::new();
                'nibbles: loop {
                    let byte = b.u8(at)?;
                    at += 1;
                    for n in [byte >> 4, byte & 15] {
                        match n {
                            0..=9 => s.push((b'0' + n) as char),
                            0xa => s.push('.'),
                            0xb => s.push('E'),
                            0xc => s.push_str("E-"),
                            0xe => s.push('-'),
                            0xf => break 'nibbles,
                            _ => {}
                        }
                    }
                }
                stack.push(s.parse().unwrap_or(0.0));
            }
            32..=246 => stack.push(b0 as f64 - 139.0),
            247..=250 => {
                stack.push((b0 as f64 - 247.0) * 256.0 + b.u8(at)? as f64 + 108.0);
                at += 1;
            }
            251..=254 => {
                stack.push(-(b0 as f64 - 251.0) * 256.0 - b.u8(at)? as f64 - 108.0);
                at += 1;
            }
            _ => return Err(Error::BadValue), // 22..27, 31, 255 are reserved in DICTs
        }
        if stack.len() > MAX_STACK {
            return Err(Error::BadValue);
        }
    }
    Ok(out)
}

fn operand(d: &[(u16, Vec<f64>)], op: u16, i: usize) -> Option<f64> {
    d.iter().find(|x| x.0 == op).and_then(|x| x.1.get(i).copied())
}

fn bias(count: usize) -> i64 {
    if count < 1240 {
        107
    } else if count < 33900 {
        1131
    } else {
        32768
    }
}

/// Where a CFF table keeps what drawing a glyph needs, read once per font.
#[derive(Debug, Clone)]
pub struct Prepared {
    charstrings: usize,
    gsubrs: usize,
    /// The local subroutines' INDEX: one for a plain font, one per Font DICT for a CID-keyed one.
    subrs: Vec<Option<usize>>,
    /// For a CID-keyed font, where FDSelect is.
    fd_select: Option<usize>,
}

fn local_subrs_at(cff: Bytes, size: usize, offset: usize) -> Result<Option<usize>, Error> {
    let private = dict(cff.sub(offset, size)?)?;
    Ok(match operand(&private, 19, 0) {
        Some(rel) if rel > 0.0 => Some(offset + rel as usize),
        _ => None,
    })
}

/// Reads a CFF table's header, Top DICT and Private DICT(s).
pub fn prepare(cff: Bytes) -> Result<Prepared, Error> {
    let hdr_size = cff.u8(2)? as usize;
    let names = Index::read(cff, hdr_size)?;
    let tops = Index::read(cff, hdr_size + names.len)?;
    let strings = Index::read(cff, hdr_size + names.len + tops.len)?;
    let gsubrs = hdr_size + names.len + tops.len + strings.len;
    Index::read(cff, gsubrs)?;
    let top = dict(tops.get(0)?)?;
    if operand(&top, 1206, 0).is_some_and(|t| t != 2.0) {
        return Err(Error::BadValue); // only Type 2 charstrings exist in OpenType
    }
    let charstrings = operand(&top, 17, 0).ok_or(Error::MissingTable)? as usize;
    Index::read(cff, charstrings)?;
    let private = |d: &[(u16, Vec<f64>)]| -> Result<Option<usize>, Error> {
        match (operand(d, 18, 0), operand(d, 18, 1)) {
            (Some(size), Some(off)) => local_subrs_at(cff, size as usize, off as usize),
            _ => Ok(None),
        }
    };
    if let (Some(fda), Some(fds)) = (operand(&top, 1236, 0), operand(&top, 1237, 0)) {
        let fonts = Index::read(cff, fda as usize)?;
        let mut subrs = Vec::with_capacity(fonts.count);
        for i in 0..fonts.count {
            // a Font DICT that can't be read leaves its glyphs without local subroutines
            subrs.push(fonts.get(i).and_then(|b| dict(b)).ok().and_then(|d| private(&d).ok().flatten()));
        }
        Ok(Prepared { charstrings, gsubrs, subrs, fd_select: Some(fds as usize) })
    } else {
        Ok(Prepared { charstrings, gsubrs, subrs: vec![private(&top)?], fd_select: None })
    }
}

/// The outline of glyph `glyph` from a CFF table.
pub fn outline(cff: Bytes, glyph: u16) -> Result<Outline, Error> {
    outline_prepared(cff, &prepare(cff)?, glyph)
}

/// The outline of glyph `glyph`, with the table's header already read.
pub fn outline_prepared(cff: Bytes, p: &Prepared, glyph: u16) -> Result<Outline, Error> {
    let charstrings = Index::read(cff, p.charstrings)?;
    let gsubrs = Index::read(cff, p.gsubrs)?;
    let code = charstrings.get(glyph as usize)?;
    let fd = match p.fd_select {
        Some(at) => fd_select(cff, at, glyph, charstrings.count)?,
        None => 0,
    };
    let subrs = match p.subrs.get(fd).copied().flatten() {
        Some(at) => Some(Index::read(cff, at)?),
        None => None,
    };
    let mut run = Run {
        gsubrs,
        subrs,
        stack: Vec::with_capacity(MAX_STACK),
        stems: 0,
        width_done: false,
        x: 0.0,
        y: 0.0,
        open: false,
        out: Outline::default(),
        bounds: [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
        ops: 0,
    };
    run.exec(code, 0)?;
    run.close();
    if !run.out.segments.is_empty() {
        run.out.bounds = run.bounds;
    }
    Ok(run.out)
}

fn fd_select(cff: Bytes, at: usize, glyph: u16, glyphs: usize) -> Result<usize, Error> {
    match cff.u8(at)? {
        0 => {
            if glyph as usize >= glyphs {
                return Err(Error::BadValue);
            }
            Ok(cff.u8(at + 1 + glyph as usize)? as usize)
        }
        3 => {
            let n = cff.u16(at + 1)? as usize;
            for r in 0..n {
                let first = cff.u16(at + 3 + 3 * r)?;
                let next = cff.u16(at + 3 + 3 * (r + 1))?; // the next range's first, or the sentinel
                if glyph >= first && glyph < next {
                    return Ok(cff.u8(at + 5 + 3 * r)? as usize);
                }
            }
            Err(Error::BadValue)
        }
        _ => Err(Error::BadValue),
    }
}

struct Run<'a> {
    gsubrs: Index<'a>,
    subrs: Option<Index<'a>>,
    stack: Vec<f64>,
    stems: usize,
    width_done: bool,
    x: f64,
    y: f64,
    open: bool,
    out: Outline,
    bounds: [f32; 4],
    ops: u32,
}

impl Run<'_> {
    fn pt(&mut self, x: f64, y: f64) -> Point {
        let (x, y) = (x as f32, y as f32);
        self.bounds = [self.bounds[0].min(x), self.bounds[1].min(y), self.bounds[2].max(x), self.bounds[3].max(y)];
        Point { x, y }
    }

    fn close(&mut self) {
        if self.open {
            self.out.segments.push(Segment::Close);
            self.open = false;
        }
    }

    fn move_to(&mut self, dx: f64, dy: f64) {
        self.close();
        self.x += dx;
        self.y += dy;
        let p = self.pt(self.x, self.y);
        self.out.segments.push(Segment::Move(p));
        self.open = true;
    }

    fn line_to(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
        let p = self.pt(self.x, self.y);
        self.out.segments.push(Segment::Line(p));
    }

    #[allow(clippy::too_many_arguments)]
    fn curve_to(&mut self, dx1: f64, dy1: f64, dx2: f64, dy2: f64, dx3: f64, dy3: f64) {
        let (x1, y1) = (self.x + dx1, self.y + dy1);
        let (x2, y2) = (x1 + dx2, y1 + dy2);
        self.x = x2 + dx3;
        self.y = y2 + dy3;
        let (a, b, c) = (self.pt(x1, y1), self.pt(x2, y2), self.pt(self.x, self.y));
        self.out.segments.push(Segment::Cubic(a, b, c));
    }

    /// The first stack-clearing operator may carry the advance width below its arguments: drop
    /// it when the stack has one more value than the operator takes.
    fn width(&mut self, expect_even: bool, n: usize) {
        if !self.width_done {
            self.width_done = true;
            let extra = if expect_even { self.stack.len() % 2 == 1 } else { self.stack.len() > n };
            if extra && !self.stack.is_empty() {
                self.stack.remove(0);
            }
        }
    }

    fn exec(&mut self, code: Bytes, depth: u32) -> Result<bool, Error> {
        if depth > MAX_SUBR_DEPTH {
            return Err(Error::BadValue);
        }
        let mut at = 0;
        while at < code.len() {
            self.ops += 1;
            if self.ops > MAX_OPS {
                return Err(Error::BadValue);
            }
            let b0 = code.u8(at)?;
            at += 1;
            match b0 {
                28 => {
                    self.push(code.i16(at)? as f64)?;
                    at += 2;
                    continue;
                }
                32..=246 => {
                    self.push(b0 as f64 - 139.0)?;
                    continue;
                }
                247..=250 => {
                    self.push((b0 as f64 - 247.0) * 256.0 + code.u8(at)? as f64 + 108.0)?;
                    at += 1;
                    continue;
                }
                251..=254 => {
                    self.push(-(b0 as f64 - 251.0) * 256.0 - code.u8(at)? as f64 - 108.0)?;
                    at += 1;
                    continue;
                }
                255 => {
                    self.push(code.u32(at)? as i32 as f64 / 65536.0)?;
                    at += 4;
                    continue;
                }
                _ => {}
            }
            match b0 {
                1 | 3 | 18 | 23 => {
                    // hstem, vstem, hstemhm, vstemhm: hints are not used, only counted
                    self.width(true, 0);
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                }
                19 | 20 => {
                    // hintmask, cntrmask: arguments left on the stack are an implied vstem
                    self.width(true, 0);
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                    at += self.stems.div_ceil(8);
                }
                21 => {
                    self.width(false, 2);
                    let (dx, dy) = (self.arg(0)?, self.arg(1)?);
                    self.move_to(dx, dy);
                    self.stack.clear();
                }
                22 => {
                    self.width(false, 1);
                    let dx = self.arg(0)?;
                    self.move_to(dx, 0.0);
                    self.stack.clear();
                }
                4 => {
                    self.width(false, 1);
                    let dy = self.arg(0)?;
                    self.move_to(0.0, dy);
                    self.stack.clear();
                }
                5 => {
                    let a = std::mem::take(&mut self.stack);
                    for p in a.as_chunks::<2>().0 {
                        self.line_to(p[0], p[1]);
                    }
                }
                6 | 7 => {
                    // hlineto / vlineto: alternating horizontal and vertical lines
                    let a = std::mem::take(&mut self.stack);
                    let mut horizontal = b0 == 6;
                    for &d in &a {
                        if horizontal { self.line_to(d, 0.0) } else { self.line_to(0.0, d) }
                        horizontal = !horizontal;
                    }
                }
                8 => {
                    let a = std::mem::take(&mut self.stack);
                    for c in a.as_chunks::<6>().0 {
                        self.curve_to(c[0], c[1], c[2], c[3], c[4], c[5]);
                    }
                }
                24 => {
                    // rcurveline: curves, then one line
                    let a = std::mem::take(&mut self.stack);
                    if a.len() >= 8 {
                        let curves = (a.len() - 2) / 6;
                        for c in a[..curves * 6].as_chunks::<6>().0 {
                            self.curve_to(c[0], c[1], c[2], c[3], c[4], c[5]);
                        }
                        self.line_to(a[curves * 6], a[curves * 6 + 1]);
                    }
                }
                25 => {
                    // rlinecurve: lines, then one curve
                    let a = std::mem::take(&mut self.stack);
                    if a.len() >= 8 {
                        let lines = (a.len() - 6) / 2;
                        for p in a[..lines * 2].as_chunks::<2>().0 {
                            self.line_to(p[0], p[1]);
                        }
                        let c = &a[lines * 2..];
                        self.curve_to(c[0], c[1], c[2], c[3], c[4], c[5]);
                    }
                }
                26 => {
                    // vvcurveto: [dx1] {dya dxb dyb dyc}+
                    let a = std::mem::take(&mut self.stack);
                    let (mut dx1, rest) = if a.len() % 2 == 1 { (a[0], &a[1..]) } else { (0.0, &a[..]) };
                    for c in rest.as_chunks::<4>().0 {
                        self.curve_to(dx1, c[0], c[1], c[2], 0.0, c[3]);
                        dx1 = 0.0;
                    }
                }
                27 => {
                    // hhcurveto: [dy1] {dxa dxb dyb dxc}+
                    let a = std::mem::take(&mut self.stack);
                    let (mut dy1, rest) = if a.len() % 2 == 1 { (a[0], &a[1..]) } else { (0.0, &a[..]) };
                    for c in rest.as_chunks::<4>().0 {
                        self.curve_to(c[0], dy1, c[1], c[2], c[3], 0.0);
                        dy1 = 0.0;
                    }
                }
                30 | 31 => {
                    // vhcurveto / hvcurveto: curves that alternate between starting vertical and
                    // horizontal; a fifth value on the last curve is its end's other coordinate
                    let a = std::mem::take(&mut self.stack);
                    let mut horizontal = b0 == 31;
                    let mut i = 0;
                    while i + 4 <= a.len() {
                        let last = a.len() - i == 5;
                        let extra = if last { a[i + 4] } else { 0.0 };
                        if horizontal {
                            self.curve_to(a[i], 0.0, a[i + 1], a[i + 2], extra, a[i + 3]);
                        } else {
                            self.curve_to(0.0, a[i], a[i + 1], a[i + 2], a[i + 3], extra);
                        }
                        horizontal = !horizontal;
                        i += 4;
                    }
                }
                10 | 29 => {
                    // callsubr / callgsubr: the index on the stack is biased
                    let n = self.stack.pop().ok_or(Error::BadValue)? as i64;
                    let subrs = if b0 == 10 { self.subrs.ok_or(Error::BadValue)? } else { self.gsubrs };
                    let i = n + bias(subrs.count);
                    if i < 0 {
                        return Err(Error::BadValue);
                    }
                    let sub = subrs.get(i as usize)?;
                    if self.exec(sub, depth + 1)? {
                        return Ok(true); // endchar inside a subroutine ends the glyph
                    }
                }
                11 => return Ok(false), // return
                14 => {
                    // endchar (the old accent form "seac" with 4 arguments is not supported)
                    self.width(false, 0);
                    self.stack.clear();
                    self.close();
                    return Ok(true);
                }
                12 => {
                    let b1 = code.u8(at)?;
                    at += 1;
                    let a = std::mem::take(&mut self.stack);
                    match (b1, a.len()) {
                        (35, 13) => {
                            // flex: two curves
                            self.curve_to(a[0], a[1], a[2], a[3], a[4], a[5]);
                            self.curve_to(a[6], a[7], a[8], a[9], a[10], a[11]);
                        }
                        (34, 7) => {
                            // hflex
                            self.curve_to(a[0], 0.0, a[1], a[2], a[3], 0.0);
                            self.curve_to(a[4], 0.0, a[5], -a[2], a[6], 0.0);
                        }
                        (36, 9) => {
                            // hflex1
                            self.curve_to(a[0], a[1], a[2], a[3], a[4], 0.0);
                            self.curve_to(a[5], 0.0, a[6], a[7], a[8], -(a[1] + a[3] + a[7]));
                        }
                        (37, 11) => {
                            // flex1: the last point moves along the longer direction
                            let dx: f64 = a[0] + a[2] + a[4] + a[6] + a[8];
                            let dy: f64 = a[1] + a[3] + a[5] + a[7] + a[9];
                            let (dx6, dy6) = if dx.abs() > dy.abs() { (a[10], -dy) } else { (-dx, a[10]) };
                            self.curve_to(a[0], a[1], a[2], a[3], a[4], a[5]);
                            self.curve_to(a[6], a[7], a[8], a[9], dx6, dy6);
                        }
                        _ => {} // the arithmetic and storage operators: not used by OpenType fonts
                    }
                }
                _ => self.stack.clear(), // reserved operators
            }
        }
        Ok(false)
    }

    fn push(&mut self, v: f64) -> Result<(), Error> {
        if self.stack.len() >= MAX_STACK {
            return Err(Error::BadValue);
        }
        self.stack.push(v);
        Ok(())
    }

    fn arg(&self, i: usize) -> Result<f64, Error> {
        self.stack.get(i).copied().ok_or(Error::BadValue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dict_operands_of_every_size() {
        // 139 -> 0, 247 0 -> 108, 251 0 -> -108, 28 (i16) 1000, 29 (i32) -100000, real -2.25, op 17
        let mut b = vec![139, 247, 0, 251, 0, 28, 0x03, 0xE8, 29];
        b.extend_from_slice(&(-100000i32).to_be_bytes());
        b.extend_from_slice(&[30, 0xE2, 0xA2, 0x5F, 17]);
        let d = dict(Bytes(&b)).unwrap();
        assert_eq!(d, vec![(17, vec![0.0, 108.0, -108.0, 1000.0, -100000.0, -2.25])]);
    }

    fn run_code(code: &[u8]) -> Outline {
        let empty = Index { count: 0, off_size: 1, offsets: Bytes(&[]), data: Bytes(&[]), len: 2 };
        let mut r = Run { gsubrs: empty, subrs: None, stack: Vec::new(), stems: 0, width_done: false, x: 0.0, y: 0.0,
                          open: false, out: Outline::default(), bounds: [f32::MAX, f32::MAX, f32::MIN, f32::MIN], ops: 0 };
        r.exec(Bytes(code), 0).unwrap();
        r.close();
        r.out
    }

    #[test]
    fn a_square_with_a_width_before_its_first_move() {
        // width 500, rmoveto 100 100, hlineto 300, vlineto 300, hlineto -300, endchar
        let n = |v: i32| (v + 139) as u8;
        let code = [28, 0x01, 0xF4, n(100), n(100), 21, 28, 0x01, 0x2C, 6, 28, 0x01, 0x2C, 7, 28, 0xFE, 0xD4, 6, 14];
        let o = run_code(&code);
        let p = |x, y| Point { x, y };
        assert_eq!(o.segments, vec![
            Segment::Move(p(100.0, 100.0)), Segment::Line(p(400.0, 100.0)), Segment::Line(p(400.0, 400.0)),
            Segment::Line(p(100.0, 400.0)), Segment::Close,
        ]);
    }

    #[test]
    fn hvcurveto_alternates_and_takes_a_last_extra_value() {
        // rmoveto 0 0; hvcurveto 10 10 10 10 | 10 10 10 10 5 (two curves, the last with an extra dx... dy)
        let n = |v: i32| (v + 139) as u8;
        let code = [n(0), n(0), 21, n(10), n(10), n(10), n(10), n(10), n(10), n(10), n(10), n(5), 31, 14];
        let o = run_code(&code);
        let ends: Vec<(f32, f32)> = o.segments.iter().filter_map(|s| match s {
            Segment::Cubic(_, _, e) => Some((e.x, e.y)), _ => None }).collect();
        // first: starts horizontal (10,0) -> +(10,10) -> ends vertical +(0,10) = (20, 20)
        // second: starts vertical (0,10) -> +(10,10) -> ends horizontal +(10, 5) = (40, 45)
        assert_eq!(ends, vec![(20.0, 20.0), (40.0, 45.0)]);
    }

    #[test]
    fn runaway_input_stops() {
        // a stack overflow and a call to a subroutine that doesn't exist are errors, not hangs
        let empty = Index { count: 0, off_size: 1, offsets: Bytes(&[]), data: Bytes(&[]), len: 2 };
        let mut r = Run { gsubrs: empty, subrs: None, stack: Vec::new(), stems: 0, width_done: false, x: 0.0, y: 0.0,
                          open: false, out: Outline::default(), bounds: [0.0; 4], ops: 0 };
        assert!(r.exec(Bytes(&[139; 60]), 0).is_err());
        r.stack.clear();
        assert!(r.exec(Bytes(&[139, 29]), 0).is_err());
    }
}
