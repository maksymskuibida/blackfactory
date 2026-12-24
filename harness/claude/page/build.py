#!/usr/bin/env python3
"""Design pages: one template and one data file make a page.

usage: python3 build.py DATA [--name NAME] [--out DIR]

  DATA   the data file: text in the format below, or the same content as JSON (a name ending in .json)
  NAME   the folder of the page under DIR (default: made from the title)
  DIR    where the page folders live (default: a folder named out in the current folder)

Writes into DIR/NAME:
  index.html    the page, the file an artifact is created or updated from
  data.json     the data as the page gets it (also the JSON form of the data file)
  history.json  what each version said, so that the next build can mark what changed
  preview.html  the same page inside a copy of the artifact skeleton, for a local look

A refusal says what is wrong, why it matters and how to fix it. Nothing is written after a refusal.

The text form of the data file:

  # Title of the page
  version: 1
  date: 2026-01-12
  author: who wrote it
  source: where it comes from
  intro: One or two sentences under the title.
  gate-question: The one question the page asks the reader.
  changes:
  - One line for each thing that changed in this version.

  ## 1. Section name
  note: One line under the heading.

  ### J-1 Group name

  - N-1 | promise | One sentence.
    quote: the reader's own words
    more: detail behind a fold
    problem: what makes a question hard
    options: a) first | b) second [my pick] | c) third
    undo: how to take a decision back
    state: where it stands
    code:
      lines of code, indented deeper
    picture: sketch.png | what it shows
    link: https://example.com/page | the label

Sections, groups and kinds are free. A group id is optional. An id holds letters, digits and _ - . ~ : @ +, at most 80,
and is used once; marks are stored by id, so keep the id of an item when its text changes. A line that starts with any
other short word is a fact shown on the face of the item. Items of the kind promise get the mark "You approve this";
`approve: rule, behaviour` in the head names other kinds. `[my pick]` marks the option the author proposes. More head
lines: `crumbs: A | B`, `reasons: Wrong | Unclear`, `name: folder-name`, `string.<key>: text` (a word of the page, keys
in template/strings.json), `fact.<word>: label`.

The JSON form (a data file whose name ends in .json) is the one an engine hands over, so that a page shows exactly what
the engine read and not a second reading of the text. It is the same content as data.json below DIR/NAME:
  {"title": "...", "version": 2, "gate": "the question", "changes": ["..."],
   "sections": [{"name": "...", "note": "...", "groups": [{"id": "J-1", "name": "...", "items": [
     {"id": "N-1", "kind": "promise", "text": "One sentence.", "more": "...",
      "options": [{"key": "a", "text": "first"}, {"key": "b", "text": "second", "pick": true}]}]}]}]}
Head words (date, author, source, intro, crumbs, approve, reasons) are keys at the top; the facts of an item are its
`facts`, a list of {"k": word, "label": text, "value": text}. `fold` is a list of texts that each stand behind a fold of their
own: the first line of each is the name of the fold. A long text that many items show stands once, in `texts` of the file: a name
and its lines. A fold then is {"name", "of": the name of the text, "marks": the lines it is about, "shown": the lines to show}, with
lines as `1, 4-6`, counted from 1; without numbers it shows all. With "open": true it stands open, with its name above it. The engine writes the file and runs `python3 build.py FILE.json --name NAME --out DIR`; the page is then
DIR/NAME/index.html.
"""
import argparse
import base64
import difflib
import hashlib
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TEMPLATE = HERE / 'template'

ATTRS = ('quote', 'more', 'problem', 'options', 'undo', 'state', 'code', 'picture', 'link')
ONCE = ('quote', 'more', 'problem', 'options', 'undo', 'state')
HEAD = ('version', 'date', 'author', 'source', 'intro', 'gate-question', 'approve', 'reasons', 'crumbs', 'name')
# A mark is stored in a document named after the item, so an id may only hold what a document name may hold.
ID = re.compile(r'^[A-Za-z0-9][A-Za-z0-9_.~:@+-]{0,79}$')
PICK = re.compile(r'\s*\[(?:my )?pick\]\s*', re.I)
IMAGES = {'.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.gif': 'image/gif', '.webp': 'image/webp', '.svg': 'image/svg+xml'}
SKELETON = ('<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"><style>'
            ':root{color-scheme:light;padding-top:env(safe-area-inset-top,0px);padding-bottom:env(safe-area-inset-bottom,0px)}body{margin:0;font:14px system-ui,sans-serif}'
            'img{max-width:100%}[hidden]{display:none!important}</style></head><body>')


