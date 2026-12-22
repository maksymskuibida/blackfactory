#!/usr/bin/env python3
"""Fail when a covered file shares a run of 12 or more words in a row with the reference's installed copy (C-44).

    python3 tools/harness-scan/reference_overlap.py <engine repo> <workspace> <reference copy>

The covered files are named by covered.txt beside this script. Every covered file and every file of the reference
copy is split into words (letters and digits, without regard to case, so a change of spacing, punctuation or case
hides nothing). Only a token of two or more characters that holds at least one letter is a word: a single letter or
a run of digits is no text but the stuff of code idioms (a sort comparator of one-letter names and 0, 1, -1), and
counting it made two unrelated files look alike. The same filter reads the covered files and the reference, so a
copied prose passage still lines up word for word. A run of 12 words in a row that both hold fails the scan; the report names both files and never
prints the shared words. Exit code 0 passes, 1 means a shared passage, 2 means a bad argument or rule. It only reads
and calls no program but `git`. Standard library only.
"""
import re
import sys

sys.dont_write_bytecode = True

from covered_files import ScanError, covered_files, need_folder, read_text, run, walk  # noqa: E402

RUN = 12
WORD = re.compile(r"[^\W_]+", re.UNICODE)


def words_of(text):
    """The words of a text: two or more characters, at least one a letter, in lower case."""
    return [w for w in WORD.findall(text.lower()) if len(w) >= 2 and not w.isdigit()]


def main():
    args = sys.argv[1:]
    if len(args) > 3:
        raise ScanError("too many arguments, expected <engine repo> <workspace> <reference copy>")
    args += [None] * (3 - len(args))
    engine = need_folder(args[0], "<engine repo>")
    workspace = need_folder(args[1], "<workspace>")
    reference = need_folder(args[2], "<reference copy>")

    covered = covered_files(engine, workspace)
    if not covered:
        raise ScanError("covered.txt names no file that exists, so the scan would read nothing")
    ref_files = walk(reference, [], [])
    # Index every run of RUN words of the reference by its hash: hash -> (file number, position).
    seen = {}
    ref_words = {}
    ref_read = 0
    for number, path in enumerate(ref_files):
        text = read_text(path)
        if text is None:
            continue
        ref_read += 1
        words = words_of(text)
        ref_words[number] = words if len(words) >= RUN else None
        for i in range(len(words) - RUN + 1):
            seen.setdefault(hash(tuple(words[i : i + RUN])), (number, i))
    if ref_read == 0:
        raise ScanError("argument <reference copy> holds no text file, so the scan would compare with nothing")

    failures = []
    for label, path in covered:
        text = read_text(path)
        if text is None:
            continue
        words = words_of(text)
        hit = None
        for i in range(len(words) - RUN + 1):
            found = seen.get(hash(tuple(words[i : i + RUN])))
            if found is None:
                continue
            number, at = found
            ref = ref_words.get(number)
            if ref is not None and ref[at : at + RUN] == words[i : i + RUN]:
                hit = number
                break
        if hit is not None:
            failures.append((label, ref_files[hit].relative_to(reference)))
    for label, ref in failures:
        print(f"shared passage of {RUN} or more words: {label} and reference:{ref}")
    if failures:
        return 1
    print(f"reference_overlap: ok, {len(covered)} covered files against {ref_read} reference files")
    return 0


if __name__ == "__main__":
    run(main)
