//! The plain C interface of the library. Every function is safe to call with damaged fonts:
//! errors come back as negative numbers (see [`Error::code`]), and a panic inside the library,
//! should one ever happen, is caught and reported as -100.
//!
//! Text is passed as UTF-32 code points, paths and names as UTF-8 without a terminator.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

use crate::font::{face_count, Font, Metrics};
use crate::{linebreak, shape, system, Error};

const PANIC: i32 = -100;
const NULL: i32 = -101;

fn guard<F: FnOnce() -> i32>(f: F) -> i32 {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(PANIC)
}

unsafe fn text<'a>(p: *const u32, n: usize) -> &'a [u32] {
    if p.is_null() || n == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(p, n)
    }
}

unsafe fn utf8<'a>(p: *const u8, n: usize) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    std::str::from_utf8(std::slice::from_raw_parts(p, n)).ok()
}

/// Copies `s` into `buf` (as much as fits) and returns the full length in bytes.
unsafe fn put(s: &str, buf: *mut u8, cap: usize) -> i32 {
    if !buf.is_null() {
        let n = s.len().min(cap);
        std::ptr::copy_nonoverlapping(s.as_ptr(), buf, n);
    }
    s.len().min(i32::MAX as usize) as i32
}

fn finish(result: Result<Font, Error>, err: *mut i32) -> *mut Font {
    let (font, code) = match result {
        Ok(f) => (Box::into_raw(Box::new(f)), 0),
        Err(e) => (std::ptr::null_mut(), e.code()),
    };
    if !err.is_null() {
        unsafe { *err = code };
    }
    font
}

/// The version of the library: major * 10000 + minor * 100 + patch.
#[no_mangle]
pub extern "C" fn tp_version() -> u32 {
    1
}

/// Opens face `index` of a font file. Returns a handle for [`tp_font_close`], or null with the
/// error code in `err`.
///
/// # Safety
/// `path` must point to `path_len` bytes; `err` must be null or point to an `i32`.
#[no_mangle]
pub unsafe extern "C" fn tp_font_open(path: *const u8, path_len: usize, index: u32, err: *mut i32) -> *mut Font {
    let result = catch_unwind(AssertUnwindSafe(|| match utf8(path, path_len) {
        Some(p) => Font::open(&PathBuf::from(p), index),
        None => Err(Error::BadValue),
    }));
    finish(result.unwrap_or(Err(Error::BadValue)), err)
}

/// Opens face `index` of a font file held in memory (the bytes are copied).
///
/// # Safety
/// `data` must point to `len` bytes; `err` must be null or point to an `i32`.
#[no_mangle]
pub unsafe extern "C" fn tp_font_from_memory(data: *const u8, len: usize, index: u32, err: *mut i32) -> *mut Font {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if data.is_null() {
            return Err(Error::BadValue);
        }
        Font::from_bytes(std::slice::from_raw_parts(data, len).to_vec(), index)
    }));
    finish(result.unwrap_or(Err(Error::BadValue)), err)
}

/// Closes a font. Null is allowed.
///
/// # Safety
/// `font` must be null or a handle from this library that has not been closed.
#[no_mangle]
pub unsafe extern "C" fn tp_font_close(font: *mut Font) {
    if !font.is_null() {
        drop(Box::from_raw(font));
    }
}

/// The number of faces in a font file, or a negative error.
///
/// # Safety
/// `path` must point to `path_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn tp_face_count(path: *const u8, path_len: usize) -> i32 {
    guard(|| {
        let Some(p) = utf8(path, path_len) else { return Error::BadValue.code() };
        match system::faces_in(&PathBuf::from(p)) {
            Ok(faces) => faces.len() as i32,
            Err(_) => match std::fs::read(p) {
                Ok(data) => face_count(&data).map(|n| n as i32).unwrap_or_else(|e| e.code()),
                Err(_) => Error::Io.code(),
            },
        }
    })
}

/// Fills `out` with the font's metrics.
///
/// # Safety
/// `font` must be a live handle; `out` must point to a `Metrics`.
#[no_mangle]
pub unsafe extern "C" fn tp_font_metrics(font: *const Font, out: *mut Metrics) -> i32 {
    if font.is_null() || out.is_null() {
        return NULL;
    }
    *out = (*font).metrics;
    0
}

/// Writes one of the font's names into `buf` as UTF-8 and returns its full length in bytes.
/// `which`: 1 family, 2 subfamily, 4 full name, 6 PostScript name, 16 typographic family,
/// 17 typographic subfamily.
///
/// # Safety
/// `font` must be a live handle; `buf` must be null or point to `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn tp_font_name(font: *const Font, which: u32, buf: *mut u8, cap: usize) -> i32 {
    if font.is_null() {
        return NULL;
    }
    let names = &(*font).names;
    let s = match which {
        1 => &names.family,
        2 => &names.subfamily,
        4 => &names.full,
        6 => &names.postscript,
        16 => &names.typographic_family,
        17 => &names.typographic_subfamily,
        _ => return Error::BadValue.code(),
    };
    put(s, buf, cap)
}

