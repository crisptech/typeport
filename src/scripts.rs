//! Scripts whose letters change shape, order and place with their neighbours (Devanagari, Bengali, Tamil, Khmer, Thai,
//! Burmese, Tibetan and their kin), shaped by the system's own engine: DirectWrite on Windows, HarfBuzz where the system
//! has it. What a font's own rules say is theirs to read; this module hands them the font and the text and takes the
//! glyphs with their places. Also the words of the scripts written without spaces between them, for line breaks, from the
//! ICU library Windows 10 (1903) and most Linux systems carry.

use crate::font::Font;

/// A glyph with its place: `x` and `y` (up) move it from where the advances put it. Font units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub id: u16,
    pub advance: i32,
    pub x: i32,
    pub y: i32,
    /// Index in the text of the first character of the syllable the glyph belongs to.
    pub cluster: u32,
}

/// Whether a character belongs to a left-to-right script that needs `shape`.
pub fn is_complex(cp: u32) -> bool {
    matches!(cp, 0x0900..=0x109F | 0x1700..=0x17FF | 0x1900..=0x1CFF | 0xA800..=0xA82F | 0xA880..=0xA8FF
        | 0xA930..=0xA9FF | 0xAA00..=0xAADF | 0xABC0..=0xABFF | 0x11000..=0x11FFF)
}

/// Whether a character belongs to a script written without spaces between its words (line breaking class SA).
pub fn is_unspaced(cp: u32) -> bool {
    matches!(cp, 0x0E01..=0x0E3A | 0x0E40..=0x0E4E | 0x0E81..=0x0EBD | 0x0EC0..=0x0ECE | 0x0EDC..=0x0EDF
        | 0x1000..=0x103F | 0x1050..=0x108F | 0x109A..=0x109F | 0x1780..=0x17D3 | 0x17D7 | 0x17DC..=0x17DD
        | 0x1950..=0x19DF | 0x1A20..=0x1AAD | 0xA9E0..=0xA9EF | 0xA9FA..=0xA9FE | 0xAA60..=0xAADF)
}

/// Shapes left-to-right text of one font; None when the system has no engine for it (or the text or font is damaged).
pub fn shape(font: &Font, text: &[u32]) -> Option<Vec<Placed>> {
    if text.is_empty() || text.len() > 1 << 16 {
        return None;
    }
    let out = font.system_face(|| os::Face::new(font.data(), font.index))?.shape(text, font.metrics.units_per_em)?;
    // what comes back is the system's word: a glyph the font lacks would be read past its tables by a careless caller
    (!out.is_empty() && out.iter().all(|g| (g.id as i32) < font.metrics.num_glyphs && (g.cluster as usize) < text.len())).then_some(out)
}

pub use os::Face;

/// Marks in `breaks` (linebreak::line_breaks' answer for `text`) where a line may break between the words of unspaced scripts.
pub fn word_breaks(text: &[u32], breaks: &mut [u8]) {
    if text.len() != breaks.len() {
        return;
    }
    let mut i = 0;
    while i < text.len() {
        if !is_unspaced(text[i]) {
            i += 1;
            continue;
        }
        let end = (i..text.len()).find(|&k| !is_unspaced(text[k])).unwrap_or(text.len());
        for at in icu::words(&text[i..end]) {
            if at > 0 && i + at < end && breaks[i + at - 1] == crate::linebreak::NO_BREAK {
                breaks[i + at - 1] = crate::linebreak::ALLOWED;
            }
        }
        i = end;
    }
}

/// `text` as UTF-16, and for each unit the index of its character.
#[cfg_attr(not(windows), allow(dead_code))]
fn utf16(text: &[u32]) -> (Vec<u16>, Vec<u32>) {
    let (mut units, mut from) = (Vec::with_capacity(text.len()), Vec::with_capacity(text.len()));
    for (i, &cp) in text.iter().enumerate() {
        let mut b = [0u16; 2];
        for &mut u in char::from_u32(cp).unwrap_or('\u{fffd}').encode_utf16(&mut b) {
            units.push(u);
            from.push(i as u32);
        }
    }
    (units, from)
}

