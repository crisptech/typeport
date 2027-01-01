//! Turning an outline into an anti-aliased coverage bitmap.
//!
//! Exact area coverage, derived here from first principles: every straight piece of the path is
//! split at pixel boundaries, so each piece lies inside one pixel. A piece that falls `dy` rows
//! (signed by its direction) at mean horizontal position `m` inside its pixel (0..1 from the
//! pixel's left edge) covers `dy * (1 - m)` of that pixel to its right, and all of `dy` of every
//! pixel further right. So it adds `dy * (1 - m)` to its own cell and `dy * m` to the next one
//! in an accumulation row, and a running sum along the row gives each pixel's signed covered
//! area. Its magnitude, clamped to 1, is the coverage (non-zero winding for contours that don't
//! overlap themselves; holes wind the other way and cancel). Curves are flattened to lines
//! fine enough that the error stays under 1/16 of a pixel.

use crate::outline::{Outline, Point, Segment};

/// An 8-bit coverage bitmap. `left` and `top` place it: the bitmap's top-left pixel corner sits
/// at (left, top) pixels from the glyph origin, with y pointing up (so `top` is usually > 0).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    /// Row by row from the top, `width` bytes each, 0 = empty, 255 = fully covered.
    pub data: Vec<u8>,
}

/// Flattening tolerance in pixels.
const TOLERANCE: f32 = 1.0 / 16.0;
/// A bitmap may not be bigger than this many pixels on a side (a damaged outline or an absurd
/// size must not allocate gigabytes).
const MAX_SIDE: f32 = 8192.0;

/// Accumulates signed area, then resolves to coverage.
pub struct Canvas {
    width: usize,
    height: usize,
    acc: Vec<f32>, // (width + 2) per row: the spill cell past the right edge has room
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Canvas {
        Canvas { width, height, acc: vec![0.0; (width + 2) * height] }
    }

    /// Adds a straight edge from (x0, y0) to (x1, y1), in pixels, y pointing down.
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        if y0 == y1 || !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return;
        }
        let dir = if y1 > y0 { 1.0 } else { -1.0 };
        let (xa, ya, xb, yb) = if y0 < y1 { (x0, y0, x1, y1) } else { (x1, y1, x0, y0) };
        let dxdy = (xb - xa) / (yb - ya);
        let top = ya.max(0.0);
        let bottom = yb.min(self.height as f32);
        if top >= bottom {
            return;
        }
        let mut row = top.floor() as usize;
        while row < self.height && (row as f32) < bottom {
            let t = (row as f32).max(top);
            let b = ((row + 1) as f32).min(bottom);
            let xt = xa + (t - ya) * dxdy;
            let xbm = xa + (b - ya) * dxdy;
            self.row_piece(row, xt, xbm, (b - t) * dir);
            row += 1;
        }
    }

    /// A piece of an edge inside one row, from x `xs` to `xe`, falling `dy` (signed).
    fn row_piece(&mut self, row: usize, xs: f32, xe: f32, dy: f32) {
        let w = self.width as f32;
        // Left of the bitmap counts as its left edge (everything to the right is covered);
        // right of it changes nothing visible.
        let xs = xs.clamp(0.0, w);
        let xe = xe.clamp(0.0, w);
        let base = row * (self.width + 2);
        let (lo, hi) = if xs < xe { (xs, xe) } else { (xe, xs) };
        let first = lo.floor();
        if hi - first <= 1.0 {
            let cell = first as usize;
            let m = (xs + xe) * 0.5 - first;
            self.acc[base + cell] += dy * (1.0 - m);
            self.acc[base + cell + 1] += dy * m;
            return;
        }
        // split at every whole x between lo and hi; each part's fall is its share of the width
        let span = hi - lo;
        let mut x = lo;
        while x < hi {
            let cell = x.floor();
            let next = (cell + 1.0).min(hi);
            let part = dy * (next - x) / span;
            let m = (x + next) * 0.5 - cell;
            let c = cell as usize;
            self.acc[base + c] += part * (1.0 - m);
            self.acc[base + c + 1] += part * m;
            x = next;
        }
    }

    /// The coverage, 0..255, row by row.
    pub fn coverage(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width * self.height);
        for row in 0..self.height {
            let mut sum = 0.0f32;
            let base = row * (self.width + 2);
            for x in 0..self.width {
                sum += self.acc[base + x];
                out.push((sum.abs().min(1.0) * 255.0 + 0.5) as u8);
            }
        }
        out
    }
}

