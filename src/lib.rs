//! Detect fake staff accounts, copycat user names and look-alike domains.
//!
//! A platform (a chat app, a dating app, a job board, a marketplace) lists
//! the names it wants to protect: its staff and admins, its brand, the
//! employers that post on it, its own domains. For any display name, user
//! name or domain, [`Protected`] says which entry it copies, how closely,
//! and why, in plain words:
//!
//! ```
//! use targa_lookalike::{Confidence, Protected};
//!
//! let protected = Protected::new(["Pavel Durov", "binance", "acme.com"]);
//!
//! // A display name with a Cyrillic "а".
//! let finding = protected.check_name("Pаvel Durov").unwrap();
//! assert_eq!(finding.value, "Pavel Durov");
//! assert_eq!(finding.confidence, Confidence::High);
//! assert_eq!(
//!     finding.reasons[0].detail,
//!     "Look-alike characters: Cyrillic а (U+0430) in place of Latin a."
//! );
//!
//! // A user name: a digit for a letter, and a word added.
//! let finding = protected.check_username("b1nance_support").unwrap();
//! assert!(finding.has_reason("digit_substitution") && finding.has_reason("added_word"));
//!
//! // A domain: the brand plus a word, on a different registrable domain.
//! let finding = protected.check_domain("https://acme-careers.net/apply").unwrap();
//! assert_eq!(finding.reasons[0].code, "combined_domain");
//!
//! // Somebody else, and the real thing.
//! assert!(protected.check_name("Pavel Petrov").is_none());
//! assert!(protected.check_domain("careers.acme.com").is_none());
//! ```
//!
//! Each result is a [`Finding`], the type shared by the Targa tools: kind
//! [`Kind::Lookalike`], a label (`name`, `username` or `domain`), the
//! protected entry as the value, a [`Confidence`] and a list of reasons with
//! stable codes ([`REASON_CODES`]). [`Detail`] adds a closeness score for
//! ranking. The `serde` feature makes findings serializable.
//!
//! Underneath are the building blocks, usable on their own: the mechanisms
//! of [Unicode Technical Standard #39](https://www.unicode.org/reports/tr39/)
//! (confusable skeletons, script detection, mixed-script and whole-script
//! checks), a host name comparison, and the older one-call check
//! [`impersonates`]:
//!
//! ```
//! use targa_lookalike::{impersonates, is_lookalike_domain, MatchKind, Options};
//!
//! let protected = ["binance", "Pavel Durov"];
//! let hit = impersonates("b1nance_support", &protected, &Options::new()).unwrap();
//! assert_eq!(hit.protected, "binance");
//! assert_eq!(hit.kind, MatchKind::Affix);
//!
//! // A look-alike domain: "rn" reads as "m".
//! assert!(is_lookalike_domain("telegrarn.org", "telegram.org"));
//! ```
//!
//! The crate compares strings. It does not know which names or domains are
//! real: you supply the names to protect and decide what to do with a match.
//!
//! Every function runs in bounded time on any input and never panics; see
//! each item for its cost. The Unicode tables and the Public Suffix List are
//! compiled in; nothing is read or downloaded at run time. The only
//! dependency is `targa-finding`, the result type, and there is no `unsafe`
//! code. [`skeleton`], [`is_confusable`], [`scripts`], [`mixed_script`],
//! [`whole_script_confusables`], [`is_lookalike_domain`],
//! [`skeleton_distance`] and [`impersonates`] give the same answers as the
//! Python package `targa-lookalike` 0.2.1 and the npm package of the same
//! name.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeSet;
use std::fmt;

mod distance;
mod domain;
mod host;
mod impersonate;
mod protected;
mod punycode;
mod tables;
mod text;

use tables::ScriptSet;

pub use protected::{
    registrable_domain, Detail, Protected, PUBLIC_SUFFIX_LIST_VERSION, REASON_CODES,
};
/// The result type shared by the Targa tools, re-exported: the crate itself
/// and the types the checks of [`Protected`] return.
pub use targa_finding::{self, Confidence, Finding, Kind, Reason, Span};

/// Unicode version of the bundled data files.
///
/// ```
/// assert_eq!(targa_lookalike::UNICODE_VERSION, "18.0.0");
/// ```
pub const UNICODE_VERSION: &str = tables::UNICODE_VERSION;

