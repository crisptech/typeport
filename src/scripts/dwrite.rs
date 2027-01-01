//! DirectWrite's text analyzer (dwrite.h, dwrite_3.h, Windows SDK 10.0.26100), its interfaces called by their place in
//! their tables of functions, declared by hand.

use std::ffi::c_void;
use std::sync::OnceLock;

use super::{utf16, Placed};

type Obj = *mut c_void;
type Hr = i32;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const FACTORY: Guid = Guid(0xb859ee5a, 0xd838, 0x4b5b, [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48]);
const FACTORY5: Guid = Guid(0x958db99a, 0xbe2a, 0x4f09, [0xaf, 0x7d, 0x65, 0x18, 0x98, 0x03, 0xd1, 0xd3]);

extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(lib: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
}

/// DWriteCreateFactory, the library loaded when first needed (a program that never shows such text goes without it).
///
/// # Safety
/// `out` is written with the factory asked for by `iid`.
unsafe fn create_factory(iid: *const Guid, out: *mut Obj) -> Hr {
    let name: Vec<u16> = "dwrite.dll\0".encode_utf16().collect();
    let lib = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), 0x800); // System32 only; it stays loaded
    let f = if lib.is_null() { lib } else { GetProcAddress(lib, c"DWriteCreateFactory".as_ptr()) };
    if f.is_null() {
        return -1;
    }
    let f: unsafe extern "system" fn(i32, *const Guid, *mut Obj) -> Hr = std::mem::transmute(f);
    f(0, iid, out) // 0: the process's shared factory
}

/// Function `n` of an object's table, as the type given.
macro_rules! call {
    ($obj:expr, $n:expr, ($($t:ty),*), $($a:expr),* $(,)?) => {{
        let table = *($obj as *const *const *const c_void);
        let f: unsafe extern "system" fn(Obj, $($t),*) -> Hr = std::mem::transmute(*table.add($n));
        f($obj, $($a),*)
    }};
}

unsafe fn release(o: Obj) {
    if !o.is_null() {
        let table = *(o as *const *const *const c_void);
        let f: unsafe extern "system" fn(Obj) -> u32 = std::mem::transmute(*table.add(2));
        f(o);
    }
}

/// An object let go when dropped.
struct Com(Obj);

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: a reference of our own
        unsafe { release(self.0) };
    }
}

/// The process's factory, text analyzer and loader of fonts from memory.
struct Engine {
    factory: Obj,
    analyzer: Obj,
    loader: Obj,
}
// SAFETY: DirectWrite's objects may be used from any thread at once (the factory is the shared one)
unsafe impl Send for Engine {}
// SAFETY: as above
unsafe impl Sync for Engine {}

fn engine() -> Option<&'static Engine> {
    static ENGINE: OnceLock<Option<Engine>> = OnceLock::new();
    ENGINE
        .get_or_init(|| {
            let (mut base, mut factory, mut analyzer, mut loader): (Obj, Obj, Obj, Obj) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            // SAFETY: each call fills one pointer; the places are IUnknown::QueryInterface (0), IDWriteFactory's
            // CreateTextAnalyzer (21) and RegisterFontFileLoader (13), IDWriteFactory5's CreateInMemoryFontFileLoader (44).
            // All are kept for the life of the process
            unsafe {
                if create_factory(&FACTORY, &mut base) < 0 || base.is_null() {
                    return None;
                }
                let base = Com(base);
                if call!(base.0, 0, (*const Guid, *mut Obj), &FACTORY5, &mut factory) < 0 // before Windows 10 1703
                    || call!(factory, 21, (*mut Obj), &mut analyzer) < 0
                    || call!(factory, 44, (*mut Obj), &mut loader) < 0
                    || call!(factory, 13, (Obj), loader) < 0
                {
                    return None;
                }
            }
            Some(Engine { factory, analyzer, loader })
        })
        .as_ref()
}

/// A font as DirectWrite holds it (a copy of its file).
pub struct Face(Com);
// SAFETY: as Engine's
unsafe impl Send for Face {}
// SAFETY: as Engine's
unsafe impl Sync for Face {}

