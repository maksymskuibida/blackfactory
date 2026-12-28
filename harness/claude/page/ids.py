#!/usr/bin/env python3
"""Gives every known id on a page you wrote yourself a tooltip with its kind and title, and checks that it has one.

usage: bf glossary --json | python3 ids.py PAGE.html -
       python3 ids.py PAGE.html GLOSSARY.json
       python3 ids.py --check PAGE.html GLOSSARY.json

  PAGE.html      the page, a whole document or the part an artifact is made from
  GLOSSARY.json  what `bf glossary --json` prints, or - to read it from the input

Without --check it writes one block at the end of the page: the tip script of this tool, its style and the entries that
the page names. Run it again after every edit: the block is replaced, never added twice. What a script of the page
writes later gets its tooltips too.

With --check it writes nothing. It refuses the page when a known id stands in its text and the block does not know the id,
says something else of it, or is not there. Nothing makes a session run it, and it cannot see:
- an id that only a script of the page writes. It gets its tooltip all the same, once the page is open.
- an id that markup splits (<b>D</b>-1) or that is written with another sign than the plain hyphen, such as the non-breaking one.
  Neither gets a tooltip.
What is a part of a path, a file name, an address or a longer word (wip/D-1, D-1.md, D-1-old) is taken for no id.

A page that build.py made carries its own tooltips and is left as it is. --check looks for the known ids that its data names and
that it cannot say anything of.

A note, never a refusal: a word with the form of an id that the glossary does not hold, and a known id in a place that takes
no tooltip: a drawing, an input, or an attribute (alt, title, placeholder, aria-label). Write the kind and the title beside those.
"""
import argparse
import json
import re
import sys
from html import unescape
from html.parser import HTMLParser
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from build import CONTRACT, TEMPLATE, Refusal, glossary_of, refuse  # noqa: E402

START, END = '<!-- bf-ids: made by ids.py, do not edit -->', '<!-- /bf-ids -->'
BLOCK = re.compile(re.escape(START) + r'.*?' + re.escape(END) + r'\n?', re.S)
MADE_HERE = 'id="dp-data"'
VOID = {'area', 'base', 'br', 'col', 'embed', 'hr', 'img', 'input', 'link', 'meta', 'source', 'track', 'wbr'}
UNSEEN = {'script', 'style', 'template', 'head', 'title', 'noscript'}
# The tip script passes these over.
NO_TIP = {'svg', 'textarea', 'select'}
# The attributes that a reader meets, and that take no tooltip.
SAID = {'alt', 'title', 'placeholder', 'aria-label'}
IN_HEAD = {'title', 'meta', 'link', 'style', 'script', 'base', 'noscript', 'template'}
# The rules of tips.js: a whole word that is no part of a path, a file name or an address, and an ordinary word or a small number only behind its label.
BEFORE, AFTER = r'(?<![A-Za-z0-9_-])', r'(?![A-Za-z0-9_]|[.-][A-Za-z0-9])'
ADDRESS = re.compile(r'[A-Za-z][A-Za-z0-9+.-]*://\S+')
LISTED = re.compile(r'(?:^|[^A-Za-z0-9_/\\.-])(?:[A-Z]{1,4}-[0-9][A-Za-z0-9_.]*/)+$')
LIST = re.compile(r'(?:/[A-Z]{1,4}-[0-9][A-Za-z0-9_.]*)+(?![A-Za-z0-9_/\\-])')
ORDINARY = re.compile(r'(?!(?:[A-Z]{1,3}-[0-9a-f]{6,}|(?:chg|fix)-.+|[a-z]+\..+|since-promises|lines-skipped)\Z)(?:[0-9]{1,4}|[^0-9]+)\Z')
LOOKS_LIKE = re.compile(BEFORE + r'[A-Z]{1,4}-[0-9][0-9a-z]*(?:\.[0-9]+)*' + AFTER)
TOKENS = ('tip-bg', 'tip-fg', 'tip-line')


