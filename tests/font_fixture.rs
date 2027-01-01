//! A small font assembled by hand, byte by byte, from the OpenType specification, and what the
//! library must read from it. Also the damaged-input loop: thousands of mutated copies of the
//! fixture (and of an installed font, when there is one) must give errors or values, never a
//! panic or a hang.

use std::time::Instant;

use typeport::font::Font;
use typeport::shape::{shape, KERN, LIGATURES};
use typeport::system;

fn be16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn be32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn words(list: &[u16]) -> Vec<u8> {
    let mut v = Vec::new();
    for &x in list {
        be16(&mut v, x);
    }
    v
}

fn head() -> Vec<u8> {
    let mut t = vec![0u8; 54];
    t[18..20].copy_from_slice(&1000u16.to_be_bytes()); // unitsPerEm
    t[36..38].copy_from_slice(&(-50i16).to_be_bytes()); // xMin
    t[38..40].copy_from_slice(&(-200i16).to_be_bytes()); // yMin
    t[40..42].copy_from_slice(&900i16.to_be_bytes()); // xMax
    t[42..44].copy_from_slice(&800i16.to_be_bytes()); // yMax
    t
}

fn hhea(h_metrics: u16) -> Vec<u8> {
    let mut t = vec![0u8; 36];
    t[4..6].copy_from_slice(&800i16.to_be_bytes());
    t[6..8].copy_from_slice(&(-200i16).to_be_bytes());
    t[8..10].copy_from_slice(&90i16.to_be_bytes());
    t[34..36].copy_from_slice(&h_metrics.to_be_bytes());
    t
}

fn os2() -> Vec<u8> {
    let mut t = vec![0u8; 96];
    let mut put = |off: usize, v: u16| t[off..off + 2].copy_from_slice(&v.to_be_bytes());
    put(0, 2); // version
    put(2, 480); // xAvgCharWidth
    put(4, 400); // usWeightClass
    put(6, 5); // usWidthClass
    put(26, 50); // yStrikeoutSize
    put(28, 260); // yStrikeoutPosition
    put(62, 0x40); // fsSelection: regular
    put(68, 750); // sTypoAscender
    put(70, (-250i16) as u16); // sTypoDescender
    put(72, 100); // sTypoLineGap
    put(74, 820); // usWinAscent
    put(76, 210); // usWinDescent
    put(86, 500); // sxHeight
    put(88, 700); // sCapHeight
    t
}

/// Format 4: 'A'..'C' -> glyphs 1..3 by delta, 'f'..'i' through the glyph id array (f 4, i 5).
fn cmap() -> Vec<u8> {
    let mut sub = words(&[4, 0, 0, 6, 4, 1, 2]); // format, length (set below), language, segCountX2, search fields
    sub.extend(words(&[0x43, 0x69, 0xFFFF])); // endCode
    sub.extend(words(&[0])); // reservedPad
    sub.extend(words(&[0x41, 0x66, 0xFFFF])); // startCode
    sub.extend(words(&[(1i32 - 0x41) as u16, 0, 1])); // idDelta
    sub.extend(words(&[0, 4, 0])); // idRangeOffset: segment 1 reaches the array 4 bytes on
    sub.extend(words(&[4, 0, 0, 5])); // glyphIdArray for f, g, h, i
    let len = sub.len() as u16;
    sub[2..4].copy_from_slice(&len.to_be_bytes());
    let mut t = words(&[0, 1, 3, 1]); // version, one record: platform 3, encoding 1
    be32(&mut t, 12);
    t.extend(sub);
    t
}

/// One horizontal format 0 subtable: A B -50.
fn kern() -> Vec<u8> {
    let mut t = words(&[0, 1, 0, 20, 1, 1, 6, 0, 0]);
    t.extend(words(&[1, 2, (-50i16) as u16]));
    t
}

