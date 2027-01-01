//! Finding a font among the fonts installed on the computer, by family name, weight and style.
//!
//! The font folders are listed once per process. Only the table directory and the name, OS/2
//! and head tables of each face are read, with seeks, so that large fonts cost no more than
//! small ones.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::bytes::Bytes;
use crate::font::{name_strings, tag};
use crate::Error;

/// One installed face.
#[derive(Debug, Clone)]
pub struct Face {
    pub path: PathBuf,
    pub index: u32,
    /// Family names (name id 1) in every language the font gives, lower case.
    pub families: Vec<String>,
    /// Typographic family names (name id 16), lower case.
    pub typographic: Vec<String>,
    /// Full names (name id 4), lower case.
    pub full: Vec<String>,
    pub weight: u16,
    pub width: u16,
    pub bold: bool,
    pub italic: bool,
    /// TrueType outlines (a glyf table).
    pub truetype: bool,
}

/// The answer to a search.
#[derive(Debug, Clone)]
pub struct Found {
    pub path: PathBuf,
    pub index: u32,
    /// The face is not bold although bold was asked for.
    pub missing_bold: bool,
    /// The face is not italic although italic was asked for.
    pub missing_italic: bool,
}

const MAX_NAME_TABLE: usize = 4 << 20;

fn read_at(f: &mut File, off: u64, len: usize) -> Result<Vec<u8>, Error> {
    let mut buf = vec![0u8; len];
    f.seek(SeekFrom::Start(off)).map_err(|_| Error::Io)?;
    f.read_exact(&mut buf).map_err(|_| Error::Truncated)?;
    Ok(buf)
}

/// The faces of one font file.
pub fn faces_in(path: &Path) -> Result<Vec<Face>, Error> {
    let mut f = File::open(path).map_err(|_| Error::Io)?;
    let head = read_at(&mut f, 0, 12)?;
    let b = Bytes(&head);
    let mut starts: Vec<u64> = Vec::new();
    if b.u32(0)? == tag(b"ttcf") {
        let n = b.u32(8)? as usize;
        if n == 0 || n > 4096 {
            return Err(Error::NotAFont);
        }
        let offsets = read_at(&mut f, 12, 4 * n)?;
        for i in 0..n {
            starts.push(Bytes(&offsets).u32(4 * i)? as u64);
        }
    } else {
        starts.push(0);
    }
    let mut out = Vec::new();
    for (index, &start) in starts.iter().enumerate() {
        if let Ok(face) = face_at(&mut f, path, index as u32, start) {
            out.push(face);
        }
    }
    Ok(out)
}

fn face_at(f: &mut File, path: &Path, index: u32, start: u64) -> Result<Face, Error> {
    let head = read_at(f, start, 12)?;
    let b = Bytes(&head);
    let version = b.u32(0)?;
    if !matches!(version, 0x0001_0000 | 0x7472_7565 | 0x4F54_544F) {
        return Err(Error::NotAFont);
    }
    let n = b.u16(4)? as usize;
    if n > 512 {
        return Err(Error::NotAFont);
    }
    let dir = read_at(f, start + 12, 16 * n)?;
    let d = Bytes(&dir);
    let mut find = |t: u32, cap: usize| -> Option<Vec<u8>> {
        for i in 0..n {
            if d.u32(16 * i).ok()? == t {
                let (off, len) = (d.u32(16 * i + 8).ok()? as u64, d.u32(16 * i + 12).ok()? as usize);
                return read_at(f, off, len.min(cap)).ok();
            }
        }
        None
    };
    let name = find(tag(b"name"), MAX_NAME_TABLE).ok_or(Error::MissingTable)?;
    let os2 = find(tag(b"OS/2"), 96);
    let head_table = find(tag(b"head"), 54);
    let truetype = (0..n).any(|i| d.u32(16 * i) == Ok(tag(b"glyf")));
    let (mut weight, mut width, mut bold, mut italic) = (400u16, 5u16, false, false);
    if let Some(h) = &head_table {
        let mac_style = Bytes(h).u16(44).unwrap_or(0);
        bold = mac_style & 1 != 0;
        italic = mac_style & 2 != 0;
    }
    if let Some(o) = &os2 {
        let o = Bytes(o);
        weight = o.u16(4).unwrap_or(400);
        width = o.u16(6).unwrap_or(5);
        if let Ok(selection) = o.u16(62) {
            // fsSelection: bit 0 italic, bit 5 bold, bit 9 oblique.
            bold = selection & 0x20 != 0;
            italic = selection & 0x201 != 0;
        }
    }
    let mut face = Face {
        path: path.to_path_buf(),
        index,
        families: Vec::new(),
        typographic: Vec::new(),
        full: Vec::new(),
        weight,
        width,
        bold,
        italic,
        truetype,
    };
    for (id, _platform, _language, text) in name_strings(Bytes(&name), &[1, 4, 16]) {
        let text = text.to_lowercase();
        let list = match id {
            1 => &mut face.families,
            16 => &mut face.typographic,
            _ => &mut face.full,
        };
        if !list.contains(&text) {
            list.push(text);
        }
    }
    if face.families.is_empty() && face.typographic.is_empty() && face.full.is_empty() {
        return Err(Error::MissingTable);
    }
    Ok(face)
}

