//! Effects on coverage bitmaps for drawing text over pictures: a grown copy (the soft dark edge
//! around subtitle letters, or a border) and a Gaussian blur (a soft shadow or glow).
//!
//! Both take a bitmap and give a bigger one, with `left`/`top` moved so that it stays in place.

use crate::raster::Bitmap;

/// A bitmap may not grow past this many pixels on a side.
const MAX_SIDE: usize = 8192;

fn padded(b: &Bitmap, pad: usize) -> Option<(usize, usize)> {
    let (w, h) = (b.width as usize + 2 * pad, b.height as usize + 2 * pad);
    (b.width > 0 && w <= MAX_SIDE && h <= MAX_SIDE).then_some((w, h))
}

/// One row of a grow shape: its dy, the half-width of its run of weight-1 taps (or which window maximum it
/// uses), and its other taps (dx, weight).
type ShapeRow = (i32, Option<usize>, Vec<(i32, f32)>);

/// Grows the covered area by `radius` pixels in every direction (a rounded, anti-aliased
/// Minkowski sum with a disk): each output pixel is the strongest input pixel within reach,
/// weighted by how much of that pixel the disk's edge covers. The shape of an outline stroked
/// on its outside, for radii of a few pixels.
///
/// Worked out a whole output row at a time: each disk row's run of weight-1 taps is a sliding-window maximum
/// (van Herk / Gil-Werman, once per input row), its other taps are passes over a zero-padded row; the compiler
/// turns these into vector code. The bytes are those of the plain loop over every tap (maxima are order-free).
pub fn grow(b: &Bitmap, radius: f32) -> Bitmap {
    if !(radius.is_finite() && radius > 0.0) {
        return b.clone();
    }
    let reach = radius.ceil() as usize + 1;
    grow_with(b, reach, reach, |dx, dy| {
        let d = ((dx * dx + dy * dy) as f32).sqrt();
        // distances run between pixel centres; the shape's edge is half a pixel inside its edge pixel
        (radius + 1.0 - d).clamp(0.0, 1.0)
    })
}

/// Grows the covered area by `rx` pixels sideways and `ry` up and down (an ellipse; an ASS border with \\xbord
/// and \\ybord apart). Each offset's weight is that of `grow` with the radius the ellipse has in its direction;
/// equal radii are exactly `grow`.
pub fn grow_xy(b: &Bitmap, rx: f32, ry: f32) -> Bitmap {
    let ok = |v: f32| v.is_finite() && v >= 0.0;
    if !(ok(rx) && ok(ry)) || (rx <= 0.0 && ry <= 0.0) {
        return b.clone();
    }
    if rx == ry {
        return grow(b, rx);
    }
    let (ex, ey) = (rx.max(1e-3), ry.max(1e-3));
    grow_with(b, rx.ceil() as usize + 1, ry.ceil() as usize + 1, |dx, dy| {
        let d = ((dx * dx + dy * dy) as f32).sqrt();
        if d == 0.0 {
            return 1.0;
        }
        let (c, s) = (dx as f32 / d, dy as f32 / d);
        let radius = 1.0 / ((c / ex).powi(2) + (s / ey).powi(2)).sqrt();
        (radius + 1.0 - d).clamp(0.0, 1.0)
    })
}

