//! A reusable list of protected names, user names and domains.

mod engine;
mod explain;
mod words;

use std::collections::{HashMap, HashSet};

use targa_finding::{Confidence, Finding, Kind, Reason};

use crate::host::{self, Host};
use crate::text::{casefold, strip};
use crate::{distance, tables};
use engine::{Affixes, Hit, HitKind, Index, MAX_CHARS};
use explain::{describe, Facts, Seps, SwapClass, Typo};

/// Every reason code a finding of this crate can carry, strongest evidence
/// first. A finding lists its reasons in this order, so the first reason is
/// the main one.
///
/// | Code | Meaning |
/// |---|---|
/// | `brand_in_userinfo` | A protected domain written before the "@" of a URL that goes elsewhere. |
/// | `brand_in_subdomain` | A protected domain or name used as a subdomain of another domain. |
/// | `confusable_characters` | Characters of another script or shape in place of the real ones. |
/// | `invisible_characters` | Zero-width or other invisible characters between the letters. |
/// | `digit_substitution` | Digits in place of letters: "adm1n", "supp0rt". |
/// | `ascii_lookalike` | Plain letters that read alike: "rn" for "m", capital "I" for "l". |
/// | `typo` | One or two edits away: a letter doubled, dropped, swapped or changed. |
/// | `combined_domain` | The protected name plus other words, in a different domain. |
/// | `added_word` | A word such as "support" or "official" added to the name. |
/// | `accent_marks` | Accent marks added or removed. |
/// | `letter_variant` | Another way to write the same letter: Persian "ی" for Arabic "ي", dotless "ı" for "i". |
/// | `separators` | Dots, underscores, hyphens or spaces added, removed or moved. |
/// | `tld_swap` | The same name under a different ending: ".co" for ".com". |
/// | `added_digits` | Digits added before or after the name. |
/// | `identical` | The same name, ignoring case. Only with [`Protected::identical`]. |
/// | `mixed_script` | Extra detail: the candidate mixes scripts in one name. |
/// | `punycode` | Extra detail: the domain is internationalized; both forms are shown. |
///
/// ```
/// assert!(targa_lookalike::REASON_CODES.contains(&"confusable_characters"));
/// ```
pub const REASON_CODES: [&str; 17] = [
    "brand_in_userinfo",
    "brand_in_subdomain",
    "confusable_characters",
    "invisible_characters",
    "digit_substitution",
    "ascii_lookalike",
    "typo",
    "combined_domain",
    "added_word",
    "accent_marks",
    "letter_variant",
    "separators",
    "tld_swap",
    "added_digits",
    "identical",
    "mixed_script",
    "punycode",
];

/// The reason codes, in the order of [`REASON_CODES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Code {
    BrandInUserinfo,
    BrandInSubdomain,
    Confusable,
    Invisible,
    Digit,
    Ascii,
    Typo,
    Combined,
    AddedWord,
    Accent,
    Variant,
    Separators,
    TldSwap,
    AddedDigits,
    Identical,
    MixedScript,
    Punycode,
}

impl Code {
    fn as_str(self) -> &'static str {
        REASON_CODES[self as usize]
    }
}

/// What kind of string is being checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Name,
    Username,
    Domain,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Mode::Name => "name",
            Mode::Username => "username",
            Mode::Domain => "domain",
        }
    }

    fn what(self) -> &'static str {
        match self {
            Mode::Name => "name",
            Mode::Username => "user name",
            Mode::Domain => "domain name",
        }
    }
}

/// What a check found, with a closeness score: the richer form of a
/// [`Finding`].
///
/// Returned by [`Protected::name_detail`], [`Protected::username_detail`]
/// and [`Protected::domain_detail`]; the `check_` methods return the same
/// thing as a [`Finding`], without the score.
///
/// # The score
///
/// `score` says how close the candidate is to the protected entry, from 0.0
/// to 1.0. It starts at 1.0 and is multiplied by one factor for each kind of
/// change the candidate made:
///
/// | Reason | Factor |
/// |---|---|
/// | `identical` | 1.0 |
/// | `invisible_characters` | 0.98 |
/// | `confusable_characters` | 0.95 |
/// | `ascii_lookalike`, `accent_marks`, `letter_variant` | 0.92 |
/// | `separators` | 0.90 |
/// | `digit_substitution` | 0.88 |
/// | `added_digits`, `tld_swap` | 0.85 |
/// | `brand_in_userinfo` | 0.80 |
/// | `brand_in_subdomain` | 0.80 for the whole domain, 0.60 for the name alone |
/// | `added_word` | 0.75 |
/// | `combined_domain` | 0.70 with a known word, 0.60 otherwise |
/// | `typo` | 0.9 × (1 − edits ÷ letters of the protected entry) |
/// | `mixed_script`, `punycode` | 1.0 (extra detail only) |
///
/// So "Pаvel Durov" with a Cyrillic "а" scores 0.95 and "b1nance_support"
/// scores 0.88 × 0.75 = 0.66. The score is a ranking aid for sorting a
/// review queue or picking the closest of several matches. It is not a
/// probability that the candidate is an impersonation: use `confidence`
/// to decide what to act on.
///
/// ```
/// use targa_lookalike::{Confidence, Protected};
///
/// let staff = Protected::new(["Pavel Durov"]);
/// let detail = staff.name_detail("Pаvel Durov").unwrap(); // Cyrillic "а"
/// assert_eq!(detail.protected, "Pavel Durov");
/// assert_eq!(detail.label, "name");
/// assert_eq!(detail.confidence, Confidence::High);
/// assert!((detail.score - 0.95).abs() < 1e-6);
/// assert_eq!(detail.reasons[0].code, "confusable_characters");
/// assert_eq!(
///     detail.reasons[0].detail,
///     "Look-alike characters: Cyrillic а (U+0430) in place of Latin a."
/// );
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Detail<'a> {
    /// The protected entry that was copied, exactly as given to
    /// [`Protected::new`].
    pub protected: &'a str,
    /// What was checked: `name`, `username` or `domain`.
    pub label: &'static str,
    /// How close the candidate is to the entry, 0.0 to 1.0. A ranking aid,
    /// not a probability.
    pub score: f32,
    /// How sure the check is that this is a copy and not an honest name.
    pub confidence: Confidence,
    /// Why, strongest evidence first. Codes are listed in [`REASON_CODES`].
    pub reasons: Vec<Reason>,
}