fn layout_table(feature: &[u8; 4], lookup_type: u16, subtable: Vec<u8>) -> Vec<u8> {
    let mut t = words(&[1, 0, 10, 30, 44]); // version 1.0, script, feature and lookup list offsets
    // ScriptList at 10: one script 'latn' -> Script at +8; default LangSys at +4 of the script.
    t.extend(words(&[1]));
    t.extend_from_slice(b"latn");
    t.extend(words(&[8]));
    t.extend(words(&[4, 0])); // Script: defaultLangSys offset, no other language systems
    t.extend(words(&[0, 0xFFFF, 1, 0])); // LangSys: no required feature, one feature: 0
    assert_eq!(t.len(), 30);
    // FeatureList at 30: one feature -> Feature at +8.
    t.extend(words(&[1]));
    t.extend_from_slice(feature);
    t.extend(words(&[8]));
    t.extend(words(&[0, 1, 0])); // Feature: no params, one lookup: 0
    assert_eq!(t.len(), 44);
    // LookupList at 44: one lookup at +4, one subtable at +8 of the lookup.
    t.extend(words(&[1, 4]));
    t.extend(words(&[lookup_type, 0, 1, 8]));
    t.extend(subtable);
    t
}

/// GPOS pair adjustment, format 1: A C -80 on the first glyph's advance.
fn gpos() -> Vec<u8> {
    let mut sub = words(&[1, 12, 4, 0, 1, 18]); // format, coverage offset, value formats, one pair set
    sub.extend(words(&[1, 1, 1])); // Coverage format 1: glyph 1
    sub.extend(words(&[1, 3, (-80i16) as u16])); // PairSet: second glyph 3, xAdvance -80
    layout_table(b"kern", 2, sub)
}

/// GSUB ligature: f i -> glyph 2.
fn gsub() -> Vec<u8> {
    let mut sub = words(&[1, 8, 1, 14]); // format, coverage offset, one ligature set
    sub.extend(words(&[1, 1, 4])); // Coverage format 1: glyph 4
    sub.extend(words(&[1, 4])); // LigatureSet: one ligature at +4
    sub.extend(words(&[2, 2, 5])); // Ligature: glyph 2 from two components, the second is glyph 5
    layout_table(b"liga", 4, sub)
}

fn name() -> Vec<u8> {
    let strings: [(u16, &str); 2] = [(1, "Fixture Sans"), (2, "Regular")];
    let mut records = Vec::new();
    let mut storage = Vec::new();
    for (id, s) in strings {
        let raw: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        records.extend(words(&[3, 1, 0x409, id, raw.len() as u16, storage.len() as u16]));
        storage.extend(raw);
    }
    let mut t = words(&[0, 2, 6 + 24]);
    t.extend(records);
    t.extend(storage);
    t
}

fn post() -> Vec<u8> {
    let mut t = vec![0u8; 32];
    t[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
    t[8..10].copy_from_slice(&(-100i16).to_be_bytes());
    t[10..12].copy_from_slice(&50i16.to_be_bytes());
    t
}

fn assemble(tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut sorted: Vec<&(&[u8; 4], Vec<u8>)> = tables.iter().collect();
    sorted.sort_by_key(|t| t.0);
    let mut out = Vec::new();
    be32(&mut out, 0x0001_0000);
    be16(&mut out, sorted.len() as u16);
    out.extend(words(&[0, 0, 0]));
    let mut offset = 12 + 16 * sorted.len();
    let mut body = Vec::new();
    for (tag, data) in sorted {
        out.extend_from_slice(*tag);
        be32(&mut out, 0);
        be32(&mut out, offset as u32);
        be32(&mut out, data.len() as u32);
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset = 12 + 16 * tables.len() + body.len();
    }
    out.extend(body);
    out
}

fn fixture(with_layout: bool) -> Vec<u8> {
    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"head", head()),
        (b"hhea", hhea(5)),
        (b"maxp", words(&[0, 0x5000, 6])),
        // Five full records (advance, side bearing), then one glyph that shares the last advance.
        (b"hmtx", words(&[500, 0, 600, 10, 700, 20, 300, 30, 250, 40, 50])),
        (b"cmap", cmap()),
        (b"kern", kern()),
        (b"name", name()),
        (b"OS/2", os2()),
        (b"post", post()),
    ];
    if with_layout {
        tables.push((b"GPOS", gpos()));
        tables.push((b"GSUB", gsub()));
    }
    assemble(&tables)
}

fn cps(s: &str) -> Vec<u32> {
    s.chars().map(|c| c as u32).collect()
}

