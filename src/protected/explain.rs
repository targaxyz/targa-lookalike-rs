//! What exactly a candidate changed to copy a protected entry: the facts
//! behind the reasons of a finding.

use super::engine::{is_letter, Affixes, Hit, HitKind, Index, Keyed, Step};
use crate::tables;
use crate::text::{casefold, nfd};

/// How one stretch of the candidate differs from the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SwapClass {
    /// A character of another script or shape: Cyrillic "а" for Latin "a".
    Confusable,
    /// One plain letter drawn like another: capital "I" for small "l".
    AsciiOne,
    /// Two plain letters drawn like one: "rn" for "m". Reported with
    /// confidence only for entries of at least this many letters.
    AsciiPair(usize),
    /// A digit for a letter: "1" for "i".
    Digit,
    /// The same letter with or without an accent mark.
    Accent,
    /// Another way to write the same letter: Persian "ی" for Arabic "ي",
    /// Turkish dotless "ı" for "i".
    Variant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Swap {
    pub(crate) cand: String,
    pub(crate) prot: String,
    pub(crate) class: SwapClass,
}

/// Separators inside the name, compared with the entry's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seps {
    /// The entry has none here; the candidate added these, this many times.
    Added(Vec<char>, usize),
    /// The entry has some; the candidate has none.
    Removed,
    /// Both have some, in different places or of different kinds; the
    /// candidate has this many more.
    Changed(usize),
}

/// The one edit of a typo. Positions index the candidate's key (`x`) or
/// the entry's key (`y`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    /// `y[0]` and `y[1]` are swapped.
    Swapped(usize, usize),
    /// `x[0]` is written twice.
    Doubled(usize),
    /// The doubled `y[0]` is written once.
    Undoubled(usize),
    /// `y[0]` is left out.
    Dropped(usize),
    /// `x[0]` is added.
    Added(usize),
    /// `x[with]` stands where `y[from]` should.
    Replaced {
        from: usize,
        with: usize,
    },
    Two,
}

/// The one edit of a typo, with the characters as they were written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Typo {
    Swapped(char, char),
    Doubled(char),
    Undoubled(char),
    Dropped(char),
    Added(char),
    Replaced { from: char, with: char },
    Two,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Facts {
    pub(crate) swaps: Vec<Swap>,
    /// Invisible characters between the letters of the name.
    pub(crate) invisible: Vec<char>,
    pub(crate) seps: Option<Seps>,
    /// Visible characters added before or after the name.
    pub(crate) edge: Vec<char>,
    /// Known words added around the name.
    pub(crate) words: Vec<String>,
    /// A word is written right against the name, with no separator.
    pub(crate) glued: bool,
    /// Digits added around the name.
    pub(crate) digits: String,
    pub(crate) edit: Option<Typo>,
    /// Scripts mixed in the candidate, when the entry mixes none.
    pub(crate) scripts: Vec<&'static str>,
}

impl Facts {
    /// True when nothing but separators inside the name differs.
    pub(crate) fn only_separators(&self) -> bool {
        self.swaps.is_empty()
            && self.invisible.is_empty()
            && self.words.is_empty()
            && self.digits.is_empty()
            && self.edit.is_none()
    }
}

/// Scripts whose letters join, where zero-width joiners are ordinary spelling.
const JOINING: [&str; 19] = [
    "Arabic",
    "Syriac",
    "Nko",
    "Mongolian",
    "Devanagari",
    "Bengali",
    "Gurmukhi",
    "Gujarati",
    "Oriya",
    "Tamil",
    "Telugu",
    "Kannada",
    "Malayalam",
    "Sinhala",
    "Khmer",
    "Myanmar",
    "Tibetan",
    "Thai",
    "Lao",
];

fn is_variation_selector(ch: char) -> bool {
    matches!(ch, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}' | '\u{180b}'..='\u{180d}' | '\u{180f}')
}

/// An accent, a tone mark or another mark that is not part of the key.
fn is_mark(ch: char) -> bool {
    !ch.is_ascii() && !is_letter(ch) && (tables::combining_class(ch) != 0 || tables::is_mark(ch))
}

/// What `ch` at `at` is, when it is neither a letter nor a mark.
enum Other {
    /// Hidden on purpose: a zero-width space between letters.
    Invisible,
    /// A visible separator, or a joiner where joiners are spelling.
    Separator,
    /// Decoration that says nothing: a variation selector after an emoji.
    Nothing,
}