#[repr(C)]
#[derive(Clone, Copy)]
struct Script {
    script: u16,
    shapes: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Offset {
    advance: f32,
    ascender: f32,
}

impl Face {
    pub fn new(data: &[u8], index: u32) -> Option<Face> {
        let e = engine()?;
        let size = u32::try_from(data.len()).ok()?;
        let (mut file, mut face): (Obj, Obj) = (std::ptr::null_mut(), std::ptr::null_mut());
        let (mut known, mut file_type, mut face_type, mut faces) = (0i32, 0i32, 0i32, 0u32);
        // SAFETY: the loader copies `data` (no owner is given); IDWriteInMemoryFontFileLoader::
        // CreateInMemoryFontFileReference is 4, IDWriteFontFile::Analyze 5, IDWriteFactory::CreateFontFace 9
        unsafe {
            if call!(e.loader, 4, (Obj, *const u8, u32, Obj, *mut Obj), e.factory, data.as_ptr(), size, std::ptr::null_mut(), &mut file) < 0 {
                return None;
            }
            let file = Com(file);
            if call!(file.0, 5, (*mut i32, *mut i32, *mut i32, *mut u32), &mut known, &mut file_type, &mut face_type, &mut faces) < 0 || known == 0 || index >= faces {
                return None;
            }
            if call!(e.factory, 9, (i32, u32, *const Obj, u32, i32, *mut Obj), face_type, 1, &file.0, index, 0, &mut face) < 0 || face.is_null() {
                return None;
            }
        }
        Some(Face(Com(face)))
    }

    pub fn shape(&self, text: &[u32], upm: i32) -> Option<Vec<Placed>> {
        let e = engine()?;
        let (units, from) = utf16(text);
        let mut out = Vec::with_capacity(units.len());
        for (at, len, script) in scripts(e, &units)? {
            let t = &units[at..at + len];
            let n = len as u32;
            let mut map = vec![0u16; len];
            let mut text_props = vec![0u16; len];
            let (mut ids, mut props, mut count) = (Vec::new(), Vec::new(), 0u32);
            let locale = [0u16];
            let mut room = 3 * len / 2 + 16;
            // SAFETY: every buffer has the length said; no features, no digits of another script. GetGlyphs is 7,
            // GetGlyphPlacements 8
            unsafe {
                loop {
                    ids.resize(room, 0u16);
                    props.resize(room, 0u16);
                    let hr = call!(
                        e.analyzer, 7,
                        (*const u16, u32, Obj, i32, i32, *const Script, *const u16, Obj, Obj, Obj, u32, u32, *mut u16, *mut u16, *mut u16, *mut u16, *mut u32),
                        t.as_ptr(), n, self.0 .0, 0, 0, &script, locale.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0,
                        room as u32, map.as_mut_ptr(), text_props.as_mut_ptr(), ids.as_mut_ptr(), props.as_mut_ptr(), &mut count,
                    );
                    if hr == 0x8007_007Au32 as i32 && room < 64 * len + 64 {
                        room *= 2; // ERROR_INSUFFICIENT_BUFFER
                        continue;
                    }
                    if hr < 0 || count as usize > room {
                        return None;
                    }
                    break;
                }
                let k = count as usize;
                let mut advances = vec![0f32; k];
                let mut offsets = vec![Offset::default(); k];
                if call!(
                    e.analyzer, 8,
                    (*const u16, *const u16, *mut u16, u32, *const u16, *const u16, u32, Obj, f32, i32, i32, *const Script, *const u16, Obj, Obj, u32, *mut f32, *mut Offset),
                    t.as_ptr(), map.as_ptr(), text_props.as_mut_ptr(), n, ids.as_ptr(), props.as_ptr(), count, self.0 .0, upm as f32, 0, 0, &script,
                    locale.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), 0, advances.as_mut_ptr(), offsets.as_mut_ptr(),
                ) < 0
                {
                    return None;
                }
                // `map`: for each unit its syllable's first glyph
                let mut first = 0;
                for g in 0..k {
                    if let Some(u) = map.iter().position(|&m| m as usize == g) {
                        first = u;
                    }
                    out.push(Placed {
                        id: ids[g], advance: advances[g].round() as i32, x: offsets[g].advance.round() as i32,
                        y: offsets[g].ascender.round() as i32, cluster: from[at + first],
                    });
                }
            }
        }
        Some(out)
    }
}