/// The UTS #39 skeleton of `s`.
///
/// Two strings that look alike share a skeleton. The steps follow the
/// standard: NFD, drop default-ignorable characters (zero-width spaces and
/// the like), replace each character with its confusable prototype, NFD
/// again. The result is meant for comparison only, never for display.
///
/// Time is linear in the length of `s`.
///
/// ```
/// use targa_lookalike::skeleton;
///
/// // "rn" and "m" are drawn alike; so are a Cyrillic "а" and a Latin "a".
/// assert_eq!(skeleton("telegram"), "telegrarn");
/// assert_eq!(skeleton("Pаvel"), skeleton("Pavel"));
/// // Zero-width characters are dropped.
/// assert_eq!(skeleton("pa\u{200b}vel"), "pavel");
/// ```
pub fn skeleton(s: &str) -> String {
    let mut mapped = String::with_capacity(s.len());
    for ch in text::nfd(s).chars() {
        if tables::is_default_ignorable(ch) {
            continue;
        }
        match tables::prototype(ch) {
            Some(prototype) => mapped.push_str(prototype),
            None => mapped.push(ch),
        }
    }
    text::nfd(&mapped)
}

/// True when `a` and `b` have the same skeleton, so they can pass for each other.
///
/// Following UTS #39, identical strings count as confusable; check `a != b`
/// yourself when you are looking for an imitation. With `ignore_case` both
/// strings are case-folded first, so "PAVEL" also matches "pavel".
///
/// Time is linear in the lengths of `a` and `b`.
///
/// ```
/// use targa_lookalike::is_confusable;
///
/// assert!(is_confusable("Pаvel", "Pavel", false)); // Cyrillic "а"
/// assert!(is_confusable("telegrarn", "telegram", false));
/// assert!(!is_confusable("Pavel", "Pablo", false));
///
/// assert!(!is_confusable("PAVEL", "pavel", false));
/// assert!(is_confusable("PAVEL", "pavel", true));
/// assert!(is_confusable("STRASSE", "Straße", true)); // full case folding
/// ```
pub fn is_confusable(a: &str, b: &str, ignore_case: bool) -> bool {
    if ignore_case {
        skeleton(&text::casefold(a)) == skeleton(&text::casefold(b))
    } else {
        skeleton(a) == skeleton(b)
    }
}

fn names(set: &ScriptSet) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    for (id, name) in tables::SCRIPT_NAMES.iter().enumerate() {
        if set[id / 64] >> (id % 64) & 1 == 1 {
            out.insert(*name);
        }
    }
    out
}

fn script_ids(s: &str) -> ScriptSet {
    let mut found = [0; tables::SET_WORDS];
    for id in s.chars().filter_map(tables::script_id) {
        found[id / 64] |= 1 << (id % 64);
    }
    found
}

/// Scripts used in `s`, by Unicode long name ("Latin", "Cyrillic", ...).
///
/// Characters shared across scripts (digits, punctuation, spaces, combining
/// marks) are left out, as are unassigned code points.
///
/// Time is linear in the length of `s`.
///
/// ```
/// use targa_lookalike::scripts;
///
/// assert_eq!(scripts("Pavel").into_iter().collect::<Vec<_>>(), ["Latin"]);
/// assert_eq!(scripts("Pаvel").into_iter().collect::<Vec<_>>(), ["Cyrillic", "Latin"]);
/// assert!(scripts("123 !?").is_empty());
/// ```
pub fn scripts(s: &str) -> BTreeSet<&'static str> {
    names(&script_ids(s))
}

/// True when `s` mixes scripts that are not normally written together.
///
/// Uses the UTS #39 resolved script set: "Pаvel" with a Cyrillic "а" is
/// mixed, while Japanese text that combines Han, Hiragana and Katakana is
/// not. Digits and punctuation never make a string mixed. Note that a string
/// mixing whole words from two scripts ("Telegram Телеграм") is mixed too;
/// split on spaces first if you want to check word by word.
///
/// Time is linear in the length of `s`.
///
/// ```
/// use targa_lookalike::mixed_script;
///
/// assert!(mixed_script("Pаvel")); // Cyrillic "а" among Latin letters
/// assert!(!mixed_script("Pavel 2024!"));
/// assert!(!mixed_script("東京タワー")); // Han and Katakana: Japanese
/// ```
pub fn mixed_script(s: &str) -> bool {
    let mut resolved = [u64::MAX; tables::SET_WORDS];
    for set in s.chars().filter_map(tables::augmented) {
        let mut any = 0;
        for (word, other) in resolved.iter_mut().zip(set) {
            *word &= other;
            any |= *word;
        }
        if any == 0 {
            return true;
        }
    }
    false
}