fn other(chars: &[char], at: usize) -> Other {
    let ch = chars[at];
    if !tables::is_default_ignorable(ch) {
        return Other::Separator;
    }
    if is_variation_selector(ch) {
        return Other::Nothing;
    }
    if matches!(ch, '\u{200c}' | '\u{200d}') {
        // Between emoji, or after a letter of a joining script: ordinary.
        let before = chars[..at].iter().rev().find(|c| !is_mark(**c));
        let joins = match before {
            Some(&b) if is_letter(b) => {
                tables::script_id(b).is_some_and(|id| JOINING.contains(&tables::script_name(id)))
            }
            Some(_) => true,
            None => false,
        };
        if joins {
            return Other::Nothing;
        }
    }
    Other::Invisible
}

fn base(s: &str) -> String {
    casefold(&nfd(s).chars().filter(|c| !is_mark(*c)).collect::<String>())
}

fn classify(cand: &str, prot: &str) -> Option<SwapClass> {
    if casefold(cand) == casefold(prot) {
        return None;
    }
    if base(cand) == base(prot) {
        return Some(SwapClass::Accent);
    }
    if variant(cand, prot) {
        return Some(SwapClass::Variant);
    }
    if !(cand.is_ascii() && prot.is_ascii()) {
        return Some(SwapClass::Confusable);
    }
    let digit = |s: &str| s.bytes().any(|b| b.is_ascii_digit());
    if digit(cand) != digit(prot) {
        return Some(SwapClass::Digit);
    }
    if cand.len() == 1 && prot.len() == 1 {
        return Some(SwapClass::AsciiOne);
    }
    // "cl" for "d" is the weakest pair: a gap shows between the letters.
    let d = |s: &str| s.eq_ignore_ascii_case("d") || s.eq_ignore_ascii_case("cl");
    Some(SwapClass::AsciiPair(if d(cand) || d(prot) { 8 } else { 7 }))
}

/// Letters that keyboards and spelling habits of one language exchange.
const VARIANTS: [&str; 4] = ["iı", "يیىې", "كکڪ", "هھہەة"];

fn variant(cand: &str, prot: &str) -> bool {
    let one = |s: &str| {
        let mut chars = s.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) => Some(ch),
            _ => None,
        }
    };
    match (one(cand), one(prot)) {
        (Some(c), Some(p)) => VARIANTS
            .iter()
            .any(|set| set.contains(c) && set.contains(p)),
        _ => false,
    }
}

/// Letters and their marks of `chars[from..=to]`, with the accents that
/// follow the last letter.
fn letters(chars: &[char], from: usize, to: usize) -> String {
    let mut out = String::new();
    for (at, &ch) in chars.iter().enumerate().skip(from) {
        let accent = is_mark(ch) && !tables::is_default_ignorable(ch);
        if at > to && !accent {
            break;
        }
        if is_letter(ch) || accent {
            out.push(ch);
        }
    }
    out
}

fn run_end(keyed: &Keyed, at: usize, limit: usize) -> usize {
    let mut end = at + 1;
    while end < limit && keyed.src[end] == keyed.src[at] {
        end += 1;
    }
    end
}

/// Visible separators between the first and last letter of a key range,
/// each with the number of key characters before it.
fn separators(chars: &[char], keyed: &Keyed, start: usize, end: usize) -> Vec<(usize, char)> {
    let mut out = Vec::new();
    let mut k = start;
    let first = usize::from(keyed.src[start]);
    let last = usize::from(keyed.last[end - 1]);
    for at in first + 1..last {
        let ch = chars[at];
        if is_letter(ch) || is_mark(ch) || !matches!(other(chars, at), Other::Separator) {
            continue;
        }
        while k < end && usize::from(keyed.src[k]) < at {
            k += 1;
        }
        let ch = if ch.is_whitespace() { ' ' } else { ch };
        // A run of separators counts once.
        if out.last().map_or(true, |&(pos, _)| pos != k - start) {
            out.push((k - start, ch));
        }
    }
    out
}

/// Visible, non-space characters outside the first and last letter.
fn edges(chars: &[char], first: usize, last: usize) -> Vec<char> {
    let mut out = Vec::new();
    let outside = chars[..first].iter().chain(&chars[last + 1..]);
    for (at, &ch) in outside.enumerate() {
        let at = if at < first {
            at
        } else {
            at - first + last + 1
        };
        let visible = !is_letter(ch)
            && !is_mark(ch)
            && !ch.is_whitespace()
            && matches!(other(chars, at), Other::Separator);
        if visible && !out.contains(&ch) {
            out.push(ch);
        }
    }
    out
}

