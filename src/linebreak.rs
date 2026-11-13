//! Line breaking opportunities by the Unicode Line Breaking Algorithm (UAX #14, revision 57, for
//! Unicode 18.0), with the default rules LB1 to LB31 and no tailoring. The classes come from
//! `unicode_data.rs`, which `tools/gen_unicode.py` writes from the Unicode Character Database.

use crate::unicode_data::RANGES;

pub const AL: u8 = 0;
pub const BK: u8 = 1;
pub const CR: u8 = 2;
pub const LF: u8 = 3;
pub const NL: u8 = 4;
pub const SP: u8 = 5;
pub const ZW: u8 = 6;
pub const WJ: u8 = 7;
pub const GL: u8 = 8;
pub const CM: u8 = 9;
pub const ZWJ: u8 = 10;
pub const B2: u8 = 11;
pub const BA: u8 = 12;
pub const BB: u8 = 13;
pub const HY: u8 = 14;
pub const HH: u8 = 15;
pub const CB: u8 = 16;
pub const CL: u8 = 17;
pub const CP: u8 = 18;
pub const EX: u8 = 19;
pub const IN: u8 = 20;
pub const NS: u8 = 21;
pub const OP: u8 = 22;
pub const QU: u8 = 23;
pub const IS: u8 = 24;
pub const NU: u8 = 25;
pub const PO: u8 = 26;
pub const PR: u8 = 27;
pub const SY: u8 = 28;
pub const AK: u8 = 29;
pub const AP: u8 = 30;
pub const AS: u8 = 31;
pub const EB: u8 = 32;
pub const EM: u8 = 33;
pub const H2: u8 = 34;
pub const H3: u8 = 35;
pub const HL: u8 = 36;
pub const ID: u8 = 37;
pub const JL: u8 = 38;
pub const JV: u8 = 39;
pub const JT: u8 = 40;
pub const RI: u8 = 41;
pub const VF: u8 = 42;
pub const VI: u8 = 43;

pub const FLAG_EAST_ASIAN: u8 = 1;
pub const FLAG_PI: u8 = 2;
pub const FLAG_PF: u8 = 4;
pub const FLAG_PICT_UNASSIGNED: u8 = 8;

/// No break is allowed after this character.
pub const NO_BREAK: u8 = 0;
/// A line may end after this character.
pub const ALLOWED: u8 = 1;
/// A line must end after this character.
pub const MANDATORY: u8 = 2;

/// The line breaking class of a code point as rule LB1 resolves it, and its flags.
pub fn class_of(cp: u32) -> (u8, u8) {
    let (mut lo, mut hi) = (0usize, RANGES.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (first, last, class, flags) = RANGES[mid];
        if cp < first {
            hi = mid;
        } else if cp > last {
            lo = mid + 1;
        } else {
            return (class, flags);
        }
    }
    (AL, 0)
}

/// One character with the combining marks that rule LB9 attaches to it.
#[derive(Clone, Copy)]
struct Unit {
    class: u8,
    flags: u8,
    /// Index of the last code point of the unit.
    last: u32,
    /// The unit's last code point is a zero width joiner (LB8a).
    ends_zwj: bool,
    /// The base character is U+25CC DOTTED CIRCLE (LB28a).
    dotted_circle: bool,
}

fn units(text: &[u32]) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::with_capacity(text.len());
    for (i, &cp) in text.iter().enumerate() {
        let (class, flags) = class_of(cp);
        if class == CM || class == ZWJ {
            // LB9: a mark joins the character before it, unless that is a break or a space.
            if let Some(prev) = out.last_mut() {
                if !matches!(prev.class, BK | CR | LF | NL | SP | ZW) {
                    prev.last = i as u32;
                    prev.ends_zwj = class == ZWJ;
                    continue;
                }
            }
            // LB10: a mark with nothing to join acts like a letter.
            out.push(Unit { class: AL, flags, last: i as u32, ends_zwj: class == ZWJ, dotted_circle: false });
            continue;
        }
        out.push(Unit { class, flags, last: i as u32, ends_zwj: false, dotted_circle: cp == 0x25CC });
    }
    out
}

fn east_asian(u: &Unit) -> bool {
    u.flags & FLAG_EAST_ASIAN != 0
}

fn alpha(c: u8) -> bool {
    c == AL || c == HL
}

/// AK, the dotted circle, or AS (LB28a).
fn aksara(u: &Unit) -> bool {
    u.class == AK || u.class == AS || u.dotted_circle
}

