#!/usr/bin/env python3
"""Refresh the vendored Public Suffix List in data/.

Usage:
    python3 scripts/update_psl.py

Downloads https://publicsuffix.org/list/public_suffix_list.dat and stores it
unchanged as data/public_suffix_list.dat. The file carries its own snapshot
date (the "// VERSION:" line) and its licence notice (MPL 2.0).

build.rs turns the rules into a compact table at compile time, so nothing is
read or downloaded at run time. Afterwards, update the snapshot date in
README.md and in the documentation of PUBLIC_SUFFIX_LIST_VERSION, and run
`cargo test`.
"""

from __future__ import annotations

import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = ROOT / "data" / "public_suffix_list.dat"
URL = "https://publicsuffix.org/list/public_suffix_list.dat"


def main() -> int:
    print(f"fetching {URL}")
    req = urllib.request.Request(URL, headers={"User-Agent": "targa-lookalike-update"})
    with urllib.request.urlopen(req, timeout=120) as resp:
        data = resp.read()
    text = data.decode("utf-8")
    version = next(
        (ln.split(":", 1)[1].strip() for ln in text.splitlines() if ln.startswith("// VERSION:")),
        None,
    )
    if version is None or "===BEGIN ICANN DOMAINS===" not in text:
        print("the download does not look like the Public Suffix List", file=sys.stderr)
        return 1
    rules = sum(1 for ln in text.splitlines() if ln.strip() and not ln.startswith("//"))
    TARGET.write_bytes(data)
    print(f"wrote {TARGET.relative_to(ROOT)}: snapshot {version}, {rules} rules")
    return 0


if __name__ == "__main__":
    sys.exit(main())