fn edit(x: &[char], y: &[char]) -> Edit {
    let p = x.iter().zip(y).take_while(|(a, b)| a == b).count();
    let doubled =
        |s: &[char], p: usize| (p > 0 && s[p - 1] == s[p]) || (p + 1 < s.len() && s[p + 1] == s[p]);
    if x.len() == y.len() && p < x.len() {
        if p + 1 < x.len() && x[p] == y[p + 1] && x[p + 1] == y[p] && x[p + 2..] == y[p + 2..] {
            return Edit::Swapped(p, p + 1);
        }
        if x[p + 1..] == y[p + 1..] {
            return Edit::Replaced { from: p, with: p };
        }
    } else if x.len() == y.len() + 1 && x[p + 1..] == y[p..] {
        return if doubled(x, p) {
            Edit::Doubled(p)
        } else {
            Edit::Added(p)
        };
    } else if x.len() + 1 == y.len() && x[p..] == y[p + 1..] {
        return if doubled(y, p) {
            Edit::Undoubled(p)
        } else {
            Edit::Dropped(p)
        };
    }
    Edit::Two
}

/// Works out what the candidate `chars` changed to match the hit's entry.
pub(crate) fn explain(index: &Index, hit: &Hit, chars: &[char], affixes: &Affixes) -> Facts {
    let mut facts = Facts::default();
    let item = index.item(hit.item);
    let prot = index.key_of(hit.item, hit.reading);
    let cand = &hit.cand;
    if hit.start >= hit.end || hit.end > cand.key.len() || prot.key.is_empty() {
        return facts;
    }
    let first = usize::from(cand.src[hit.start]);
    let last = usize::from(cand.last[hit.end - 1]);
    let m = prot.key.len();

    if hit.kind == HitKind::Typo {
        // Name the letters as they were written, not as the key holds them.
        let small = |c: char| c.to_lowercase().next().unwrap_or(c);
        let ours = |k: usize| {
            let at = cand.src.get(hit.start + k).map_or(0, |&s| usize::from(s));
            small(chars.get(at).copied().unwrap_or(' '))
        };
        let theirs = |k: usize| {
            let at = prot.src.get(k).map_or(0, |&s| usize::from(s));
            small(item.text.get(at).copied().unwrap_or(' '))
        };
        let found = if hit.distance == 1 {
            edit(&cand.key[hit.start..hit.end], &prot.key)
        } else {
            Edit::Two
        };
        facts.edit = Some(match found {
            Edit::Swapped(a, b) => Typo::Swapped(theirs(a), theirs(b)),
            Edit::Doubled(k) => Typo::Doubled(ours(k)),
            Edit::Undoubled(k) => Typo::Undoubled(theirs(k)),
            Edit::Dropped(k) => Typo::Dropped(theirs(k)),
            Edit::Added(k) => Typo::Added(ours(k)),
            Edit::Replaced { from, with } => Typo::Replaced {
                from: theirs(from),
                with: ours(with),
            },
            Edit::Two => Typo::Two,
        });
    } else {
        // Walk both keys in step, one stretch of equal length at a time.
        let (mut i, mut j) = (hit.start, 0);
        while i < hit.end && j < m {
            let mut ie = run_end(cand, i, hit.end);
            let mut je = run_end(&prot, j, m);
            while ie - i != je - j {
                if ie - i < je - j && ie < hit.end {
                    ie = run_end(cand, ie, hit.end);
                } else if ie - i > je - j && je < m {
                    je = run_end(&prot, je, m);
                } else {
                    break;
                }
            }
            let c = letters(chars, cand.src[i].into(), cand.last[ie - 1].into());
            let p = letters(&item.text, prot.src[j].into(), prot.last[je - 1].into());
            if let Some(class) = classify(&c, &p) {
                let swap = Swap {
                    cand: c,
                    prot: p,
                    class,
                };
                if !facts.swaps.contains(&swap) {
                    facts.swaps.push(swap);
                }
            }
            (i, j) = (ie, je);
        }
        let ours = separators(chars, cand, hit.start, hit.end);
        let theirs = separators(&item.text, &prot, 0, m);
        if ours != theirs {
            facts.seps = Some(if theirs.is_empty() {
                let mut added = Vec::new();
                for (_, ch) in &ours {
                    if !added.contains(ch) {
                        added.push(*ch);
                    }
                }
                Seps::Added(added, ours.len())
            } else if ours.is_empty() {
                Seps::Removed
            } else {
                Seps::Changed(ours.len().saturating_sub(theirs.len()))
            });
        }
    }

    for at in first + 1..last {
        let ch = chars[at];
        if matches!(other(chars, at), Other::Invisible) && !facts.invisible.contains(&ch) {
            facts.invisible.push(ch);
        }
    }

    // Is the word next to the name glued to it?
    let gap = |a: usize, b: usize| {
        chars[a..b]
            .iter()
            .any(|ch| !is_letter(*ch) && !is_mark(*ch))
    };
    if let Some(&(Step::Word(_), _, _)) = hit.before.last() {
        facts.glued |= !gap(usize::from(cand.src[hit.start - 1]), first);
    }
    if let Some(&(Step::Word(_), from, _)) = hit.after.first() {
        facts.glued |= !gap(last, usize::from(cand.src[from]));
    }
    for &(step, from, _) in hit.before.iter().chain(&hit.after) {
        match step {
            Step::Word(id) => {
                if let Some(word) = affixes.words.get(id as usize) {
                    if !facts.words.contains(word) {
                        facts.words.push(word.clone());
                    }
                }
            }
            Step::Digit => {
                if let Some(&ch) = chars.get(usize::from(cand.src[from])) {
                    facts.digits.push(ch);
                }
            }
        }
    }

    if hit.before.is_empty() && hit.after.is_empty() {
        let ours = edges(chars, first, last);
        let (pf, pl) = (usize::from(prot.src[0]), usize::from(prot.last[m - 1]));
        if !ours.is_empty() && ours != edges(&item.text, pf, pl) {
            facts.edge = ours;
        }
    }

    let core: String = chars[first..=last].iter().collect();
    let entry: String = item.text.iter().collect();
    if crate::mixed_script(&core) && !crate::mixed_script(&entry) {
        facts.scripts = crate::scripts(&core).into_iter().collect();
    }
    facts
}