class Refusal(Exception):
    pass


def refuse(what, why, fix, line=None):
    at = f'Line {line}: ' if line else ''
    raise Refusal(f'Refused. {at}{what}\n  Why: {why}\n  Fix: {fix}')


# ---------------------------------------------------------------- the text form
def parse_text(src, path):
    """The text form: a title, head lines, sections, groups and items. The format is in the header of this file."""
    d = {'title': '', 'head': {}, 'facts': [], 'changes': [], 'strings': {}, 'fact_labels': {}, 'sections': []}
    ignored = []
    alike = {}             # a fact word that looks like a part word, and the first item that uses it
    sec = grp = item = None
    attr = None            # (name, indent of its line) of the attribute that following deeper lines continue
    blanks = 0             # empty lines seen inside a code attribute, kept only when more code follows
    in_changes = False
    for n, raw in enumerate(src.split('\n'), 1):
        line = raw.rstrip()
        if not line.strip():
            if attr and attr[0] == 'code':
                blanks += 1
            in_changes = False
            continue
        indent = len(line) - len(line.lstrip(' '))
        text = line.strip()
        if '\t' in line[:indent + 1]:
            refuse('The line starts with a tab.', 'Indentation tells an item from the lines under it.', 'Indent with spaces.', n)

        # ---- headings
        if indent == 0 and text.startswith('# ') and not d['title'] and sec is None:
            d['title'] = text[2:].strip()
            continue
        if indent == 0 and text.startswith('## ') and not text.startswith('###'):
            sec = {'name': text[3:].strip(), 'note': '', 'groups': []}
            d['sections'].append(sec)
            grp = item = attr = None
            continue
        if indent == 0 and text.startswith('### '):
            if sec is None:
                refuse('A group heading (###) stands before the first section (##).', 'A group lives inside a section.', 'Put a "## Section name" line above it.', n)
            name = text[4:].strip()
            m = re.match(r'^([A-Za-z]{1,6}-[0-9][0-9.]*)\s+(.+)$', name)
            grp = {'id': m.group(1), 'name': m.group(2)} if m else {'id': '', 'name': name}
            grp.update(note='', items=[])
            sec['groups'].append(grp)
            item = attr = None
            continue

        # ---- the head: everything before the first section
        if sec is None:
            if in_changes and text.startswith('- '):
                d['changes'].append(text[2:].strip())
                continue
            in_changes = False
            m = re.match(r'^([A-Za-z][A-Za-z0-9.-]*):\s*(.*)$', text) if indent == 0 else None
            if not m:
                ignored.append(n)
                continue
            key, val = m.group(1), m.group(2).strip()
            low = key.lower()
            if low == 'changes':
                in_changes = True
                if val:
                    d['changes'].append(val)
            elif low.startswith('string.'):
                d['strings'][key[7:]] = val
            elif low.startswith('fact.'):
                d['fact_labels'][low[5:]] = val
            elif low in HEAD:
                d['head'][low] = val
            else:
                d['facts'].append({'k': '', 'label': key, 'value': val})
            continue

        # ---- inside a section
        if indent == 0 and text.startswith('- '):
            parts = [p.strip() for p in text[2:].split('|', 2)]
            if len(parts) < 3 or not all(parts):
                refuse(f'This item line has no id, kind and sentence: "{text[:80]}"', 'An item is "- ID | kind | One sentence."',
                       'Write all three parts, split by " | ".', n)
            if grp is None:
                grp = {'id': '', 'name': '', 'note': '', 'items': []}
                sec['groups'].append(grp)
            item = {'id': parts[0], 'kind': parts[1], 'text': parts[2], '_line': n}
            grp['items'].append(item)
            attr = None
            blanks = 0
            continue
        if indent == 0:
            m = re.match(r'^note:\s*(.+)$', text)
            if m and item is None:
                target = grp if grp is not None else sec
                if target['note']:
                    refuse('A second note under the same heading.', 'A heading takes one note line.', 'Join the two notes into one line.', n)
                target['note'] = m.group(1).strip()
                continue
            refuse(f'This line is not a heading, a note or an item: "{text[:80]}"',
                   'Inside a section every line is shown, so a line the page cannot place would be lost.',
                   'Make it a "note:" line right under a heading, an item "- ID | kind | Sentence.", or an indented line under an item.', n)

        # ---- an indented line: an attribute of the item above, or more text for the attribute above
        if item is None:
            refuse(f'An indented line with no item above it: "{text[:80]}"', 'Indented lines add to the item above them.',
                   'Start the item with "- ID | kind | Sentence." or remove the indentation.', n)
        if attr and indent > attr[1]:
            name = attr[0]
            if name == 'code':
                block = item['code'][-1]
                base = block.setdefault('_base', indent)
                block['text'] += ('\n' * (blanks + 1) if block['text'] else '') + raw.rstrip()[min(base, indent):]
                blanks = 0
            elif name == 'options':
                item['options'] += ' | ' + text
            elif name in ('picture', 'link'):
                item[name][-1] += ' ' + text
            elif name == 'fact':
                item['facts'][-1]['value'] += ' ' + text
            else:
                item[name] += '\n' + text
            continue
        m = re.match(r'^([a-z][a-z0-9-]{0,19}):\s*(.*)$', text)
        if not m:
            refuse(f'A line under item {item["id"]} does not start with a word and a colon: "{text[:80]}"',
                   'The page shows each part of an item in its own way, so it has to know which part this is.',
                   'Start it with one of: ' + ', '.join(a + ':' for a in ATTRS) + ', or with a short word of your own for a fact shown on the item, such as "when: Friday". '
                   'To go on with the part above, indent the line deeper than that part.', n)
        name, val = m.group(1), m.group(2).strip()
        if name not in ATTRS:
            # any other word is a fact: a short label and value shown on the face of the item
            if not val:
                refuse(f'The line "{name}:" under item {item["id"]} has no text.', 'A fact is a word and what it says.', f'Write the text after "{name}:", or remove the line.', n)
            if any(f['k'] == name for f in item.get('facts', [])):
                refuse(f'Item {item["id"]} has two "{name}:" lines.', 'An item takes one of each.', 'Join them, or indent the second deeper to continue the first.', n)
            item.setdefault('facts', []).append({'k': name, 'value': val})
            if name not in d['fact_labels'] and name not in alike:
                near = next((a for a in ATTRS + ('note',) if difflib.SequenceMatcher(None, name, a).ratio() >= 0.75), None)
                if near:
                    alike[name] = (item['id'], near)
            attr = ('fact', indent)
            blanks = 0
            continue
        if name in ONCE and name in item:
            refuse(f'Item {item["id"]} has two "{name}:" lines.', 'An item takes one of each.', 'Join them, or indent the second deeper to continue the first.', n)
        if name == 'code':
            item.setdefault('code', []).append({'text': val})
        elif name in ('picture', 'link'):
            item.setdefault(name, []).append(val)
        else:
            item[name] = val
        attr = (name, indent)
        blanks = 0
    if ignored:
        print(f'note: {len(ignored)} head lines are not "key: value" and are left out of the page (lines {compact(ignored)})')
    for word, (iid, near) in alike.items():
        print(f'note: "{word}:" under item {iid} is shown as a fact on the item. If "{near}:" was meant, correct the word.')
    return d


