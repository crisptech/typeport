//! Glyph outlines from the `glyf` and `loca` tables (TrueType outlines). Written from Microsoft's
//! OpenType specification 1.9.1, chapters "glyf" and "loca" (and "head" for indexToLocFormat).
//!
//! An outline is a list of path segments in font design units, y pointing up, the way the font
//! stores them: straight lines and quadratic curves. CFF outlines (cubic) come later; the path type
//! already has a cubic segment for them.

use crate::bytes::Bytes;
use crate::font::{tag, Font};
use crate::Error;

/// A point in font units (y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// One step of a glyph's path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    /// Start a new contour at this point.
    Move(Point),
    /// A straight line to this point.
    Line(Point),
    /// A quadratic curve: control point, then end point.
    Quad(Point, Point),
    /// A cubic curve: two control points, then end point.
    Cubic(Point, Point, Point),
    /// Close the contour with a line back to its start.
    Close,
}

/// A glyph's path and the box around its points, in font units.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline {
    pub segments: Vec<Segment>,
    /// x_min, y_min, x_max, y_max of every point (controls included), 0 for an empty glyph.
    pub bounds: [f32; 4],
}

/// Composite glyphs may nest, but a font that nests deeper than this is treated as damaged
/// (it also stops a glyph that includes itself).
const MAX_DEPTH: u32 = 8;
/// A glyph may not have more points than this (a damaged count must not allocate gigabytes).
const MAX_POINTS: usize = 1 << 16;

// glyf simple-glyph flags
const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const REPEAT: u8 = 0x08;
const X_SAME_OR_POSITIVE: u8 = 0x10;
const Y_SAME_OR_POSITIVE: u8 = 0x20;

// glyf composite-glyph flags
const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
const ARGS_ARE_XY_VALUES: u16 = 0x0002;
const WE_HAVE_A_SCALE: u16 = 0x0008;
const MORE_COMPONENTS: u16 = 0x0020;
const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x0040;
const WE_HAVE_A_TWO_BY_TWO: u16 = 0x0080;
const SCALED_COMPONENT_OFFSET: u16 = 0x0800;

/// A contour as stored: points with their on-curve flag.
type Contour = Vec<(f32, f32, bool)>;

impl Font {
    /// The outline of a glyph. An empty glyph (a space) gives an outline with no segments.
    /// TrueType outlines come from `glyf`, PostScript outlines from `CFF ` (CFF2 is not read yet).
    pub fn outline(&self, glyph: u16) -> Result<Outline, Error> {
        if glyph as i32 >= self.metrics.num_glyphs {
            return Err(Error::BadValue);
        }
        let Some(glyf) = self.table(tag(b"glyf")) else {
            // PostScript outlines (an OpenType font with a CFF table)
            let cff = self.table(tag(b"CFF ")).ok_or(Error::MissingTable)?;
            return crate::cff::outline_prepared(cff, self.cff_prepared(cff)?, glyph);
        };
        let loca = self.table(tag(b"loca")).ok_or(Error::MissingTable)?;
        let long = self.table(tag(b"head")).ok_or(Error::MissingTable)?.i16(50)? != 0;
        let mut contours = Vec::new();
        let mut points = 0usize;
        read_glyph(glyf, loca, long, glyph, 0, &mut contours, &mut points)?;
        Ok(to_outline(&contours))
    }
}

/// The byte range of a glyph in `glyf`, or None for an empty glyph.
fn glyph_range<'a>(glyf: Bytes<'a>, loca: Bytes, long: bool, glyph: u16) -> Result<Option<Bytes<'a>>, Error> {
    let g = glyph as usize;
    let (start, end) = if long {
        (loca.u32(4 * g)? as usize, loca.u32(4 * g + 4)? as usize)
    } else {
        (2 * loca.u16(2 * g)? as usize, 2 * loca.u16(2 * g + 2)? as usize)
    };
    if end <= start {
        return Ok(None); // equal offsets: no outline (a space); fewer: damaged, read as empty
    }
    glyf.sub(start, end - start).map(Some)
}

fn read_glyph<'a>(glyf: Bytes<'a>, loca: Bytes<'a>, long: bool, glyph: u16, depth: u32,
                  out: &mut Vec<Contour>, points: &mut usize) -> Result<(), Error> {
    if depth > MAX_DEPTH {
        return Err(Error::BadValue);
    }
    let Some(g) = glyph_range(glyf, loca, long, glyph)? else {
        return Ok(());
    };
    let n = g.i16(0)?;
    if n >= 0 {
        read_simple(g, n as usize, out, points)
    } else {
        read_composite(glyf, loca, long, g, depth, out, points)
    }
}

