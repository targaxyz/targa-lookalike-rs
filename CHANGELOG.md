# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). The version
matches the Python package `targa-lookalike` whose answers it reproduces.

## [Unreleased]

Not published yet. The first release will be 0.2.1, the version of the Python
package it matches.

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

[Unreleased]: https://github.com/targaxyz/targa-lookalike-rs/commits/main