def compact(nums):
    out, start, prev = [], None, None
    for x in nums:
        if start is None:
            start = prev = x
        elif x == prev + 1:
            prev = x
        else:
            out.append(f'{start}-{prev}' if prev > start else str(start))
            start = prev = x
    if start is not None:
        out.append(f'{start}-{prev}' if prev > start else str(start))
    return ', '.join(out)


def options_of(val, item_id, line=None):
    opts = []
    for i, part in enumerate(p.strip() for p in val.split('|') if p.strip()):
        pick = bool(PICK.search(part))
        part = PICK.sub(' ', part).strip()
        m = re.match(r'^([A-Za-z0-9]{1,3})\)\s+(.+)$', part)
        key, text = (m.group(1), m.group(2).strip()) if m else (chr(ord('a') + i), part)
        opts.append({'key': key, 'text': text, **({'pick': True} if pick else {})})
    return opts


def picture_of(val, base, item_id):
    path, _, alt = val.partition('|')
    path, alt = path.strip(), alt.strip()
    if path.startswith('data:image/'):
        return {'src': path, 'alt': alt}
    f = (base / path).resolve()
    kind = IMAGES.get(f.suffix.lower())
    if not kind:
        refuse(f'The picture of item {item_id} is not a png, jpg, gif, webp or svg file: {path}', 'A page can only show these.', 'Save the picture in one of these forms.')
    if not f.is_file():
        refuse(f'The picture of item {item_id} is not there: {path}', 'The page carries its pictures inside itself.', f'Put the file beside the data file, or correct the path. Looked at {f}.')
    return {'src': f'data:{kind};base64,' + base64.b64encode(f.read_bytes()).decode('ascii'), 'alt': alt}


