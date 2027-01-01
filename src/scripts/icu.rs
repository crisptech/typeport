//! ICU's line break iterator (unicode/ubrk.h), which knows the words of Thai, Lao, Khmer and Burmese. Loaded when first
//! needed: icu.dll comes with Windows 10 1903, libicuuc with most Linux systems (its functions there carry its version).

use std::ffi::{c_char, c_void};
use std::sync::OnceLock;

#[cfg(windows)]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(lib: *mut c_void, name: *const c_char) -> *mut c_void;
}
#[cfg(not(windows))]
extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
}

type Open = unsafe extern "C" fn(i32, *const c_char, *const u16, i32, *mut i32) -> *mut c_void;
type Next = unsafe extern "C" fn(*mut c_void) -> i32;
type Close = unsafe extern "C" fn(*mut c_void);

struct Icu {
    open: Open,
    next: Next,
    close: Close,
}

#[cfg(windows)]
fn load() -> Option<Icu> {
    let name: Vec<u16> = "icu.dll\0".encode_utf16().collect();
    // SAFETY: a name that ends with a zero, looked for in System32 only (LOAD_LIBRARY_SEARCH_SYSTEM32); it stays loaded;
    // each function with the type ubrk.h gives it
    unsafe {
        let lib = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), 0x800);
        if lib.is_null() {
            return None;
        }
        let f = |n: &std::ffi::CStr| Some(GetProcAddress(lib, n.as_ptr())).filter(|p| !p.is_null());
        let (open, next, close) = (f(c"ubrk_open")?, f(c"ubrk_next")?, f(c"ubrk_close")?);
        Some(Icu {
            open: std::mem::transmute::<*mut c_void, Open>(open),
            next: std::mem::transmute::<*mut c_void, Next>(next),
            close: std::mem::transmute::<*mut c_void, Close>(close),
        })
    }
}

#[cfg(not(windows))]
fn load() -> Option<Icu> {
    // SAFETY: names that end with a zero; the library stays loaded; each function with the type ubrk.h gives it
    (55..100).rev().find_map(|v| unsafe {
        let name = std::ffi::CString::new(format!("libicuuc.so.{v}")).ok()?;
        let lib = dlopen(name.as_ptr(), 2);
        if lib.is_null() {
            return None;
        }
        let f = |n: &str| Some(dlsym(lib, std::ffi::CString::new(format!("{n}_{v}")).ok()?.as_ptr())).filter(|p| !p.is_null());
        let (open, next, close) = (f("ubrk_open")?, f("ubrk_next")?, f("ubrk_close")?);
        Some(Icu {
            open: std::mem::transmute::<*mut c_void, Open>(open),
            next: std::mem::transmute::<*mut c_void, Next>(next),
            close: std::mem::transmute::<*mut c_void, Close>(close),
        })
    })
}

/// The places (character indexes) where a line may break inside `text`, a run of one unspaced script.
pub fn words(text: &[u32]) -> Vec<usize> {
    static ICU: OnceLock<Option<Icu>> = OnceLock::new();
    let Some(icu) = ICU.get_or_init(load) else { return Vec::new() };
    let (units, from) = super::utf16(text);
    let Ok(n) = i32::try_from(units.len()) else { return Vec::new() };
    let mut out = Vec::new();
    let mut status = 0;
    // SAFETY: UBRK_LINE (2) over text that outlives the iterator, in the language "th" (the rules for the scripts are the
    // same in every language)
    unsafe {
        let it = (icu.open)(2, c"th".as_ptr(), units.as_ptr(), n, &mut status);
        if it.is_null() || status > 0 {
            return out;
        }
        loop {
            let at = (icu.next)(it);
            if at < 0 || at >= n {
                break;
            }
            out.push(from[at as usize] as usize);
        }
        (icu.close)(it);
    }
    out
}