/// Any character hidden anywhere in `chars`, for a candidate that differs
/// from the entry in nothing else.
pub(crate) fn hidden(chars: &[char]) -> Vec<char> {
    let mut out = Vec::new();
    for (at, &ch) in chars.iter().enumerate() {
        if tables::is_default_ignorable(ch)
            && matches!(other(chars, at), Other::Invisible)
            && !out.contains(&ch)
        {
            out.push(ch);
        }
    }
    out
}

/// How a character or a short group is named in a reason: "Cyrillic а
/// (U+0430)", "Latin a", "digit 1", "“rn”".
pub(crate) fn describe(group: &str) -> String {
    let mut chars = group.chars();
    let (Some(ch), None) = (chars.next(), chars.next()) else {
        return format!("“{group}”");
    };
    if ch.is_ascii_digit() {
        return format!("digit {ch}");
    }
    let script = tables::script_id(ch).map(tables::script_name);
    match script {
        Some(script) if ch.is_ascii() => format!("{script} {ch}"),
        Some(script) => format!("{script} {ch} (U+{:04X})", u32::from(ch)),
        None => format!("{ch} (U+{:04X})", u32::from(ch)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_edit() {
        let c = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(edit(&c("binnance"), &c("binance")), Edit::Doubled(3));
        assert_eq!(edit(&c("gogle"), &c("google")), Edit::Undoubled(2));
        assert_eq!(edit(&c("binnace"), &c("binance")), Edit::Swapped(3, 4));
        assert_eq!(edit(&c("bxnanxe"), &c("binance")), Edit::Two);
        assert_eq!(edit(&c("bniance"), &c("binance")), Edit::Swapped(1, 2));
        assert_eq!(edit(&c("binace"), &c("binance")), Edit::Dropped(4));
        assert_eq!(edit(&c("binancee"), &c("binance")), Edit::Doubled(7));
        assert_eq!(edit(&c("binancex"), &c("binance")), Edit::Added(7));
        assert_eq!(
            edit(&c("binanse"), &c("binance")),
            Edit::Replaced { from: 5, with: 5 }
        );
    }

    #[test]
    fn describes_characters() {
        assert_eq!(describe("а"), "Cyrillic а (U+0430)");
        assert_eq!(describe("a"), "Latin a");
        assert_eq!(describe("1"), "digit 1");
        assert_eq!(describe("rn"), "“rn”");
        assert_eq!(classify("I", "l"), Some(SwapClass::AsciiOne));
        assert_eq!(classify("rn", "m"), Some(SwapClass::AsciiPair(7)));
        assert_eq!(classify("cl", "d"), Some(SwapClass::AsciiPair(8)));
        assert_eq!(classify("0", "o"), Some(SwapClass::Digit));
        assert_eq!(classify("é", "e"), Some(SwapClass::Accent));
        assert_eq!(classify("е", "e"), Some(SwapClass::Confusable));
        assert_eq!(classify("A", "a"), None);
        assert_eq!(classify("ی", "ي"), Some(SwapClass::Variant));
        assert_eq!(classify("ı", "i"), Some(SwapClass::Variant));
    }
}
