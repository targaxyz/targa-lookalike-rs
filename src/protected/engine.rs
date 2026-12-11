//! The matcher behind [`Protected`](crate::Protected): comparison keys, the
//! hashed index of protected entries, and the search for the entry a
//! candidate copies.
//!
//! Every protected entry is stored under two comparison keys. A candidate is
//! turned into the same kind of keys and looked up, so finding an exact,
//! look-alike or separator match costs the same whatever the length of the
//! list. Words and digits around a name are taken off the candidate, not
//! tried per entry, and typos are found through an index of the keys with
//! one or two letters deleted.

use std::collections::HashMap;

use crate::text::casefold;
use crate::{distance, tables};

/// Longest candidate and longest protected entry, in characters. Longer
/// candidates are cut here; longer entries are not protected.
pub(crate) const MAX_CHARS: usize = 128;

/// Longest comparison key. One character can stand for up to 18 (the
/// longest prototype in the confusables data), so keys are capped too.
const MAX_KEY: usize = 512;

/// Typos are searched for keys of at most this many characters.
const TYPO_MAX_KEY: usize = 64;

/// At most this many entries are compared letter by letter per typo lookup.
const TYPO_MAX_VERIFY: usize = 64;

/// At most this many "name with words taken off" forms get a typo lookup.
const TYPO_MAX_CORES: usize = 8;

/// How a string is read when its key is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// Case-folded first: what the string says, whatever its capitals.
    Folded,
    /// As written: a capital "I" is drawn like a small "l", a capital "L"
    /// is like neither.
    Visual,
    /// As written, but capital "I" and "L" are the letters they are. For
    /// names typed in capitals: "ВILL" with a Cyrillic "В".
    Capitals,
    /// As [`Reading::Capitals`], for a string in capitals throughout: a
    /// small "l" among them stands for a capital "I" ("BlNANCE").
    Shouted,
}

/// A comparison key with, for each key character, where it came from.
#[derive(Debug, Clone, Default)]
pub(crate) struct Keyed {
    pub(crate) key: Vec<char>,
    /// Index in the original characters of the source of each key character.
    pub(crate) src: Vec<u16>,
    /// Index of the last original character behind each key character:
    /// the same as `src` unless two letters were folded into one.
    pub(crate) last: Vec<u16>,
    /// The source of the key character is a digit.
    pub(crate) digit: Vec<bool>,
    /// Number of letters and digits in the original.
    pub(crate) letters: usize,
}

fn folded(ch: char) -> (&'static str, Option<char>) {
    if ch.is_ascii() {
        ("", Some(ch.to_ascii_lowercase()))
    } else {
        match tables::case_fold(ch) {
            Some(s) => (s, None),
            None => ("", Some(ch)),
        }
    }
}

fn each_folded(ch: char, mut f: impl FnMut(char)) {
    let (many, one) = folded(ch);
    many.chars().chain(one).for_each(&mut f);
}

fn each_prototype(ch: char, mut f: impl FnMut(char)) {
    match tables::prototype(ch) {
        Some(p) => p.chars().for_each(&mut f),
        None => f(ch),
    }
}

/// Canonical decomposition of one character without its marks.
fn each_base(ch: char, mut f: impl FnMut(char)) {
    if ch.is_ascii() {
        f(ch);
        return;
    }
    let mut buf = [0u8; 4];
    for part in crate::text::nfd(ch.encode_utf8(&mut buf)).chars() {
        if tables::combining_class(part) == 0 && !tables::is_default_ignorable(part) {
            f(part);
        }
    }
}

/// Digits that stand in for letters in handles ("supp0rt" and "adm1n" are
/// covered by the confusables data: "0" is drawn like "O", "1" like "l").
fn leet(ch: char, one_as_i: bool) -> char {
    match ch {
        '3' => 'e',
        '4' => 'a',
        '5' => 's',
        '7' => 't',
        '8' => 'b',
        '1' if one_as_i => 'i',
        _ => ch,
    }
}