/// The break between unit `j - 1` and unit `j` (1 <= j < units.len()).
fn between(u: &[Unit], j: usize) -> u8 {
    let before = &u[j - 1];
    let after = &u[j];
    let (a, b) = (before.class, after.class);
    let next = u.get(j + 1);
    let before2 = if j >= 2 { Some(&u[j - 2]) } else { None };
    // LB4, LB5
    if a == BK || (a == CR && b != LF) || a == LF || a == NL {
        return MANDATORY;
    }
    if a == CR {
        return NO_BREAK;
    }
    // LB6, LB7
    if matches!(b, BK | CR | LF | NL | SP | ZW) {
        return NO_BREAK;
    }
    // The last unit before any run of spaces that ends at the break.
    let mut k = j - 1;
    while k > 0 && u[k].class == SP {
        k -= 1;
    }
    let spaces = a == SP;
    let base = &u[k]; // may be a space when the text starts with spaces
    // LB8
    if base.class == ZW {
        return ALLOWED;
    }
    // LB8a
    if before.ends_zwj {
        return NO_BREAK;
    }
    // LB11, LB12
    if a == WJ || b == WJ || a == GL {
        return NO_BREAK;
    }
    // LB12a
    if b == GL && !matches!(a, SP | HY | HH) {
        return NO_BREAK;
    }
    // LB13
    if matches!(b, CL | CP | EX | SY) {
        return NO_BREAK;
    }
    // LB14
    if base.class == OP {
        return NO_BREAK;
    }
    // LB15a
    if base.class == QU && base.flags & FLAG_PI != 0 {
        let opens = k == 0 || matches!(u[k - 1].class, BK | CR | LF | NL | OP | QU | GL | SP | ZW);
        if opens {
            return NO_BREAK;
        }
    }
    // LB15b
    if b == QU && after.flags & FLAG_PF != 0 {
        let closes = match next {
            None => true,
            Some(n) => matches!(n.class, SP | GL | WJ | CL | QU | CP | EX | IS | SY | BK | CR | LF | NL | ZW),
        };
        if closes {
            return NO_BREAK;
        }
    }
    // LB15c
    if a == SP && b == IS && next.is_some_and(|n| n.class == NU) {
        return ALLOWED;
    }
    // LB15d
    if b == IS {
        return NO_BREAK;
    }
    // LB16
    if b == NS && matches!(base.class, CL | CP) {
        return NO_BREAK;
    }
    // LB17
    if b == B2 && base.class == B2 {
        return NO_BREAK;
    }
    // LB18
    if spaces {
        return ALLOWED;
    }
    // LB19
    if b == QU && after.flags & FLAG_PI == 0 {
        return NO_BREAK;
    }
    if a == QU && before.flags & FLAG_PF == 0 {
        return NO_BREAK;
    }
    // LB19a
    if b == QU && (!east_asian(before) || next.is_none_or(|n| !east_asian(n))) {
        return NO_BREAK;
    }
    if a == QU && (!east_asian(after) || before2.is_none_or(|p| !east_asian(p))) {
        return NO_BREAK;
    }
    // LB20
    if a == CB || b == CB {
        return ALLOWED;
    }
    // LB20a
    if matches!(a, HY | HH) && alpha(b) {
        let starts = match before2 {
            None => true,
            Some(p) => matches!(p.class, BK | CR | LF | NL | SP | ZW | CB | GL),
        };
        if starts {
            return NO_BREAK;
        }
    }
    // LB21
    if matches!(b, BA | HH | HY | NS) || a == BB {
        return NO_BREAK;
    }
    // LB21a
    if matches!(a, HY | HH) && b != HL && before2.is_some_and(|p| p.class == HL) {
        return NO_BREAK;
    }
    // LB21b
    if a == SY && b == HL {
        return NO_BREAK;
    }
    // LB22
    if b == IN {
        return NO_BREAK;
    }
    // LB23
    if (alpha(a) && b == NU) || (a == NU && alpha(b)) {
        return NO_BREAK;
    }
    // LB23a
    if (a == PR && matches!(b, ID | EB | EM)) || (matches!(a, ID | EB | EM) && b == PO) {
        return NO_BREAK;
    }
    // LB24
    if (matches!(a, PR | PO) && alpha(b)) || (alpha(a) && matches!(b, PR | PO)) {
        return NO_BREAK;
    }
    // LB25
    if matches!(b, PO | PR) {
        let mut m = j - 1;
        if matches!(u[m].class, CL | CP) && m > 0 {
            m -= 1;
        }
        while m > 0 && matches!(u[m].class, SY | IS) {
            m -= 1;
        }
        if u[m].class == NU {
            return NO_BREAK;
        }
    }
    if matches!(a, PO | PR) {
        if b == NU {
            return NO_BREAK;
        }
        if b == OP {
            if let Some(n) = next {
                if n.class == NU || (n.class == IS && u.get(j + 2).is_some_and(|x| x.class == NU)) {
                    return NO_BREAK;
                }
            }
        }
    }
    if b == NU {
        if matches!(a, HY | IS) {
            return NO_BREAK;
        }
        let mut m = j - 1;
        while m > 0 && matches!(u[m].class, SY | IS) {
            m -= 1;
        }
        if u[m].class == NU {
            return NO_BREAK;
        }
    }
    // LB26
    if (a == JL && matches!(b, JL | JV | H2 | H3)) || (matches!(a, JV | H2) && matches!(b, JV | JT)) || (matches!(a, JT | H3) && b == JT) {
        return NO_BREAK;
    }
    // LB27
    if (matches!(a, JL | JV | JT | H2 | H3) && b == PO) || (a == PR && matches!(b, JL | JV | JT | H2 | H3)) {
        return NO_BREAK;
    }
    // LB28
    if alpha(a) && alpha(b) {
        return NO_BREAK;
    }
    // LB28a
    if a == AP && aksara(after) {
        return NO_BREAK;
    }
    if aksara(before) && matches!(b, VF | VI) {
        return NO_BREAK;
    }
    if a == VI && (b == AK || after.dotted_circle) && before2.is_some_and(aksara) {
        return NO_BREAK;
    }
    if aksara(before) && aksara(after) && next.is_some_and(|n| n.class == VF) {
        return NO_BREAK;
    }
    // LB29
    if a == IS && alpha(b) {
        return NO_BREAK;
    }
    // LB30
    if (alpha(a) || a == NU) && b == OP && !east_asian(after) {
        return NO_BREAK;
    }
    if a == CP && !east_asian(before) && (alpha(b) || b == NU) {
        return NO_BREAK;
    }
    // LB30a
    if a == RI && b == RI {
        let mut count = 0;
        let mut m = j;
        while m > 0 && u[m - 1].class == RI {
            count += 1;
            m -= 1;
        }
        if count % 2 == 1 {
            return NO_BREAK;
        }
    }
    // LB30b
    if b == EM && (a == EB || before.flags & FLAG_PICT_UNASSIGNED != 0) {
        return NO_BREAK;
    }
    // LB31
    ALLOWED
}