/// Feeds an outline's segments to `line`, flattening curves; `map` turns font units into pixels.
pub fn flatten(outline: &Outline, map: impl Fn(Point) -> (f32, f32), mut line: impl FnMut(f32, f32, f32, f32)) {
    let mut start = (0.0, 0.0);
    let mut at = (0.0, 0.0);
    let mut open = false;
    for s in &outline.segments {
        match *s {
            Segment::Move(p) => {
                if open && at != start {
                    line(at.0, at.1, start.0, start.1);
                }
                start = map(p);
                at = start;
                open = true;
            }
            Segment::Line(p) => {
                let q = map(p);
                line(at.0, at.1, q.0, q.1);
                at = q;
            }
            Segment::Quad(c, p) => {
                let (c, p) = (map(c), map(p));
                // a quadratic's chord error with n pieces is |p0 - 2c + p1| / (8 n^2)
                let dd = ((at.0 - 2.0 * c.0 + p.0).powi(2) + (at.1 - 2.0 * c.1 + p.1).powi(2)).sqrt();
                let n = ((dd / (8.0 * TOLERANCE)).sqrt().ceil() as usize).clamp(1, 256);
                let mut prev = at;
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    let q = (u * u * at.0 + 2.0 * u * t * c.0 + t * t * p.0,
                             u * u * at.1 + 2.0 * u * t * c.1 + t * t * p.1);
                    line(prev.0, prev.1, q.0, q.1);
                    prev = q;
                }
                at = p;
            }
            Segment::Cubic(c1, c2, p) => {
                let (c1, c2, p) = (map(c1), map(c2), map(p));
                // a cubic's chord error with n pieces is at most 3/4 max(|second differences|) / n^2
                let d1 = ((at.0 - 2.0 * c1.0 + c2.0).powi(2) + (at.1 - 2.0 * c1.1 + c2.1).powi(2)).sqrt();
                let d2 = ((c1.0 - 2.0 * c2.0 + p.0).powi(2) + (c1.1 - 2.0 * c2.1 + p.1).powi(2)).sqrt();
                let n = ((0.75 * d1.max(d2) / TOLERANCE).sqrt().ceil() as usize).clamp(1, 256);
                let mut prev = at;
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    let (a, b, cc, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    let q = (a * at.0 + b * c1.0 + cc * c2.0 + d * p.0, a * at.1 + b * c1.1 + cc * c2.1 + d * p.1);
                    line(prev.0, prev.1, q.0, q.1);
                    prev = q;
                }
                at = p;
            }
            Segment::Close => {
                if open && at != start {
                    line(at.0, at.1, start.0, start.1);
                }
                at = start;
                open = false;
            }
        }
    }
    if open && at != start {
        line(at.0, at.1, start.0, start.1);
    }
}

/// Renders an outline at `scale` pixels per font unit, shifted right by `dx` and up by `dy`
/// pixels (sub-pixel placement, 0..1). The bitmap is just big enough for the glyph.
pub fn render(outline: &Outline, scale: f32, dx: f32, dy: f32) -> Bitmap {
    if outline.segments.is_empty() || !(scale.is_finite() && scale > 0.0) {
        return Bitmap::default();
    }
    let (left, top, w, h) = frame(outline, scale, dx, dy);
    if w <= 0.0 || h <= 0.0 || beyond(w, h) {
        return Bitmap::default();
    }
    let mut canvas = Canvas::new(w as usize, h as usize);
    flatten(outline, |p| (p.x * scale + dx - left, top - (p.y * scale + dy)),
            |a, b, c, d| canvas.line(a, b, c, d));
    Bitmap { width: w as u32, height: h as u32, left: left as i32, top: top as i32, data: canvas.coverage() }
}

/// The bitmap's left and top edge, width and height, in whole pixels.
fn frame(outline: &Outline, scale: f32, dx: f32, dy: f32) -> (f32, f32, f32, f32) {
    let [x0, y0, x1, y1] = outline.bounds;
    let (left, top) = ((x0 * scale + dx).floor(), (y1 * scale + dy).ceil());
    (left, top, (x1 * scale + dx).ceil() - left, top - (y0 * scale + dy).floor())
}

fn beyond(w: f32, h: f32) -> bool {
    !(w.is_finite() && h.is_finite()) || w > MAX_SIDE || h > MAX_SIDE
}

