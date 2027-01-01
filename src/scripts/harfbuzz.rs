//! HarfBuzz (hb.h), loaded when first needed: every Linux desktop has it. Without it, and on the Mac, `Face::new` is None
//! and text keeps the plain shaping.

use std::ffi::{c_char, c_void, CStr};
use std::sync::OnceLock;

use super::Placed;

extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
}
const RTLD_NOW: i32 = 2;
type Obj = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Info {
    codepoint: u32,
    _mask: u32,
    cluster: u32,
    _var: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Position {
    x_advance: i32,
    _y_advance: i32,
    x_offset: i32,
    y_offset: i32,
    _var: u32,
}

/// The functions used, by name from the library.
struct Hb {
    blob_create: unsafe extern "C" fn(*const u8, u32, i32, Obj, Obj) -> Obj,
    blob_destroy: unsafe extern "C" fn(Obj),
    face_create: unsafe extern "C" fn(Obj, u32) -> Obj,
    face_destroy: unsafe extern "C" fn(Obj),
    font_create: unsafe extern "C" fn(Obj) -> Obj,
    font_make_immutable: unsafe extern "C" fn(Obj),
    font_destroy: unsafe extern "C" fn(Obj),
    set_funcs: unsafe extern "C" fn(Obj),
    buffer_create: unsafe extern "C" fn() -> Obj,
    buffer_destroy: unsafe extern "C" fn(Obj),
    add_utf32: unsafe extern "C" fn(Obj, *const u32, i32, u32, i32),
    guess: unsafe extern "C" fn(Obj),
    shape: unsafe extern "C" fn(Obj, Obj, Obj, u32),
    infos: unsafe extern "C" fn(Obj, *mut u32) -> *const Info,
    positions: unsafe extern "C" fn(Obj, *mut u32) -> *const Position,
}

fn hb() -> Option<&'static Hb> {
    static HB: OnceLock<Option<Hb>> = OnceLock::new();
    HB.get_or_init(|| {
        let names: [&CStr; 2] = [c"libharfbuzz.so.0", c"libharfbuzz.so"];
        // SAFETY: names that end with a zero; the library stays loaded for good
        let lib = names.iter().map(|n| unsafe { dlopen(n.as_ptr(), RTLD_NOW) }).find(|l| !l.is_null())?;
        /// A function of the library as the type it is declared with above.
        unsafe fn get<F: Copy>(lib: Obj, name: &CStr) -> Option<F> {
            const { assert!(std::mem::size_of::<F>() == std::mem::size_of::<Obj>()) };
            let p = dlsym(lib, name.as_ptr());
            (!p.is_null()).then(|| std::mem::transmute_copy(&p))
        }
        // SAFETY: each name with the type hb.h gives it
        unsafe {
            Some(Hb {
                blob_create: get(lib, c"hb_blob_create")?,
                blob_destroy: get(lib, c"hb_blob_destroy")?,
                face_create: get(lib, c"hb_face_create")?,
                face_destroy: get(lib, c"hb_face_destroy")?,
                font_create: get(lib, c"hb_font_create")?,
                font_make_immutable: get(lib, c"hb_font_make_immutable")?,
                font_destroy: get(lib, c"hb_font_destroy")?,
                set_funcs: get(lib, c"hb_ot_font_set_funcs")?,
                buffer_create: get(lib, c"hb_buffer_create")?,
                buffer_destroy: get(lib, c"hb_buffer_destroy")?,
                add_utf32: get(lib, c"hb_buffer_add_utf32")?,
                guess: get(lib, c"hb_buffer_guess_segment_properties")?,
                shape: get(lib, c"hb_shape")?,
                infos: get(lib, c"hb_buffer_get_glyph_infos")?,
                positions: get(lib, c"hb_buffer_get_glyph_positions")?,
            })
        }
    })
    .as_ref()
}