impl Detail<'_> {
    /// The code of the main reason: the first one.
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// let brands = Protected::new(["binance"]);
    /// let detail = brands.username_detail("b1nance_support").unwrap();
    /// assert_eq!(detail.main_reason(), "digit_substitution");
    /// assert!(detail.reasons.iter().any(|r| r.code == "added_word"));
    /// ```
    pub fn main_reason(&self) -> &str {
        self.reasons.first().map_or("", |r| r.code.as_str())
    }

    /// The same result as a [`Finding`]: kind [`Kind::Lookalike`], the label,
    /// the protected entry as the value, the confidence and the reasons.
    ///
    /// ```
    /// use targa_lookalike::{Kind, Protected};
    ///
    /// let brands = Protected::new(["binance"]);
    /// let finding = brands.username_detail("b1nance").unwrap().to_finding();
    /// assert_eq!(finding.kind, Kind::Lookalike);
    /// assert_eq!(finding.label, "username");
    /// assert_eq!(finding.value, "binance");
    /// ```
    pub fn to_finding(&self) -> Finding {
        let mut finding =
            Finding::new(Kind::Lookalike, self.label, self.protected).confidence(self.confidence);
        finding.reasons = self.reasons.clone();
        finding
    }
}

impl From<Detail<'_>> for Finding {
    fn from(detail: Detail<'_>) -> Finding {
        let mut finding = Finding::new(Kind::Lookalike, detail.label, detail.protected)
            .confidence(detail.confidence);
        finding.reasons = detail.reasons;
        finding
    }
}

/// Reasons, score and confidence while a result is put together.
struct Verdict {
    reasons: Vec<(Code, String)>,
    score: f32,
    confidence: Confidence,
}

impl Verdict {
    fn new() -> Self {
        Verdict {
            reasons: Vec::new(),
            score: 1.0,
            confidence: Confidence::Low,
        }
    }

    fn add(&mut self, code: Code, factor: f32, detail: String) {
        self.reasons.push((code, detail));
        self.score *= factor;
    }

    fn at_least(&mut self, confidence: Confidence) {
        self.confidence = self.confidence.max(confidence);
    }
}

fn quoted(items: impl IntoIterator<Item = impl std::fmt::Display>) -> String {
    let items: Vec<String> = items.into_iter().map(|i| format!("“{i}”")).collect();
    items.join(", ")
}

fn code_points(chars: &[char]) -> String {
    let items: Vec<String> = chars
        .iter()
        .map(|c| format!("U+{:04X}", u32::from(*c)))
        .collect();
    items.join(", ")
}

/// A list of names, user names and domains to protect, indexed once so that
/// many candidates can be checked against it quickly.
///
/// Give it everything other people must not pass for: your staff and
/// admins, your brand, the employers on your job board, your own domains.
/// Then ask, for any display name, user name or domain, whether it copies
/// one of them:
///
/// ```
/// use targa_lookalike::{Confidence, Protected};
///
/// let protected = Protected::new(["Pavel Durov", "binance", "acme.com"]);
///
/// // A display name with a Cyrillic "а".
/// let finding = protected.check_name("Pаvel Durov").unwrap();
/// assert_eq!(finding.value, "Pavel Durov");
/// assert_eq!(finding.confidence, Confidence::High);
/// assert_eq!(finding.reasons[0].code, "confusable_characters");
///
/// // A user name with a digit for a letter and a word added.
/// let finding = protected.check_username("@b1nance_support").unwrap();
/// assert_eq!(finding.value, "binance");
/// assert!(finding.has_reason("digit_substitution") && finding.has_reason("added_word"));
///
/// // A domain that puts the brand next to a word, and one that hides it
/// // in a subdomain.
/// let finding = protected.check_domain("https://acme-careers.net/apply").unwrap();
/// assert_eq!(finding.reasons[0].code, "combined_domain");
/// let finding = protected.check_domain("acme.com.evil.example").unwrap();
/// assert_eq!(finding.reasons[0].code, "brand_in_subdomain");
///
/// // Honest names and the real domain are not findings.
/// assert!(protected.check_name("Pavel Petrov").is_none());
/// assert!(protected.check_domain("careers.acme.com").is_none());
/// ```
///
/// # What counts as a protected domain
///
/// An entry with a dot whose ending is in the Public Suffix List
/// ("acme.com", "shop.acme.co.uk", `https://acme.com/about`) is a domain:
/// its registrable domain and every subdomain of it are never findings, and
/// its name ("acme") is what other domains are compared with. Every other
/// entry is a name; [`Protected::check_domain`] also compares domains with
/// it, but a domain that is exactly the name ("acme.net" for the entry
/// "Acme") is not a finding, because the list does not say which domains
/// are yours. List your real domains.
///
/// # False alarms
///
/// Real people share names and short names collide, so the checks hold
/// back where honest strings look the same:
///
/// - **Weak entries.** An entry of three letters or fewer, or a single
///   common first name ("Anna", "Alex"), is shared by many honest people.
///   For it only look-alike and invisible characters reach
///   [`Confidence::Medium`]; everything else is [`Confidence::Low`], and it
///   gets no typo matching.
/// - **Typos scale with length.** No typo matching below five letters; one
///   edit for five to nine letters; two edits from ten letters on (when
///   [`Protected::max_typo_distance`] allows two). For names and user names
///   a typo alone is always `Low`, because real names sit one edit apart
///   ("Maria Garcia" and "Mario Garcia", "Hansen" and "Jansen"). For
///   domains a doubled, undoubled or swapped letter in a name of eight
///   letters or more is `Medium` ("microsooft.com"); every other typo is
///   `Low`, because words and names sit one edit apart there too
///   ("finder.com" and "tinder.com", "wikimedia.org" and "wikipedia.org").
/// - **Identical names.** A candidate equal to an entry, ignoring case, is
///   the entry itself and is not reported, unless [`Protected::identical`]
///   is set. The same goes for the changes that are other spellings of one
///   name: in display names, accents added or removed ("José", "Jose"),
///   letters two keyboards write differently (Persian "ی" and Arabic "ي",
///   Turkish "ı" and "i") and separators removed or moved ("Mary Ann",
///   "Maryann") are `Low` unless identical names are reported, and then
///   `Medium`.
/// - **Digits, edges and one separator.** Digits or punctuation added at
///   the ends ("anna_", "johnsmith1") and one or two separators added
///   ("john.smith") are what the second honest holder of a name picks:
///   `Low`. Three or more separators added ("b.i.n.a.n.c.e") are `Medium`.
/// - **Words glued to short names.** A known word written right against
///   an entry of four letters or fewer is `Low` in names and user names:
///   "teammate" is not "mate" with a word added. With a separator
///   ("acme_hr"), or for longer entries ("binancesupport"), it is `Medium`.
/// - **Letter pairs.** Two plain letters that read as one ("rn" for "m",
///   "vv" for "w") count with confidence only for entries of seven letters
///   or more, and "cl" for "d" from eight, because short words differ in
///   just that way ("modern" and "modem", "Clara" and "Dara").
/// - **A capital "L" is not an "I".** A capital "I", a small "l" and a
///   digit "1" are drawn alike; a capital "L" and a small "i" are not, so
///   "Lan" does not match "Ian".
/// - **Brand inside a longer word.** In a domain the brand must be the
///   whole name, a whole hyphen-separated part, or the name with known
///   words around it. "macmeyer-demo.com" does not contain "acme".
/// - **The same name under another ending.** "acme.de" beside "acme.com" is
///   often an unrelated company or a national site: `Low`. It is `Medium`
///   only when the ending itself is one edit from a protected ending of
///   three letters or more (".co", ".cm" for ".com").
///
/// # Cost
///
/// Building the list takes time and memory in proportion to its total
/// length; with typos on, each entry of five letters or more also stores
/// one hash per letter (per pair of letters for entries of ten or more when
/// two edits are allowed).
///
/// Checking one candidate does not depend on the length of the list for
/// identical, look-alike, separator and added-word matches: the candidate
/// is turned into at most five comparison keys and each is looked up in a
/// hash table. Candidates are cut at 128 characters and keys at 512, so the
/// work is bounded: at most about 512² ÷ 2 look-ups for a candidate built
/// to be slow, a few dozen for an ordinary one. Typos are looked up through
/// the stored hashes (keys of at most 64 characters, at most 64 entries
/// compared letter by letter per look-up, at most 9 look-ups per key).
/// [`Protected::check_domain`] reads at most the first 4,096 characters of
/// its input and accepts hosts of at most 255.
#[derive(Debug, Clone)]
pub struct Protected {
    entries: Vec<String>,
    names: Index,
    /// Names of protected domains ("acme") and name entries, for domains.
    labels: Index,
    /// For each item of `labels`: the endings it is protected under.
    endings: HashMap<u32, Vec<String>>,
    /// Registrable domain -> entry.
    domains: HashMap<String, u32>,
    /// Most labels in a protected registrable domain.
    domain_depth: usize,
    allowed: HashSet<String>,
    allowed_domains: HashSet<String>,
    affixes: Affixes,
    typos: usize,
    identical: bool,
}

