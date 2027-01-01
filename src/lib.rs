//! typeport: fonts and text.
//!
//! Reads TrueType and OpenType fonts, finds installed fonts by name, turns text into glyphs
//! with advances (kerning and standard ligatures for Latin text), and finds line breaking
//! opportunities by the Unicode Line Breaking Algorithm. The core uses the Rust standard
//! library only. [`capi`] is the plain C interface that the Python package wraps.

pub mod bytes;
// the C interface (tp_*): on by default; a Rust crate that links typeport (reelport) turns it off so
// its own DLL does not export typeport's functions
#[cfg(feature = "capi")]
pub mod capi;
pub mod effects;
pub mod cff;
pub mod font;
pub mod layout;
pub mod linebreak;
pub mod outline;
pub mod raster;
pub mod scripts;
pub mod shape;
pub mod system;
mod unicode_data;

/// Why a font could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The file could not be read.
    Io,
    /// The data ends before a value that the font says is there.
    Truncated,
    /// The data is not a TrueType or OpenType font.
    NotAFont,
    /// A table that every font must have is missing.
    MissingTable,
    /// The file has no face with the index asked for.
    BadFaceIndex,
    /// A value in the font, or an argument, makes no sense.
    BadValue,
}

impl Error {
    /// The error as the C interface reports it.
    pub fn code(self) -> i32 {
        match self {
            Error::Io => -2,
            Error::Truncated => -3,
            Error::NotAFont => -4,
            Error::MissingTable => -5,
            Error::BadFaceIndex => -6,
            Error::BadValue => -7,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Error::Io => "the file could not be read",
            Error::Truncated => "the font data ends too soon",
            Error::NotAFont => "not a TrueType or OpenType font",
            Error::MissingTable => "the font lacks a required table",
            Error::BadFaceIndex => "the font file has no such face",
            Error::BadValue => "a value makes no sense",
        })
    }
}

impl std::error::Error for Error {}