def link_of(val, item_id):
    href, _, label = val.partition('|')
    href, label = href.strip(), label.strip()
    if not href.startswith('https://'):
        refuse(f'The link of item {item_id} does not start with https://: {href[:60]}', 'A page links only to https addresses.', 'Give the full https address.')
    return {'href': href, 'label': label}


# ---------------------------------------------------------------- one shape for both forms
def shape(d, base, words=None):
    """Turns what either form holds into the data the page gets. Refuses what the page could not show or store."""
    head = d.get('head', {})
    title = (d.get('title') or '').strip()
    if not title:
        refuse('The data has no title.', 'The title names the page and the artifact.', 'Start the text form with "# Title", or give "title" in the JSON form.')
    version = d.get('version', head.get('version', 1))
    try:
        version = int(str(version).strip())
    except ValueError:
        refuse(f'The version is not a whole number: "{version}"', 'Versions are compared to mark what changed.', 'Write "version: 2".')
    if version < 1:
        refuse(f'The version is {version}.', 'Versions start at 1.', 'Write "version: 1".')
    out = {'title': title, 'version': version}
    out['intro'] = d.get('intro', head.get('intro', '')).strip()
    out['gate'] = d.get('gate', head.get('gate-question', '')).strip()
    crumbs = d.get('crumbs', head.get('crumbs', ''))
    out['crumbs'] = [c.strip() for c in crumbs.split('|') if c.strip()] if isinstance(crumbs, str) else [str(c) for c in crumbs]
    approve = d.get('approve', head.get('approve', 'promise'))
    out['approve'] = [a.strip() for a in approve.split(',') if a.strip()] if isinstance(approve, str) else [str(a) for a in approve]
    given = {f.get('k'): f.get('value', '') for f in d.get('facts', []) if f.get('k')}      # the JSON form keeps these three among its facts
    facts = [{'k': k, 'label': '', 'value': str(d.get(k, head.get(k, given.get(k, '')))).strip()} for k in ('date', 'author', 'source')]
    out['facts'] = [f for f in facts if f['value']] + [{'k': '', 'label': str(f.get('label', '')), 'value': str(f['value'])} for f in d.get('facts', []) if f.get('value') and not f.get('k')]
    out['date'] = str(d.get('date', head.get('date', ''))).strip()
    out['changes'] = [c for c in d.get('changes', []) if c]
    strings = dict(d.get('strings', {}))
    reasons = d.get('reasons', head.get('reasons'))
    if reasons:
        strings['reasons'] = [r.strip() for r in reasons.split('|') if r.strip()] if isinstance(reasons, str) else list(reasons)
    out['strings'] = strings
    # the label of a fact word: the data file's own (fact.<word>:), else the template's (fact<Word> in strings.json), else the word
    labels = {str(k).strip().lower(): str(v).strip() for k, v in (d.get('fact_labels') or d.get('factLabels') or {}).items() if str(v).strip()}
    words = words or {}

    texts = {str(k): [str(x) for x in v] for k, v in (d.get('texts') or {}).items()}
    if texts:
        out['texts'] = texts

    seen, slugs, sections = {}, {}, []
    for s in d.get('sections', []):
        groups = list(s.get('groups', []))
        if s.get('items'):
            groups.insert(0, {'id': '', 'name': '', 'note': '', 'items': s['items']})
        sec = {'name': str(s.get('name', '')).strip(), 'note': str(s.get('note', '')).strip(), 'groups': []}
        if s.get('folded'):
            sec['folded'] = True
        # a line that is seen while the section is closed
        if str(s.get('face', '')).strip():
            sec['face'] = str(s['face']).strip()
        if not sec['name']:
            refuse('A section has no name.', 'The name is its heading and its chip in the navigation.', 'Give every section a name.')
        for g in groups:
            grp = {'id': str(g.get('id', '')).strip(), 'name': str(g.get('name', '')).strip(), 'note': str(g.get('note', '')).strip(), 'items': []}
            for it in g.get('items', []):
                grp['items'].append(item_of(it, base, out['approve'], seen, slugs, labels, words, texts))
            if grp['items'] or grp['name']:
                sec['groups'].append(grp)
        sections.append(sec)
    if not sections:
        refuse('The data has no section.', 'A page is made of sections with items.', 'Add "## Section name" and items under it.')
    if not seen:
        refuse('The data has no item.', 'Read marks and judge controls sit on items.', 'Add items: "- ID | kind | One sentence."')
    for s in sections:
        for g in s['groups']:
            if g['id'] and g['id'] in seen:
                refuse(f'The group "{g["id"]} {g["name"]}" has the id of an item.', 'A reference to that id could mean either.', 'Give the group or the item another id.')
    out['sections'] = sections
    return out