/// Other scripts in which every letter of `s` has a look-alike.
///
/// "аре" written in Cyrillic returns `{"Latin"}`: the whole word can be
/// faked with Cyrillic letters only, so a mixed-script check alone would not
/// catch it. Returns an empty set when no other script can imitate the whole
/// string, or when `s` has no letters. This is a per-character approximation
/// of the UTS #39 whole-script test; it does not prove that any particular
/// word in the other script exists.
///
/// Time is linear in the length of `s`.
///
/// ```
/// use targa_lookalike::whole_script_confusables;
///
/// // All Cyrillic letters, reads as Latin "ape".
/// assert!(whole_script_confusables("аре").contains("Latin"));
/// assert!(whole_script_confusables("scope").contains("Cyrillic"));
/// assert!(whole_script_confusables("Привет").is_empty());
/// ```
pub fn whole_script_confusables(s: &str) -> BTreeSet<&'static str> {
    let mut candidates: Option<ScriptSet> = None;
    for ch in text::nfd(s).chars() {
        if tables::is_default_ignorable(ch) {
            continue;
        }
        let Some(id) = tables::script_id(ch) else {
            continue;
        };
        let mut here = tables::lookalike_scripts(ch)
            .copied()
            .unwrap_or([0; tables::SET_WORDS]);
        here[id / 64] |= 1 << (id % 64);
        let set = candidates.get_or_insert(here);
        let mut any = 0;
        for (word, other) in set.iter_mut().zip(here) {
            *word &= other;
            any |= *word;
        }
        if any == 0 {
            return BTreeSet::new();
        }
    }
    let Some(mut set) = candidates else {
        return BTreeSet::new();
    };
    for (word, own) in set.iter_mut().zip(script_ids(s)) {
        *word &= !own;
    }
    names(&set)
}

/// True when two different domain names look the same.
///
/// A trailing dot is dropped, ideographic and fullwidth dots ("。") read as
/// ".", and punycode labels ("xn--...") are decoded before skeletons are
/// compared, so "telegrarn.org" matches "telegram.org" and
/// "xn--pypal-4ve.com" matches "paypal.com". Each host is compared both
/// lower-cased and as written (its skeleton lower-cased after), so
/// "paypaI.com" with a capital i matches "paypal.com". The same domain
/// written twice, in any case, returns `false`. Pass bare host names, not
/// URLs.
///
/// Time is O(n log n) in the lengths of `a` and `b`.
///
/// ```
/// use targa_lookalike::is_lookalike_domain;
///
/// assert!(is_lookalike_domain("telegrarn.org", "telegram.org"));
/// assert!(is_lookalike_domain("xn--pypal-4ve.com", "paypal.com")); // punycode
/// assert!(is_lookalike_domain("paypaI.com", "paypal.com")); // capital i
/// assert!(!is_lookalike_domain("telegram.org", "TELEGRAM.org.")); // same domain
/// assert!(!is_lookalike_domain("example.com", "example.net"));
/// ```
pub fn is_lookalike_domain(a: &str, b: &str) -> bool {
    domain::is_lookalike_domain(a, b)
}

/// Edit distance between the skeletons of `a` and `b`.
///
/// Counts insertions, deletions, substitutions and swaps of two adjacent
/// characters (optimal string alignment distance). 0 means confusable; small
/// numbers catch typo look-alikes such as "telgram". Where to draw the line
/// is up to you.
///
/// Time is proportional to the product of the two lengths, memory to the
/// length of `b`. Cap the length of untrusted input before calling this.
///
/// ```
/// use targa_lookalike::skeleton_distance;
///
/// assert_eq!(skeleton_distance("telgram", "telegram"), 1);
/// assert_eq!(skeleton_distance("Pаvel", "Pavel"), 0); // Cyrillic "а"
/// assert_eq!(skeleton_distance("Pavle", "Pavel"), 1); // a swap counts once
/// ```
pub fn skeleton_distance(a: &str, b: &str) -> usize {
    let x: Vec<char> = skeleton(a).chars().collect();
    let y: Vec<char> = skeleton(b).chars().collect();
    distance::osa(&x, &y)
}