class Text(HTMLParser):
    """The texts a reader sees: (text, whether it takes a tooltip, whether it is all that stands in a <code>)."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.open, self.texts, self.body_end = [], [], None

    def leave_head(self):
        """A page may leave </head> out: the first thing that no head can hold ends it, as in a browser."""
        at = next((i for i, (t, _) in enumerate(self.open) if t == 'head'), None)
        if at is not None:
            del self.open[at:]

    def said_in(self, attrs):
        self.texts += [(v, False, False) for k, v in attrs if k in SAID and v and v.strip()]

    def handle_starttag(self, tag, attrs):
        if tag not in IN_HEAD and tag not in ('html', 'head') and not {t for t, _ in self.open} & (UNSEEN - {'head'}):
            self.leave_head()
        self.said_in(attrs)
        if tag not in VOID:
            self.open.append((tag, any(k == 'data-bf-skip' for k, _ in attrs)))

    def handle_startendtag(self, tag, attrs):
        self.said_in(attrs)

    def handle_endtag(self, tag):
        if tag == 'body':
            self.body_end = self.getpos()
        at = next((i for i in range(len(self.open) - 1, -1, -1) if self.open[i][0] == tag), None)
        if at is not None:
            del self.open[at:]

    def handle_data(self, data):
        if data.strip() and self.open and self.open[-1][0] == 'head':
            self.leave_head()
        tags = {t for t, _ in self.open}
        if data.strip() and not tags & UNSEEN:
            takes = not tags & NO_TIP and not any(skip for _, skip in self.open)
            self.texts.append((data, takes, bool(self.open) and self.open[-1][0] == 'code'))


def bare(text):
    """The text with every address blanked out: an id in one is no id. The places of everything else stay."""
    return ADDRESS.sub(lambda m: ' ' * len(m.group(0)), text)


def is_whole(text, at, end):
    """Whether a hit is no part of a path. In a list of ids, such as D-1/D-2, each one is whole."""
    if text[at - 1:at] in ('/', '\\') and not LISTED.search(text[max(0, at - 200):at]):
        return False
    return text[end:end + 1] not in ('/', '\\') or bool(LIST.match(text, end))


def finder(ids):
    """A function that gives the known ids of a text, by the rules of tips.js."""
    plain = sorted((i for i in ids if not ORDINARY.match(i)), key=len, reverse=True)
    find = re.compile(BEFORE + '(?:' + '|'.join(map(re.escape, plain)) + ')' + AFTER) if plain else None
    behind = {}
    for i in ids:
        if ORDINARY.match(i):
            labels = '|'.join(re.escape(e.get('label') or e['kind']) for e in [ids[i]] + ids[i].get('also', []))
            behind[i] = re.compile(r'(?:^|[^A-Za-z0-9])(?i:' + labels + r')\s' + re.escape(i) + AFTER)

    def ids_in(text, is_code=False):
        whole, text = text.strip(), bare(text)
        found = {m.group(0) for m in find.finditer(text) if is_whole(text, m.start(), m.end())} if find else set()
        found |= {i for i, r in behind.items() if any(is_whole(text, m.end() - len(i), m.end()) for m in r.finditer(text))}
        return found | ({whole} & set(ids) if is_code else set())
    return ids_in


def look(page, ids):
    """The known ids that take a tooltip, those that stand where none can be, and the words that only look like an id."""
    p = Text()
    p.feed(BLOCK.sub('', page))
    p.close()
    ids_in, with_tip, without, unknown = finder(ids), set(), set(), set()
    for text, takes, is_code in p.texts:
        (with_tip if takes else without).update(ids_in(text, is_code))
        text = bare(text)
        unknown.update(m.group(0) for m in LOOKS_LIKE.finditer(text) if m.group(0) not in ids and is_whole(text, m.start(), m.end()))
    return with_tip, without, unknown


def tokens():
    """The colours of the tip, from the values that views/ writes into system.css: the light ones, then the dark ones."""
    css = (TEMPLATE / 'system.css').read_text(encoding='utf-8')
    found = [re.findall(r'--' + name + r':\s*([^;]+);', css) for name in TOKENS]
    if any(len(v) < 2 for v in found):
        refuse('template/system.css lacks the colours of the tip.', 'The tip takes its colours from there.', 'Run python3 views/dev/build.py in the repository of the factory.')
    return ['; '.join(f'--{n}: {v[at]}' for n, v in zip(TOKENS, found)) for at in (0, 1)]


def block_of(ids):
    light, dark = tokens()
    css = (f'#bf-tip {{ {light} }}\n@media (prefers-color-scheme: dark) {{ :root:not([data-theme="light"]) #bf-tip {{ {dark} }} }}\n'
           f':root[data-theme="dark"] #bf-tip {{ {dark} }}\n' + (TEMPLATE / 'tips.css').read_text(encoding='utf-8'))
    data = json.dumps({'contract': CONTRACT, 'ids': ids}, ensure_ascii=False, sort_keys=True, separators=(',', ':')).replace('<', '\\u003c')
    run = ('{\n  const glossary = JSON.parse(document.getElementById("bf-ids").textContent), wrap = el => el && bfTips(el, glossary);\n'
           '  const start = () => {\n    wrap(document.body);\n'
           '    new MutationObserver(all => all.forEach(m => m.addedNodes.forEach(n => { if (n.isConnected) wrap(n.nodeType === 1 ? n : n.parentElement); }))).observe(document.body, { childList: true, subtree: true });\n'
           '  };\n  if (document.readyState === "loading") addEventListener("DOMContentLoaded", start); else start();\n}')
    js = (TEMPLATE / 'tips.js').read_text(encoding='utf-8')
    return f'{START}\n<style>\n{css}</style>\n<script type="application/json" id="bf-ids">{data}</script>\n<script>\n{js}{run}\n</script>\n{END}\n'


def before_end(page, block):
    """The page with a block before the end of its body, or at its end where it does not close the body."""
    p = Text()
    p.feed(page)
    p.close()
    if not p.body_end:
        return page.rstrip('\n') + '\n' + block
    # the place of the tag itself: a script may hold the same letters as text
    line, column = p.body_end
    at = sum(len(x) + 1 for x in page.split('\n')[:line - 1]) + column
    head = page[:at]
    return head + ('' if head.endswith('\n') else '\n') + block + page[at:]


def with_block(page, ids):
    """The page with the block of these ids in place of the one it has."""
    bare = BLOCK.sub('', page)
    return before_end(bare, block_of(ids)) if ids else bare


def used(page, ids):
    """The entries that the page names anywhere, its scripts too, so that a page never carries every title of the project."""
    source = BLOCK.sub('', page)
    source += unescape(source)      # an id may be written with a character reference, such as N&#45;1
    return {i: e for i, e in ids.items() if i in source}


def listed(ids):
    ids = sorted(ids)
    return ', '.join(ids[:12]) + (f' and {len(ids) - 12} more' if len(ids) > 12 else '')


def read_glossary(name):
    try:
        text = sys.stdin.read() if name == '-' else Path(name).read_text(encoding='utf-8')
        g = json.loads(text)
    except (OSError, ValueError) as e:
        refuse(f'The glossary cannot be read: {e}', 'It says what each id stands for.', 'Give the file that `bf glossary --json` wrote, or - and its output as input.')
    ids = glossary_of(g)
    if not isinstance(g, dict) or 'ids' not in g:
        refuse('The glossary is empty.', 'With no ids nothing would be found, and the check would pass a page full of them.', 'Run `bf glossary --json` in the project, with --intent NAME where the session works on no intent.')
    return ids


def has_block(page, ids):
    """The ids whose entry in the block of the page is the one of the glossary, when the block is the one this tool writes."""
    found = BLOCK.search(page)
    data = found and re.search(r'id="bf-ids">(.*?)</script>', found.group(0), re.S)
    try:
        there = json.loads(data.group(1))['ids'] if data else {}
        whole = bool(found) and found.group(0).rstrip('\n') == block_of(there).rstrip('\n')
    except (ValueError, KeyError, TypeError):
        return set()
    return {i for i, e in there.items() if ids.get(i) == e} if whole else set()


def strings_in(v):
    if isinstance(v, str):
        yield v
    elif isinstance(v, (dict, list)):
        for x in v.values() if isinstance(v, dict) else v:
            yield from strings_in(x)


def unsaid(page, ids):
    """The known ids that a page of build.py names, and that are neither in its glossary nor an item or a group of its own."""
    found = re.search(MADE_HERE + r'>(.*?)</script>', page, re.S)
    try:
        data = json.loads(found.group(1)) if found else {}
    except ValueError:
        data = {}
    ids_in, sections = finder(ids), data.get('sections') or []
    groups = [g for s in sections for g in s.get('groups') or []]
    own = {str(x.get('id')) for x in groups + [it for p in sections + groups for it in p.get('items') or []]}
    own |= set((data.get('glossary') or {}).get('ids') or {})
    return {i for text in strings_in(data) for i in ids_in(text)} - own


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('page')
    ap.add_argument('glossary')
    ap.add_argument('--check', action='store_true')
    got = ap.parse_args(argv)
    file = Path(got.page)
    if not file.is_file():
        refuse(f'The page is not there: {file}', 'The tooltips go into the page itself.', 'Give the path of the page.')
    try:
        page = file.read_bytes().decode('utf-8')
    except UnicodeDecodeError as e:
        refuse(f'The page is not written in UTF-8: {e.reason} at byte {e.start}.', 'Read another way, its letters could be changed.', 'Save the page as UTF-8.')
    ids = read_glossary(got.glossary)
    if MADE_HERE in page:
        lack = unsaid(page, ids) if got.check else ()
        if lack:
            refuse(f'Known ids on the page with no tooltip: {listed(lack)}.', 'The reader sees an id and cannot tell what it is.',
                   'Build the page again with --glossary FILE, where FILE holds what `bf glossary --json` prints.')
        print('build.py made this page, and it carries its own tooltips.')
        return 0
    with_tip, without, unknown = look(page, ids)
    if got.check:
        lack = with_tip - has_block(page, ids)
        if lack:
            refuse(f'Known ids on the page with no tooltip, or one that is out of date: {listed(lack)}.',
                   'The reader sees an id and cannot tell what it is.', f'Run: bf glossary --json | python3 {sys.argv[0]} {file} -')
        print(f'Known ids on the page, each with a tooltip: {len(with_tip)}.')
    else:
        now = with_block(page, used(page, ids))
        if now != page:
            file.write_bytes(now.encode('utf-8'))
        print(f'Known ids on the page, now with a tooltip: {listed(with_tip) or "none"}.')
    if without:
        print(f'note: these stand where no tooltip can be, so write the kind and the title beside each: {listed(without)}')
    if unknown:
        print(f'note: these look like ids and the glossary does not hold them, so write the kind and the title beside each: {listed(unknown)}')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main(sys.argv[1:]))
    except Refusal as e:
        print(e, file=sys.stderr)
        sys.exit(1)