/// Key characters for one base character, drawn as written.
fn visual(ch: char, one_as_i: bool, keep_capital_l: bool, out: &mut Vec<char>) {
    each_prototype(leet(ch, one_as_i), |q| {
        if q == 'L' && keep_capital_l {
            out.push('L');
            return;
        }
        each_folded(q, |x| {
            each_prototype(x, |y| {
                each_base(y, |z| {
                    each_folded(z, |c| {
                        if is_letter(c) {
                            out.push(c);
                        }
                    });
                });
            });
        });
    });
}

/// True for what a key is made of: letters and digits; characters of a
/// script that are drawn like one (a Kangxi radical for a Han character);
/// and the marks that spell a word in its script (the vowel signs of
/// Devanagari or Thai), as opposed to accents and tone marks.
pub(crate) fn is_letter(ch: char) -> bool {
    if ch.is_ascii() {
        return ch.is_ascii_alphanumeric();
    }
    if tables::is_alnum(ch) {
        return true;
    }
    if tables::script_id(ch).is_none() {
        return false;
    }
    if tables::is_mark(ch) {
        return tables::combining_class(ch) == 0;
    }
    tables::prototype(ch).is_some_and(|p| p.chars().any(tables::is_alnum))
}

/// Two plain letters drawn like one. Keys hold the single letter, so that
/// "rn" and "m" compare equal and a typo is still one edit.
fn pair(a: char, b: char) -> Option<char> {
    match (a, b) {
        ('r', 'n') => Some('m'),
        ('v', 'v') => Some('w'),
        ('c', 'l') => Some('d'),
        _ => None,
    }
}

/// The comparison key of `chars`: separators, marks and invisible characters
/// dropped, every letter replaced by what it is drawn like.
pub(crate) fn keyed(chars: &[char], reading: Reading, one_as_i: bool) -> Keyed {
    let mut out = Keyed::default();
    let mut piece = Vec::new();
    for (index, &ch) in chars.iter().enumerate().take(usize::from(u16::MAX)) {
        if !is_letter(ch) {
            continue;
        }
        piece.clear();
        each_base(ch, |b| match reading {
            Reading::Folded => each_folded(b, |f| visual(f, one_as_i, false, &mut piece)),
            Reading::Visual if b == 'L' => piece.push('L'),
            Reading::Visual => visual(b, one_as_i, true, &mut piece),
            Reading::Capitals | Reading::Shouted if b == 'I' => piece.push('i'),
            Reading::Capitals | Reading::Shouted if b == 'L' => piece.push('l'),
            Reading::Shouted if b == 'l' => piece.push('i'),
            Reading::Capitals | Reading::Shouted => visual(b, one_as_i, false, &mut piece),
        });
        if piece.is_empty() {
            continue;
        }
        if out.key.len() + piece.len() > MAX_KEY {
            break;
        }
        out.letters += 1;
        for &c in &piece {
            // "m" comes out of the data as "rn"; fold the pairs back.
            let joined = out.key.last().and_then(|&last| pair(last, c));
            match (joined, out.key.last_mut(), out.last.last_mut()) {
                (Some(one), Some(key), Some(last)) => {
                    *key = one;
                    *last = index as u16;
                }
                _ => {
                    out.key.push(c);
                    out.src.push(index as u16);
                    out.last.push(index as u16);
                    out.digit.push(ch.is_numeric());
                }
            }
        }
    }
    out
}

/// One protected entry as the index holds it.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    /// The entry as compared: trimmed, without a leading "@".
    pub(crate) text: Vec<char>,
    /// Index of the entry in the list given to `Protected::new`.
    pub(crate) entry: u32,
    /// A short name or a common first name: honest people share it.
    pub(crate) weak: bool,
    /// Number of letters and digits.
    pub(crate) letters: usize,
    /// Keys read [`Reading::Folded`] and [`Reading::Visual`].
    keys: [Vec<char>; 2],
}

