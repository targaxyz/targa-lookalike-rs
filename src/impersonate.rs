//! The impersonation check: does a name pass for a protected one?

use std::collections::HashSet;

use crate::text::{casefold, strip};
use crate::{distance, skeleton, tables, Match, MatchKind, Options, DEFAULT_AFFIXES};

/// Trimmed, without leading "@", case-folded.
fn plain(s: &str) -> String {
    casefold(strip(s).trim_start_matches('@'))
}

/// Comparison key: case-folded skeleton, so "0"/"O"/"o" fall together.
///
/// One step past UTS #39: "l" is folded into "i", because a digit one, a
/// lowercase L and a capital i stand in for each other in handles ("b1nance").
fn fold(s: &str) -> Vec<char> {
    casefold(&skeleton(&casefold(s)))
        .chars()
        .map(|ch| if ch == 'l' { 'i' } else { ch })
        .collect()
}

/// `s` without separators (underscores, dots, spaces, dashes, emoji...).
fn squash(s: &str) -> String {
    s.chars().filter(|&ch| tables::is_alnum(ch)).collect()
}

/// `key` and everything left of it after taking affixes off either end.
///
/// Each such core is `key[i..j]`, where `key[..i]` and `key[j..]` are runs of
/// affixes and `i < j`. Only those positions are kept: listing every core
/// would take time cubic in the length of `key`.
struct Cores {
    key: Vec<char>,
    /// `starts[i]`: a core may start at `i`.
    starts: Vec<bool>,
    /// `ends[j]`: a core may end before `j`.
    ends: Vec<bool>,
}

impl Cores {
    fn new(key: Vec<char>, affixes: &[Vec<char>]) -> Self {
        let n = key.len();
        let mut starts = vec![false; n + 1];
        let mut ends = vec![false; n + 1];
        if n > 0 {
            starts[0] = true;
            let mut todo = vec![0];
            while let Some(i) = todo.pop() {
                for a in affixes {
                    let k = i + a.len();
                    if k < n && !starts[k] && key[i..].starts_with(a) {
                        starts[k] = true;
                        todo.push(k);
                    }
                }
            }
        }
        ends[n] = true;
        let mut todo = vec![n];
        while let Some(j) = todo.pop() {
            for a in affixes {
                if a.len() < j && !ends[j - a.len()] && key[..j].ends_with(a) {
                    ends[j - a.len()] = true;
                    todo.push(j - a.len());
                }
            }
        }
        Cores { key, starts, ends }
    }

    /// Is `word` one of the cores? Linear in both lengths: every occurrence
    /// of `word` in the key is found in one pass, then checked for position.
    fn contains(&self, word: &[char]) -> bool {
        let (n, m) = (self.key.len(), word.len());
        if m == 0 || m > n {
            return false; // never called with an empty word
        }
        // Knuth-Morris-Pratt.
        let mut fail = vec![0; m];
        let mut k = 0;
        for i in 1..m {
            while k > 0 && word[i] != word[k] {
                k = fail[k - 1];
            }
            if word[i] == word[k] {
                k += 1;
            }
            fail[i] = k;
        }
        k = 0;
        for (i, &ch) in self.key.iter().enumerate() {
            while k > 0 && ch != word[k] {
                k = fail[k - 1];
            }
            if ch == word[k] {
                k += 1;
            }
            if k == m {
                let end = i + 1;
                if self.ends[end] && self.starts[end - m] {
                    return true;
                }
                k = fail[k - 1];
            }
        }
        false
    }

    /// A core 1 to `max_distance` edits from `word`; only cores whose length
    /// is within `max_distance` of it can be.
    fn near(&self, word: &[char], max_distance: usize) -> bool {
        let (n, m) = (self.key.len(), word.len());
        // No distance exceeds the longer length, so a larger limit changes nothing.
        let max_distance = max_distance.min(n.max(m));
        for i in (0..n).filter(|&i| self.starts[i]) {
            let longest = (n - i).min(m + max_distance);
            let shortest = (m - max_distance.min(m)).max(1);
            if !(shortest..=longest).any(|len| self.ends[i + len]) {
                continue; // no core of a fitting length starts here
            }
            let rows = distance::prefix_distances(&self.key[i..i + longest], word, max_distance);
            let hit = |len: usize| self.ends[i + len] && (1..=max_distance).contains(&rows[len]);
            if (shortest..=longest).any(hit) {
                return true;
            }
        }
        false
    }
}

pub(crate) fn impersonates<'a, S: AsRef<str>>(
    name: &str,
    protected: &'a [S],
    options: &Options<'_>,
) -> Option<Match<'a>> {
    let cand = plain(name);
    if cand.is_empty() {
        return None;
    }
    let affixes: HashSet<Vec<char>> = options
        .affixes
        .unwrap_or(&DEFAULT_AFFIXES)
        .iter()
        .filter(|a| !a.is_empty())
        .map(|a| fold(a))
        .filter(|a| !a.is_empty())
        .collect();
    let affixes: Vec<Vec<char>> = affixes.into_iter().collect();
    let cand_fold = fold(&cand);
    let squashed = squash(&cand);
    let cand_sq = fold(&squashed);
    let trimmed = squashed.trim_matches(|ch: char| ch.is_ascii_digit());
    let mut cores = vec![Cores::new(cand_sq.clone(), &affixes)];
    if trimmed != squashed {
        cores.push(Cores::new(fold(trimmed), &affixes));
    }
    let found = |original: &'a S, kind| {
        Some(Match {
            protected: original.as_ref(),
            kind,
        })
    };
    let mut typo = None;
    for original in protected {
        let prot = plain(original.as_ref());
        if prot.is_empty() {
            continue;
        }
        if cand == prot {
            if options.identical {
                return found(original, MatchKind::Identical);
            }
            continue;
        }
        if cand_fold == fold(&prot) {
            return found(original, MatchKind::Confusable);
        }
        let prot_sq = fold(&squash(&prot));
        if prot_sq.is_empty() {
            continue;
        }
        if cand_sq == prot_sq {
            return found(original, MatchKind::Separator);
        }
        if cores.iter().any(|c| c.contains(&prot_sq)) {
            return found(original, MatchKind::Affix);
        }
        if typo.is_none()
            && options.max_distance > 0
            && prot_sq.len() >= 5
            && cores.iter().any(|c| c.near(&prot_sq, options.max_distance))
        {
            typo = found(original, MatchKind::Typo);
        }
    }
    typo
}