/// The folders that hold installed fonts on this system.
pub fn font_folders() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("windir"));
        out.push(root.map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows")).join("Fonts"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            out.push(PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"));
        }
    } else if cfg!(target_os = "macos") {
        out.push(PathBuf::from("/System/Library/Fonts"));
        out.push(PathBuf::from("/Library/Fonts"));
        if let Some(home) = std::env::var_os("HOME") {
            out.push(PathBuf::from(home).join("Library").join("Fonts"));
        }
    } else {
        out.push(PathBuf::from("/usr/share/fonts"));
        out.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            out.push(home.join(".local").join("share").join("fonts"));
            out.push(home.join(".fonts"));
        }
    }
    out
}

fn scan(dir: &Path, depth: u32, out: &mut Vec<Face>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            if depth < 4 {
                scan(&path, depth + 1, out);
            }
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if matches!(ext.as_str(), "ttf" | "ttc" | "otf" | "otc") {
            if let Ok(faces) = faces_in(&path) {
                out.extend(faces);
            }
        }
    }
}

/// Every face in the given folders (and their subfolders).
pub fn faces_under(folders: &[PathBuf]) -> Vec<Face> {
    let mut out = Vec::new();
    for folder in folders {
        scan(folder, 0, &mut out);
    }
    out
}

/// The faces installed on this computer, listed at the first call.
pub fn installed() -> &'static [Face] {
    static FACES: OnceLock<Vec<Face>> = OnceLock::new();
    FACES.get_or_init(|| faces_under(&font_folders()))
}

/// The face among `faces` that best answers a family name with a weight and a style. The
/// family is matched without regard to case against family names first, then typographic
/// family names, then full names. None when no face carries the name.
pub fn find_in(faces: &[Face], family: &str, bold: bool, italic: bool) -> Option<Found> {
    let wanted = family.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let lists: [fn(&Face) -> &Vec<String>; 3] = [|f| &f.families, |f| &f.typographic, |f| &f.full];
    for list in lists {
        let best = faces.iter().filter(|f| list(f).contains(&wanted)).min_by_key(|f| {
            let style = (f.italic != italic) as u32 * 4 + (f.bold != bold) as u32 * 2;
            let weight = (f.weight as i32 - if bold { 700 } else { 400 }).unsigned_abs();
            let width = (f.width as i32 - 5).unsigned_abs();
            (style, !f.truetype as u32, width, weight)
        });
        if let Some(f) = best {
            return Some(Found {
                path: f.path.clone(),
                index: f.index,
                missing_bold: bold && !f.bold,
                missing_italic: italic && !f.italic,
            });
        }
    }
    None
}

/// [`find_in`] over the installed fonts.
pub fn find(family: &str, bold: bool, italic: bool) -> Option<Found> {
    find_in(installed(), family, bold, italic)
}

/// Free fonts drawn to the widths of a font that comes with Windows or Office.
const TWINS: &[(&[&str], &[&str])] = &[
    (&["arial", "helvetica"], &["Arial", "Liberation Sans", "Arimo"]),
    (&["times new roman", "times"], &["Times New Roman", "Liberation Serif", "Tinos"]),
    (&["courier new", "courier"], &["Courier New", "Liberation Mono", "Cousine"]),
    (&["calibri"], &["Carlito"]),
    (&["cambria"], &["Caladea"]),
];

/// What plain text is set in when neither its font nor a twin of it is there: the first of these that is.
const PLAIN: &[&str] = &[
    "Arial", "Liberation Sans", "Arimo", "Helvetica Neue", "Helvetica", "DejaVu Sans", "Noto Sans", "Ubuntu", "Cantarell",
];

/// The face among `faces` that stands in for a family that isn't one of them: a font of the same widths, else a plain
/// sans-serif, else any face at all. None only when there are no faces.
pub fn stand_in_in(faces: &[Face], family: &str, bold: bool, italic: bool) -> Option<Found> {
    let wanted = family.trim().to_lowercase();
    let twins = TWINS.iter().find(|(of, _)| of.contains(&wanted.as_str())).map_or(&[][..], |(_, twins)| twins);
    twins.iter().chain(PLAIN).find_map(|name| find_in(faces, name, bold, italic)).or_else(|| {
        let any = faces.iter().find(|f| !f.families.is_empty())?;
        find_in(faces, &any.families[0], bold, italic)
    })
}

