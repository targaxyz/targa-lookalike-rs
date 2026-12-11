#!/usr/bin/env python3
"""Refresh the vendored Unicode data in data/ and tests/data/.

Usage:
    python3 scripts/update_unicode.py            # latest published version
    python3 scripts/update_unicode.py 18.0.0     # a specific version

Downloads from unicode.org and stores unchanged:
  - <v>/security/confusables.txt        (UTS #39 confusable prototypes)
  - <v>/ucd/Scripts.txt                 (Script property)
  - <v>/ucd/ScriptExtensions.txt        (Script_Extensions property)
  - <v>/ucd/NormalizationTest.txt       (into tests/data/, for the NFD test)
and derives small files so the large sources need not be vendored:
  - script_aliases.txt     from PropertyValueAliases.txt (sc short -> long name)
  - default_ignorable.txt  from DerivedCoreProperties.txt (Default_Ignorable_Code_Point)
  - case_folding.txt       from CaseFolding.txt (full case folding, statuses C and F)
  - decomposition.txt      from UnicodeData.txt (combining class, canonical decomposition)
  - alnum.txt              from UnicodeData.txt (letters and numbers)
  - marks.txt              from UnicodeData.txt (combining marks)

build.rs turns the files in data/ into compact tables at compile time.
Afterwards, update the Unicode version in README.md and run `cargo test`.
"""

from __future__ import annotations

import re
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "data"
TEST_DATA = ROOT / "tests" / "data"
BASE = "https://www.unicode.org/Public"


def fetch(url: str) -> str:
    print(f"fetching {url}")
    req = urllib.request.Request(url, headers={"User-Agent": "targa-lookalike-update"})
    with urllib.request.urlopen(req, timeout=120) as resp:
        return resp.read().decode("utf-8")


def urls(version: str) -> dict[str, str]:
    if version == "latest":
        sec, ucd = f"{BASE}/security/latest", f"{BASE}/UCD/latest/ucd"
    else:
        sec, ucd = f"{BASE}/{version}/security", f"{BASE}/{version}/ucd"
    return {
        "confusables.txt": f"{sec}/confusables.txt",
        "Scripts.txt": f"{ucd}/Scripts.txt",
        "ScriptExtensions.txt": f"{ucd}/ScriptExtensions.txt",
        "PropertyValueAliases.txt": f"{ucd}/PropertyValueAliases.txt",
        "DerivedCoreProperties.txt": f"{ucd}/DerivedCoreProperties.txt",
        "CaseFolding.txt": f"{ucd}/CaseFolding.txt",
        "UnicodeData.txt": f"{ucd}/UnicodeData.txt",
        "NormalizationTest.txt": f"{ucd}/NormalizationTest.txt",
    }


def header(text: str) -> str:
    """The first two comment lines of a UCD file: its name and version/date."""
    lines = [ln for ln in text.splitlines()[:3] if ln.startswith("#")]
    return "\n".join(lines[:2])


def script_aliases(text: str) -> str:
    out = [header(text), "# Derived: Script (sc) short alias ; long name", ""]
    for line in text.splitlines():
        m = re.match(r"^sc\s*;\s*(\w+)\s*;\s*(\w+)", line)
        if m:
            out.append(f"{m.group(1)} ; {m.group(2)}")
    return "\n".join(out) + "\n"


def default_ignorable(text: str) -> str:
    out = [header(text), "# Derived: Default_Ignorable_Code_Point ranges", ""]
    for line in text.splitlines():
        body = line.split("#", 1)[0].strip()
        if not body:
            continue
        cps, prop = (p.strip() for p in body.split(";")[:2])
        if prop == "Default_Ignorable_Code_Point":
            out.append(cps)
    return "\n".join(out) + "\n"


def case_folding(text: str) -> str:
    out = [header(text), "# Derived: full case folding (statuses C and F), code ; mapping", ""]
    for line in text.splitlines():
        body = line.split("#", 1)[0].strip()
        if not body:
            continue
        code, status, mapping = (p.strip() for p in body.split(";")[:3])
        if status in ("C", "F"):
            out.append(f"{code} ; {mapping}")
    return "\n".join(out) + "\n"