def item_of(it, base, approve, seen, slugs, labels, words, texts):
    iid, line = str(it.get('id', '')).strip(), it.get('_line')
    if not ID.match(iid):
        refuse(f'The id "{iid}" cannot name a stored mark.', 'A mark is stored under the id of its item, and a stored name may hold letters, digits and _ - . ~ : @ + only, at most 80.',
               'Use an id such as N-3 or J-1.2.', line)
    if iid in seen:
        refuse(f'The id {iid} is used twice (lines {seen[iid]} and {line}).' if line else f'The id {iid} is used twice.',
               'Marks are stored by id, so two items with one id would share their marks.', 'Give one of them another id.')
    seen[iid] = line
    slug = re.sub(r'[^A-Za-z0-9]+', '-', iid)
    if slug in slugs:
        refuse(f'The ids {slugs[slug]} and {iid} differ only in punctuation.', 'Their places on the page would get the same address.', 'Rename one of them.', line)
    slugs[slug] = iid
    kind, text = str(it.get('kind', '')).strip(), str(it.get('text', '')).strip()
    if not kind or not text:
        refuse(f'Item {iid} has no kind or no sentence.', 'An item is an id, a kind and one sentence.', 'Write "- ID | kind | One sentence."', line)
    o = {'id': iid, 'kind': kind, 'text': text}
    for k in ('quote', 'more', 'problem', 'undo', 'state'):
        v = str(it.get(k, '')).strip()
        if v:
            o[k] = v
    facts = it.get('facts') or []
    if isinstance(facts, dict):
        facts = [{'label': k, 'value': v} for k, v in facts.items()]
    facts = [(str(f.get('k') or f.get('label') or '').strip(), str(f.get('label') or '').strip(), str(f.get('value', '')).strip()) for f in facts]
    facts = [{'k': k, 'label': labels.get(k.lower()) or own or words.get(k.lower()) or k, 'value': v} for k, own, v in facts if k and v]
    if facts:
        o['facts'] = facts
    opts = it.get('options')
    if isinstance(opts, str):
        opts = options_of(opts, iid, line)
    if opts:
        opts = [{'key': str(x.get('key', '')).strip() or chr(ord('a') + i), 'text': str(x.get('text', '')).strip(), **({'pick': True} if x.get('pick') else {})} for i, x in enumerate(opts)]
        if any(not x['text'] for x in opts):
            refuse(f'An option of item {iid} has no text.', 'An option is something the reader can choose.', 'Write a text for every option, split by " | ".', line)
        if len({x['key'] for x in opts}) != len(opts) or any(x['key'] == 'other' for x in opts):
            refuse(f'Two options of item {iid} have the same key, or one is called "other".', 'The answer is stored by the key of the option; "other" is kept for Something else.',
                   'Start the options with a) b) c).', line)
        if sum(1 for x in opts if x.get('pick')) > 1:
            refuse(f'Item {iid} marks more than one option as the pick.', 'The page shows one proposed option.', 'Keep "[my pick]" on one option.', line)
        o['options'] = opts
    code = [c['text'] if isinstance(c, dict) else str(c) for c in it.get('code', [])] if not isinstance(it.get('code'), str) else [it['code']]
    code = [c for c in code if c.strip()]
    if code:
        o['code'] = code
    folds = []
    for x in it.get('fold', []):
        if isinstance(x, dict):
            if x.get('of') not in texts:
                refuse(f'A fold of item {iid} shows the text "{x.get("of")}", which the data file does not hold.', 'It would open empty.',
                       'Put that text into `texts`.', line)
            folds.append({k: str(x.get(k, '')).strip() for k in ('name', 'of', 'marks', 'shown')} | ({'open': True} if x.get('open') is True else {}))
            continue
        name, _, text = str(x).strip().partition('\n')
        if name.strip() and text.strip():
            folds.append({'name': name.strip(), 'text': text.strip()})
    if folds:
        o['folds'] = folds
    pics = it.get('pictures', it.get('picture', []))
    pics = [picture_of(p, base, iid) if isinstance(p, str) else p for p in ([pics] if isinstance(pics, str) else pics)]
    if pics:
        o['pictures'] = pics
    links = it.get('links', it.get('link', []))
    links = [link_of(x, iid) if isinstance(x, str) else x for x in ([links] if isinstance(links, str) else links)]
    if links:
        o['links'] = links
    if it.get('approve') is True or kind in approve:
        o['approve'] = True
    o['h'] = item_hash(o)
    return o