/// How a candidate matches an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HitKind {
    /// The same string, ignoring case.
    Identical,
    /// The same key: look-alike characters or different separators.
    Exact,
    /// The same key once words and digits are taken off the candidate.
    Affix,
    /// One or two edits away, possibly after taking words and digits off.
    Typo,
}

/// A step of a run of affixes: the word used, or a digit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Word(u32),
    Digit,
}

/// What the search found.
#[derive(Debug, Clone)]
pub(crate) struct Hit {
    pub(crate) item: u32,
    pub(crate) kind: HitKind,
    pub(crate) reading: Reading,
    /// The candidate's key under `reading`.
    pub(crate) cand: Keyed,
    /// The part of the candidate's key that matches the entry.
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// Affix steps before and after that part, each with its key range.
    pub(crate) before: Vec<(Step, usize, usize)>,
    pub(crate) after: Vec<(Step, usize, usize)>,
    /// Edits between that part and the entry's key (0 unless a typo).
    pub(crate) distance: usize,
}

/// Affix words as compared, with the word as given for messages.
#[derive(Debug, Clone, Default)]
pub(crate) struct Affixes {
    pub(crate) keys: Vec<Vec<char>>,
    pub(crate) words: Vec<String>,
}

impl Affixes {
    pub(crate) fn new<'a>(words: impl Iterator<Item = &'a str>) -> Self {
        let mut out = Affixes::default();
        for word in words {
            let chars: Vec<char> = casefold(word).chars().take(MAX_CHARS).collect();
            let key = keyed(&chars, Reading::Folded, false).key;
            if !key.is_empty() && !out.keys.contains(&key) {
                out.keys.push(key);
                out.words.push(chars.into_iter().collect());
            }
        }
        out
    }
}

/// Where a "name with affixes taken off" may start and end in a key.
struct Cores {
    /// `starts[k]`: the key up to `k` is a run of affixes; the last step.
    starts: Vec<Option<(usize, Step)>>,
    /// `ends[j]`: the key from `j` is a run of affixes; the first step.
    ends: Vec<Option<(usize, Step)>>,
}

impl Cores {
    fn new(cand: &Keyed, affixes: &Affixes) -> Self {
        let key = &cand.key;
        let n = key.len();
        let mut starts = vec![None; n + 1];
        let mut ends = vec![None; n + 1];
        // The step stored for the two ends of the key is never read.
        starts[0] = Some((0, Step::Digit));
        ends[n] = Some((n, Step::Digit));
        let mut todo = vec![0];
        while let Some(i) = todo.pop() {
            let mut reach = |k: usize, step: Step, todo: &mut Vec<usize>| {
                if k < n && starts[k].is_none() {
                    starts[k] = Some((i, step));
                    todo.push(k);
                }
            };
            if cand.digit[i] {
                // All key characters of one digit go together.
                let mut k = i + 1;
                while k < n && cand.src[k] == cand.src[i] {
                    k += 1;
                }
                reach(k, Step::Digit, &mut todo);
            }
            for (id, a) in affixes.keys.iter().enumerate() {
                if key[i..].starts_with(a) {
                    reach(i + a.len(), Step::Word(id as u32), &mut todo);
                }
            }
        }
        let mut todo = vec![n];
        while let Some(j) = todo.pop() {
            let mut reach = |k: usize, step: Step, todo: &mut Vec<usize>| {
                if k > 0 && ends[k].is_none() {
                    ends[k] = Some((j, step));
                    todo.push(k);
                }
            };
            if cand.digit[j - 1] {
                let mut k = j - 1;
                while k > 0 && cand.src[k - 1] == cand.src[j - 1] {
                    k -= 1;
                }
                reach(k, Step::Digit, &mut todo);
            }
            for (id, a) in affixes.keys.iter().enumerate() {
                if a.len() < j && key[..j].ends_with(a) {
                    reach(j - a.len(), Step::Word(id as u32), &mut todo);
                }
            }
        }
        Cores { starts, ends }
    }