#[cfg(windows)]
#[path = "scripts/dwrite.rs"]
mod os;
#[cfg(not(windows))]
#[path = "scripts/harfbuzz.rs"]
mod os;
#[path = "scripts/icu.rs"]
mod icu;

#[cfg(test)]
mod tests {
    use super::*;

    fn cps(s: &str) -> Vec<u32> {
        s.chars().map(|c| c as u32).collect()
    }

    fn font(names: &[&str]) -> Option<Font> {
        names.iter().find_map(|n| crate::system::find(n, false, false)).and_then(|f| Font::open(&f.path, f.index).ok())
    }

    #[test]
    fn a_vowel_sign_goes_before_its_letter_and_letters_join() {
        let Some(f) = font(&["Nirmala UI", "Noto Sans Devanagari", "Lohit Devanagari"]) else { return };
        // KA + sign I: the sign is drawn first, the pair is one syllable
        let g = shape(&f, &cps("कि")).unwrap();
        assert_eq!(g.len(), 2);
        assert_eq!(g[1].id, f.glyph('क' as u32));
        assert!(g.iter().all(|g| g.cluster == 0));
        // KA + virama + SSA: one glyph, neither letter's
        let g = shape(&f, &cps("क्ष")).unwrap();
        assert_eq!(g.len(), 1);
        assert!(g[0].id != f.glyph('क' as u32) && g[0].id != f.glyph('ष' as u32) && g[0].advance > 0);
        // syllables keep their order and their first characters
        let g = shape(&f, &cps("नमस्ते दुनिया")).unwrap();
        assert!(g.windows(2).all(|w| w[0].cluster <= w[1].cluster) && g.last().unwrap().cluster >= 11);
        // the control: the plain shaper leaves the sign where it is typed
        let plain = crate::shape::shape(&f, &cps("कि"), 0);
        assert_eq!(plain[0].id, f.glyph('क' as u32));
    }

    #[test]
    fn marks_have_places_and_odd_text_is_no_trouble() {
        let Some(f) = font(&["Leelawadee UI", "Noto Sans Thai", "Loma"]) else { return };
        // THO THAN + sara II + mai ek: the tone mark sits above the vowel, not in it
        let g = shape(&f, &cps("ที่")).unwrap();
        assert!(g.len() == 3 && g[2].advance == 0 && g[1].id != g[2].id);
        for odd in ["\u{0e48}", "\u{0e48}\u{0e48}\u{0e48}", "a\u{10ffff}ก", "\u{1f600}ก", "\u{200d}"] {
            let _ = shape(&f, &cps(odd));
        }
        assert!(shape(&f, &[]).is_none());
        assert!(shape(&f, &[0xD800, 0x0e01, 0xffff_ffff]).is_none_or(|g| g.iter().all(|g| g.cluster < 3)));
    }

    #[test]
    fn many_threads_shape_with_one_font() {
        let Some(f) = font(&["Nirmala UI", "Noto Sans Devanagari", "Lohit Devanagari"]) else { return };
        let want = shape(&f, &cps("क्षत्रिय")).unwrap();
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| (0..200).for_each(|_| assert_eq!(shape(&f, &cps("क्षत्रिय")).unwrap(), want)));
            }
        });
    }

    #[test]
    fn thai_breaks_between_words_only() {
        let text = cps("ภาษาไทยเป็นภาษา and");
        let mut b = crate::linebreak::line_breaks(&text);
        assert!(b[..15].iter().all(|&x| x == crate::linebreak::NO_BREAK), "the control: the plain rules find no words");
        word_breaks(&text, &mut b);
        if icu::words(&text[..15]).is_empty() {
            return; // no ICU here
        }
        let at: Vec<usize> = (0..15).filter(|&i| b[i] != crate::linebreak::NO_BREAK).map(|i| i + 1).collect();
        assert_eq!(at, [4, 7, 11]); // language, Thai, is, language
    }
}