fn read_simple(g: Bytes, n: usize, out: &mut Vec<Contour>, points: &mut usize) -> Result<(), Error> {
    if n == 0 {
        return Ok(());
    }
    let mut ends = Vec::with_capacity(n);
    for i in 0..n {
        ends.push(g.u16(10 + 2 * i)? as usize);
    }
    let count = ends[n - 1] + 1;
    if ends.windows(2).any(|w| w[1] < w[0]) || *points + count > MAX_POINTS {
        return Err(Error::BadValue);
    }
    *points += count;
    let ins = g.u16(10 + 2 * n)? as usize;
    let mut at = 12 + 2 * n + ins;
    // flags, with runs
    let mut flags = Vec::with_capacity(count);
    while flags.len() < count {
        let f = g.u8(at)?;
        at += 1;
        flags.push(f);
        if f & REPEAT != 0 {
            let r = g.u8(at)? as usize;
            at += 1;
            for _ in 0..r.min(count - flags.len()) {
                flags.push(f);
            }
        }
    }
    // x then y, each a delta from the previous point
    let mut xs = Vec::with_capacity(count);
    let mut v = 0i32;
    for &f in &flags {
        if f & X_SHORT != 0 {
            let d = g.u8(at)? as i32;
            at += 1;
            v += if f & X_SAME_OR_POSITIVE != 0 { d } else { -d };
        } else if f & X_SAME_OR_POSITIVE == 0 {
            v += g.i16(at)? as i32;
            at += 2;
        }
        xs.push(v);
    }
    let mut v = 0i32;
    let mut start = 0;
    let mut contour = Contour::new();
    for (i, &f) in flags.iter().enumerate() {
        if f & Y_SHORT != 0 {
            let d = g.u8(at)? as i32;
            at += 1;
            v += if f & Y_SAME_OR_POSITIVE != 0 { d } else { -d };
        } else if f & Y_SAME_OR_POSITIVE == 0 {
            v += g.i16(at)? as i32;
            at += 2;
        }
        contour.push((xs[i] as f32, v as f32, f & ON_CURVE != 0));
        if ends.get(start) == Some(&i) {
            out.push(std::mem::take(&mut contour));
            start += 1;
            // several contours may end on the same point in a damaged font: skip those ends
            while ends.get(start) == Some(&i) {
                start += 1;
            }
        }
    }
    Ok(())
}

fn f2dot14(b: Bytes, at: usize) -> Result<f32, Error> {
    Ok(b.i16(at)? as f32 / 16384.0)
}

fn read_composite<'a>(glyf: Bytes<'a>, loca: Bytes<'a>, long: bool, g: Bytes<'a>, depth: u32,
                      out: &mut Vec<Contour>, points: &mut usize) -> Result<(), Error> {
    let mut at = 10;
    loop {
        let flags = g.u16(at)?;
        let child = g.u16(at + 2)?;
        at += 4;
        let (a1, a2) = if flags & ARG_1_AND_2_ARE_WORDS != 0 {
            at += 4;
            if flags & ARGS_ARE_XY_VALUES != 0 {
                (g.i16(at - 4)? as f32, g.i16(at - 2)? as f32)
            } else {
                (g.u16(at - 4)? as f32, g.u16(at - 2)? as f32)
            }
        } else {
            at += 2;
            if flags & ARGS_ARE_XY_VALUES != 0 {
                (g.u8(at - 2)? as i8 as f32, g.u8(at - 1)? as i8 as f32)
            } else {
                (g.u8(at - 2)? as f32, g.u8(at - 1)? as f32)
            }
        };
        // the 2x2 matrix [a b; c d]: x' = a x + c y + dx, y' = b x + d y + dy
        let (mut a, mut b, mut c, mut d) = (1.0, 0.0, 0.0, 1.0);
        if flags & WE_HAVE_A_SCALE != 0 {
            a = f2dot14(g, at)?;
            d = a;
            at += 2;
        } else if flags & WE_HAVE_AN_X_AND_Y_SCALE != 0 {
            a = f2dot14(g, at)?;
            d = f2dot14(g, at + 2)?;
            at += 4;
        } else if flags & WE_HAVE_A_TWO_BY_TWO != 0 {
            a = f2dot14(g, at)?;
            b = f2dot14(g, at + 2)?;
            c = f2dot14(g, at + 4)?;
            d = f2dot14(g, at + 6)?;
            at += 8;
        }
        let first = out.len();
        read_glyph(glyf, loca, long, child, depth + 1, out, points)?;
        let (mut dx, mut dy) = (0.0, 0.0);
        if flags & ARGS_ARE_XY_VALUES != 0 {
            (dx, dy) = (a1, a2);
            if flags & SCALED_COMPONENT_OFFSET != 0 {
                (dx, dy) = (a * a1 + c * a2, b * a1 + d * a2);
            }
        } else {
            // Point matching: the child's point a2 goes onto the parent's point a1 (points are
            // numbered over everything placed so far, the parent's first).
            let placed: Vec<(f32, f32)> = out[..first].iter().flatten().map(|p| (p.0, p.1)).collect();
            let child_pts: Vec<(f32, f32)> = out[first..].iter().flatten()
                .map(|p| (a * p.0 + c * p.1, b * p.0 + d * p.1)).collect();
            if let (Some(p), Some(q)) = (placed.get(a1 as usize), child_pts.get(a2 as usize)) {
                (dx, dy) = (p.0 - q.0, p.1 - q.1);
            }
        }
        for contour in &mut out[first..] {
            for p in contour.iter_mut() {
                let (x, y) = (p.0, p.1);
                p.0 = a * x + c * y + dx;
                p.1 = b * x + d * y + dy;
            }
        }
        if flags & MORE_COMPONENTS == 0 {
            return Ok(());
        }
    }
}