/// Which script a character is of, as a number: 0 for signs, digits and spaces many scripts share.
fn script(cp: u32) -> u32 {
    match cp {
        0x0000..=0x0040 | 0x005B..=0x0060 | 0x007B..=0x00BF | 0x0300..=0x036F | 0x0964 | 0x0965 | 0x2000..=0x20CF | 0x25CC => 0,
        0xA8E0..=0xA8FF => 0x0900, // more Devanagari
        0x0900..=0x0EFF => cp & !0x7F, // the scripts of India, Thai and Lao: 128 characters each
        0x0F00..=0x0FFF => 0x0F00,
        0x1000..=0x109F | 0xA9E0..=0xA9FF | 0xAA60..=0xAA7F => 0x1000,
        0x1780..=0x17FF | 0x19E0..=0x19FF => 0x1780,
        0x1A20..=0x1AAF => 0x1A20,
        0x1B00..=0x1BFF | 0xA800..=0xABFF => cp & !0x3F,
        0x1100..=0xFFFF => cp & !0xFF,
        0x11000..=0x11FFF => cp & !0x7F,
        _ => 1,
    }
}

/// A font as HarfBuzz holds it (a copy of its file).
pub struct Face(Obj);
// SAFETY: made immutable: HarfBuzz lets any number of threads use it
unsafe impl Send for Face {}
// SAFETY: as above
unsafe impl Sync for Face {}

impl Drop for Face {
    fn drop(&mut self) {
        if let Some(h) = hb() {
            // SAFETY: a reference of our own
            unsafe { (h.font_destroy)(self.0) };
        }
    }
}

impl Face {
    pub fn new(data: &[u8], index: u32) -> Option<Face> {
        let h = hb()?;
        // SAFETY: the blob copies `data` (HB_MEMORY_MODE_DUPLICATE, 0); each object keeps the one it is made from
        unsafe {
            let blob = (h.blob_create)(data.as_ptr(), u32::try_from(data.len()).ok()?, 0, std::ptr::null_mut(), std::ptr::null_mut());
            let face = (h.face_create)(blob, index);
            (h.blob_destroy)(blob);
            let font = (h.font_create)(face);
            (h.face_destroy)(face);
            (h.set_funcs)(font);
            (h.font_make_immutable)(font); // its scale is the font's own units already
            Some(Face(font))
        }
    }

    pub fn shape(&self, text: &[u32], _upm: i32) -> Option<Vec<Placed>> {
        // each script in turn: HarfBuzz takes a text's script from its first letter
        let mut out = Vec::with_capacity(text.len());
        let mut at = 0;
        while at < text.len() {
            let mut now = script(text[at]);
            let mut end = at + 1;
            while end < text.len() && (script(text[end]) == 0 || now == 0 || script(text[end]) == now) {
                now = now.max(script(text[end]));
                end += 1;
            }
            out.extend(self.shape_one(text, at, end)?);
            at = end;
        }
        Some(out)
    }

    fn shape_one(&self, text: &[u32], at: usize, end: usize) -> Option<Vec<Placed>> {
        let h = hb()?;
        // SAFETY: the buffer's arrays are read before it goes, as many as it says; `at` and `end` are inside `text`
        unsafe {
            let b = (h.buffer_create)();
            (h.add_utf32)(b, text.as_ptr(), text.len() as i32, at as u32, (end - at) as i32);
            (h.guess)(b);
            (h.shape)(self.0, b, std::ptr::null_mut(), 0);
            let (mut n, mut m) = (0u32, 0u32);
            let (infos, positions) = ((h.infos)(b, &mut n), (h.positions)(b, &mut m));
            let out = if infos.is_null() || positions.is_null() || n != m {
                None
            } else {
                let (i, p) = (std::slice::from_raw_parts(infos, n as usize), std::slice::from_raw_parts(positions, n as usize));
                i.iter().zip(p).map(|(i, p)| Some(Placed { id: u16::try_from(i.codepoint).ok()?, advance: p.x_advance, x: p.x_offset, y: p.y_offset, cluster: i.cluster })).collect()
            };
            (h.buffer_destroy)(b);
            out
        }
    }
}