    /// Every core but the whole key, as (start, end).
    fn pairs(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let n = self.starts.len() - 1;
        let starts = (0..n).filter(|&i| self.starts[i].is_some());
        starts.flat_map(move |i| {
            (i + 1..=n)
                .filter(move |&j| self.ends[j].is_some() && (i, j) != (0, n))
                .map(move |j| (i, j))
        })
    }

    /// The affix steps before `start` and after `end`, in reading order.
    #[allow(clippy::type_complexity)]
    fn steps(
        &self,
        start: usize,
        end: usize,
    ) -> (Vec<(Step, usize, usize)>, Vec<(Step, usize, usize)>) {
        let mut before = Vec::new();
        let mut k = start;
        while k > 0 {
            let Some((from, step)) = self.starts[k] else {
                break;
            };
            before.push((step, from, k));
            k = from;
        }
        before.reverse();
        let mut after = Vec::new();
        let n = self.ends.len() - 1;
        let mut j = end;
        while j < n {
            let Some((to, step)) = self.ends[j] else {
                break;
            };
            after.push((step, j, to));
            j = to;
        }
        (before, after)
    }
}

/// Continues an FNV-1a hash over `part`.
fn hash(mut h: u64, part: &[char]) -> u64 {
    for &ch in part {
        h = (h ^ u64::from(u32::from(ch))).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Hashes of `key` with up to `deletions` characters left out.
fn neighbourhood(seed: u64, key: &[char], deletions: usize, mut f: impl FnMut(u64)) {
    let start = 0xcbf2_9ce4_8422_2325 ^ seed;
    f(hash(start, key));
    if deletions == 0 {
        return;
    }
    let mut before = start;
    for i in 0..key.len() {
        // `before` is the hash of key[..i].
        f(hash(before, &key[i + 1..]));
        if deletions >= 2 {
            let mut between = before;
            for j in i + 1..key.len() {
                // `between` is the hash of key[..j] without key[i].
                f(hash(between, &key[j + 1..]));
                between = hash(between, &key[j..=j]);
            }
        }
        before = hash(before, &key[i..=i]);
    }
}

/// The hashed index of protected entries.
#[derive(Debug, Clone, Default)]
pub(crate) struct Index {
    pub(crate) items: Vec<Item>,
    /// Case-folded text -> item.
    plain: HashMap<String, u32>,
    /// Key -> items, one map per reading.
    keys: [HashMap<Vec<char>, Vec<u32>>; 2],
    /// `lens[n]`: some key has `n` characters.
    lens: Vec<bool>,
    /// (Hash of a key with letters deleted, item), sorted, for typos.
    typo: Vec<(u64, u32)>,
    typo_distance: usize,
    /// The `max` the typo index was last built for.
    typo_built: Option<usize>,
}

/// Which of the two stored keys a reading of the candidate is compared to.
fn slot(reading: Reading) -> usize {
    match reading {
        Reading::Folded | Reading::Capitals | Reading::Shouted => 0,
        Reading::Visual => 1,
    }
}

/// Edits allowed for an entry of `letters` letters: none below five, where
/// names collide with ordinary words; one up to nine; two from ten on.
pub(crate) fn allowed_edits(letters: usize, weak: bool, max: usize) -> usize {
    let by_length = match letters {
        0..=4 => 0,
        5..=9 => 1,
        _ => 2,
    };
    if weak {
        0
    } else {
        by_length.min(max)
    }
}

impl Index {
    /// Adds an entry unless the same text (ignoring case) is there already.
    /// Returns the item it is stored as.
    pub(crate) fn add(&mut self, text: &str, entry: u32, weak: impl Fn(&str, usize) -> bool) {
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() || chars.len() > MAX_CHARS {
            return;
        }
        let plain = casefold(text);
        if self.plain.contains_key(&plain) {
            return;
        }
        let folded = keyed(&chars, Reading::Folded, false);
        if folded.key.is_empty() {
            return;
        }
        let visual = keyed(&chars, Reading::Visual, false);
        let id = self.items.len() as u32;
        for (slot, key) in [&folded.key, &visual.key].into_iter().enumerate() {
            self.keys[slot].entry(key.clone()).or_default().push(id);
            if self.lens.len() <= key.len() {
                self.lens.resize(key.len() + 1, false);
            }
            self.lens[key.len()] = true;
        }
        self.items.push(Item {
            weak: weak(&plain, folded.letters),
            letters: folded.letters,
            text: chars,
            entry,
            keys: [folded.key, visual.key],
        });
        self.plain.insert(plain, id);
        self.typo_built = None;
    }

    /// Builds the typo index for typos of up to `max` edits.
    pub(crate) fn index_typos(&mut self, max: usize) {
        if self.typo_built == Some(max) {
            return;
        }
        self.typo_built = Some(max);
        self.typo.clear();
        self.typo_distance = 0;
        for (id, item) in self.items.iter().enumerate() {
            let allowed = allowed_edits(item.letters, item.weak, max);
            if allowed == 0 {
                continue;
            }
            for (slot, key) in item.keys.iter().enumerate() {
                if key.len() > TYPO_MAX_KEY || (slot == 1 && *key == item.keys[0]) {
                    continue;
                }
                self.typo_distance = self.typo_distance.max(allowed);
                let typo = &mut self.typo;
                neighbourhood(slot as u64, key, allowed, |h| typo.push((h, id as u32)));
            }
        }
        self.typo.sort_unstable();
        self.typo.dedup();
        self.typo.shrink_to_fit();
    }

    pub(crate) fn item(&self, id: u32) -> &Item {
        &self.items[id as usize]
    }

    /// The item with this text, ignoring case.
    pub(crate) fn identical(&self, plain: &str) -> Option<u32> {
        self.plain.get(plain).copied()
    }

    fn lookup(&self, reading: Reading, key: &[char]) -> Option<u32> {
        self.keys[slot(reading)].get(key)?.first().copied()
    }

    /// The closest entry within its allowed number of edits of `key`.
    fn near(&self, reading: Reading, key: &[char], max: usize) -> Option<(u32, usize)> {
        if key.len() < 4 || key.len() > TYPO_MAX_KEY || self.typo_distance == 0 {
            return None;
        }
        let slot = slot(reading);
        let mut seen: Vec<u32> = Vec::new();
        neighbourhood(slot as u64, key, self.typo_distance.min(max), |h| {
            let from = self.typo.partition_point(|&(other, _)| other < h);
            for &(_, id) in self.typo[from..]
                .iter()
                .take_while(|&&(other, _)| other == h)
            {
                if seen.len() < TYPO_MAX_VERIFY && !seen.contains(&id) {
                    seen.push(id);
                }
            }
        });
        let mut best: Option<(u32, usize)> = None;
        for id in seen {
            let item = self.item(id);
            let allowed = allowed_edits(item.letters, item.weak, max);
            let d = distance::prefix_distances(key, &item.keys[slot], allowed)
                .pop()
                .unwrap_or(usize::MAX);
            if (1..=allowed).contains(&d) && best.map_or(true, |(b, bd)| (d, id) < (bd, b)) {
                best = Some((id, d));
            }
        }
        best
    }

    /// The entry `chars` copies, if any. `typos` is the largest number of
    /// edits to look for; 0 skips the typo search.
    pub(crate) fn search(&self, chars: &[char], affixes: &Affixes, typos: usize) -> Option<Hit> {
        if self.items.is_empty() {
            return None;
        }
        let plain = casefold(&chars.iter().collect::<String>());
        let hit = |item, kind, reading, cand: &Keyed, start, end, distance| Hit {
            item,
            kind,
            reading,
            cand: cand.clone(),
            start,
            end,
            before: Vec::new(),
            after: Vec::new(),
            distance,
        };
        // A digit one can stand for "l" (as drawn) or for "i".
        let has_one = chars.contains(&'1');
        // In capitals throughout, but for small "l"s.
        let shouted = chars.iter().any(char::is_ascii_uppercase)
            && !chars.iter().any(|c| c.is_lowercase() && *c != 'l');
        let capitals = if shouted {
            Reading::Shouted
        } else {
            Reading::Capitals
        };
        let mut readings: Vec<(Reading, Keyed)> = Vec::with_capacity(5);
        for (reading, one_as_i) in [
            (Reading::Folded, false),
            (Reading::Visual, false),
            (capitals, false),
            (Reading::Visual, true),
            (capitals, true),
        ] {
            if one_as_i && !has_one {
                continue;
            }
            let cand = keyed(chars, reading, one_as_i);
            let seen = readings
                .iter()
                .any(|(r, k)| slot(*r) == slot(reading) && k.key == cand.key);
            if !cand.key.is_empty() && !seen {
                readings.push((reading, cand));
            }
        }
        if let Some(item) = self.identical(&plain) {
            let (reading, cand) = readings.first()?;
            return Some(hit(
                item,
                HitKind::Identical,
                *reading,
                cand,
                0,
                cand.key.len(),
                0,
            ));
        }
        for (reading, cand) in &readings {
            if let Some(item) = self.lookup(*reading, &cand.key) {
                return Some(hit(
                    item,
                    HitKind::Exact,
                    *reading,
                    cand,
                    0,
                    cand.key.len(),
                    0,
                ));
            }
        }
        let cores: Vec<Cores> = readings
            .iter()
            .map(|(_, cand)| Cores::new(cand, affixes))
            .collect();
        // The longest core that is an entry: the most specific match.
        let mut best: Option<(usize, u32, usize, usize)> = None;
        for (at, (reading, cand)) in readings.iter().enumerate() {
            for (i, j) in cores[at].pairs() {
                let len = j - i;
                if !self.lens.get(len).copied().unwrap_or(false) {
                    continue;
                }
                if best.is_some_and(|(_, _, bi, bj)| bj - bi > len) {
                    continue;
                }
                if let Some(item) = self.lookup(*reading, &cand.key[i..j]) {
                    let better = best.map_or(true, |(_, b, bi, bj)| {
                        (bj - bi, std::cmp::Reverse(b)) < (len, std::cmp::Reverse(item))
                    });
                    if better {
                        best = Some((at, item, i, j));
                    }
                }
            }
        }
        if let Some((at, item, i, j)) = best {
            let (reading, cand) = &readings[at];
            let mut found = hit(item, HitKind::Affix, *reading, cand, i, j, 0);
            (found.before, found.after) = cores[at].steps(i, j);
            return Some(found);
        }
        if typos == 0 {
            return None;
        }
        let mut best: Option<(usize, u32, usize, usize, usize)> = None;
        for (at, (reading, cand)) in readings.iter().enumerate() {
            if matches!(reading, Reading::Capitals | Reading::Shouted) {
                continue;
            }
            let n = cand.key.len();
            let whole = std::iter::once((0, n));
            // Shortest cores first: the most words taken off.
            let mut parts: Vec<(usize, usize)> = cores[at].pairs().collect();
            parts.sort_by_key(|&(i, j)| j - i);
            for (i, j) in whole.chain(parts.into_iter().take(TYPO_MAX_CORES)) {
                if let Some((item, d)) = self.near(*reading, &cand.key[i..j], typos) {
                    // Fewest edits, then the fewest words taken off.
                    let rank = (d, n - (j - i), item);
                    if best.map_or(true, |(_, b, bi, bj, bd)| rank < (bd, n - (bj - bi), b)) {
                        best = Some((at, item, i, j, d));
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        let (at, item, i, j, d) = best?;
        let (reading, cand) = &readings[at];
        let mut found = hit(item, HitKind::Typo, *reading, cand, i, j, d);
        (found.before, found.after) = cores[at].steps(i, j);
        Some(found)
    }

    /// The entry's key that a hit under `reading` was compared to.
    pub(crate) fn key_of(&self, item: u32, reading: Reading) -> Keyed {
        let reading = match reading {
            Reading::Visual => Reading::Visual,
            _ => Reading::Folded,
        };
        keyed(&self.item(item).text, reading, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &str, reading: Reading) -> String {
        let chars: Vec<char> = s.chars().collect();
        keyed(&chars, reading, false).key.into_iter().collect()
    }

    #[test]
    fn keys_follow_how_letters_are_drawn() {
        // A capital I is drawn like a small l; a capital L is not.
        assert_eq!(key("Ian", Reading::Visual), key("lan", Reading::Visual));
        assert_ne!(key("Ian", Reading::Visual), key("Lan", Reading::Visual));
        assert_ne!(key("Ian", Reading::Folded), key("Lan", Reading::Folded));
        assert_ne!(key("ian", Reading::Visual), key("lan", Reading::Visual));
        // Capitals read as the letters they are.
        assert_eq!(key("ВILL", Reading::Capitals), key("Bill", Reading::Folded));
        assert_ne!(key("LAN", Reading::Capitals), key("Ian", Reading::Folded));
        // Digits, marks, separators and the pairs added to the data.
        assert_eq!(
            key("supp0rt", Reading::Visual),
            key("support", Reading::Visual)
        );
        assert_eq!(key("b1ll", Reading::Visual), key("bIll", Reading::Visual));
        assert_eq!(key("José", Reading::Folded), key("jose", Reading::Folded));
        assert_eq!(key("p.a_v-e l", Reading::Folded), "pavei".replace('i', "l"));
        assert_eq!(
            key("BlNANCE", Reading::Shouted),
            key("Binance", Reading::Folded)
        );
        assert_eq!(
            key("李⼩龙", Reading::Folded),
            key("李小龙", Reading::Folded)
        );
        assert_eq!(key("telegram", Reading::Folded), "telegram");
        // Vowel signs spell the word; accents and tone marks do not.
        assert_ne!(key("अमित", Reading::Folded), key("अमिता", Reading::Folded));
        assert_ne!(key("สมชาย", Reading::Folded), key("สมชย", Reading::Folded));
        assert_eq!(key("Zoë", Reading::Folded), key("Zoe", Reading::Folded));
        assert_eq!(
            key("vvindow", Reading::Folded),
            key("window", Reading::Folded)
        );
        assert_eq!(key("clean", Reading::Folded), key("dean", Reading::Folded));
        assert_eq!(
            key("telegrarn", Reading::Folded),
            key("telegram", Reading::Folded)
        );
        assert_eq!(
            key("h4ck3r", Reading::Visual),
            key("hacker", Reading::Visual)
        );
    }

    #[test]
    fn a_digit_one_reads_as_i_or_l_but_i_is_not_l() {
        let chars: Vec<char> = "adm1n".chars().collect();
        let as_i: String = keyed(&chars, Reading::Visual, true)
            .key
            .into_iter()
            .collect();
        assert_eq!(as_i, key("admin", Reading::Visual));
        assert_ne!(key("adm1n", Reading::Visual), key("admin", Reading::Visual));
        assert_eq!(key("adm1n", Reading::Visual), key("admln", Reading::Visual));
    }

    #[test]
    fn keys_are_capped() {
        let long: Vec<char> = "\u{fdfa}".repeat(MAX_CHARS).chars().collect();
        assert!(keyed(&long, Reading::Folded, false).key.len() <= MAX_KEY);
    }
}