def item_hash(o):
    """Changes when anything the reader sees of the item changes. Only parts that are present count, so a part added to
    the format later does not move the hash of items that do not use it."""
    c = {k: o[k] for k in ('kind', 'text', 'quote', 'more', 'problem', 'undo', 'state', 'code') if o.get(k)}
    if o.get('options'):
        c['options'] = [[x['key'], x['text'], bool(x.get('pick'))] for x in o['options']]
    if o.get('facts'):
        c['facts'] = [[f['k'], f['value']] for f in o['facts']]      # the word and what it says: another label alone is not a change of text
    if o.get('folds'):
        c['folds'] = [[f['name'], f['text']] if 'text' in f else [f['name'], f['of'], f['marks'], f['shown']] for f in o['folds']]
    if o.get('pictures'):
        c['pictures'] = [[hashlib.sha256(p['src'].encode()).hexdigest()[:16], p.get('alt', '')] for p in o['pictures']]
    if o.get('links'):
        c['links'] = [[x['href'], x.get('label', '')] for x in o['links']]
    return hashlib.sha256(json.dumps(c, ensure_ascii=False, sort_keys=True, separators=(',', ':')).encode('utf-8')).hexdigest()[:12]


# ---------------------------------------------------------------- versions
PARTS = ('kind', 'text', 'facts', 'quote', 'more', 'problem', 'options', 'undo', 'state', 'code')


def snapshot(data):
    items = {}
    for s in data['sections']:
        for g in s['groups']:
            for it in g['items']:
                items[it['id']] = {k: it[k] for k in ('h',) + PARTS if k in it}
    return {'version': data['version'], 'date': data.get('date', ''), 'changes': data.get('changes', []), 'items': items}