/// The maximum over offsets within (`rx`, `ry`) pixels of each input pixel times `weight(dx, dy)`, which must
/// be 1 on a run of offsets centred on dx = 0 in each row (any convex shape around the pixel).
fn grow_with(b: &Bitmap, reach_x: usize, reach_y: usize, weight: impl Fn(i32, i32) -> f32) -> Bitmap {
    let (w, h) = (b.width as usize + 2 * reach_x, b.height as usize + 2 * reach_y);
    if b.width == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Bitmap::default();
    }
    let (r, ry) = (reach_x as i32, reach_y as i32);
    let reach = reach_x;
    // the shape by row: (dy, the half-width of its run of weight-1 taps if any, its other taps (dx, weight))
    let mut rows: Vec<ShapeRow> = Vec::new();
    for dy in -ry..=ry {
        let mut core = None;
        let mut edge = Vec::new();
        for dx in -r..=r {
            let wgt = weight(dx, dy);
            if wgt >= 1.0 {
                core = Some(core.unwrap_or(0).max(dx.unsigned_abs() as usize));
            } else if wgt > 0.0 {
                edge.push((dx, wgt));
            }
        }
        if core.is_some() || !edge.is_empty() {
            rows.push((dy, core, edge));
        }
    }
    let (bw, bh) = (b.width as usize, b.height as usize);
    // for each core half-width c: every input row's maximum over x-c..=x+c, at x = -r..bw+r (index x + r)
    let span = bw + 2 * reach;
    let mut cores: Vec<usize> = rows.iter().filter_map(|r| r.1).collect();
    cores.sort_unstable();
    cores.dedup();
    let wide: Vec<Vec<u8>> = cores.iter().map(|&c| {
        let k = 2 * c + 1;
        let mut out = vec![0u8; span * bh];
        // the row padded with zeros so that position x - c of the window starts at index x + r
        let mut row = vec![0u8; span + 2 * c + k];
        let (mut pre, mut suf) = (vec![0u8; row.len()], vec![0u8; row.len()]);
        for y in 0..bh {
            row.fill(0);
            row[reach + c..reach + c + bw].copy_from_slice(&b.data[y * bw..(y + 1) * bw]);
            // block-wise running maxima from the left and from the right (blocks of k)
            for i in 0..row.len() {
                pre[i] = if i % k == 0 { row[i] } else { pre[i - 1].max(row[i]) };
            }
            for i in (0..row.len()).rev() {
                suf[i] = if i % k == k - 1 || i + 1 == row.len() { row[i] } else { suf[i + 1].max(row[i]) };
            }
            for (x, o) in out[y * span..(y + 1) * span].iter_mut().enumerate() {
                // window row[x..x + k]
                *o = suf[x].max(pre[x + k - 1]);
            }
        }
        out
    }).collect();
    let core_of = |c: usize| cores.iter().position(|&v| v == c).unwrap();
    let rows: Vec<ShapeRow> = rows.into_iter().map(|(dy, c, e)| (dy, c.map(core_of), e)).collect();
    // each input row padded with 2 * reach zeros on both sides: output x's tap dx is at x - r + dx + 2 * reach
    let pw = bw + 4 * reach;
    let mut padded_rows = vec![0u8; pw * bh];
    for y in 0..bh {
        padded_rows[y * pw + 2 * reach..y * pw + 2 * reach + bw].copy_from_slice(&b.data[y * bw..(y + 1) * bw]);
    }
    let mut out = vec![0u8; w * h];
    let mut best = vec![0f32; w];
    for y in 0..h as i32 {
        let sy = y - ry;
        best.fill(0.0);
        let mut touched = false;
        for (dy, core, edge) in &rows {
            let iy = sy + dy;
            if iy < 0 || iy >= bh as i32 {
                continue;
            }
            touched = true;
            if let Some(ci) = core {
                // weight 1: the strongest pixel in the run is the strongest product
                let line = &wide[*ci][iy as usize * span..(iy as usize + 1) * span];
                for (bv, &v) in best.iter_mut().zip(line) {
                    *bv = bv.max(v as f32);
                }
            }
            let line = &padded_rows[iy as usize * pw..(iy as usize + 1) * pw];
            for &(dx, wgt) in edge {
                let off = (dx - r + 2 * reach as i32) as usize;
                for (bv, &v) in best.iter_mut().zip(&line[off..off + w]) {
                    *bv = bv.max(v as f32 * wgt);
                }
            }
        }
        if touched {
            for (o, &bv) in out[y as usize * w..(y as usize + 1) * w].iter_mut().zip(&best) {
                *o = (bv + 0.5) as u8;
            }
        }
    }
    Bitmap { width: w as u32, height: h as u32, left: b.left - r, top: b.top + ry, data: out }
}