/// Words imitators add around a name: "binance_support", "official_binance".
///
/// [`impersonates`] ignores these around a protected name unless
/// [`Options::affixes`] replaces them.
///
/// ```
/// assert!(targa_lookalike::DEFAULT_AFFIXES.contains(&"support"));
/// ```
#[rustfmt::skip]
pub const DEFAULT_AFFIXES: [&str; 32] = [
    "support", "official", "admin", "administrator", "help", "helpdesk",
    "helper", "team", "real", "the", "mod", "moderator", "service",
    "care", "desk", "staff", "agent", "manager", "ceo", "owner", "founder",
    "customer", "customercare", "assistance", "assist", "verify",
    "verified", "security", "recovery", "claim", "airdrop", "bot",
];

/// How a name copies a protected one; see [`impersonates`].
///
/// ```
/// use targa_lookalike::MatchKind;
///
/// assert_eq!(MatchKind::Confusable.as_str(), "confusable");
/// assert_eq!(MatchKind::Typo.to_string(), "typo");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MatchKind {
    /// The same name, ignoring case and a leading "@".
    Identical,
    /// Look-alike characters: "Pаvel" with a Cyrillic "а", "b1nance".
    Confusable,
    /// Separators added or removed: "bin_ance", "b.i.n.a.n.c.e".
    Separator,
    /// Digits or words such as "support" around the name: "binance_support".
    Affix,
    /// Within [`Options::max_distance`] edits: "binnance".
    Typo,
}

impl MatchKind {
    /// The lower-case name, as the Python and JavaScript packages report it.
    ///
    /// ```
    /// assert_eq!(targa_lookalike::MatchKind::Affix.as_str(), "affix");
    /// ```
    pub fn as_str(self) -> &'static str {
        match self {
            MatchKind::Identical => "identical",
            MatchKind::Confusable => "confusable",
            MatchKind::Separator => "separator",
            MatchKind::Affix => "affix",
            MatchKind::Typo => "typo",
        }
    }
}

impl fmt::Display for MatchKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What [`impersonates`] found.
///
/// ```
/// use targa_lookalike::{impersonates, Match, MatchKind, Options};
///
/// let hit = impersonates("b1nance", &["binance"], &Options::new());
/// assert_eq!(hit, Some(Match { protected: "binance", kind: MatchKind::Confusable }));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Match<'a> {
    /// The name being copied, exactly as you passed it.
    pub protected: &'a str,
    /// How it is copied.
    pub kind: MatchKind,
}

/// Settings for [`impersonates`]. The default reports look-alikes,
/// separators and affixes, but neither identical names nor typos.
///
/// ```
/// use targa_lookalike::Options;
///
/// let options = Options::new().identical(true).max_distance(1).affixes(&["vip"]);
/// assert!(options.identical);
/// assert_eq!(options.max_distance, 1);
/// assert_eq!(options.affixes, Some(&["vip"][..]));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options<'a> {
    /// Also report a name that equals a protected one (ignoring case and a
    /// leading "@"). Use it for display names, where you already know the
    /// account is a different one.
    pub identical: bool,
    /// Report typos within this many edits. 0, the default, turns typos off.
    pub max_distance: usize,
    /// Words to ignore around a name instead of [`DEFAULT_AFFIXES`]. `None`
    /// keeps the defaults; an empty slice turns affixes off.
    pub affixes: Option<&'a [&'a str]>,
}

impl<'a> Options<'a> {
    /// The default settings.
    ///
    /// ```
    /// use targa_lookalike::Options;
    ///
    /// assert_eq!(Options::new(), Options::default());
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets [`Options::identical`].
    ///
    /// ```
    /// use targa_lookalike::{impersonates, MatchKind, Options};
    ///
    /// let names = ["Pavel Durov"];
    /// assert!(impersonates("pavel durov", &names, &Options::new()).is_none());
    /// let hit = impersonates("pavel durov", &names, &Options::new().identical(true));
    /// assert_eq!(hit.map(|m| m.kind), Some(MatchKind::Identical));
    /// ```
    pub fn identical(mut self, identical: bool) -> Self {
        self.identical = identical;
        self
    }