#[test]
fn metrics_and_names() {
    let f = Font::from_bytes(fixture(true), 0).unwrap();
    let m = f.metrics;
    assert_eq!((m.units_per_em, m.num_glyphs), (1000, 6));
    assert_eq!((m.ascender, m.descender, m.line_gap), (800, -200, 90));
    assert_eq!((m.typo_ascender, m.typo_descender, m.typo_line_gap), (750, -250, 100));
    assert_eq!((m.win_ascent, m.win_descent), (820, 210));
    assert_eq!((m.x_height, m.cap_height, m.weight, m.width), (500, 700, 400, 5));
    assert_eq!((m.underline_position, m.underline_thickness), (-100, 50));
    assert_eq!((m.strikeout_position, m.strikeout_size), (260, 50));
    assert_eq!((m.x_min, m.y_min, m.x_max, m.y_max), (-50, -200, 900, 800));
    assert_eq!((m.has_os2, m.outlines, m.symbol), (1, 0, 0));
    assert_eq!(f.names.family, "Fixture Sans");
    assert_eq!(f.names.subfamily, "Regular");
}

#[test]
fn character_map_and_advances() {
    let f = Font::from_bytes(fixture(true), 0).unwrap();
    let glyphs: Vec<u16> = cps("ABCfgiZ").iter().map(|&c| f.glyph(c)).collect();
    assert_eq!(glyphs, vec![1, 2, 3, 4, 0, 5, 0]);
    assert_eq!(f.glyph(0x1F600), 0);
    let advances: Vec<i32> = (0..7).map(|g| f.advance(g)).collect();
    assert_eq!(advances, vec![500, 600, 700, 300, 250, 250, 250]);
}

#[test]
fn kerning_from_gpos_wins_over_the_kern_table() {
    let f = Font::from_bytes(fixture(true), 0).unwrap();
    let plain: Vec<i32> = shape(&f, &cps("ACAB"), 0).iter().map(|g| g.advance).collect();
    assert_eq!(plain, vec![600, 300, 600, 700]);
    let kerned: Vec<i32> = shape(&f, &cps("ACAB"), KERN).iter().map(|g| g.advance).collect();
    assert_eq!(kerned, vec![520, 300, 600, 700]); // A C -80 from GPOS; A B is only in the kern table
}

#[test]
fn kerning_from_the_kern_table() {
    let f = Font::from_bytes(fixture(false), 0).unwrap();
    assert_eq!(f.kern_pair(1, 2), -50);
    assert_eq!(f.kern_pair(2, 1), 0);
    let kerned: Vec<i32> = shape(&f, &cps("ACAB"), KERN).iter().map(|g| g.advance).collect();
    assert_eq!(kerned, vec![600, 300, 550, 700]);
}

#[test]
fn ligatures() {
    let f = Font::from_bytes(fixture(true), 0).unwrap();
    let shaped = shape(&f, &cps("AfiB"), LIGATURES);
    let ids: Vec<u16> = shaped.iter().map(|g| g.id).collect();
    let clusters: Vec<u32> = shaped.iter().map(|g| g.cluster).collect();
    assert_eq!(ids, vec![1, 2, 2]);
    assert_eq!(clusters, vec![0, 1, 3]);
    assert_eq!(shape(&f, &cps("AfiB"), 0).len(), 4);
    // A font without GSUB leaves the text alone.
    assert_eq!(shape(&Font::from_bytes(fixture(false), 0).unwrap(), &cps("fi"), LIGATURES).len(), 2);
}

#[test]
fn not_a_font() {
    assert!(Font::from_bytes(Vec::new(), 0).is_err());
    assert!(Font::from_bytes(b"this is not a font file at all".to_vec(), 0).is_err());
    assert!(Font::from_bytes(fixture(true), 1).is_err());
    let mut cut = fixture(true);
    cut.truncate(100);
    assert!(Font::from_bytes(cut, 0).is_err());
}

#[test]
fn finding_a_face_by_name_and_style() {
    let face = |family: &str, bold, italic, weight| system::Face {
        path: format!("{family}-{weight}-{italic}.ttf").into(),
        index: 0,
        families: vec![family.to_lowercase()],
        typographic: Vec::new(),
        full: Vec::new(),
        weight,
        width: 5,
        bold,
        italic,
        truetype: true,
    };
    let faces = vec![
        face("Fixture Sans", false, false, 400),
        face("Fixture Sans", true, false, 700),
        face("Fixture Sans", false, true, 400),
        face("Other", false, false, 400),
    ];
    let found = system::find_in(&faces, "FIXTURE sans", true, false).unwrap();
    assert!(found.path.to_string_lossy().contains("700") && !found.missing_bold);
    let found = system::find_in(&faces, "Fixture Sans", true, true).unwrap();
    assert!(found.missing_bold && !found.missing_italic); // no bold italic: the italic face, bold missing
    let found = system::find_in(&faces, "Other", true, true).unwrap();
    assert!(found.missing_bold && found.missing_italic);
    assert!(system::find_in(&faces, "Nowhere", false, false).is_none());
}

