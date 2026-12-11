# targa-lookalike

[![crates.io](https://img.shields.io/crates/v/targa-lookalike)](https://crates.io/crates/targa-lookalike)
[![docs.rs](https://img.shields.io/docsrs/targa-lookalike)](https://docs.rs/targa-lookalike)
[![CI](https://github.com/targaxyz/targa-lookalike-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/targaxyz/targa-lookalike-rs/actions/workflows/ci.yml)
[![Rust 1.71+](https://img.shields.io/badge/rust-1.71%2B-blue)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Detect fake staff accounts, copycat usernames and look-alike domains in Rust, using public Unicode data and the Public Suffix List.

A platform (a chat app, a dating app, a job board, a marketplace) has names
other people must not pass for: its staff and admins, its brand, the employers
that post on it, its own domains. Give this crate that list. For any display
name, username or domain it tells you which entry is being copied, how closely,
and why, in plain words.

```rust
use targa_lookalike::{Confidence, Protected};

// Everything you protect, in one list.
let protected = Protected::new(["Pavel Durov", "binance", "acme.com"]);

// A fake staff account: a display name with a Cyrillic "а".
let finding = protected.check_name("Pаvel Durov").unwrap();
assert_eq!(finding.value, "Pavel Durov");
assert_eq!(finding.confidence, Confidence::High);
assert_eq!(finding.reasons[0].code, "confusable_characters");
assert_eq!(
    finding.reasons[0].detail,
    "Look-alike characters: Cyrillic а (U+0430) in place of Latin a."
);

// A copycat username: a digit for a letter, and "support" added.
let finding = protected.check_username("@b1nance_support").unwrap();
assert_eq!(finding.value, "binance");
assert!(finding.has_reason("digit_substitution") && finding.has_reason("added_word"));

// A fake employer domain: the brand plus a word.
let finding = protected.check_domain("https://acme-careers.net/apply").unwrap();
assert_eq!(finding.reasons[0].code, "combined_domain");

// The brand hidden in a subdomain of something else.
let finding = protected.check_domain("acme.com.evil.example").unwrap();
assert_eq!(finding.reasons[0].code, "brand_in_subdomain");

// Somebody else, and the real thing.
assert!(protected.check_name("Pavel Petrov").is_none());
assert!(protected.check_domain("careers.acme.com").is_none());
```

It is a general tool against spam, scams and abuse on any platform that shows
names or links. It compares strings: it does not know who owns a name, so you
supply the list and decide what to do with a finding.

## Install

```sh
cargo add targa-lookalike
```

Rust 1.71 or later. No `unsafe` code. The Unicode tables and the Public Suffix
List are built into the crate at compile time; nothing is read or downloaded
at run time.

One dependency: [`targa-finding`](https://github.com/targaxyz/targa-rs), the
small result type shared by the Targa tools (it has no required dependencies
of its own). The optional `serde` feature makes findings serializable. `serde_json`
is used by the tests only.

## What each check catches

| Trick | Example (protected entry) | `check_name` | `check_username` | `check_domain` | Reason code |
|---|---|---|---|---|---|
| Look-alike letters from another script | "Pаvel" with a Cyrillic "а" | yes | yes | yes | `confusable_characters` |
| Invisible characters between letters | "Pa​vel" with a zero-width space | yes | yes | yes | `invisible_characters` |
| Digits for letters | "adm1n", "supp0rt", "t3legram" | yes | yes | yes | `digit_substitution` |
| Plain letters that read alike | "telegrarn" (rn/m), "vvhatsapp" (vv/w), "clurov" (cl/d), "paypaI" (capital I for l) | yes | yes | yes | `ascii_lookalike` |
| A typo: a letter doubled, dropped, swapped, changed | "binnance", "telgram", "binanse" | yes | yes | yes | `typo` |
| A word added | "Binance Support", "official_binance", "acme_hr" | yes | yes | | `added_word` |
| The brand plus words, on a different domain | "acme-careers.net", "acmejobs.net", "login-acme.com" (acme.com) | | | yes | `combined_domain` |
| Separators added, removed or moved | "b.i.n.a.n.c.e", "pavel.durov" for "pavel_durov", "pay-pal.com" | yes | yes | yes | `separators` |
| Digits added at the ends | "binance24" | yes | yes | yes | `added_digits` |
| Accents added or removed | "Pável", "telegrám.org" | yes | yes | yes | `accent_marks` |
| Another way to write a letter | Persian "ی" for Arabic "ي", dotless "ı" for "i" | yes | yes | yes | `letter_variant` |
| The same name under a different ending | "acme.cm", "acme.com.co" (acme.com) | | | yes | `tld_swap` |
| The brand as a subdomain of something else | "acme.com.evil.example", "acme.example.net" | | | yes | `brand_in_subdomain` |
| The brand before the "@" of a link | "https://acme.com@evil.example" | | | yes | `brand_in_userinfo` |
| An identical name, when you ask for it | "pavel durov" | yes | yes | | `identical` |

Two more codes add detail to a finding: `mixed_script` (the candidate mixes
scripts in one name) and `punycode` (the domain is internationalized; the
detail shows it decoded and encoded, "pаypal.com" and "xn--pypal-4ve.com").
`REASON_CODES` lists all of them, strongest evidence first; a finding lists
its reasons in that order, so the first is the main one.

`check_domain` takes a host name or a URL and compares registrable domains
(the public suffix plus one label), so "login.acme.co.uk" is judged as
"acme.co.uk". A protected domain and its subdomains are never findings.

## The result

Every check returns `Option<Finding>`. `Finding` is the type shared by the
Targa tools (re-exported from `targa-finding`):

| Field | Value |
|---|---|
| `kind` | `Kind::Lookalike` |
| `label` | `name`, `username` or `domain` |
| `value` | the protected entry that is copied, as you gave it |
| `confidence` | `High`, `Medium` or `Low` |
| `reasons` | one or more `Reason { code, detail }`: a stable snake_case code and one plain sentence |

`name_detail`, `username_detail` and `domain_detail` return the same result as
a `Detail`, with a numeric `score`.

**Confidence** says how sure the check is that this is a copy and not an
honest name. Act on `High`; review `Medium`; treat `Low` as a hint to add to
other signals. Look-alike and invisible characters, digits for letters and the
brand inside another domain are `High`. Added words, combined domains and
spelled-out names are `Medium`. What an honest namesake also does (a typo
away, digits or an underscore at the end, another country's ending) is `Low`.

**Score** says how close the candidate is to the protected entry, from 0.0 to
1.0. It starts at 1.0 and is multiplied by one factor per kind of change:

| Change | Factor |
|---|---|
| `identical` | 1.0 |
| `invisible_characters` | 0.98 |
| `confusable_characters` | 0.95 |
| `ascii_lookalike`, `accent_marks`, `letter_variant` | 0.92 |
| `separators` | 0.90 |
| `digit_substitution` | 0.88 |
| `added_digits`, `tld_swap` | 0.85 |
| `brand_in_userinfo` | 0.80 |
| `brand_in_subdomain` | 0.80 for the whole domain, 0.60 for the name alone |
| `added_word` | 0.75 |
| `combined_domain` | 0.70 with a known word, 0.60 otherwise |
| `typo` | 0.9 × (1 − edits ÷ letters of the entry) |

"Pаvel Durov" scores 0.95; "b1nance_support" scores 0.88 × 0.75 = 0.66. The
score is a ranking aid, for sorting a review queue or choosing between
matches. It is not a probability.

## Options

```rust
use targa_lookalike::Protected;

let protected = Protected::new(["binance", "binance.com"])
    .max_typo_distance(2)                       // 0 = no typos, 1 = default, 2 = most
    .affixes(["support", "vip"])                // replace the default word list
    .allow(["@Binance_Support", "binance.us"])  // real accounts and sites that would match
    .identical(true);                           // also report the same name on another account

assert!(protected.check_username("binance_support").is_none()); // allowed
assert!(protected.check_username("binance_vip").is_some());
assert!(protected.check_domain("www.binance.us").is_none());    // allowed
assert!(protected.check_name("BINANCE").is_some());             // identical
```

| Option | Default | What it does |
|---|---|---|
| `max_typo_distance(n)` | 1 | Edits that still count as a typo. Two edits apply only to entries of ten letters or more. |
| `affixes(words)` | `Protected::DEFAULT_AFFIXES` | The words that make "name + word" a finding ("support", "official", "team", "hr", "careers", "login" and about 100 more). |
| `allow(names)` | none | Names and domains that are fine: your real support handle, a regional site. |
| `identical(true)` | off | Report a candidate equal to an entry. For display names, where the account is known to be a different one. |

Entries that are domains ("acme.com", "shop.acme.co.uk", a URL) are told apart
by their ending, which must be in the Public Suffix List. Every other entry is
a name. A domain that is exactly a name entry ("acme.net" for the entry
"Acme") is not a finding, because the list does not say which domains are
yours: list your real domains.

## False alarms

Real people share names and short names collide, so the checks hold back
where honest strings look the same. The rules:

- **Weak entries.** An entry of three letters or fewer (one character in
  Chinese, Japanese or Korean), or a single common first name ("Anna",
  "Alex"), is shared by many honest people. Only look-alike and invisible
  characters reach `Medium` for it; everything else is `Low`, and it gets no
  typo matching.
- **Typos scale with length.** None below five letters, one edit for five to
  nine, two from ten on. In names and usernames a typo alone is always `Low`:
  real names sit one edit apart ("Maria Garcia" and "Mario Garcia"). In
  domains only a doubled, undoubled or swapped letter in a name of eight
  letters or more is `Medium` ("microsooft.com"); words sit one edit apart
  too ("finder.com" and "tinder.com").
- **Identical names** are reported only when asked. Other spellings of one
  display name (accents, "ی" for "ي", separators removed: "Mary Ann" and
  "Maryann") are `Low` unless identical names are reported.
- **What a namesake picks.** Digits or punctuation at the ends
  ("johnsmith1", "anna_") and one or two separators ("john.smith") are `Low`.
  Three or more added separators ("b.i.n.a.n.c.e") are `Medium`.
- **Letter pairs.** "rn" for "m" and "vv" for "w" count with confidence from
  seven letters, "cl" for "d" from eight: short words differ in just that way
  ("modern" and "modem", "Clara" and "Dara").
- **A capital "L" is not an "I".** A capital "I", a small "l" and a digit "1"
  are drawn alike; a capital "L" and a small "i" are not, so "Lan" does not
  match "Ian".
- **Words glued to short names.** "teammate" is not "mate" with a word added:
  a known word written right against an entry of four letters or fewer is
  `Low` in names and usernames.
- **Brand inside a longer word.** In a domain the brand must be the whole
  name, a whole hyphen-separated part, or the name with known words around
  it. "macmeyer-demo.com" does not contain "acme". A brand with unknown words
  ("apple-tree.org") is `Low`.
- **The same name under another ending** is often an unrelated company or a
  national site: `Low`. It is `Medium` only when the ending itself is one
  edit from the protected one (".co", ".cm" for ".com").
- **Emoji and decoration** after a name are not hidden characters, and a
  zero-width joiner is ordinary spelling in Persian or Hindi.

Two files of test cases hold the checks to this, as plain JSON so that ports
in other languages can replay them:

| File | Pairs | Result with the default settings |
|---|---|---|
| `tests/innocent.json` | 499 honest pairs (177 names, 148 usernames, 174 domains): other real people, ordinary usernames, unrelated domains, many of them one letter from the protected entry | 498 give no finding (298) or a `Low` hint (200); 1 (0.2%) gives a `Medium` finding and is marked as a known false alarm |
| `tests/lookalikes.json` | 447 copies (146 names, 140 usernames, 161 domains) in Latin, Cyrillic, Greek, Armenian, Arabic, Hebrew, Han, Japanese, Korean, Thai, Devanagari and Georgian | 442 (98.9%) are found with the expected main reason; 324 (72.5%) at `Medium` or `High`; 5 are marked as known misses |

The pairs were written by hand for this crate; they measure these rules, not
traffic on a real platform. The copies found only at `Low` are the typos and
the added digits and separators, by the rules above.

The corpora are kept in [targa-testdata](https://github.com/targaxyz/targa-testdata), which holds the same files for every port of the tools; `tests/` carries a byte-for-byte copy.

## Limits

- It compares strings. It is not a spam filter, a phishing detector or a
  moderation system, and it does not know which names or domains are real.
- Two honest names that read the same are reported, because that is what a
  look-alike is: "Erna Schmidt" and "Ema Schmidt" in a sans-serif font.
- A brand's own second domain ("microsoftonline.com" beside "microsoft.com")
  is a combined domain to the check. Put it in the list or in `allow`.
- Added words are found from a list. "Pavel Durov CEO Telegram" is not a
  finding unless "telegram" is an affix; pass your own list with `affixes`.
- Only the registrable name and whole subdomain labels are compared.
  A look-alike with words in a subdomain ("paypa1-login.example.net") is
  not found.
- Look-alikes made from pictures, emoji, translation or transliteration
  ("Павел" for "Pavel") are out of scope.
- A skeleton is for comparison, never for display.
- The UTS #39 functions follow `confusables.txt` exactly. Some pairs people
  consider look-alikes are not in it: the digit `0` matches capital `O` but
  not lowercase `o`, so `is_confusable("g00gle", "google", false)` is
  `false`. The protected list is looser on purpose: it reads digits as the
  letters they stand for and adds "vv"/"w" and "cl"/"d".
- `mixed_script` flags whole words from two scripts too ("Telegram Телеграм");
  split on spaces first if you want to check word by word.
- `whole_script_confusables` is a per-letter approximation: it says another
  script could imitate the string, not that a real word exists there.

### Running time

Every function returns on any input and none panics.

- `Protected::new` takes time and memory in proportion to the total length of
  the list. With typos on, each entry of five letters or more also stores one
  hash per letter (per pair of letters, for entries of ten or more with
  `max_typo_distance(2)`).
- `check_name` and `check_username` cut the candidate at 128 characters and
  its comparison keys at 512. Identical, look-alike, separator and added-word
  matches are hash look-ups, so their cost does not depend on the length of
  the list: a few dozen look-ups for an ordinary candidate, at most about
  512² ÷ 2 for one built to be slow. Typos are found through the stored
  hashes, by binary search: for keys of at most 64 characters, one look-up
  per letter (per pair of letters with `max_typo_distance(2)`), for at most
  9 readings of the candidate, and at most 64 entries compared letter by
  letter each time.
- `check_domain` and `registrable_domain` read at most the first 4,096
  characters of the input and accept hosts of at most 255.
- `skeleton`, `is_confusable`, the script functions and `is_lookalike_domain`
  take time in proportion to the input (times a logarithm for very long
  punycode labels). `impersonates` without typos is linear in the name for a
  fixed list of affixes. `skeleton_distance` takes time in proportion to the
  product of the two lengths, and `impersonates` with `max_distance` set can
  take up to about the length of the name, times the length of a protected
  name, times `max_distance`. Cap the length of untrusted input before you
  call those two.

The tests include inputs built to be slow and a list of 60,000 entries; a
`cargo-fuzz` target covers every public function.

## The building blocks

The functions under the protected list are public too. They follow
[Unicode Technical Standard #39](https://www.unicode.org/reports/tr39/)
(Unicode Security Mechanisms) and give the same answers as the Python package
[`targa-lookalike`](https://pypi.org/project/targa-lookalike/) 0.2.1 and the
npm package of the same name.

| Function | What it returns |
|---|---|
| `skeleton(s)` | The UTS #39 skeleton of `s`, for comparison only. Strings that look alike share one. |
| `is_confusable(a, b, ignore_case)` | `true` when `a` and `b` share a skeleton. Identical strings count; check `a != b` for imitations. |
| `scripts(s)` | The scripts used ("Latin", "Cyrillic", ...), ignoring digits, punctuation and marks. |
| `mixed_script(s)` | `true` when `s` mixes scripts that are not written together. Japanese and Korean combinations are allowed. |
| `whole_script_confusables(s)` | Other scripts in which every letter of `s` has a look-alike. |
| `is_lookalike_domain(a, b)` | `true` when two different host names look the same. |
| `skeleton_distance(a, b)` | Edit distance between the two skeletons; a swap of adjacent letters counts as one. |
| `impersonates(name, protected, options)` | `Some(Match { protected, kind })` when `name` passes for one of the protected names. The older one-call check: no reasons, no domains, time in proportion to the list. |
| `registrable_domain(host_or_url)` | The public suffix plus one label: "acme.co.uk" for "https://login.acme.co.uk/x". |
| `DEFAULT_AFFIXES`, `UNICODE_VERSION`, `PUBLIC_SUFFIX_LIST_VERSION` | The words `impersonates` ignores around a name; the versions of the bundled data. |

```rust
use targa_lookalike::{impersonates, is_lookalike_domain, MatchKind, Options};

let protected = ["binance", "Pavel Durov"];
let check = |name| impersonates(name, &protected, &Options::new());

assert_eq!(check("b1nance_support").unwrap().kind, MatchKind::Affix);
assert_eq!(check("Pаvel Durov").unwrap().kind, MatchKind::Confusable);
assert!(check("alice").is_none());

assert!(is_lookalike_domain("telegrarn.org", "telegram.org"));
assert!(is_lookalike_domain("xn--pypal-4ve.com", "paypal.com")); // punycode
assert!(!is_lookalike_domain("telegram.org", "TELEGRAM.org")); // the same domain
```

`impersonates` takes an `Options` value: `identical(true)` also reports a name
equal to a protected one, `max_distance(n)` reports typos within `n` edits
(protected names of five characters or more), and `affixes(&[...])` replaces
`DEFAULT_AFFIXES`. `MatchKind` is one of `Identical`, `Confusable`,
`Separator`, `Affix`, `Typo`, checked in that order.

Differences from the Python package: the answers of the functions above are
the same, with two exceptions that follow from the languages. Python takes
normalization, case folding and "is this a letter or a digit" from the
interpreter, whose Unicode version depends on the Python release; this crate
takes all three from the bundled Unicode version, so the two can disagree on
characters newer than the interpreter's tables. A Python string can hold lone
surrogates and a Rust string cannot; surrogates that come out of a punycode
label are still compared as Python compares them. The protected list
(`Protected`, findings, domains by registrable domain) is new in this crate
and not yet in the Python and JavaScript packages.

## How it compares

- [`unicode-security`](https://crates.io/crates/unicode-security) implements
  the UTS #39 mechanisms as building blocks: a skeleton iterator, mixed-script
  detection, restriction levels and the identifier profile. Choose it for
  checking identifiers the way a compiler does, or when you want those pieces
  and will write the comparisons yourself. It builds on `unicode-normalization`
  and `unicode-script`.
- [`decancer`](https://crates.io/crates/decancer) cleans a string: it turns
  homoglyphs, leetspeak, Zalgo text and more into plain text with its own
  table of characters, handles right-to-left text, and can search and censor
  the result. Choose it when you want to read or filter what a message says.
- [`disarm`](https://crates.io/crates/disarm) canonicalizes text before it
  reaches classifiers, indexes and identifiers: UTS #39 confusable folding,
  removal of bidi and zero-width characters, host name analysis and
  transliteration, with bindings for several languages. Choose it for a
  full text-cleaning pipeline.
- This crate starts from a list of names you protect and answers one
  question per candidate: which entry does it copy, how closely, and why. It
  explains each finding (which characters, which word, which edit), judges
  domains by registrable domain with the Public Suffix List, and carries
  rules and test files against false alarms on honest names. It does not
  clean or rewrite text.

No speed comparison is made here; none has been measured.

## How the data is updated

The crate bundles two sets of data in `data/`. `build.rs` turns them into
lookup tables when the crate is compiled.

**Unicode 18.0.0**, from the Unicode Character Database and UTS #39:
`confusables.txt`, `Scripts.txt` and `ScriptExtensions.txt` unchanged, plus
six small files derived from `PropertyValueAliases.txt`,
`DerivedCoreProperties.txt`, `CaseFolding.txt` and `UnicodeData.txt`. After a
new Unicode release:

```sh
python3 scripts/update_unicode.py          # or: python3 scripts/update_unicode.py 18.0.0
cargo test
```

The script downloads the files from unicode.org, including the Unicode
normalization test that `cargo test` runs. Then update the version above and
in the documentation of `UNICODE_VERSION`.

**The Public Suffix List**, snapshot **2026-12-08** (the `VERSION` line of the
file; `PUBLIC_SUFFIX_LIST_VERSION` at run time), stored unchanged as
`data/public_suffix_list.dat`. Wildcard rules ("*.ck"), exception rules
("!www.ck"), internationalized suffixes and the private section (hosting
platforms such as "github.io") are all used. The list changes every few
weeks; refresh it when you release:

```sh
python3 scripts/update_psl.py
cargo test
```

Then update the snapshot date above and in the documentation of
`PUBLIC_SUFFIX_LIST_VERSION`.

`tests/vectors.json` holds about 9,000 answers recorded from the Python
package for the building blocks; copy the new file from the JavaScript port
(`test/vectors.json`) when the Python package changes. `tests/innocent.json`
and `tests/lookalikes.json` come from targa-testdata (change them there and
copy them in with its `tools/sync.py`); a row the checks get wrong
carries a `known` note, and the tests fail when such a row starts passing.

Fuzzing: `cargo +nightly fuzz run api -- -max_len=4096` (needs `cargo-fuzz`).

## Licence

MIT, see [LICENSE](LICENSE). The Unicode data files are © Unicode, Inc. and
used under the Unicode License v3, see [LICENSE-UNICODE](LICENSE-UNICODE). The
Public Suffix List (`data/public_suffix_list.dat`) is distributed unchanged
under the Mozilla Public License 2.0; the notice is at the top of the file.

Built and used by Targa (https://targa.dev)