/// [`stand_in_in`] over the installed fonts.
pub fn stand_in(family: &str, bold: bool, italic: bool) -> Option<Found> {
    stand_in_in(installed(), family, bold, italic)
}

/// Families to try, in order, when the font a subtitle asks for lacks a character: Windows'
/// own interface fonts per script, then symbols and emoji, then what Linux and Mac systems have.
pub const FALLBACK_FAMILIES: &[&str] = &[
    "Segoe UI", "Segoe UI Symbol", "Segoe UI Emoji", "Microsoft YaHei UI", "Microsoft JhengHei UI",
    "Yu Gothic UI", "Malgun Gothic", "Nirmala UI", "Ebrima", "Leelawadee UI", "Gadugi",
    "Myanmar Text", "Javanese Text", "Mongolian Baiti", "Segoe UI Historic", "Arial Unicode MS",
    "Noto Sans", "DejaVu Sans", "Noto Sans CJK SC", "Noto Sans CJK JP", "Noto Sans CJK KR", "Noto Sans CJK TC",
    "Noto Sans Arabic", "Noto Naskh Arabic", "Noto Sans Hebrew", "Noto Sans Thai", "Noto Sans Lao", "Noto Sans Khmer",
    "Noto Sans Myanmar", "Noto Sans Devanagari", "Noto Sans Bengali", "Noto Sans Tamil", "Noto Sans Telugu",
    "Noto Sans Kannada", "Noto Sans Malayalam", "Noto Sans Gujarati", "Noto Sans Gurmukhi", "Noto Sans Sinhala",
    "Noto Sans Ethiopic", "Noto Sans Armenian", "Noto Sans Georgian", "Noto Sans Symbols", "Noto Sans Symbols 2",
    "Lohit Devanagari", "Lohit Bengali", "Lohit Tamil", "WenQuanYi Micro Hei", "WenQuanYi Zen Hei", "FreeSans", "FreeSerif",
    "Noto Color Emoji", "PingFang SC", "Hiragino Sans", "Apple SD Gothic Neo", "Geeza Pro", "Thonburi", "Kohinoor Devanagari",
    "Apple Symbols", "Apple Color Emoji",
];

/// The first face of `families` (in order) that has a glyph for `cp`, with the weight and style
/// asked for as closely as the family allows. Fonts are opened once per process.
pub fn fallback(cp: u32, bold: bool, italic: bool, families: &[&str]) -> Option<Found> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    type Opened = HashMap<(PathBuf, u32), Option<Arc<crate::font::Font>>>;
    static OPEN: OnceLock<Mutex<Opened>> = OnceLock::new();
    let open = OPEN.get_or_init(|| Mutex::new(HashMap::new()));
    for family in families {
        let Some(found) = find(family, bold, italic) else { continue };
        let font = {
            let mut cache = open.lock().unwrap_or_else(|e| e.into_inner());
            cache.entry((found.path.clone(), found.index))
                .or_insert_with(|| crate::font::Font::open(&found.path, found.index).ok().map(Arc::new))
                .clone()
        };
        if font.is_some_and(|f| f.glyph(cp) != 0) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(family: &str, bold: bool) -> Face {
        Face { path: PathBuf::from(format!("{family}{bold}.ttf")), index: 0, families: vec![family.to_lowercase()],
               typographic: Vec::new(), full: Vec::new(), weight: if bold { 700 } else { 400 }, width: 5, bold, italic: false, truetype: true }
    }

    #[test]
    fn a_missing_font_has_a_stand_in_wherever_there_is_a_font() {
        let of = |names: &[&str], wanted: &str, bold: bool| {
            let faces: Vec<Face> = names.iter().flat_map(|n| [face(n, false), face(n, true)]).collect();
            stand_in_in(&faces, wanted, bold, false).map(|f| f.path.to_string_lossy().into_owned())
        };
        let linux = ["Ubuntu", "DejaVu Sans", "Liberation Mono", "Liberation Serif", "Carlito"];
        assert_eq!(of(&linux, "Arial", false).as_deref(), Some("DejaVu Sansfalse.ttf"));
        assert_eq!(of(&linux, " COURIER NEW ", true).as_deref(), Some("Liberation Monotrue.ttf"));
        assert_eq!(of(&linux, "Times", false).as_deref(), Some("Liberation Seriffalse.ttf"));
        assert_eq!(of(&linux, "Calibri", false).as_deref(), Some("Carlitofalse.ttf"));
        assert_eq!(of(&["Carlito", "Arial"], "No Such Font", true).as_deref(), Some("Arialtrue.ttf"));
        assert_eq!(of(&["Something Else"], "Arial", true).as_deref(), Some("Something Elsetrue.ttf"));
        assert_eq!(of(&[], "Arial", false), None);
    }
}