def with_history(data, hist_file):
    """Marks on every item the version that brought its present content, keeps what it said before, and lists what each
    version changed. The history file is the only memory of earlier versions: without it nothing is marked as changed,
    while the read marks still work, because they compare what the reader read with what the item says now."""
    hist = {'versions': []}
    if hist_file.is_file():
        hist = json.loads(hist_file.read_text(encoding='utf-8'))
    vs = [v for v in hist.get('versions', []) if v['version'] != data['version']]
    same = next((v for v in hist.get('versions', []) if v['version'] == data['version']), None)
    if vs and vs[-1]['version'] > data['version']:
        refuse(f'The data says version {data["version"]}, and version {vs[-1]["version"]} was built before.', 'A lower version would mark old text as the newest.',
               f'Give the data a version above {vs[-1]["version"]}, or remove {hist_file} to start the history again.')
    vs.append(snapshot(data))
    hist['versions'] = vs
    if same:
        moved = [k for k, v in vs[-1]['items'].items() if k in same['items'] and same['items'][k]['h'] != v['h']]
        gone = [k for k in same['items'] if k not in vs[-1]['items']]
        if moved or gone:
            print(f'note: version {data["version"]} was built before with other text: {len(moved)} items differ {moved[:10]}, {len(gone)} are gone {gone[:10]}. '
                  f'If the reader has seen that page, raise the version: only a new version can show what changed.')
    log = []
    for i, v in enumerate(vs):
        prev = vs[i - 1]['items'] if i else {}
        new = [k for k in v['items'] if k not in prev] if i else []
        changed = [k for k in v['items'] if k in prev and prev[k]['h'] != v['items'][k]['h']]
        removed = [{'id': k, 'text': prev[k].get('text', '')} for k in prev if k not in v['items']]
        if v.get('changes') or new or changed or removed:
            log.append({'version': v['version'], 'date': v.get('date', ''), 'lines': v.get('changes', []), 'new': new, 'changed': changed, 'removed': removed})
    data['log'] = log[::-1]
    for s in data['sections']:
        for g in s['groups']:
            for it in g['items']:
                runs = [(v['version'], v['items'][it['id']]) for v in vs if it['id'] in v['items']]
                it['born'] = runs[0][0]
                since, was = runs[0][0], []
                for (pv, p), (nv, c) in zip(runs, runs[1:]):
                    if p['h'] != c['h']:
                        since = nv
                        was.append({'v': pv, 'h': p['h'], 'said': p})
                it['since'] = since
                # what an earlier version said, only the parts that differ from now
                earlier = []
                for w in was:
                    diff = {k: w['said'].get(k, '') for k in PARTS if w['said'].get(k) != it.get(k)}
                    if diff:
                        # the same text in two earlier versions is kept once, at its latest place, so the last entry is what the version before said
                        earlier = [e for e in earlier if e['h'] != w['h']] + [{'v': w['v'], 'h': w['h'], 'diff': diff}]
                if earlier:
                    it['was'] = earlier
    return hist


# ---------------------------------------------------------------- the page
def slug_of(title):
    return re.sub(r'[^a-z0-9]+', '-', title.lower()).strip('-') or 'page'


def fill(tpl, key, value):
    mark = f'/*DP:{key}*/'
    if tpl.count(mark) != 1:
        refuse(f'The template has the mark {mark} {tpl.count(mark)} times.', 'Each part of the page goes in at one place.', f'Keep {mark} once in template/shell.html.')
    return tpl.replace(mark, value)


def esc(s):
    return str(s).replace('&', '&amp;').replace('<', '&lt;').replace('>', '&gt;').replace('"', '&quot;').replace("'", '&#39;')


def warn_wording(data):
    long_dash = [it['id'] for s in data['sections'] for g in s['groups'] for it in g['items'] if re.search('[\u2014\u2013]', json.dumps(it, ensure_ascii=False))]
    if long_dash:
        print(f'note: a long dash stands in {len(long_dash)} items ({", ".join(long_dash[:8])}); the house wording has none')
    long = [it['id'] for s in data['sections'] for g in s['groups'] for it in g['items'] if len(it['text']) > 260]
    if long:
        print(f'note: {len(long)} items have a sentence over 260 characters ({", ".join(long[:8])}); detail belongs behind "more:"')