/// The glyph of each code point (0 where the font has none).
///
/// # Safety
/// `font` must be a live handle; `cps` and `out` must each point to `n` items.
#[no_mangle]
pub unsafe extern "C" fn tp_font_glyphs(font: *const Font, cps: *const u32, n: usize, out: *mut u16) -> i32 {
    if font.is_null() || out.is_null() {
        return NULL;
    }
    guard(|| {
        let f = &*font;
        for (i, &cp) in text(cps, n).iter().enumerate() {
            *out.add(i) = f.glyph(cp);
        }
        n.min(i32::MAX as usize) as i32
    })
}

/// The glyph and the advance (font units, no kerning) of each code point: the fast way to
/// measure text that is set without kerning or ligatures.
///
/// # Safety
/// `font` must be a live handle; `cps`, `glyphs` and `advances` must each point to `n` items
/// (`glyphs` may be null).
#[no_mangle]
pub unsafe extern "C" fn tp_font_advances(font: *const Font, cps: *const u32, n: usize, glyphs: *mut u16, advances: *mut i32) -> i32 {
    if font.is_null() || advances.is_null() {
        return NULL;
    }
    guard(|| {
        let f = &*font;
        for (i, &cp) in text(cps, n).iter().enumerate() {
            let g = f.glyph(cp);
            if !glyphs.is_null() {
                *glyphs.add(i) = g;
            }
            *advances.add(i) = f.advance(g);
        }
        n.min(i32::MAX as usize) as i32
    })
}

/// Shapes text: glyph ids, advances (font units) and for each glyph the index of its first
/// character. `flags`: 1 kerning, 2 ligatures. Returns the number of glyphs, which is never
/// more than `n`; when `cap` is smaller nothing is written.
///
/// # Safety
/// `font` must be a live handle; `cps` must point to `n` items and each output to `cap` items.
#[no_mangle]
pub unsafe extern "C" fn tp_shape(
    font: *const Font,
    cps: *const u32,
    n: usize,
    flags: u32,
    glyphs: *mut u16,
    advances: *mut i32,
    clusters: *mut u32,
    cap: usize,
) -> i32 {
    if font.is_null() || glyphs.is_null() || advances.is_null() || clusters.is_null() {
        return NULL;
    }
    guard(|| {
        let shaped = shape::shape(&*font, text(cps, n), flags);
        if shaped.len() <= cap {
            for (i, g) in shaped.iter().enumerate() {
                *glyphs.add(i) = g.id;
                *advances.add(i) = g.advance;
                *clusters.add(i) = g.cluster;
            }
        }
        shaped.len().min(i32::MAX as usize) as i32
    })
}

/// Where the font's kerning comes from: 0 none, 1 the kern table, 2 GPOS.
///
/// # Safety
/// `font` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn tp_kern_source(font: *const Font) -> i32 {
    if font.is_null() {
        return NULL;
    }
    guard(|| {
        let f = &*font;
        if !f.gpos().is_empty() {
            2
        } else {
            f.has_kern_table() as i32
        }
    })
}

/// Whether the font has standard ligatures (the GSUB 'liga' feature): 1 or 0.
///
/// # Safety
/// `font` must be a live handle.
#[no_mangle]
pub unsafe extern "C" fn tp_has_ligatures(font: *const Font) -> i32 {
    if font.is_null() {
        return NULL;
    }
    guard(|| !(*font).gsub().is_empty() as i32)
}

/// Line breaking by UAX #14: for each code point, 0 no break after it, 1 a line may end after
/// it, 2 a line must end after it.
///
/// # Safety
/// `cps` and `out` must each point to `n` items.
#[no_mangle]
pub unsafe extern "C" fn tp_line_breaks(cps: *const u32, n: usize, out: *mut u8) -> i32 {
    if out.is_null() {
        return NULL;
    }
    guard(|| {
        let breaks = linebreak::line_breaks(text(cps, n));
        std::ptr::copy_nonoverlapping(breaks.as_ptr(), out, breaks.len());
        breaks.len().min(i32::MAX as usize) as i32
    })
}

/// Finds an installed font by family name. Writes the file path as UTF-8 into `path` and
/// returns its full length, or -1 when no installed font has the name. `index` receives the
/// face index; `flags` receives 1 when bold was asked for and the face is not bold, plus 2 when
/// italic was asked for and the face is not italic.
///
/// # Safety
/// `family` must point to `family_len` bytes; `path` must be null or point to `cap` bytes;
/// `index` and `flags` must be null or point to a `u32`.
#[no_mangle]
pub unsafe extern "C" fn tp_find_font(
    family: *const u8,
    family_len: usize,
    bold: i32,
    italic: i32,
    path: *mut u8,
    cap: usize,
    index: *mut u32,
    flags: *mut u32,
) -> i32 {
    guard(|| {
        let Some(name) = utf8(family, family_len) else { return Error::BadValue.code() };
        let Some(found) = system::find(name, bold != 0, italic != 0) else { return -1 };
        if !index.is_null() {
            *index = found.index;
        }
        if !flags.is_null() {
            *flags = found.missing_bold as u32 | (found.missing_italic as u32) << 1;
        }
        put(&found.path.to_string_lossy(), path, cap)
    })
}

/// The number of font faces installed on this computer.
#[no_mangle]
pub extern "C" fn tp_system_font_count() -> i32 {
    guard(|| system::installed().len().min(i32::MAX as usize) as i32)
}