/// Everything the library does with a font, on data that may be damaged.
fn exercise(data: Vec<u8>) -> bool {
    let Ok(f) = Font::from_bytes(data, 0) else { return false };
    let text: Vec<u32> = (0x20..0x180).chain([0x2019, 0x4E00, 0xF0B7, 0x1F600]).collect();
    let mut sum = 0i64;
    for flags in [0, KERN, LIGATURES, KERN | LIGATURES] {
        for g in shape(&f, &text, flags) {
            sum += g.advance as i64 + g.id as i64;
        }
    }
    // outlines and their bitmaps, for the glyphs of a short text
    for &cp in &text[..80] {
        if let Ok(o) = f.outline(f.glyph(cp)) {
            let b = typeport::raster::render(&o, 32.0 / f.metrics.units_per_em.max(1) as f32, 0.25, 0.0);
            sum += b.data.len() as i64 + o.segments.len() as i64;
        }
    }
    std::hint::black_box(sum);
    true
}

/// A small generator (xorshift), so that the loop needs no crate and repeats exactly.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn mutate(seed: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut data = seed.to_vec();
    match rng.next() % 4 {
        0 => data.truncate((rng.next() % (data.len() as u64 + 1)) as usize),
        1 => {
            // overwrite a 16-bit value with an extreme
            let at = (rng.next() % data.len() as u64) as usize & !1;
            let v = [0u16, 1, 0x7FFF, 0x8000, 0xFFFF, 0xFFFE][(rng.next() % 6) as usize];
            if at + 2 <= data.len() {
                data[at..at + 2].copy_from_slice(&v.to_be_bytes());
            }
        }
        _ => {
            for _ in 0..1 + rng.next() % 8 {
                let at = (rng.next() % data.len() as u64) as usize;
                data[at] = rng.next() as u8;
            }
        }
    }
    data
}

#[test]
fn damaged_fonts_never_panic() {
    let mut seeds = vec![fixture(true), fixture(false)];
    // An installed font, cut to its first 300 KB so that the directory and most tables are hit
    // often; without one the loop runs on the fixtures alone.
    let installed = system::find("Arial", false, false).and_then(|f| std::fs::read(f.path).ok());
    let with_installed = installed.is_some();
    if let Some(data) = installed {
        seeds.push(data);
    }
    // and an installed CFF font (PostScript outlines), so the charstring interpreter sees damage
    let cff = std::fs::read("C:/Windows/Fonts/MiriamLibre-Regular.otf").ok();
    let with_cff = cff.is_some();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut cases, mut opened, mut slowest) = (0, 0, 0u128);
    let per_seed = if with_installed { vec![2500, 1500, 500, 1500] } else { vec![2500, 1500, 1500] };
    if let Some(data) = cff {
        seeds.push(data);
    }
    for (seed, &count) in seeds.iter().zip(&per_seed) {
        for _ in 0..count {
            let data = mutate(seed, &mut rng);
            let start = Instant::now();
            opened += exercise(data) as u32;
            slowest = slowest.max(start.elapsed().as_millis());
            cases += 1;
        }
    }
    println!("damaged fonts: {cases} cases, {opened} still opened, slowest {slowest} ms, installed font used: {with_installed}, CFF font used: {with_cff}");
    assert!(slowest < 2000, "a damaged font took {slowest} ms");
    assert!(cases >= 4000);
}

#[test]
fn an_installed_font_when_there_is_one() {
    let Some(found) = system::find("Arial", false, false) else {
        println!("installed font: NOT RUN (no Arial on this computer)");
        return;
    };
    let f = Font::open(&found.path, found.index).unwrap();
    // Arial's design: 2048 units per em, and the digits share one advance.
    assert_eq!(f.metrics.units_per_em, 2048);
    let digits: Vec<i32> = shape(&f, &cps("0123456789"), 0).iter().map(|g| g.advance).collect();
    assert!(digits.iter().all(|&a| a == digits[0] && a > 0));
    assert!(f.glyph('A' as u32) != 0 && f.glyph(0x10FFFF) == 0);
}