def build(argv):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter, usage='python3 build.py DATA [--name NAME] [--out DIR]')
    ap.add_argument('data')
    ap.add_argument('--name')
    ap.add_argument('--out')
    got = ap.parse_args(argv)
    opt = {k: v for k, v in (('name', got.name), ('out', got.out)) if v}
    src = Path(got.data).resolve()
    if not src.is_file():
        refuse(f'The data file is not there: {src}', 'One template and one data file make a page.', 'Give the path of the data file.')
    raw = src.read_text(encoding='utf-8')
    d = json.loads(raw) if src.suffix == '.json' else parse_text(raw, src)
    base_words = json.loads((TEMPLATE / 'strings.json').read_text(encoding='utf-8'))
    base_words.update(d.get('strings') if isinstance(d.get('strings'), dict) else {})
    words = {k[4:].lower(): v.strip() for k, v in base_words.items() if re.match(r'^fact[A-Z]', k) and isinstance(v, str) and v.strip()}
    data = shape(d, src.parent, words)
    name = opt.get('name') or (d.get('head', {}).get('name') if isinstance(d.get('head'), dict) else None) or d.get('name') or d.get('key') or slug_of(data['title'])
    if not re.match(r'^[a-z0-9][a-z0-9-]{0,60}$', name):
        refuse(f'The page name "{name}" is not made of small letters, digits and hyphens.', 'It names a folder and the place where the browser keeps your theme.', 'Pass --name with such a name.')
    data['key'] = name
    out = Path(opt.get('out') or 'out').resolve() / name
    out.mkdir(parents=True, exist_ok=True)
    hist = with_history(data, out / 'history.json')

    strings = json.loads((TEMPLATE / 'strings.json').read_text(encoding='utf-8'))
    unknown = sorted(k for k in data['strings'] if k not in strings)
    if unknown:
        refuse(f'The data sets words the template does not have: {", ".join(unknown)}', 'A word that no part of the page uses would never show.',
               'Use the names of template/strings.json.')
    strings.update(data['strings'])
    data['strings'] = strings

    css = (TEMPLATE / 'system.css').read_text(encoding='utf-8') + '\n' + (TEMPLATE / 'page.css').read_text(encoding='utf-8')
    js = (TEMPLATE / 'page.js').read_text(encoding='utf-8')
    for part, text, bad in (('template/system.css or page.css', css, '</style'), ('template/page.js', js, '</script')):
        if bad in text.lower():
            refuse(f'{part} holds the text {bad}.', 'It would end that part of the page early.', 'Write it another way.')
    page = (TEMPLATE / 'shell.html').read_text(encoding='utf-8')
    page = fill(page, 'CSS', css)
    page = fill(page, 'JS', js)
    page = fill(page, 'TITLE', esc(data['title']))
    page = fill(page, 'SEARCH', esc(strings.get('search', '')))
    page = fill(page, 'DATA', json.dumps(data, ensure_ascii=False, separators=(',', ':')).replace('<', '\\u003c'))

    (out / 'index.html').write_text(page, encoding='utf-8')
    (out / 'data.json').write_text(json.dumps(data, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
    (out / 'history.json').write_text(json.dumps(hist, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
    (out / 'preview.html').write_text(f'{SKELETON}{page}</body></html>', encoding='utf-8')

    items = [it for s in data['sections'] for g in s['groups'] for it in g['items']]
    print(f'{data["title"]} · version {data["version"]} · {len(data["sections"])} sections · {len(items)} items · '
          f'{sum(1 for it in items if it.get("approve"))} to approve · {sum(1 for it in items if it.get("options"))} with options · {len(page) / 1000:.0f} KB')
    fact_n = {}
    for it in items:
        for f in it.get('facts', []):
            fact_n[f['label']] = fact_n.get(f['label'], 0) + 1
    if fact_n:
        print('facts on items: ' + ' · '.join(f'{k} {n}' for k, n in fact_n.items()))
    now = next((x for x in data['log'] if x['version'] == data['version']), None)
    if now and len(hist['versions']) > 1:
        print(f'against version {hist["versions"][-2]["version"]}: new {len(now["new"])} {now["new"][:12]} · changed {len(now["changed"])} {now["changed"][:12]} · '
              f'removed {len(now["removed"])} {[r["id"] for r in now["removed"]][:12]}')
    warn_wording(data)
    print(f'page: {out / "index.html"}')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(build(sys.argv[1:]))
    except Refusal as e:
        print(e, file=sys.stderr)
        sys.exit(1)