/// A Gaussian blur with standard deviation `sigma` pixels (separable, kernel to 3 sigma). The
/// total coverage is kept, so a blurred shadow is as strong overall as the shape it comes from.
///
/// Each pass runs tap by tap over whole rows (the compiler turns these into vector code); every pixel still adds
/// its taps in the same order, and rows of nothing are skipped (adding 0 changes no sum), so the bytes are the
/// same as a pixel-by-pixel loop.
pub fn blur(b: &Bitmap, sigma: f32) -> Bitmap {
    if !(sigma.is_finite() && sigma > 0.0) {
        return b.clone();
    }
    let reach = (3.0 * sigma).ceil() as usize;
    let Some((w, h)) = padded(b, reach) else { return Bitmap::default() };
    let k: Vec<f32> = {
        let raw: Vec<f32> = (-(reach as i32)..=reach as i32)
            .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
        let s: f32 = raw.iter().sum();
        raw.into_iter().map(|v| v / s).collect()
    };
    let (bw, bh) = (b.width as usize, b.height as usize);
    // horizontal pass, into the padded rows that hold the input (the others stay 0)
    let mut tmp = vec![0f32; w * h];
    let mut src = vec![0f32; w + 2 * reach]; // one input row, padded by reach on both sides of the padded width
    let mut used = vec![false; h];
    for y in 0..bh {
        let row = &b.data[y * bw..(y + 1) * bw];
        if row.iter().all(|&v| v == 0) {
            continue;
        }
        used[y + reach] = true;
        src.fill(0.0);
        for (d, &v) in src[2 * reach..2 * reach + bw].iter_mut().zip(row) {
            *d = v as f32;
        }
        let acc = &mut tmp[(y + reach) * w..(y + reach + 1) * w];
        for (j, &kv) in k.iter().enumerate() {
            // output x takes input x + j - reach, which is src[x + j]
            for (a, &v) in acc.iter_mut().zip(&src[j..j + w]) {
                *a += v * kv;
            }
        }
    }
    // vertical pass
    let mut out = vec![0u8; w * h];
    let mut acc = vec![0f32; w];
    for y in 0..h {
        acc.fill(0.0);
        let mut any = false;
        for (j, &kv) in k.iter().enumerate() {
            let yi = y as i64 + j as i64 - reach as i64;
            if yi < 0 || yi as usize >= h || !used[yi as usize] {
                continue;
            }
            any = true;
            for (a, &v) in acc.iter_mut().zip(&tmp[yi as usize * w..(yi as usize + 1) * w]) {
                *a += v * kv;
            }
        }
        if any {
            for (o, &a) in out[y * w..(y + 1) * w].iter_mut().zip(&acc) {
                *o = (a + 0.5).min(255.0) as u8;
            }
        }
    }
    let r = reach as i32;
    Bitmap { width: w as u32, height: h as u32, left: b.left - r, top: b.top + r, data: out }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(side: u32) -> Bitmap {
        Bitmap { width: side, height: side, left: 0, top: side as i32, data: vec![255; (side * side) as usize] }
    }

    fn total(b: &Bitmap) -> f32 {
        b.data.iter().map(|&v| v as f32 / 255.0).sum()
    }

    #[test]
    fn growing_a_square_adds_its_rounded_border() {
        // a square grown by r covers s^2 + 4 s r + pi r^2
        for (s, r) in [(20u32, 2.0f32), (30, 3.5), (16, 1.0)] {
            let g = grow(&square(s), r);
            let want = (s * s) as f32 + 4.0 * s as f32 * r + std::f32::consts::PI * r * r;
            assert!((total(&g) / want - 1.0).abs() < 0.02, "s {s} r {r}: {} vs {want}", total(&g));
            // it stays where it was: the original square's top-left pixel is still full
            let reach = r.ceil() as i32 + 1;
            assert_eq!(g.left, -reach);
            assert_eq!(g.top, s as i32 + reach);
        }
    }

    #[test]
    fn blurring_keeps_the_total_and_spreads_like_a_gaussian() {
        let b = blur(&square(10), 2.0);
        assert!((total(&b) / 100.0 - 1.0).abs() < 0.01, "{}", total(&b));
        // the middle row rises smoothly from the edge to the centre, symmetric
        let w = b.width as usize;
        let mid = &b.data[(b.height as usize / 2) * w..(b.height as usize / 2 + 1) * w];
        assert!(mid.windows(2).take(w / 2 - 1).all(|p| p[1] >= p[0]), "{mid:?}");
        assert_eq!(mid[0], mid[w - 1]);
        assert!(mid[w / 2] > 200 && mid[0] < 5);
    }

    /// Grows the covered area by `radius` pixels in every direction (a rounded, anti-aliased
    /// Minkowski sum with a disk): each output pixel is the strongest input pixel within reach,
    /// weighted by how much of that pixel the disk's edge covers. The shape of an outline stroked
    /// on its outside, for radii of a few pixels.
    fn grow_reference(b: &Bitmap, radius: f32) -> Bitmap {
        if !(radius.is_finite() && radius > 0.0) {
            return b.clone();
        }
        let reach = radius.ceil() as usize + 1;
        let Some((w, h)) = padded(b, reach) else { return Bitmap::default() };
        // the disk's weights, one per offset within reach
        let r = reach as i32;
        let mut disk = Vec::new();
        for dy in -r..=r {
            for dx in -r..=r {
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                // distances run between pixel centres; the shape's edge is half a pixel inside its edge pixel
                let wgt = (radius + 1.0 - d).clamp(0.0, 1.0);
                if wgt > 0.0 {
                    disk.push((dx, dy, wgt));
                }
            }
        }
        let (bw, bh) = (b.width as i32, b.height as i32);
        let mut out = vec![0u8; w * h];
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let (sx, sy) = (x - r, y - r); // this pixel in the input's coordinates
                let mut best = 0.0f32;
                for &(dx, dy, wgt) in &disk {
                    let (ix, iy) = (sx + dx, sy + dy);
                    if ix >= 0 && iy >= 0 && ix < bw && iy < bh {
                        let v = b.data[(iy * bw + ix) as usize] as f32 * wgt;
                        if v > best {
                            best = v;
                        }
                    }
                }
                out[(y as usize) * w + x as usize] = (best + 0.5) as u8;
            }
        }
        Bitmap { width: w as u32, height: h as u32, left: b.left - r, top: b.top + r, data: out }
    }

    /// A Gaussian blur with standard deviation `sigma` pixels (separable, kernel to 3 sigma). The
    /// total coverage is kept, so a blurred shadow is as strong overall as the shape it comes from.
    fn blur_reference(b: &Bitmap, sigma: f32) -> Bitmap {
        if !(sigma.is_finite() && sigma > 0.0) {
            return b.clone();
        }
        let reach = (3.0 * sigma).ceil() as usize;
        let Some((w, h)) = padded(b, reach) else { return Bitmap::default() };
        let k: Vec<f32> = {
            let raw: Vec<f32> = (-(reach as i32)..=reach as i32)
                .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
            let s: f32 = raw.iter().sum();
            raw.into_iter().map(|v| v / s).collect()
        };
        let mut src = vec![0f32; w * h];
        for y in 0..b.height as usize {
            for x in 0..b.width as usize {
                src[(y + reach) * w + x + reach] = b.data[y * b.width as usize + x] as f32;
            }
        }
        let mut tmp = vec![0f32; w * h];
        for y in 0..h {
            let row = &src[y * w..(y + 1) * w];
            for x in 0..w {
                let mut s = 0.0;
                for (j, &kv) in k.iter().enumerate() {
                    let xi = x as i64 + j as i64 - reach as i64;
                    if xi >= 0 && (xi as usize) < w {
                        s += row[xi as usize] * kv;
                    }
                }
                tmp[y * w + x] = s;
            }
        }
        let mut out = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut s = 0.0;
                for (j, &kv) in k.iter().enumerate() {
                    let yi = y as i64 + j as i64 - reach as i64;
                    if yi >= 0 && (yi as usize) < h {
                        s += tmp[yi as usize * w + x] * kv;
                    }
                }
                out[y * w + x] = (s + 0.5).min(255.0) as u8;
            }
        }
        let r = reach as i32;
        Bitmap { width: w as u32, height: h as u32, left: b.left - r, top: b.top + r, data: out }
    }

    /// Random coverage: blobs of 255, soft edges and empty runs, like rasterised text.
    fn noise(w: u32, h: u32, seed: u64) -> Bitmap {
        let mut x = seed;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let data = (0..w * h).map(|_| match next() % 4 { 0 | 1 => 0, 2 => 255, _ => (next() % 256) as u8 }).collect();
        Bitmap { width: w, height: h, left: 3, top: 7, data }
    }

    #[test]
    fn the_fast_effects_give_the_same_bytes_as_the_plain_loops() {
        for seed in 1..40u64 {
            let b = noise(5 + (seed % 23) as u32, 3 + (seed % 17) as u32, seed);
            for r in [0.5f32, 1.0, 2.5, 3.0, 4.0] {
                assert_eq!(grow(&b, r), grow_reference(&b, r), "grow seed {seed} r {r}");
            }
            for s in [0.5f32, 1.0, 2.0, 6.0] {
                assert_eq!(blur(&b, s), blur_reference(&b, s), "blur seed {seed} sigma {s}");
            }
        }
    }

    #[test]
    fn an_ellipse_grows_each_way_by_its_own_radius() {
        let s = square(10);
        let g = grow_xy(&s, 6.0, 1.0);
        // reach 7 sideways, 2 up and down; full coverage 6 px out sideways, 1 px out up and down, nothing beyond
        assert_eq!((g.width, g.height, g.left, g.top), (24, 14, -7, 12));
        let at = |x: usize, y: usize| g.data[y * g.width as usize + x];
        let (mx, my) = (12, 7); // a middle pixel of the input, in the output
        assert_eq!(at(mx, 1), 255, "1 px above");
        assert_eq!(at(mx, 0), 0, "2 px above");
        assert_eq!(at(1, my), 255, "6 px left");
        assert_eq!(at(0, my), 0, "7 px left");
        // equal radii are grow itself; a zero radius one way grows only the other
        assert_eq!(grow_xy(&s, 2.5, 2.5), grow(&s, 2.5));
        let flat = grow_xy(&s, 3.0, 0.0);
        assert_eq!(flat.data[0..flat.width as usize].iter().max(), Some(&0));
    }

    #[test]
    fn nothing_and_nonsense_give_back_nothing_or_the_input() {
        assert_eq!(grow(&Bitmap::default(), 2.0), Bitmap::default());
        assert_eq!(blur(&Bitmap::default(), 2.0), Bitmap::default());
        let s = square(4);
        assert_eq!(grow(&s, f32::NAN), s);
        assert_eq!(blur(&s, -1.0), s);
    }
}
