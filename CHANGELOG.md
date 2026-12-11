# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Up to 0.2.1
the version matched the Python package `targa-lookalike`, whose answers the
UTS #39 functions and `impersonates` still reproduce.

## [0.3.0] - 2026-12-11

Everything in 0.2.1 is unchanged and gives the same answers; this release
only adds.

### Added

- `Protected`: a reusable list of the names, usernames and domains you
  protect, with `check_name`, `check_username` and `check_domain`. Matches by
  look-alike characters, separators and added words are hash look-ups, so a
  check does not slow down as the list grows; typo matching is bounded.
  Options: `max_typo_distance`, `affixes`, `allow`, `identical`.
- Findings in the shared Targa shape: each check returns a `Finding`
  (`Kind::Lookalike`, label `name`, `username` or `domain`, the protected
  entry as the value, a `Confidence`, reasons). The types are re-exported
  from the new dependency `targa-finding`; the optional `serde` feature makes
  them serializable.
- Reasons with stable codes (`REASON_CODES`) and a plain sentence each, naming
  the characters, words or edit involved.
- `Detail`, from `name_detail`, `username_detail` and `domain_detail`: the
  same result with a numeric `score` from 0.0 to 1.0 for ranking.
- Domain checks by registrable domain, with a snapshot of the Public Suffix
  List (2026-12-08) compiled in: wildcard and exception rules,
  internationalized names, the private section. Catches look-alike names,
  the brand with words added, the same name under another ending, the brand
  as a subdomain of another domain and the brand before the "@" of a URL.
  A protected domain and its subdomains are never findings.
- `registrable_domain` and `PUBLIC_SUFFIX_LIST_VERSION`.
- Rules against false alarms on honest names (see the README), and two files
  of test cases replayed by the tests: `tests/innocent.json` (499 pairs) and
  `tests/lookalikes.json` (447 pairs).
- `scripts/update_psl.py` to refresh the suffix list; `data/marks.txt`,
  derived by `scripts/update_unicode.py`.
- The pathological-input tests and the fuzz target cover the new functions.

### Changed

- The crate now has one dependency, `targa-finding`.

## [0.2.1]

The first version, matching the Python package 0.2.1.

### Added

- `skeleton`, `is_confusable`, `scripts`, `mixed_script` and
  `whole_script_confusables`: the UTS #39 checks.
- `is_lookalike_domain`: host name comparison, punycode included.
- `skeleton_distance`: edit distance between skeletons.
- `impersonates` with `Options`, `Match` and `MatchKind`: does a name pass
  for one of the names you protect.
- `DEFAULT_AFFIXES` and `UNICODE_VERSION`.
- Unicode 18.0.0 data, turned into tables by `build.rs`, with
  `scripts/update_unicode.py` to refresh it.
- Tests that replay the answers recorded from the Python package, the Python
  package's own tests, the Unicode normalization test, and inputs built to be
  slow. A `cargo-fuzz` target in `fuzz/`.

[0.3.0]: https://github.com/targaxyz/targa-lookalike-rs/releases/tag/v0.3.0