/// Turns stored contours (on- and off-curve points, with implied on-curve points halfway between
/// two off-curve ones) into path segments.
fn to_outline(contours: &[Contour]) -> Outline {
    let mut o = Outline::default();
    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let pt = |p: &(f32, f32, bool)| Point { x: p.0, y: p.1 };
    let mid = |a: &(f32, f32, bool), b: &(f32, f32, bool)| Point { x: (a.0 + b.0) / 2.0, y: (a.1 + b.1) / 2.0 };
    for c in contours {
        if c.is_empty() {
            continue;
        }
        for p in c {
            bounds = [bounds[0].min(p.0), bounds[1].min(p.1), bounds[2].max(p.0), bounds[3].max(p.1)];
        }
        // the start: the first on-curve point; when every point is off-curve, the midpoint of the
        // last and first
        let n = c.len();
        let first_on = c.iter().position(|p| p.2);
        // the points visited after the start: from the start's successor round to the start itself;
        // with no on-curve point, every point once, and the last control closes onto the start
        let (start, order): (Point, Vec<usize>) = match first_on {
            Some(i) => (pt(&c[i]), (1..=n).map(|k| (i + k) % n).collect()),
            None => (mid(&c[n - 1], &c[0]), (0..n).collect()),
        };
        o.segments.push(Segment::Move(start));
        let mut control: Option<(f32, f32, bool)> = None;
        for k in order {
            let p = c[k];
            match (p.2, control) {
                (true, None) => o.segments.push(Segment::Line(pt(&p))),
                (true, Some(q)) => {
                    o.segments.push(Segment::Quad(pt(&q), pt(&p)));
                    control = None;
                }
                (false, None) => control = Some(p),
                (false, Some(q)) => {
                    o.segments.push(Segment::Quad(pt(&q), mid(&q, &p)));
                    control = Some(p);
                }
            }
        }
        if let Some(q) = control {
            o.segments.push(Segment::Quad(pt(&q), start));
        }
        o.segments.push(Segment::Close);
    }
    if !o.segments.is_empty() {
        o.bounds = bounds;
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(x: f32, y: f32) -> (f32, f32, bool) {
        (x, y, true)
    }
    fn off(x: f32, y: f32) -> (f32, f32, bool) {
        (x, y, false)
    }

    #[test]
    fn implied_points_between_two_off_curve_points() {
        let o = to_outline(&[vec![on(0.0, 0.0), off(10.0, 0.0), off(10.0, 10.0), on(0.0, 10.0)]]);
        assert_eq!(o.segments, vec![
            Segment::Move(Point { x: 0.0, y: 0.0 }),
            Segment::Quad(Point { x: 10.0, y: 0.0 }, Point { x: 10.0, y: 5.0 }),
            Segment::Quad(Point { x: 10.0, y: 10.0 }, Point { x: 0.0, y: 10.0 }),
            Segment::Line(Point { x: 0.0, y: 0.0 }),
            Segment::Close,
        ]);
        assert_eq!(o.bounds, [0.0, 0.0, 10.0, 10.0]);
    }

    #[test]
    fn a_contour_of_only_off_curve_points_starts_halfway() {
        let o = to_outline(&[vec![off(0.0, 0.0), off(10.0, 0.0), off(10.0, 10.0), off(0.0, 10.0)]]);
        assert_eq!(o.segments[0], Segment::Move(Point { x: 0.0, y: 5.0 }));
        let quads = o.segments.iter().filter(|s| matches!(s, Segment::Quad(..))).count();
        assert_eq!(quads, 4);
        // it ends where it started
        assert!(matches!(o.segments[o.segments.len() - 2], Segment::Quad(_, Point { x: 0.0, y: 5.0 })));
    }
}