#[test]
fn an_installed_fonts_outlines_render_with_their_true_area() {
    let Some(found) = system::find("Arial", false, false) else {
        println!("no Arial installed: outline test not run");
        return;
    };
    let f = Font::open(&found.path, found.index).unwrap();
    // "o" is two contours (outside and the counter), "i" two (stem and dot), "é" a composite
    let contours = |cp: u32| f.outline(f.glyph(cp)).unwrap().segments.iter()
        .filter(|s| matches!(s, typeport::outline::Segment::Move(_))).count();
    assert_eq!((contours('o' as u32), contours('i' as u32), contours(' ' as u32)), (2, 2, 0));
    assert!(contours(0xE9) >= 2, "é has the e and the accent");
    // the bitmap's coverage equals the area the flattened outline encloses (shoelace), to 0.5 %
    for cp in ['O', 'g', '&', 'B'] {
        let o = f.outline(f.glyph(cp as u32)).unwrap();
        let scale = 64.0 / f.metrics.units_per_em as f32;
        let b = typeport::raster::render(&o, scale, 0.3, 0.0);
        let covered: f64 = b.data.iter().map(|&v| v as f64 / 255.0).sum();
        let mut area = 0.0f64;
        typeport::raster::flatten(&o, |p| (p.x * scale, p.y * scale), |x0, y0, x1, y1| {
            area += (x0 as f64) * (y1 as f64) - (x1 as f64) * (y0 as f64);
        });
        let area = (area / 2.0).abs();
        assert!((covered / area - 1.0).abs() < 0.005, "{cp}: covered {covered:.1} vs area {area:.1}");
    }
}

#[test]
fn an_installed_cff_fonts_outlines_render_with_their_true_area() {
    let Ok(f) = Font::open(std::path::Path::new("C:/Windows/Fonts/MiriamLibre-Regular.otf"), 0) else {
        println!("no CFF font installed: CFF outline test not run");
        return;
    };
    assert!(f.table(typeport::font::tag(b"glyf")).is_none(), "the test font must have CFF outlines");
    let moves = |cp: u32| f.outline(f.glyph(cp)).unwrap().segments.iter()
        .filter(|s| matches!(s, typeport::outline::Segment::Move(_))).count();
    assert_eq!((moves('o' as u32), moves('l' as u32), moves(' ' as u32)), (2, 1, 0));
    for cp in ['O', 'g', '&', 'B', '@'] {
        let o = f.outline(f.glyph(cp as u32)).unwrap();
        assert!(o.segments.iter().any(|s| matches!(s, typeport::outline::Segment::Cubic(..))));
        let scale = 64.0 / f.metrics.units_per_em as f32;
        let b = typeport::raster::render(&o, scale, 0.3, 0.0);
        let covered: f64 = b.data.iter().map(|&v| v as f64 / 255.0).sum();
        let mut area = 0.0f64;
        typeport::raster::flatten(&o, |p| (p.x * scale, p.y * scale), |x0, y0, x1, y1| {
            area += (x0 as f64) * (y1 as f64) - (x1 as f64) * (y0 as f64);
        });
        let area = (area / 2.0).abs();
        assert!((covered / area - 1.0).abs() < 0.005, "{cp}: covered {covered:.1} vs area {area:.1}");
    }
}

#[test]
fn fallback_finds_a_font_for_each_script() {
    if system::find("Segoe UI", false, false).is_none() {
        println!("no Segoe UI: fallback test not run (not Windows?)");
        return;
    }
    let family_of = |cp: u32| {
        let found = system::fallback(cp, false, false, system::FALLBACK_FAMILIES)?;
        let f = Font::open(&found.path, found.index).ok()?;
        assert_ne!(f.glyph(cp), 0, "the font found must have the character");
        Some(f.names.family.clone())
    };
    assert_eq!(family_of('A' as u32).as_deref(), Some("Segoe UI"));
    let cjk = family_of(0x4E2D).expect("a CJK font for U+4E2D");
    assert!(cjk.contains("YaHei") || cjk.contains("JhengHei") || cjk.contains("Gothic"), "{cjk}");
    // Segoe UI Symbol has black-and-white emoji and comes first: colour (COLR) layers are not drawn
    let emoji = family_of(0x1F600).expect("a font for U+1F600");
    assert!(emoji.contains("Symbol") || emoji.contains("Emoji"), "{emoji}");
    assert!(family_of(0x0939).is_some(), "a Devanagari font for U+0939");
    assert_eq!(family_of(0x10FFFD), None, "a private-use plane character has no font");
}