def unicode_data(text: str) -> list[tuple[int, int, list[str]]]:
    """(first, last, fields) for every row of UnicodeData.txt, ranges joined."""
    rows = []
    first = None
    for line in text.splitlines():
        if not line.strip():
            continue
        f = line.split(";")
        cp = int(f[0], 16)
        if f[1].endswith(", First>"):
            first = cp
        elif f[1].endswith(", Last>"):
            rows.append((first, cp, f))
            first = None
        else:
            rows.append((cp, cp, f))
    return rows


def decomposition(rows: list[tuple[int, int, list[str]]], source: str) -> str:
    out = [
        f"# UnicodeData-{source}.txt",
        "# Derived: code ; Canonical_Combining_Class ; canonical decomposition",
        "# Only code points with a class other than 0 or a canonical decomposition.",
        "# Hangul syllables are decomposed by rule and are not listed.",
        "",
    ]
    for lo, hi, f in rows:
        ccc = int(f[3])
        decomp = "" if f[5].startswith("<") else f[5]
        if ccc or decomp:
            assert lo == hi
            out.append(f"{f[0]} ; {ccc} ; {decomp}".rstrip())
    return "\n".join(out) + "\n"


def alnum(rows: list[tuple[int, int, list[str]]], source: str) -> str:
    """Letters and numbers: General_Category L* or N*, or any numeric value."""
    spans: list[list[int]] = []
    for lo, hi, f in rows:
        if f[2][0] in "LN" or f[6] or f[7] or f[8]:
            if spans and spans[-1][1] + 1 == lo:
                spans[-1][1] = hi
            else:
                spans.append([lo, hi])
    out = [
        f"# UnicodeData-{source}.txt",
        "# Derived: ranges of letters and numbers (General_Category L*, N*, or a numeric value)",
        "",
    ]
    out += [f"{lo:04X}" if lo == hi else f"{lo:04X}..{hi:04X}" for lo, hi in spans]
    return "\n".join(out) + "\n"


def marks(rows: list[tuple[int, int, list[str]]], source: str) -> str:
    """Combining marks: General_Category Mn, Mc or Me."""
    spans: list[list[int]] = []
    for lo, hi, f in rows:
        if f[2][0] == "M":
            if spans and spans[-1][1] + 1 == lo:
                spans[-1][1] = hi
            else:
                spans.append([lo, hi])
    out = [
        f"# UnicodeData-{source}.txt",
        "# Derived: ranges of combining marks (General_Category Mn, Mc, Me)",
        "",
    ]
    out += [f"{lo:04X}" if lo == hi else f"{lo:04X}..{hi:04X}" for lo, hi in spans]
    return "\n".join(out) + "\n"


def main() -> None:
    version = sys.argv[1] if len(sys.argv) > 1 else "latest"
    src = {name: fetch(url) for name, url in urls(version).items()}
    DATA.mkdir(parents=True, exist_ok=True)
    TEST_DATA.mkdir(parents=True, exist_ok=True)
    for name in ("confusables.txt", "Scripts.txt", "ScriptExtensions.txt"):
        (DATA / name).write_text(src[name], encoding="utf-8")
    (TEST_DATA / "NormalizationTest.txt").write_text(src["NormalizationTest.txt"], encoding="utf-8")
    (DATA / "script_aliases.txt").write_text(script_aliases(src["PropertyValueAliases.txt"]), encoding="utf-8")
    (DATA / "default_ignorable.txt").write_text(default_ignorable(src["DerivedCoreProperties.txt"]), encoding="utf-8")
    (DATA / "case_folding.txt").write_text(case_folding(src["CaseFolding.txt"]), encoding="utf-8")
    # UnicodeData.txt carries no version header; use the one from confusables.txt.
    m = re.search(r"^# Version: (\S+)", src["confusables.txt"], re.M)
    found = m.group(1) if m else version
    rows = unicode_data(src["UnicodeData.txt"])
    (DATA / "decomposition.txt").write_text(decomposition(rows, found), encoding="utf-8")
    (DATA / "alnum.txt").write_text(alnum(rows, found), encoding="utf-8")
    (DATA / "marks.txt").write_text(marks(rows, found), encoding="utf-8")
    for path in sorted(DATA.glob("*.txt")) + sorted(TEST_DATA.glob("*.txt")):
        print(f"  {path.relative_to(ROOT)}: {header(path.read_text(encoding='utf-8')).splitlines()[0:2]}")


if __name__ == "__main__":
    main()