/// The name a list entry or a candidate is compared by: trimmed, without a
/// leading "@", cut at the longest length compared.
fn prepare(s: &str) -> Vec<char> {
    strip(s)
        .trim_start_matches('@')
        .chars()
        .take(MAX_CHARS)
        .collect()
}

/// A short name or a common first name: honest people share it. A name of
/// three letters or fewer is short; in Chinese, Japanese and Korean, where a
/// character says as much as a syllable or a word, a single character is.
fn weak(plain: &str, _letters: usize) -> bool {
    let weight: usize = plain
        .chars()
        .filter(|c| engine::is_letter(*c))
        .map(|c| match tables::script_id(c).map(tables::script_name) {
            Some("Han" | "Hangul" | "Hiragana" | "Katakana") => 2,
            _ => 1,
        })
        .sum();
    weight <= 3 || words::FIRST_NAMES.binary_search(&plain).is_ok()
}

/// The host of an entry that names a domain, if it does.
fn entry_domain(text: &str) -> Option<Host> {
    if !text.contains(['.', '\u{3002}', '\u{ff0e}', '\u{ff61}']) {
        return None;
    }
    let host = host::parse(text)?;
    (host.registrable.is_some() && host::known_suffix(&host)).then_some(host)
}

impl Protected {
    /// The words looked for around a protected name unless
    /// [`Protected::affixes`] replaces them: "support", "official", "team",
    /// "hr", "careers", "login" and the like.
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// assert!(Protected::DEFAULT_AFFIXES.contains(&"support"));
    /// assert!(Protected::DEFAULT_AFFIXES.contains(&"careers"));
    /// ```
    pub const DEFAULT_AFFIXES: &'static [&'static str] = words::AFFIXES;

    /// Builds the list. Entries may be display names, user names (with or
    /// without "@"), brands and domains, in any mix; see the type's
    /// documentation for how domains are told apart.
    ///
    /// Empty entries and entries longer than 128 characters are skipped.
    /// Defaults: typos within one edit, [`Protected::DEFAULT_AFFIXES`], no
    /// allow list, identical names not reported.
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// let protected = Protected::new(["Pavel Durov", "@durov", "telegram.org"]);
    /// assert_eq!(protected.len(), 3);
    /// assert!(protected.check_username("durov_support").is_some());
    /// ```
    pub fn new<I, S>(names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut list = Protected {
            entries: Vec::new(),
            names: Index::default(),
            labels: Index::default(),
            endings: HashMap::new(),
            domains: HashMap::new(),
            domain_depth: 0,
            allowed: HashSet::new(),
            allowed_domains: HashSet::new(),
            affixes: Affixes::new(words::AFFIXES.iter().copied()),
            typos: 1,
            identical: false,
        };
        for name in names {
            let original = name.as_ref();
            let trimmed = strip(original).trim_start_matches('@');
            if trimmed.is_empty() || trimmed.chars().count() > MAX_CHARS {
                continue;
            }
            let entry = list.entries.len() as u32;
            list.entries.push(original.to_owned());
            list.names.add(trimmed, entry, weak);
            let domain = entry_domain(trimmed).and_then(|host| {
                let at = host.registrable?;
                Some((host.join(at), host.labels[at].clone(), host.suffix()))
            });
            match domain {
                Some((registrable, label, ending)) => {
                    let depth = registrable.split('.').count();
                    list.domain_depth = list.domain_depth.max(depth);
                    list.domains
                        .entry(host::canonical(&registrable))
                        .or_insert(entry);
                    list.labels.add(&label, entry, weak);
                    if let Some(item) = list.labels.identical(&casefold(&label)) {
                        let endings = list.endings.entry(item).or_default();
                        if !endings.contains(&ending) {
                            endings.push(ending);
                        }
                    }
                }
                None => list.labels.add(trimmed, entry, weak),
            }
        }
        list.names.index_typos(list.typos);
        list.labels.index_typos(list.typos);
        list
    }

    /// Sets how many edits still count as a typo of an entry: 0 turns typo
    /// matching off, 1 is the default, 2 is the most (larger values mean 2).
    /// Two edits apply only to entries of ten letters or more; entries
    /// below five letters and weak entries never get typo matching.
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// let list = Protected::new(["telegram.org"]);
    /// assert!(list.check_domain("telegrram.org").is_some());
    /// assert!(list.max_typo_distance(0).check_domain("telegrram.org").is_none());
    ///
    /// let list = Protected::new(["Pavel Durov"]);
    /// assert!(list.check_name("Pavle Durow").is_none());
    /// assert!(list.max_typo_distance(2).check_name("Pavle Durow").is_some());
    /// ```
    #[must_use]
    pub fn max_typo_distance(mut self, edits: usize) -> Self {
        self.typos = edits.min(2);
        self.names.index_typos(self.typos);
        self.labels.index_typos(self.typos);
        self
    }

    /// Replaces [`Protected::DEFAULT_AFFIXES`]: the words that, added to a
    /// protected name, still make a finding. An empty list turns added
    /// words off; digits around a name are always noticed.
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// let list = Protected::new(["binance"]).affixes(["vip"]);
    /// assert!(list.check_username("binance_vip").is_some());
    /// assert!(list.check_username("binance_support").is_none());
    /// ```
    #[must_use]
    pub fn affixes<I, S>(mut self, words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let words: Vec<S> = words.into_iter().collect();
        self.affixes = Affixes::new(words.iter().map(AsRef::as_ref));
        self
    }

    /// Adds names that are fine: a candidate equal to one of them (ignoring
    /// case and a leading "@") is never a finding, and neither is a domain
    /// on the allow list or any subdomain of it. Use it for the real
    /// accounts and sites that would otherwise match your own list: the
    /// official support handle, a regional domain.
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// let list = Protected::new(["binance", "binance.com"]);
    /// assert!(list.check_username("binance_support").is_some());
    /// assert!(list.check_domain("binance.us").is_some());
    ///
    /// let list = list.allow(["@Binance_Support", "binance.us"]);
    /// assert!(list.check_username("binance_support").is_none());
    /// assert!(list.check_domain("www.binance.us").is_none());
    /// assert!(list.check_username("binance_supp0rt").is_some());
    /// ```
    #[must_use]
    pub fn allow<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for name in names {
            let trimmed = strip(name.as_ref()).trim_start_matches('@');
            if trimmed.is_empty() || trimmed.chars().count() > MAX_CHARS {
                continue;
            }
            self.allowed.insert(casefold(trimmed));
            let registrable = entry_domain(trimmed).and_then(|h| h.registrable_domain());
            if let Some(registrable) = registrable {
                self.allowed_domains.insert(host::canonical(&registrable));
            }
        }
        self
    }

    /// Also report a candidate that equals an entry, ignoring case and a
    /// leading "@". Off by default. Turn it on for display names, where
    /// you already know the account is not the protected one; leave it off
    /// for user names, where the same handle is the same account.
    ///
    /// With it on, other spellings of the same display name (accents,
    /// separators removed) are reported at [`Confidence::Medium`] too.
    ///
    /// ```
    /// use targa_lookalike::{Confidence, Protected};
    ///
    /// let list = Protected::new(["Pavel Durov"]);
    /// assert!(list.check_name("pavel durov").is_none());
    ///
    /// let list = list.identical(true);
    /// let finding = list.check_name("pavel durov").unwrap();
    /// assert_eq!(finding.reasons[0].code, "identical");
    /// assert_eq!(finding.confidence, Confidence::Medium);
    /// ```
    #[must_use]
    pub fn identical(mut self, identical: bool) -> Self {
        self.identical = identical;
        self
    }

    /// Number of entries in the list.
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// assert_eq!(Protected::new(["a", "", "b"]).len(), 2);
    /// ```
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the list has no entries; every check then returns `None`.
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// let empty = Protected::new(Vec::<String>::new());
    /// assert!(empty.is_empty());
    /// assert!(empty.check_name("anyone").is_none());
    /// ```
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Does this display name copy a protected entry?
    ///
    /// Looks for look-alike characters (naming each one and its script),
    /// invisible characters, digits for letters, letters that read alike,
    /// separators added, a word such as "support" or "official" added,
    /// digits added, and typos. Returns the finding for the entry copied,
    /// with label `name`, or `None`.
    ///
    /// The check compares strings. It does not know which account is the
    /// real one: skip your own staff's accounts (by account id, or with
    /// [`Protected::allow`]) before acting on a finding.
    ///
    /// ```
    /// use targa_lookalike::{Confidence, Protected};
    ///
    /// let staff = Protected::new(["Pavel Durov", "Acme Corp"]);
    ///
    /// let finding = staff.check_name("Pavel Durov Support").unwrap();
    /// assert_eq!(finding.label, "name");
    /// assert_eq!(finding.value, "Pavel Durov");
    /// assert_eq!(finding.reasons[0].code, "added_word");
    /// assert_eq!(finding.confidence, Confidence::Medium);
    ///
    /// let finding = staff.check_name("Acme\u{200b} Corp").unwrap();
    /// assert_eq!(finding.reasons[0].code, "invisible_characters");
    ///
    /// assert!(staff.check_name("Pavel Durov").is_none()); // the name itself
    /// assert!(staff.check_name("Paul Durand").is_none());
    /// ```
    pub fn check_name(&self, candidate: &str) -> Option<Finding> {
        self.name_detail(candidate).map(Finding::from)
    }

    /// [`Protected::check_name`] with the closeness score; see [`Detail`].
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// let staff = Protected::new(["Pavel Durov"]);
    /// let close = staff.name_detail("Pаvel Durov").unwrap(); // Cyrillic "а"
    /// let far = staff.name_detail("Pаvel Durov Support Team 24").unwrap();
    /// assert!(close.score > far.score);
    /// ```
    pub fn name_detail(&self, candidate: &str) -> Option<Detail<'_>> {
        self.person(candidate, Mode::Name)
    }

    /// Does this user name (handle) copy a protected entry?
    ///
    /// The handle rules: digits for letters ("adm1n", "supp0rt"), dots,
    /// underscores and hyphens added or moved, letters doubled or dropped,
    /// digits and underscores at the ends, look-alike letter pairs ("rn"
    /// for "m", "vv" for "w", "cl" for "d", capital "I" for "l", "0" for
    /// "O"), hidden characters, and words such as "support" added. A
    /// leading "@" is ignored. Returns the finding with label `username`,
    /// or `None`.
    ///
    /// ```
    /// use targa_lookalike::{Confidence, Protected};
    ///
    /// let list = Protected::new(["admin", "telegram", "pavel_durov"]);
    /// let check = |handle| list.check_username(handle).map(|f| {
    ///     (f.value, f.reasons[0].code.clone(), f.confidence)
    /// });
    ///
    /// let high = Confidence::High;
    /// assert_eq!(check("adm1n"), Some(("admin".into(), "digit_substitution".into(), high)));
    /// assert_eq!(check("telegrarn"), Some(("telegram".into(), "ascii_lookalike".into(), high)));
    /// assert_eq!(
    ///     check("p.a.v.e.l.d.u.r.o.v"),
    ///     Some(("pavel_durov".into(), "separators".into(), Confidence::Medium))
    /// );
    /// assert_eq!(check("telegrram"), Some(("telegram".into(), "typo".into(), Confidence::Low)));
    /// assert_eq!(check("telegram"), None); // the handle itself
    /// assert_eq!(check("alice"), None);
    /// ```
    pub fn check_username(&self, candidate: &str) -> Option<Finding> {
        self.username_detail(candidate).map(Finding::from)
    }

    /// [`Protected::check_username`] with the closeness score; see
    /// [`Detail`].
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// let list = Protected::new(["telegram"]);
    /// let detail = list.username_detail("te1egram").unwrap();
    /// assert_eq!(detail.label, "username");
    /// assert!((detail.score - 0.88).abs() < 1e-6);
    /// ```
    pub fn username_detail(&self, candidate: &str) -> Option<Detail<'_>> {
        self.person(candidate, Mode::Username)
    }

    /// Does this domain copy a protected entry? Takes a host name or a URL.
    ///
    /// Domains are compared by registrable domain (the part someone
    /// registers, found with the bundled Public Suffix List), so
    /// "login.acme.co.uk" is judged as "acme.co.uk". It looks for:
    ///
    /// - look-alike names: confusable characters, digits for letters,
    ///   letter pairs. Internationalized names are shown decoded and
    ///   encoded in a `punycode` reason;
    /// - typo domains: one edit, swapped neighbours;
    /// - combined domains: the protected name plus a word on a different
    ///   registrable domain ("acme-careers.net", "acmejobs.net",
    ///   "login-acme.com");
    /// - the same name under a different ending ("acme.cm" for "acme.com");
    /// - the protected domain or name as a subdomain of something else
    ///   ("acme.com.evil.example"), or before the "@" of a URL
    ///   (`https://acme.com@evil.example`).
    ///
    /// A protected domain itself and its subdomains are never findings.
    /// Returns the finding with label `domain`, or `None`, also when the
    /// input holds no domain name (an IP address, a bare word).
    ///
    /// ```
    /// use targa_lookalike::{Confidence, Protected};
    ///
    /// let list = Protected::new(["acme.com", "paypal.com"]);
    /// let check = |domain| list.check_domain(domain).map(|f| {
    ///     (f.reasons[0].code.clone(), f.confidence)
    /// });
    ///
    /// assert_eq!(check("xn--pypal-4ve.com"), Some(("confusable_characters".into(), Confidence::High)));
    /// assert_eq!(check("paypa1.com"), Some(("digit_substitution".into(), Confidence::High)));
    /// assert_eq!(check("paypall.com"), Some(("typo".into(), Confidence::Low)));
    /// assert_eq!(check("acmejobs.net"), Some(("combined_domain".into(), Confidence::Medium)));
    /// assert_eq!(check("acme.cm"), Some(("tld_swap".into(), Confidence::Medium)));
    /// assert_eq!(check("acme.de"), Some(("tld_swap".into(), Confidence::Low)));
    /// assert_eq!(check("http://acme.com.evil.example/x"), Some(("brand_in_subdomain".into(), Confidence::High)));
    /// assert_eq!(check("https://acme.com@evil.example/"), Some(("brand_in_userinfo".into(), Confidence::High)));
    /// assert_eq!(check("https://shop.acme.com/cart"), None);
    /// assert_eq!(check("macmeyer-demo.com"), None);
    ///
    /// // The punycode reason shows both forms.
    /// let finding = list.check_domain("xn--pypal-4ve.com").unwrap();
    /// let punycode = finding.reasons.iter().find(|r| r.code == "punycode").unwrap();
    /// assert!(punycode.detail.contains("pаypal.com") && punycode.detail.contains("xn--pypal-4ve.com"));
    /// ```
    pub fn check_domain(&self, candidate: &str) -> Option<Finding> {
        self.domain_detail(candidate).map(Finding::from)
    }

    /// [`Protected::check_domain`] with the closeness score; see [`Detail`].
    ///
    /// ```
    /// use targa_lookalike::Protected;
    ///
    /// let list = Protected::new(["acme.com"]);
    /// let detail = list.domain_detail("acme-login.net").unwrap();
    /// assert_eq!(detail.protected, "acme.com");
    /// assert_eq!(detail.label, "domain");
    /// assert!((detail.score - 0.70).abs() < 1e-6);
    /// ```
    pub fn domain_detail(&self, candidate: &str) -> Option<Detail<'_>> {
        let host = host::parse(candidate)?;
        let at = host.registrable?;
        let registrable = host::canonical(&host.join(at));
        if self.domains.contains_key(&registrable) || self.allowed_domains.contains(&registrable) {
            return None;
        }
        let parent = host.join(at);

        // A protected domain before the "@" of a URL that goes elsewhere.
        let shown = host::userinfo_host(candidate)
            .and_then(|user| user.registrable_domain())
            .map(|domain| host::canonical(&domain));
        if let Some((shown, &entry)) = shown.and_then(|d| self.domains.get_key_value(&d)) {
            let mut verdict = Verdict::new();
            verdict.add(
                Code::BrandInUserinfo,
                0.80,
                format!(
                    "The protected domain {shown} is written before the “@” of a link that goes to {parent}."
                ),
            );
            verdict.at_least(Confidence::High);
            return self.detail(entry, Mode::Domain, verdict);
        }

        // A protected domain, whole, among the subdomains.
        for end in (1..=at).rev() {
            for count in 2..=self.domain_depth.min(end) {
                let run = host::canonical(&host.labels[end - count..end].join("."));
                if let Some(&entry) = self.domains.get(&run) {
                    let mut verdict = Verdict::new();
                    verdict.add(
                        Code::BrandInSubdomain,
                        0.80,
                        format!("The protected domain {run} is used as a subdomain of {parent}."),
                    );
                    verdict.at_least(Confidence::High);
                    self.punycode(&host, &mut verdict);
                    return self.detail(entry, Mode::Domain, verdict);
                }
            }
        }

        let label: Vec<char> = host.written[at].chars().collect();
        if label.len() <= MAX_CHARS {
            if let Some(hit) = self.labels.search(&label, &self.affixes, 0) {
                return self.label_detail(&host, &label, &hit, false);
            }
            // The protected name as one hyphen-separated part.
            let parts: Vec<&[char]> = label.split(|c| *c == '-').collect();
            if (2..=8).contains(&parts.len()) {
                let none = Affixes::default();
                for part in parts {
                    match self.labels.search(part, &none, 0) {
                        Some(hit)
                            if !self.labels.item(hit.item).weak
                                || hit.kind != HitKind::Identical =>
                        {
                            if let Some(detail) = self.label_detail(&host, part, &hit, true) {
                                return Some(detail);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if let Some(hit) = self.labels.search(&label, &self.affixes, self.typos) {
                return self.label_detail(&host, &label, &hit, false);
            }
        }

        // The protected name alone, or a look-alike of it, as a subdomain.
        let none = Affixes::default();
        for sub in host.written[..at].iter().rev().take(8) {
            let chars: Vec<char> = sub.chars().take(MAX_CHARS).collect();
            let Some(hit) = self.labels.search(&chars, &none, 0) else {
                continue;
            };
            let item = self.labels.item(hit.item);
            let mut verdict = Verdict::new();
            if hit.kind == HitKind::Exact {
                let mut facts = explain::explain(&self.labels, &hit, &chars, &none);
                facts.seps = None;
                facts.edge.clear();
                self.judge(Mode::Domain, &facts, item.weak, item.letters, &mut verdict);
                if verdict.reasons.is_empty() {
                    continue;
                }
            } else if hit.kind != HitKind::Identical {
                continue;
            }
            let name: String = item.text.iter().collect();
            verdict.add(
                Code::BrandInSubdomain,
                0.60,
                format!("The protected name “{name}” is used as a subdomain of {parent}."),
            );
            self.punycode(&host, &mut verdict);
            return self.detail(item.entry, Mode::Domain, verdict);
        }
        None
    }

    /// The result for a match on the registrable name of `host`, or on one
    /// hyphen-separated part of it (`part`).
    fn label_detail(
        &self,
        host: &Host,
        chars: &[char],
        hit: &Hit,
        part: bool,
    ) -> Option<Detail<'_>> {
        let item = self.labels.item(hit.item);
        let endings = self.endings.get(&hit.item).map_or(&[][..], Vec::as_slice);
        let ending = host.suffix();
        let name: String = item.text.iter().collect();
        let mut verdict = Verdict::new();
        let strong = !item.weak;

        if hit.kind == HitKind::Identical && !part {
            // The same name under another ending. A name entry says nothing
            // about which domains are its own.
            if endings.is_empty() {
                return None;
            }
            // "github.io" is a host for anyone's pages; "com.ru" is the
            // protected ending with more behind it.
            let extended = endings.iter().any(|e| {
                ending
                    .strip_prefix(e.as_str())
                    .is_some_and(|r| r.starts_with('.'))
            });
            if host.private_suffix && !extended {
                verdict.add(
                    Code::BrandInSubdomain,
                    0.60,
                    format!("The protected name “{name}” is registered under the shared domain {ending}."),
                );
            } else {
                verdict.add(Code::TldSwap, 0.85, tld_detail(&ending, endings));
                if endings.iter().any(|e| lookalike_ending(&ending, e)) {
                    verdict.at_least(Confidence::Medium);
                }
            }
            self.punycode(host, &mut verdict);
            return self.detail(item.entry, Mode::Domain, verdict);
        }

        let mut facts = explain::explain(&self.labels, hit, chars, &self.affixes);
        if hit.kind == HitKind::Exact && endings.is_empty() && facts.only_separators() && !part {
            return None; // "pavel-durov.com" for the name "Pavel Durov"
        }
        let words = std::mem::take(&mut facts.words);
        if part {
            // The hyphens around the part are the combination, not a trick.
            facts.seps = None;
            facts.edge.clear();
        }
        self.judge(Mode::Domain, &facts, item.weak, item.letters, &mut verdict);
        if part {
            verdict.add(
                Code::Combined,
                0.60,
                format!("The protected name “{name}” is combined with other words in a different domain."),
            );
        } else if !words.is_empty() {
            let plural = if words.len() == 1 { "word" } else { "words" };
            verdict.add(
                Code::Combined,
                0.70,
                format!(
                    "The protected name “{name}” is combined with the {plural} {} in a different domain.",
                    quoted(&words)
                ),
            );
            if strong {
                verdict.at_least(Confidence::Medium);
            }
        }
        if let Some(edit) = facts.edit {
            // Only the slips of a typing hand, in a name long enough that
            // no other word is likely to sit one slip away.
            let slip = matches!(
                edit,
                Typo::Doubled(_) | Typo::Undoubled(_) | Typo::Swapped(..)
            );
            if slip && item.letters >= 8 {
                verdict.at_least(Confidence::Medium);
            }
        }
        let same_ending = endings.contains(&ending);
        if !endings.is_empty() && !same_ending && hit.kind != HitKind::Affix && !part {
            verdict.add(Code::TldSwap, 0.85, tld_detail(&ending, endings));
        }
        if verdict.reasons.is_empty() {
            return None;
        }
        self.punycode(host, &mut verdict);
        self.detail(item.entry, Mode::Domain, verdict)
    }

    /// Adds the `punycode` reason for an internationalized host.
    fn punycode(&self, host: &Host, verdict: &mut Verdict) {
        if !host.idn {
            return;
        }
        if let Some(ascii) = host.ascii() {
            verdict.add(
                Code::Punycode,
                1.0,
                format!(
                    "Internationalized domain name: it reads as {} and is encoded as {ascii}.",
                    host.join(0)
                ),
            );
        }
    }

    /// The check shared by display names and user names.
    fn person(&self, candidate: &str, mode: Mode) -> Option<Detail<'_>> {
        let chars = prepare(candidate);
        if chars.is_empty() {
            return None;
        }
        let plain = casefold(&chars.iter().collect::<String>());
        if self.allowed.contains(&plain) {
            return None;
        }
        let hit = self.names.search(&chars, &self.affixes, self.typos)?;
        let item = self.names.item(hit.item);
        let mut verdict = Verdict::new();
        if hit.kind == HitKind::Identical {
            if !self.identical {
                return None;
            }
            verdict.add(
                Code::Identical,
                1.0,
                format!(
                    "The same {} as the protected one, ignoring case.",
                    mode.what()
                ),
            );
            verdict.at_least(Confidence::Medium);
            return self.detail(item.entry, mode, verdict);
        }
        let facts = explain::explain(&self.names, &hit, &chars, &self.affixes);
        self.judge(mode, &facts, item.weak, item.letters, &mut verdict);
        if !facts.words.is_empty() {
            let plural = if facts.words.len() == 1 {
                "word"
            } else {
                "words"
            };
            verdict.add(
                Code::AddedWord,
                0.75,
                format!(
                    "The {plural} {} added to the protected {}.",
                    quoted(&facts.words),
                    mode.what()
                ),
            );
            // "teammate" is not "mate" with a word added.
            if !item.weak && (item.letters >= 5 || !facts.glued) {
                verdict.at_least(Confidence::Medium);
            }
        }
        if verdict.reasons.is_empty() {
            // Nothing but hidden characters or decoration at the ends.
            let hidden = explain::hidden(&chars);
            if hidden.is_empty() {
                verdict.add(
                    Code::Separators,
                    0.90,
                    format!("Written differently around the protected {}.", mode.what()),
                );
            } else {
                verdict.add(
                    Code::Invisible,
                    0.98,
                    format!(
                        "Invisible characters around the {}: {}.",
                        mode.what(),
                        code_points(&hidden)
                    ),
                );
            }
        }
        self.detail(item.entry, mode, verdict)
    }

    /// Turns the facts every mode shares into reasons, score and confidence.
    /// Added words are left to the caller: they mean different things in a
    /// name and in a domain.
    fn judge(&self, mode: Mode, facts: &Facts, weak: bool, letters: usize, verdict: &mut Verdict) {
        let strong = !weak;
        let what = mode.what();
        let domain = mode == Mode::Domain;
        // Other spellings of one name count as the name itself.
        let same_name = if self.identical {
            Confidence::Medium
        } else {
            Confidence::Low
        };
        let list = |class: fn(&SwapClass) -> bool| -> Option<String> {
            let items: Vec<String> = facts
                .swaps
                .iter()
                .filter(|s| class(&s.class))
                .map(|s| format!("{} in place of {}", describe(&s.cand), describe(&s.prot)))
                .collect();
            let shown = items.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
            match items.len() {
                0 => None,
                1..=4 => Some(shown),
                n => Some(format!("{shown} and {} more", n - 4)),
            }
        };
        if let Some(items) = list(|c| *c == SwapClass::Confusable) {
            verdict.add(
                Code::Confusable,
                0.95,
                format!("Look-alike characters: {items}."),
            );
            verdict.at_least(if strong {
                Confidence::High
            } else {
                Confidence::Medium
            });
        }
        if !facts.invisible.is_empty() {
            verdict.add(
                Code::Invisible,
                0.98,
                format!(
                    "Invisible characters inside the {what}: {}.",
                    code_points(&facts.invisible)
                ),
            );
            verdict.at_least(if strong {
                Confidence::High
            } else {
                Confidence::Medium
            });
        }
        if let Some(items) = list(|c| *c == SwapClass::Digit) {
            verdict.add(
                Code::Digit,
                0.88,
                format!("Digits in place of letters: {items}."),
            );
            if strong {
                verdict.at_least(Confidence::High);
            } else if domain {
                verdict.at_least(Confidence::Medium);
            }
        }
        if let Some(items) = list(|c| matches!(c, SwapClass::AsciiOne | SwapClass::AsciiPair(_))) {
            verdict.add(
                Code::Ascii,
                0.92,
                format!("Letters that read alike: {items}."),
            );
            let sure = facts.swaps.iter().any(|s| match s.class {
                SwapClass::AsciiOne => true,
                SwapClass::AsciiPair(min) => letters >= min,
                _ => false,
            });
            if sure && strong {
                verdict.at_least(Confidence::High);
            } else if sure && domain {
                verdict.at_least(Confidence::Medium);
            }
        }
        if let Some(edit) = facts.edit {
            let l = |c: char| format!("“{c}”");
            let how = match edit {
                Typo::Swapped(a, b) => format!("{} and {} are swapped", l(a), l(b)),
                Typo::Doubled(c) => format!("{} is doubled", l(c)),
                Typo::Undoubled(c) => format!("the doubled {} is written once", l(c)),
                Typo::Dropped(c) => format!("{} is left out", l(c)),
                Typo::Added(c) => format!("{} is added", l(c)),
                Typo::Replaced { from, with } => {
                    format!("{} is written in place of {}", l(with), l(from))
                }
                Typo::Two => String::new(),
            };
            let (edits, detail) = if edit == Typo::Two {
                (2.0, format!("Two edits away from the protected {what}."))
            } else {
                (
                    1.0,
                    format!("One edit away from the protected {what}: {how}."),
                )
            };
            let factor = 0.9 * (1.0 - edits / letters.max(1) as f32).max(0.0);
            verdict.add(Code::Typo, factor, detail);
        }
        if let Some(items) = list(|c| *c == SwapClass::Accent) {
            verdict.add(
                Code::Accent,
                0.92,
                format!("Accent marks added or removed: {items}."),
            );
            match mode {
                Mode::Name => verdict.at_least(same_name),
                _ if strong => verdict.at_least(Confidence::Medium),
                _ => {}
            }
        }
        if let Some(items) = list(|c| *c == SwapClass::Variant) {
            verdict.add(
                Code::Variant,
                0.92,
                format!("Another way to write the same letter: {items}."),
            );
            match mode {
                Mode::Name => verdict.at_least(same_name),
                Mode::Username if strong => verdict.at_least(Confidence::Medium),
                Mode::Domain if strong => verdict.at_least(Confidence::High),
                Mode::Domain => verdict.at_least(Confidence::Medium),
                Mode::Username => {}
            }
        }
        match &facts.seps {
            Some(Seps::Added(added, count)) => {
                verdict.add(
                    Code::Separators,
                    0.90,
                    format!(
                        "Separators added inside the {what}: {}.",
                        quoted(added.iter().take(3))
                    ),
                );
                // One or two are how an honest namesake writes the name
                // ("john.smith", "Mary Ann"); a name spelled out letter by
                // letter is not. A domain has no honest reason for either.
                if strong && (domain || *count >= 3) {
                    verdict.at_least(Confidence::Medium);
                } else if mode == Mode::Name {
                    verdict.at_least(same_name);
                }
            }
            Some(other) => {
                let how = if *other == Seps::Removed {
                    "removed from"
                } else {
                    "moved or changed inside"
                };
                verdict.add(
                    Code::Separators,
                    0.90,
                    format!("Separators {how} the {what}."),
                );
                let spelled_out = matches!(other, Seps::Changed(more) if *more >= 3);
                match mode {
                    _ if strong && spelled_out => verdict.at_least(Confidence::Medium),
                    Mode::Name => verdict.at_least(same_name),
                    Mode::Domain if strong => verdict.at_least(Confidence::Medium),
                    _ => {}
                }
            }
            None if !facts.edge.is_empty() => verdict.add(
                Code::Separators,
                0.90,
                format!(
                    "Characters added around the {what}: {}.",
                    quoted(facts.edge.iter().take(3))
                ),
            ),
            None => {}
        }
        if !facts.digits.is_empty() {
            verdict.add(
                Code::AddedDigits,
                0.85,
                format!("Digits “{}” added to the protected {what}.", facts.digits),
            );
        }
        if !facts.scripts.is_empty() {
            verdict.add(
                Code::MixedScript,
                1.0,
                format!(
                    "Letters of different scripts in one {what}: {}.",
                    facts.scripts.join(", ")
                ),
            );
        }
        // A typo is never the strongest kind of evidence.
        if facts.edit.is_some() {
            verdict.confidence = verdict.confidence.min(Confidence::Medium);
        }
    }

    fn detail(&self, entry: u32, mode: Mode, mut verdict: Verdict) -> Option<Detail<'_>> {
        verdict.reasons.sort_by_key(|(code, _)| *code);
        let reasons = verdict
            .reasons
            .into_iter()
            .map(|(code, detail)| Reason {
                code: code.as_str().to_owned(),
                detail,
            })
            .collect();
        Some(Detail {
            protected: self.entries.get(entry as usize)?,
            label: mode.label(),
            score: verdict.score.clamp(0.0, 1.0),
            confidence: verdict.confidence,
            reasons,
        })
    }
}

