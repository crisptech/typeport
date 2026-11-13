//! Runs every line of the Unicode Consortium's LineBreakTest.txt through the line breaker.
//!
//! The data file is not part of the repository. The test reads it from the folder named by
//! TYPEPORT_UCD, or from work/unicode; without the file it reports itself as not run.

use std::path::PathBuf;

use typeport::linebreak::{line_breaks, NO_BREAK};

fn ucd() -> PathBuf {
    match std::env::var_os("TYPEPORT_UCD") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("work").join("unicode"),
    }
}

/// (code points, break allowed after each code point) for one test line.
fn parse(line: &str) -> Option<(Vec<u32>, Vec<bool>)> {
    let data = line.split('#').next()?.trim();
    if data.is_empty() {
        return None;
    }
    let mut cps = Vec::new();
    let mut breaks = Vec::new();
    for (i, token) in data.split_whitespace().enumerate() {
        if i % 2 == 0 {
            if i > 0 {
                breaks.push(token == "\u{F7}");
            }
        } else {
            cps.push(u32::from_str_radix(token, 16).ok()?);
        }
    }
    (cps.len() == breaks.len()).then_some((cps, breaks))
}

#[test]
fn unicode_line_break_test() {
    let path = ucd().join("auxiliary").join("LineBreakTest.txt");
    let Ok(text) = std::fs::read_to_string(&path) else {
        println!("LineBreakTest: NOT RUN (no data file at {})", path.display());
        return;
    };
    let (mut total, mut passed) = (0, 0);
    let mut failures = Vec::new();
    for line in text.lines() {
        let Some((cps, expected)) = parse(line) else { continue };
        total += 1;
        let got: Vec<bool> = line_breaks(&cps).iter().map(|&b| b != NO_BREAK).collect();
        if got == expected {
            passed += 1;
        } else if failures.len() < 20 {
            failures.push(line.to_string());
        }
    }
    println!("LineBreakTest: {passed} of {total} lines pass");
    for f in &failures {
        println!("  FAIL {f}");
    }
    assert!(total > 19000, "the test file is too short: {total} lines");
    assert_eq!(passed, total, "{} lines fail", total - passed);
}

#[test]
fn the_parser_can_fail() {
    // A control: a line that asks for a break inside "ab" must not pass.
    let (cps, expected) = parse("\u{D7} 0061 \u{F7} 0062 \u{F7}\t# control").unwrap();
    let got: Vec<bool> = line_breaks(&cps).iter().map(|&b| b != NO_BREAK).collect();
    assert_ne!(got, expected);
}
