//! Unicode string operations: NFD, case folding, trimming.

use crate::tables;

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = 21 * T_COUNT;
const S_COUNT: u32 = 19 * N_COUNT;

/// Normalization Form D: canonical decomposition, then canonical ordering.
pub(crate) fn nfd(s: &str) -> String {
    if s.is_ascii() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len() + s.len() / 4);
    // A run of non-starters waiting to be put in canonical order.
    let mut marks: Vec<(u8, char)> = Vec::new();
    let mut put = |ch: char, out: &mut String| {
        let class = if ch.is_ascii() {
            0
        } else {
            tables::combining_class(ch)
        };
        if class == 0 {
            flush(&mut marks, out);
            out.push(ch);
        } else {
            marks.push((class, ch));
        }
    };
    for ch in s.chars() {
        let cp = ch as u32;
        if ch.is_ascii() {
            put(ch, &mut out);
        } else if (S_BASE..S_BASE + S_COUNT).contains(&cp) {
            let index = cp - S_BASE;
            let parts = [
                L_BASE + index / N_COUNT,
                V_BASE + (index % N_COUNT) / T_COUNT,
                T_BASE + index % T_COUNT,
            ];
            let len = if index.is_multiple_of(T_COUNT) { 2 } else { 3 };
            for part in &parts[..len] {
                // Always a valid jamo; the fallback is never taken.
                put(char::from_u32(*part).unwrap_or(ch), &mut out);
            }
        } else if let Some(parts) = tables::decomposition(ch) {
            for part in parts.chars() {
                put(part, &mut out);
            }
        } else {
            put(ch, &mut out);
        }
    }
    flush(&mut marks, &mut out);
    out
}

fn flush(marks: &mut Vec<(u8, char)>, out: &mut String) {
    if marks.len() > 1 {
        marks.sort_by_key(|&(class, _)| class); // stable
    }
    out.extend(marks.drain(..).map(|(_, ch)| ch));
}

/// Full Unicode case folding, as Python's `str.casefold`.
pub(crate) fn casefold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii() {
            out.push(ch.to_ascii_lowercase());
        } else {
            match tables::case_fold(ch) {
                Some(folded) => out.push_str(folded),
                None => out.push(ch),
            }
        }
    }
    out
}

/// What Python's `str.strip()` removes.
fn is_space(ch: char) -> bool {
    matches!(
        ch,
        '\t'..='\r'
            | '\x1c'..='\x1f'
            | ' '
            | '\u{85}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// `s` without leading and trailing white space, as Python's `str.strip()`.
pub(crate) fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

#[cfg(test)]
mod tests {
    use super::{casefold, nfd, strip};

    #[test]
    fn decomposes_and_reorders() {
        assert_eq!(nfd("é"), "e\u{301}");
        assert_eq!(nfd("한"), "\u{1112}\u{1161}\u{11ab}");
        assert_eq!(nfd("가"), "\u{1100}\u{1161}");
        // Dot below (class 220) sorts before dot above (class 230).
        assert_eq!(nfd("q\u{307}\u{323}"), "q\u{323}\u{307}");
        assert_eq!(nfd("\u{1e69}"), "s\u{323}\u{307}");
    }

    #[test]
    fn folds_case_fully() {
        assert_eq!(casefold("Straße"), "strasse");
        assert_eq!(casefold("İstanbul"), "i\u{307}stanbul");
        assert_eq!(casefold("ΣΊΣΥΦΟΣ"), "σίσυφοσ");
    }

    #[test]
    fn strips_what_python_strips() {
        assert_eq!(strip(" \t\u{a0}\u{3000}a b\u{2028}\x1f\n"), "a b");
        assert_eq!(strip("\u{200b}a"), "\u{200b}a"); // zero-width space is not white space
    }

    /// The Unicode conformance test for normalization, NFD part. The file is
    /// kept in the repository but not in the published crate.
    #[test]
    fn passes_the_unicode_normalization_test() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/NormalizationTest.txt"
        );
        let Ok(file) = std::fs::read_to_string(path) else {
            eprintln!("skipped: {path} is not present");
            return;
        };
        let column = |field: &str| -> String {
            let cps = field
                .split_whitespace()
                .map(|cp| u32::from_str_radix(cp, 16).unwrap());
            cps.map(|cp| char::from_u32(cp).unwrap()).collect()
        };
        let mut listed = std::collections::HashSet::new();
        let mut part1 = false;
        let mut rows = 0;
        for line in file.lines() {
            let body = line.split('#').next().unwrap().trim();
            if body.starts_with('@') {
                part1 = body == "@Part1";
                continue;
            }
            if body.is_empty() {
                continue;
            }
            let c: Vec<String> = body.split(';').take(5).map(column).collect();
            assert_eq!(nfd(&c[0]), c[2], "{line}");
            assert_eq!(nfd(&c[1]), c[2], "{line}");
            assert_eq!(nfd(&c[2]), c[2], "{line}");
            assert_eq!(nfd(&c[3]), c[4], "{line}");
            assert_eq!(nfd(&c[4]), c[4], "{line}");
            if part1 {
                listed.extend(c[0].chars());
            }
            rows += 1;
        }
        assert!(rows > 15_000);
        // Every character not listed in part 1 is unchanged by normalization.
        for ch in ('\0'..=char::MAX).filter(|ch| !listed.contains(ch)) {
            let s = ch.to_string();
            assert_eq!(nfd(&s), s, "U+{:04X}", ch as u32);
        }
    }
}