/// True when `ending` passes for the protected ending `protected`: one edit
/// away from an ending of three letters or more (".co", ".cm" for ".com").
fn lookalike_ending(ending: &str, protected: &str) -> bool {
    if protected.chars().count() < 3 || protected.contains('.') || ending.contains('.') {
        return false;
    }
    let a: Vec<char> = ending.chars().collect();
    let b: Vec<char> = protected.chars().collect();
    distance::prefix_distances(&a, &b, 1).pop() == Some(1)
}

fn tld_detail(ending: &str, endings: &[String]) -> String {
    let protected: Vec<String> = endings.iter().take(3).map(|e| format!(".{e}")).collect();
    format!(
        "The same name under a different ending: .{ending} in place of {}.",
        protected.join(", ")
    )
}

/// The registrable domain of a host name or URL: the public suffix plus one
/// label, the part someone registers. Lower-case, with punycode decoded.
///
/// Uses the bundled Public Suffix List ([`PUBLIC_SUFFIX_LIST_VERSION`]),
/// wildcard and exception rules and the private section (hosting platforms
/// such as "github.io") included. `None` when the input holds no domain
/// name, or is a public suffix itself.
///
/// Reads at most the first 4,096 characters; time is linear in that.
///
/// ```
/// use targa_lookalike::registrable_domain;
///
/// assert_eq!(registrable_domain("https://login.acme.co.uk/x").as_deref(), Some("acme.co.uk"));
/// assert_eq!(registrable_domain("www.xn--pypal-4ve.com").as_deref(), Some("pаypal.com"));
/// assert_eq!(registrable_domain("team.github.io").as_deref(), Some("team.github.io"));
/// assert_eq!(registrable_domain("co.uk"), None);
/// assert_eq!(registrable_domain("192.168.0.1"), None);
/// ```
pub fn registrable_domain(host_or_url: &str) -> Option<String> {
    host::parse(host_or_url)?.registrable_domain()
}

/// Snapshot of the bundled Public Suffix List: the `VERSION` line of the
/// file, a UTC date and time.
///
/// ```
/// assert!(targa_lookalike::PUBLIC_SUFFIX_LIST_VERSION.starts_with("2026-12-08"));
/// ```
pub const PUBLIC_SUFFIX_LIST_VERSION: &str = tables::PSL_VERSION;
