#!/usr/bin/env python3
"""Prove with nextest's own listing which tests the `landing` and `pages` profiles select (C-36, D-71).

    python3 tools/nextest_profiles.py

Runs `cargo nextest list --package=bf --profile <p> --message-format json` for landing, pages and default and
takes the tests whose filter-match status is `matches`. With B the default's selected tests that sit in browser
test files (the name rule: a file of crates/bf/tests/ beginning with `page_`, other than the five scans), it fails,
naming each test, unless:

  - `pages` is exactly B,
  - `landing` is exactly the default's selection less B,
  - the two share no test,
  - their union is the default's selection,
  - B is not empty.

The timing tests are what the default leaves out, so they are in none of the three; this script keeps no copy of the
timing rule. Standard library only.
"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TESTS = ROOT / "crates" / "bf" / "tests"
SCANS = {"page_accessibility", "page_build", "page_copy_scan", "page_outside_scan", "page_secret_scan"}


def browser_modules():
    """The module names of the browser test files, by the name rule, from the folder listing."""
    names = {p.stem for p in TESTS.glob("page_*.rs")}
    return names - SCANS


def selected(profile):
    """The set of test names (`<module>::<test>`) that nextest says `profile` selects."""
    out = subprocess.run(
        ["cargo", "nextest", "list", "--package=bf", "--profile", profile, "--message-format", "json"],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if out.returncode != 0:
        sys.stderr.write(out.stderr)
        raise SystemExit(f"cargo nextest list failed for profile {profile}")
    data = json.loads(out.stdout)
    names = set()
    for suite in data.get("rust-suites", {}).values():
        for name, case in suite.get("testcases", {}).items():
            status = case.get("filter-match", {}).get("status")
            if status == "matches":
                names.add(name)
    return names


def problems(landing, pages, default, modules):
    """The failures of the five rules, as lines naming each test."""
    b = {t for t in default if t.split("::", 1)[0] in modules}
    found = []
    if not b:
        found.append("B is empty: the default selects no test of a browser test file")
    for t in sorted(pages - b):
        found.append(f"pages selects a test outside the browser files: {t}")
    for t in sorted(b - pages):
        found.append(f"pages leaves out a browser test of the default: {t}")
    rest = default - b
    for t in sorted(landing - rest):
        found.append(f"landing selects a test the default does not, or a browser test: {t}")
    for t in sorted(rest - landing):
        found.append(f"landing leaves out a non-browser test of the default: {t}")
    for t in sorted(landing & pages):
        found.append(f"landing and pages both select: {t}")
    for t in sorted((landing | pages) ^ default):
        found.append(f"landing and pages together differ from the default at: {t}")
    return found, b


def main():
    modules = browser_modules()
    landing = selected("landing")
    pages = selected("pages")
    default = selected("default")
    found, b = problems(landing, pages, default, modules)
    print(f"browser test files: {len(modules)}")
    print(f"default: {len(default)} tests; browser tests B: {len(b)}")
    print(f"landing: {len(landing)} tests")
    print(f"pages: {len(pages)} tests")
    if found:
        for line in found:
            print(f"FAIL {line}")
        return 1
    print("ok: pages is exactly B, landing is the default less B, no overlap, union equals the default")
    return 0


if __name__ == "__main__":
    sys.exit(main())