// ---- the text's scripts ------------------------------------------------------------------------------------------------
// AnalyzeScript reads the text from an object of ours and tells another its runs. Both live on the stack of the call.

#[repr(C)]
struct Source {
    table: *const [usize; 8],
    text: *const u16,
    len: u32,
}

#[repr(C)]
struct Sink {
    table: *const [usize; 7],
    runs: Vec<(usize, usize, Script)>,
}

unsafe extern "system" fn itself(this: Obj, _iid: *const Guid, out: *mut Obj) -> Hr {
    *out = this;
    0
}
unsafe extern "system" fn count(_this: Obj) -> u32 {
    1
}
unsafe extern "system" fn text_at(this: *const Source, at: u32, out: *mut *const u16, len: *mut u32) -> Hr {
    let s = &*this;
    let inside = at < s.len;
    *out = if inside { s.text.add(at as usize) } else { std::ptr::null() };
    *len = if inside { s.len - at } else { 0 };
    0
}
unsafe extern "system" fn text_before(this: *const Source, at: u32, out: *mut *const u16, len: *mut u32) -> Hr {
    let s = &*this;
    let inside = at > 0 && at <= s.len;
    *out = if inside { s.text } else { std::ptr::null() };
    *len = if inside { at } else { 0 };
    0
}
unsafe extern "system" fn left_to_right(_this: Obj) -> i32 {
    0
}
unsafe extern "system" fn locale(this: *const Source, at: u32, len: *mut u32, out: *mut *const u16) -> Hr {
    static NONE: [u16; 1] = [0];
    *len = (*this).len.saturating_sub(at);
    *out = NONE.as_ptr();
    0
}
unsafe extern "system" fn digits(this: *const Source, at: u32, len: *mut u32, out: *mut Obj) -> Hr {
    *len = (*this).len.saturating_sub(at);
    *out = std::ptr::null_mut();
    0
}
unsafe extern "system" fn told(this: *mut Sink, at: u32, len: u32, script: *const Script) -> Hr {
    (*this).runs.push((at as usize, len as usize, *script));
    0
}
unsafe extern "system" fn ignored(_this: Obj, _at: u32, _len: u32, _what: *const c_void) -> Hr {
    0
}
unsafe extern "system" fn ignored_levels(_this: Obj, _at: u32, _len: u32, _a: u8, _b: u8) -> Hr {
    0
}

fn scripts(e: &Engine, units: &[u16]) -> Option<Vec<(usize, usize, Script)>> {
    let source_table = [itself as *const () as usize, count as *const () as usize, count as *const () as usize, text_at as *const () as usize,
        text_before as *const () as usize, left_to_right as *const () as usize, locale as *const () as usize, digits as *const () as usize];
    let sink_table = [itself as *const () as usize, count as *const () as usize, count as *const () as usize, told as *const () as usize,
        ignored as *const () as usize, ignored_levels as *const () as usize, ignored as *const () as usize];
    let mut source = Source { table: &source_table, text: units.as_ptr(), len: units.len() as u32 };
    let mut sink = Sink { table: &sink_table, runs: Vec::new() };
    // SAFETY: both objects outlive the call and have IDWriteTextAnalysisSource's and IDWriteTextAnalysisSink's functions in
    // their order; AnalyzeScript is 3
    let hr = unsafe { call!(e.analyzer, 3, (*mut Source, u32, u32, *mut Sink), &mut source, 0, units.len() as u32, &mut sink) };
    let mut runs = sink.runs;
    runs.sort_by_key(|r| r.0);
    let mut end = 0;
    for r in &runs {
        if r.0 != end || r.1 == 0 {
            return None;
        }
        end += r.1;
    }
    (hr >= 0 && end == units.len()).then_some(runs)
}