/// Whether `render` gives an empty bitmap because the glyph is larger than it draws. A blank or flat
/// glyph is empty too, and isn't too large.
pub fn too_large(outline: &Outline, scale: f32, dx: f32, dy: f32) -> bool {
    let (_, _, w, h) = frame(outline, scale, dx, dy);
    !outline.segments.is_empty() && beyond(w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_glyph_is_empty_and_not_too_large() {
        let flat = poly(&[(0.0, 0.0), (100.0, 0.0)]);
        assert!(render(&flat, 1.0, 0.0, 0.0).data.is_empty() && !too_large(&flat, 1.0, 0.0, 0.0));
        let square = poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);
        assert!(!render(&square, 1.0, 0.0, 0.0).data.is_empty() && !too_large(&square, 1.0, 0.0, 0.0));
        assert!(render(&square, 100.0, 0.0, 0.0).data.is_empty() && too_large(&square, 100.0, 0.0, 0.0));
        assert!(!too_large(&Outline::default(), 1e9, 0.0, 0.0));
    }

    fn poly(points: &[(f32, f32)]) -> Outline {
        let mut o = Outline::default();
        let p = |q: &(f32, f32)| Point { x: q.0, y: q.1 };
        o.segments.push(Segment::Move(p(&points[0])));
        for q in &points[1..] {
            o.segments.push(Segment::Line(p(q)));
        }
        o.segments.push(Segment::Close);
        let xs = points.iter().map(|q| q.0);
        let ys = points.iter().map(|q| q.1);
        o.bounds = [xs.clone().fold(f32::MAX, f32::min), ys.clone().fold(f32::MAX, f32::min),
                    xs.fold(f32::MIN, f32::max), ys.fold(f32::MIN, f32::max)];
        o
    }

    fn total(b: &Bitmap) -> f32 {
        b.data.iter().map(|&v| v as f32 / 255.0).sum()
    }

    #[test]
    fn a_pixel_aligned_square_is_solid_with_hard_edges() {
        let b = render(&poly(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]), 1.0, 0.0, 0.0);
        assert_eq!((b.width, b.height, b.left, b.top), (4, 4, 0, 4));
        assert!(b.data.iter().all(|&v| v == 255), "{:?}", b.data);
    }

    #[test]
    fn half_a_pixel_off_gives_half_covered_edges() {
        let b = render(&poly(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]), 1.0, 0.5, 0.0);
        assert_eq!(b.width, 5);
        for row in b.data.chunks(5) {
            assert_eq!(row, &[128, 255, 255, 255, 128]);
        }
    }

    #[test]
    fn a_triangle_covers_its_area_and_winding_does_not_matter() {
        let cw = poly(&[(0.3, 0.2), (9.1, 1.7), (4.4, 8.9)]);
        let ccw = poly(&[(0.3, 0.2), (4.4, 8.9), (9.1, 1.7)]);
        let area: f32 = 0.5 * ((9.1f32 - 0.3) * (8.9 - 0.2) - (4.4 - 0.3) * (1.7 - 0.2)).abs();
        for o in [cw, ccw] {
            let b = render(&o, 1.0, 0.0, 0.0);
            assert!((total(&b) - area).abs() < 0.05, "{} vs {area}", total(&b));
        }
    }

    #[test]
    fn a_hole_winding_the_other_way_is_empty() {
        let mut o = poly(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        let hole = poly(&[(3.0, 3.0), (3.0, 7.0), (7.0, 7.0), (7.0, 3.0)]);
        o.segments.extend(hole.segments);
        let b = render(&o, 1.0, 0.0, 0.0);
        assert!((total(&b) - 84.0).abs() < 0.01);
        assert_eq!(b.data[5 * 10 + 5], 0); // the middle of the hole
    }

    #[test]
    fn a_circle_from_quadratics_has_the_area_of_a_circle() {
        // 8 quadratic arcs approximate a circle of radius 20 to well under 0.1 %
        let r = 20.0f32;
        let mut o = Outline::default();
        let k = r / (std::f32::consts::PI / 8.0).cos();
        let at = |a: f32, rr: f32| Point { x: 25.0 + rr * a.cos(), y: 25.0 + rr * a.sin() };
        o.segments.push(Segment::Move(at(0.0, r)));
        for i in 0..8 {
            let a0 = i as f32 * std::f32::consts::FRAC_PI_4;
            o.segments.push(Segment::Quad(at(a0 + std::f32::consts::PI / 8.0, k), at(a0 + std::f32::consts::FRAC_PI_4, r)));
        }
        o.segments.push(Segment::Close);
        o.bounds = [5.0 - 2.0, 5.0 - 2.0, 45.0 + 2.0, 45.0 + 2.0];
        let b = render(&o, 1.0, 0.0, 0.0);
        let want = std::f32::consts::PI * r * r;
        assert!((total(&b) / want - 1.0).abs() < 0.01, "{} vs {want}", total(&b));
    }

    #[test]
    fn damaged_input_gives_an_empty_bitmap_not_a_panic() {
        let mut o = poly(&[(0.0, 0.0), (1e30, 0.0), (0.0, 1e30)]);
        assert_eq!(render(&o, 1.0, 0.0, 0.0), Bitmap::default());
        o.bounds = [f32::NAN; 4];
        assert_eq!(render(&o, 1.0, 0.0, 0.0), Bitmap::default());
        assert_eq!(render(&poly(&[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]), -1.0, 0.0, 0.0), Bitmap::default());
    }
}
