# targa-lookalike

[![crates.io](https://img.shields.io/crates/v/targa-lookalike)](https://crates.io/crates/targa-lookalike)
[![docs.rs](https://img.shields.io/docsrs/targa-lookalike)](https://docs.rs/targa-lookalike)
[![CI](https://github.com/targaxyz/targa-lookalike-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/targaxyz/targa-lookalike-rs/actions/workflows/ci.yml)
[![Rust 1.71+](https://img.shields.io/badge/rust-1.71%2B-blue)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Detect fake staff accounts, copycat usernames and look-alike domains in Rust, using public Unicode data.

A fake account called "Pаvel" (with a Cyrillic "а"), a "b1nance_support"
handle or a link to "telegrarn.org" reads the same as the real thing to a
person. This crate tells you when two strings can pass for each other. It is a
general tool against spam, scams and abuse on any platform that shows names or
links: chat apps, forums, marketplaces, job boards, sign-up forms, mail.

It follows [Unicode Technical Standard #39](https://www.unicode.org/reports/tr39/)
(Unicode Security Mechanisms) and gives the same answers as the Python package
[`targa-lookalike`](https://pypi.org/project/targa-lookalike/) and the npm
package of the same name.

## Install

```sh
cargo add targa-lookalike
```

No dependencies at run time and no `unsafe` code. The Unicode tables are built
into the crate at compile time. Rust 1.71 or later.

The only dependency is for the tests: `serde_json` reads the file of recorded
answers that keeps this crate in step with the Python package.

## A 30-second example

```rust
use targa_lookalike::{impersonates, is_lookalike_domain, MatchKind, Options};

// The names you protect: your staff, your brand, your company.
let protected = ["binance", "Pavel Durov"];
let check = |name| impersonates(name, &protected, &Options::new());

// An impersonator: a digit for a letter, and "support" added.
let hit = check("b1nance_support").unwrap();
assert_eq!(hit.protected, "binance");
assert_eq!(hit.kind, MatchKind::Affix);

// A display name with a Cyrillic "а".
assert_eq!(check("Pаvel Durov").unwrap().kind, MatchKind::Confusable);

// Somebody else.
assert!(check("alice").is_none());

// A look-alike domain: "rn" reads as "m".
assert!(is_lookalike_domain("telegrarn.org", "telegram.org"));
assert!(is_lookalike_domain("xn--pypal-4ve.com", "paypal.com")); // punycode
assert!(is_lookalike_domain("paypaI.com", "paypal.com")); // capital i
assert!(!is_lookalike_domain("telegram.org", "TELEGRAM.org")); // the same domain
```

`impersonates` compares strings; it does not know who owns a name. Skip
accounts you already know are real (compare account ids) before you act on a
match, or your own staff will match themselves.

## What it catches

| Trick | Example | Function |
|---|---|---|
| Look-alike letters from another script | "Pаvel" with a Cyrillic "а" | `is_confusable`, `impersonates` |
| Letters that read as other letters | "telegrarn" for "telegram" | `is_confusable`, `impersonates` |
| Digits for letters | "b1nance", "G00GLE" | `impersonates` |
| Invisible characters | a zero-width space inside a name | `skeleton`, `is_confusable` |
| Separators added or removed | "bin_ance", "b.i.n.a.n.c.e", "PavelDurov" | `impersonates` |
| Words added around a name | "binance_support", "official_binance", "real_binance_24" | `impersonates` |
| Typos, when you ask for them | "binnance" | `impersonates`, `skeleton_distance` |
| A name that mixes scripts | Latin and Cyrillic in one word | `mixed_script`, `scripts` |
| A word faked entirely in another script | an all-Cyrillic "аре" that reads as Latin | `whole_script_confusables` |
| Look-alike domains, punycode included | "xn--pypal-4ve.com" for "paypal.com" | `is_lookalike_domain` |

The functions:

| Function | What it returns |
|---|---|
| `skeleton(s)` | The UTS #39 skeleton of `s`, for comparison only. Strings that look alike share one. |
| `is_confusable(a, b, ignore_case)` | `true` when `a` and `b` share a skeleton. Identical strings count; check `a != b` for imitations. |
| `scripts(s)` | The scripts used ("Latin", "Cyrillic", ...), ignoring digits, punctuation and marks. |
| `mixed_script(s)` | `true` when `s` mixes scripts that are not written together. Japanese and Korean combinations are allowed. |
| `whole_script_confusables(s)` | Other scripts in which every letter of `s` has a look-alike. |
| `is_lookalike_domain(a, b)` | `true` when two different host names look the same. |
| `skeleton_distance(a, b)` | Edit distance between the two skeletons; a swap of adjacent letters counts as one. |
| `impersonates(name, protected, options)` | `Some(Match { protected, kind })` when `name` passes for one of the protected names. |
| `DEFAULT_AFFIXES` | The words `impersonates` ignores around a name ("support", "official", "admin", ...). |
| `UNICODE_VERSION` | The version of the bundled Unicode data. |

`MatchKind` says how a name copies a protected one. `impersonates` checks, in
this order: `Identical`, `Confusable`, `Separator`, `Affix`, `Typo`. The first
protected name with a match wins; a typo is reported only when no protected
name matches more closely.

## Options

`impersonates` takes an `Options` value. `Options::new()` reports look-alikes,
separators and affixes.

| Option | Default | What it does |
|---|---|---|
| `identical(true)` | off | Also report a name equal to a protected one, ignoring case and a leading "@". Use it for display names, where you already know the account is a different one. |
| `max_distance(n)` | 0 | Report typos within `n` edits ("binnance" with 1). Only protected names of five characters or more are compared, because short names collide with ordinary words. |
| `affixes(&[...])` | `DEFAULT_AFFIXES` | The words to ignore around a name. An empty list turns affixes off; digits around a name are always ignored. |

```rust
use targa_lookalike::{impersonates, MatchKind, Options};

let names = ["binance"];
let options = Options::new().identical(true).max_distance(1).affixes(&["vip", "support"]);

assert_eq!(impersonates("Binance", &names, &options).unwrap().kind, MatchKind::Identical);
assert_eq!(impersonates("binnance", &names, &options).unwrap().kind, MatchKind::Typo);
assert_eq!(impersonates("binance_vip", &names, &options).unwrap().kind, MatchKind::Affix);
```

`is_confusable` takes `ignore_case`: with `true` both strings are case-folded
first, so "PAVEL" matches "pavel" and "STRASSE" matches "Straße".

## Limits

- It compares strings. It is not a spam filter, a phishing detector or a
  moderation system, and it does not know which names or domains are real.
  You supply the names to protect and decide what to do with a match.
- A skeleton is for comparison, never for display.
- The UTS #39 functions follow `confusables.txt` exactly and add no mappings
  of their own. Some pairs people consider look-alikes are not in it: the
  digit `0` matches capital `O` but not lowercase `o`, so
  `is_confusable("g00gle", "google", false)` is `false`. `impersonates` is
  looser on purpose: it ignores case and treats `1`, `l` and `I` as one letter.
- `mixed_script` flags whole words from two scripts too ("Telegram Телеграм");
  split on spaces first if you want to check word by word.
- `whole_script_confusables` is a per-letter approximation: it says another
  script could imitate the string, not that a real word exists there.
- `skeleton_distance` has no built-in threshold. Short names collide with
  ordinary words quickly, so pick a cut-off that fits your data.
- `is_lookalike_domain` takes bare host names, not URLs.
- Look-alikes made from pictures, emoji or a different spelling of a name are
  out of scope.
- Running time. Every function returns on any input and none panics.
  `skeleton`, `is_confusable`, the script functions and `is_lookalike_domain`
  take time in proportion to the input (times a logarithm for very long
  punycode labels). `impersonates` without typos is linear in the name for a
  fixed list of affixes. `skeleton_distance` takes time in proportion to the
  product of the two lengths, and `impersonates` with `max_distance` set can
  take up to about the length of the name, times the length of a protected
  name, times `max_distance`. Cap the length of untrusted input before you
  call those two; names are short in practice.
- Differences from the Python package. The answers are the same, with two
  exceptions that follow from the languages. Python takes normalization, case
  folding and "is this a letter or a digit" from the interpreter, whose
  Unicode version depends on the Python release; this crate takes all three
  from the bundled Unicode version, so the two can disagree on characters
  newer than the interpreter's tables. A Python string can hold lone
  surrogates and a Rust string cannot; surrogates that come out of a punycode
  label are still compared as Python compares them. `scripts` and
  `whole_script_confusables` return sorted sets, and `max_distance` cannot be
  negative.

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
- This crate answers two questions: does this name pass for one of the names
  I protect, and does this domain pass for that one. It keeps to
  `confusables.txt` for the standard functions, adds the impersonation check
  (separators, words such as "support", typos) on top, has no dependencies,
  and has the same behaviour in Rust, Python and JavaScript, checked against
  one file of recorded answers.

## How the data is updated

The crate bundles files from the Unicode Character Database and UTS #39,
**Unicode version 18.0.0**, in `data/`: `confusables.txt`, `Scripts.txt` and
`ScriptExtensions.txt` unchanged, plus five small files derived from
`PropertyValueAliases.txt`, `DerivedCoreProperties.txt`, `CaseFolding.txt` and
`UnicodeData.txt`. `build.rs` turns them into lookup tables when the crate is
compiled, so nothing is read at run time.

After a new Unicode release:

```sh
python3 scripts/update_unicode.py          # or: python3 scripts/update_unicode.py 18.0.0
cargo test
```

The script downloads the files from unicode.org, including the Unicode
normalization test that `cargo test` runs. Then update the version above and
in the documentation of `UNICODE_VERSION`. `tests/vectors.json` holds about
9,000 answers recorded from the Python package; copy the new file from the
JavaScript port (`test/vectors.json`) when the Python package changes.

Fuzzing: `cargo +nightly fuzz run api -- -max_len=4096` (needs `cargo-fuzz`).

## Licence

MIT, see [LICENSE](LICENSE). The Unicode data files are © Unicode, Inc. and
used under the Unicode License v3, see [LICENSE-UNICODE](LICENSE-UNICODE).

Built and used by Targa (https://targa.dev)
