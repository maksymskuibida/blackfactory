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
timing rule. It also reads .config/nextest.toml and fails unless retries are only on the timing tests: no profile
retries at its top, and the only override that sets retries above 0 sits in `extended` or `timing` and uses the very filter the
default profile leaves out. Standard library only.
"""
import json
import subprocess
import sys
import tomllib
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


def retry_problems(config):
    """Failures of the retry rule: retries only on the timing tests, the filter the default leaves out."""
    found = []
    default_filter = config["profile"]["default"]["default-filter"]
    prefix = "not ("
    if not (default_filter.startswith(prefix) and default_filter.endswith(")")):
        return ["the default filter is not `not (<timing filter>)`, so the timing filter cannot be read from it"]
    timing = default_filter[len(prefix):-1]
    saw_timing_retries = {}
    for name, profile in config["profile"].items():
        if profile.get("retries", 0) != 0:
            found.append(f"profile {name} retries every test it runs")
        for rule in profile.get("overrides", []):
            if rule.get("retries", 0) != 0:
                if rule.get("filter") != timing:
                    found.append(f"profile {name} retries tests other than the timing tests: {rule.get('filter')}")
                elif name in ("extended", "timing"):
                    saw_timing_retries[name] = True
                else:
                    found.append(f"profile {name} retries timing tests, but only timing and extended run them")
    for need in ("extended", "timing"):
        if need in config["profile"] and not saw_timing_retries.get(need):
            found.append(f"profile {need} does not retry the timing tests")
    if "extended" not in config["profile"]:
        found.append("profile extended does not retry the timing tests")
    return found


def main():
    with open(ROOT / ".config" / "nextest.toml", "rb") as f:
        retry_found = retry_problems(tomllib.load(f))
    modules = browser_modules()
    landing = selected("landing")
    pages = selected("pages")
    default = selected("default")
    found, b = problems(landing, pages, default, modules)
    found += retry_found
    print(f"browser test files: {len(modules)}")
    print(f"default: {len(default)} tests; browser tests B: {len(b)}")
    print(f"landing: {len(landing)} tests")
    print(f"pages: {len(pages)} tests")
    if found:
        for line in found:
            print(f"FAIL {line}")
        return 1
    print("ok: pages is exactly B, landing is the default less B, no overlap, union equals the default; retries only on timing tests")
    return 0


if __name__ == "__main__":
    sys.exit(main())