    /// Sets [`Options::max_distance`].
    ///
    /// ```
    /// use targa_lookalike::{impersonates, MatchKind, Options};
    ///
    /// let names = ["binance"];
    /// assert!(impersonates("binnance", &names, &Options::new()).is_none());
    /// let hit = impersonates("binnance", &names, &Options::new().max_distance(1));
    /// assert_eq!(hit.map(|m| m.kind), Some(MatchKind::Typo));
    /// ```
    pub fn max_distance(mut self, max_distance: usize) -> Self {
        self.max_distance = max_distance;
        self
    }

    /// Sets [`Options::affixes`], replacing [`DEFAULT_AFFIXES`].
    ///
    /// ```
    /// use targa_lookalike::{impersonates, MatchKind, Options};
    ///
    /// let names = ["binance"];
    /// assert!(impersonates("binance_vip", &names, &Options::new()).is_none());
    /// let options = Options::new().affixes(&["vip"]);
    /// let hit = impersonates("binance_vip", &names, &options);
    /// assert_eq!(hit.map(|m| m.kind), Some(MatchKind::Affix));
    /// assert!(impersonates("binance_support", &names, &options).is_none());
    /// ```
    pub fn affixes(mut self, affixes: &'a [&'a str]) -> Self {
        self.affixes = Some(affixes);
        self
    }
}

/// Does `name` pass for one of the `protected` names?
///
/// For handles and display names on any platform: pass the name of a new
/// account (or of whoever just wrote) and the names you protect, such as
/// your staff, your brand or your company. Returns a [`Match`], or `None`.
///
/// Checked in this order, for each protected name:
///
/// - [`MatchKind::Identical`]: the same name, ignoring case and a leading
///   "@". Only reported with [`Options::identical`]; use it for display
///   names, where you already know the account is a different one.
/// - [`MatchKind::Confusable`]: look-alike characters ("Pаvel" with a
///   Cyrillic "а", "b1nance", "telegrarn").
/// - [`MatchKind::Separator`]: the same name with separators added or
///   removed ("bin_ance", "b.i.n.a.n.c.e").
/// - [`MatchKind::Affix`]: the name with digits or words such as "support",
///   "official" or "admin" around it ("binance_support",
///   "real_binance_24"). Pass your own [`Options::affixes`] to replace
///   [`DEFAULT_AFFIXES`].
/// - [`MatchKind::Typo`]: within [`Options::max_distance`] edits after all
///   of the above ("binnance"). Off by default; only names of five
///   characters or more are compared, because short names collide with
///   ordinary words.
///
/// The first protected name with a match other than a typo wins; a typo is
/// reported only when no protected name matches more closely.
///
/// The function compares strings. It does not know who really owns a name:
/// compare account ids yourself before acting on a match.
///
/// Without typos, time is linear in the length of `name` times the total
/// length of the affixes, plus the lengths of the protected names. With
/// `max_distance` set, each protected name of five characters or more adds
/// at most about `len(name) * len(protected name) * max_distance` steps.
/// Cap the length of untrusted names if you allow typos.
///
/// ```
/// use targa_lookalike::{impersonates, MatchKind, Options};
///
/// let staff = ["binance", "Pavel Durov"];
/// let kind = |name| impersonates(name, &staff, &Options::new()).map(|m| m.kind);
///
/// assert_eq!(kind("binance_support"), Some(MatchKind::Affix));
/// assert_eq!(kind("b1nance"), Some(MatchKind::Confusable));
/// assert_eq!(kind("Pаvel Durov"), Some(MatchKind::Confusable)); // Cyrillic "а"
/// assert_eq!(kind("PavelDurov"), Some(MatchKind::Separator));
/// assert_eq!(kind("alice"), None);
/// assert_eq!(kind("binance"), None); // the real name is not a copy of itself
/// ```
pub fn impersonates<'a, S: AsRef<str>>(
    name: &str,
    protected: &'a [S],
    options: &Options<'_>,
) -> Option<Match<'a>> {
    impersonate::impersonates(name, protected, options)
}

/// Runs the examples in the README as tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExamples;