/// For each code point of `text`: whether a line may ([`ALLOWED`]) or must ([`MANDATORY`]) end
/// after it, or may not ([`NO_BREAK`]). The last code point is always [`MANDATORY`] (LB3).
pub fn line_breaks(text: &[u32]) -> Vec<u8> {
    let mut out = vec![NO_BREAK; text.len()];
    if text.is_empty() {
        return out;
    }
    let u = units(text);
    for j in 1..u.len() {
        out[u[j - 1].last as usize] = between(&u, j);
    }
    out[text.len() - 1] = MANDATORY;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn breaks(s: &str) -> Vec<u8> {
        line_breaks(&s.chars().map(|c| c as u32).collect::<Vec<_>>())
    }

    #[test]
    fn classes_of_common_characters() {
        assert_eq!(class_of(0x20).0, SP);
        assert_eq!(class_of(0x41).0, AL);
        assert_eq!(class_of(0x2D).0, HY);
        assert_eq!(class_of(0xA0).0, GL);
        assert_eq!(class_of(0x4E00), (ID, FLAG_EAST_ASIAN));
        assert_eq!(class_of(0x10FFFF).0, AL);
    }

    #[test]
    fn breaks_after_spaces_and_hyphens() {
        // "ab cd-ef": after the space (LB18) and after the hyphen (LB31), nowhere else.
        assert_eq!(breaks("ab cd-ef"), vec![0, 0, 1, 0, 0, 1, 0, 2]);
    }

    #[test]
    fn no_break_space_and_newline() {
        // U+00A0 is GL (LB12); a line feed is a mandatory break (LB5).
        assert_eq!(breaks("a\u{A0}b\nc"), vec![0, 0, 0, 2, 2]);
    }

    #[test]
    fn numbers_stay_whole() {
        // LB25: "$1,234.50" has no break inside; LB13 keeps the closing bracket.
        assert_eq!(breaks("($1,234.50)"), vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
    }

    #[test]
    fn empty_text() {
        assert!(breaks("").is_empty());
    }
}
