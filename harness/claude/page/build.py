#!/usr/bin/env python3
"""Design pages and question pages: one template and one data file make a page.

usage: python3 build.py DATA [--name NAME] [--out DIR] [--glossary FILE] [--new-history]

  DATA   the data file: text in the format below, or the same content as JSON (a name ending in .json)
  NAME   the folder of the page under DIR (default: made from the title)
  DIR    where the page folders live (default: a folder named out in the current folder)
  FILE   what `bf glossary --json` printed: the tooltips of the ids. The data file of a gate holds them already, and a
         page adds its own items by itself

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

What the reader judges stands on the page and is not only named (.claude/rules/factory.md, "Show the thing").
On a design page a tree, code or before and after goes in `code:`, and a picture in `picture:`.
`fold` drops indentation: it is for prose and plain lists, and works only through the engine's records or the JSON form.
On a question page it goes in a block, under the question or under an option.

A question page has the head line `page: questions` (in JSON "page": "questions"). Each answer is
stored in the page's database as it is made, one document for each question in the collection picks, and Done sends them all to Claude as a
comment on the page. The published page needs the capabilities {"db": {}, "comments": {}}. Where sending is not possible, it offers a copy:

  # Three open questions
  page: questions
  version: 1
  intro: One or two sentences under the title.

  ## The history
  note: One line under the heading.

  - 1 | question | How long is the history kept?
    context: What the reader has to know. Each deeper line is a paragraph of its own.
    now: What the records follow today.
    advice: What you advise.
    reason: Why you advise it.
    options: A week of history [advised] | A month of history
    about: D-12
  - 2 | question | What is the export called?
    context: The name stands in the menu.
    now: It has no name.
    free-form: yes

  ## Glossary
  - D-12 | decision | The history is kept for a week.

Each `##` is a group. The id of a question is its plain number, unique on the page. Answers are kept under that number, and in
the reader's browser under NAME too, so keep both in the next version. DIR/NAME/history.json holds the numbers of every version: with it the build refuses
a question that got another number, and a number that stood for another question. A question that changed its text or its options opens
again on the page, with the earlier answer beside it. Without that file a version above 1 is refused. `--new-history` starts the numbers
afresh, for a draft that nobody has seen or when the file is lost. A question has options with one marked `[advised]`, which the page puts first, or it says
`free-form: yes`. The page letters the options and adds Other by itself. `several: yes` lets the reader pick more than one, with boxes in place
of dots, and then `[advised]` stands after each option you advise. A follow-up is a question of its own number with `follows: 1 | The text of an option`. It
stands right under question 1 or another follow-up of it, and shows only while that option is picked. While it is hidden it is neither open nor sent, and its answer comes
back with the pick. The first words of the option are enough when no other option begins with them. `about:` names the records a question is about, split by commas. An option that
names one of them, such as `Keep D-12`, leads its line in the message.

A question, and an option of it, can show the thing it is about in blocks. The word of a block stands as deep as the other parts, and
its lines stand deeper, with their own indentation kept. A block of more than 12 lines stands behind a fold. An option with a block has
a line `option:` of its own, and then every option of that question has one, in place of `options:`. Such an option can also say why in a line `why:`, which stands
under its text and is never sent:

  - 3 | question | Where does the export live?
    code: src/export.rs
      fn export() {
          write();
      }
    table: What each way costs
      Way | Files
      One file | 1
    before: The menu today
      File
    after: The menu then
      File
      Export
    picture: menu.png | What the picture shows
    advice: A folder of its own.
    reason: It can grow.
    option: A folder of its own [advised]
      tree: The folders then
        src/
          export/  # new
            mod.rs
    option: The main file
      why: Nothing new to find.

  - 4 | question | Which folders are read by you?
    follows: 3 | A folder of its own
    several: yes
    advice: The first two.
    reason: A mistake there costs money.
    options: src/export [advised] | src/pay [advised] | src/screens

`tree:` takes one name on each line, deeper for what is inside, or the output of the command tree, whose last line, the count, is left out. The name after `code:` is
needed. The first line of `table:` names the columns, and `\\|` is a | inside a cell. `after:` follows its `before:`. A picture is a file
beside the data file and goes into the page. All of it is shown as text, without backticks or HTML, and an id in it has its tooltip. An
answer carries the text of the option and never its blocks, and a changed block does not open a question again. In JSON a question and
an option have "blocks", a list in the form that the head of template/blocks.js shows; "src" of a picture is a file name or a data address.

Refused: options whose advice has no reason, no options without `free-form: yes`, a question about a gate, and a follow-up that is not under the option's question.

The glossary gives each id in the texts a tooltip, "Decision D-12: The history is kept for a week." In the text form it is the section
`## Glossary` of a question page: `- ID | kind | title`, with `label: Word` when the kind with a capital is not the word to show, and `run: old` for an
id of an earlier run. In the JSON of a question page it is a key at the top, and `also` holds other things of the same id:
  "glossary": {"contract": "glossary/1", "ids": {"D-12": {"kind": "decision", "label": "Decision", "title": "...",
                                                          "also": [{"kind": "decision", "label": "Decision", "title": "...", "run": "old"}]}}}
"""
import argparse
import base64
import difflib
import hashlib
import json
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from own_final import mend, tidy_engine  # noqa: E402

HERE = Path(__file__).resolve().parent
TEMPLATE = HERE / 'template'

ATTRS = ('quote', 'more', 'problem', 'options', 'undo', 'state', 'code', 'picture', 'link')
ONCE = ('quote', 'more', 'problem', 'options', 'undo', 'state')
HEAD = ('version', 'date', 'author', 'source', 'intro', 'gate-question', 'approve', 'reasons', 'crumbs', 'name', 'as-written')
# A mark is stored in a document named after the item, so an id may only hold what a document name may hold.
ID = re.compile(r'^[A-Za-z0-9][A-Za-z0-9_.~:@+-]{0,79}$')
PICK = re.compile(r'\s*\[(?:my )?pick\]\s*', re.I)
# A mark for the pick that is not read as one: another word in square brackets, or "my pick" in round ones, at either end of an option. "(recommended)" can be words of it.
ODD_PICK = re.compile(r'(?:^|\s)(?:\[(?:my |the )?(?:advised|proposed|recommended|recommendation|preferred|suggested|choice|the pick)\]|[({]my (?:pick|choice)[)}]|[({]pick[)}])\s*$|^(?:\[(?:my |the )?(?:advised|proposed|recommended|recommendation|preferred|suggested|choice)\]|[({](?:my )?pick[)}])', re.I)
OPTIONS_FORM = 'Write "options: a) first | b) second [my pick]". When the page is that of a gate, write it in the records and open the gate again.'
# The parts of a question on a question page, and the kind of a glossary entry that a question page must not ask about.
QUESTION = ('context', 'now', 'advice', 'reason', 'about', 'free-form', 'several', 'follows')
GATE = 'gate'
CONTRACT = 'glossary/1'
ADVISED = re.compile(r'\s*\[(?:advised|(?:my )?pick)\]\s*', re.I)
NUMBER = re.compile(r'^[1-9][0-9]{0,3}$')
# The blocks a question or an option can show, by the word that starts them in the text form.
BLOCK = re.compile(r'^(code|tree|table|before|after|picture):\s*(.*)$')
# the lines that the command tree draws, also with plain letters, and the count under them
DRAWN = re.compile(r'^((?:[\u2502|][ \xa0]{3}|[ \xa0]{4})*)(?:[\u251c\u2514]\u2500\u2500|[|`+\\]--)[ \xa0]')
COUNT = re.compile(r'[0-9]+ director(?:y|ies)(?:, [0-9]+ files?)?')
IMAGE_DATA = re.compile(r'data:image/(?:png|jpeg|gif|webp|svg\+xml);base64,[A-Za-z0-9+/=]+')
IMAGES = {'.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.gif': 'image/gif', '.webp': 'image/webp', '.svg': 'image/svg+xml'}
# How the files of each kind begin, so that a file that no browser shows is found here and not by the reader.
BEGINS = {'image/png': rb'\x89PNG\r\n\x1a\n', 'image/jpeg': rb'\xff\xd8\xff', 'image/gif': rb'GIF8[79]a', 'image/webp': rb'RIFF.{4}WEBP', 'image/svg+xml': rb'(?s).{0,4096}?<svg[\s>]'}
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
    d = {'_text': True, 'title': '', 'head': {}, 'facts': [], 'changes': [], 'strings': {}, 'fact_labels': {}, 'sections': []}
    ignored = []
    alike = {}             # a fact word that looks like a part word, and the first item that uses it
    sec = grp = item = None
    attr = None            # (name, indent of its line) of the attribute that following deeper lines continue
    blanks = 0             # empty lines seen inside a code attribute, kept only when more code follows
    in_changes = False
    verbatim = None        # (indent of its word, its lines) of the block that deeper lines go into as they stand
    for n, raw in enumerate(src.split('\n'), 1):
        if verbatim:
            if not raw.strip() or len(raw) - len(raw.lstrip(' ')) > verbatim[0]:
                verbatim[1].append(raw.rstrip())
                continue
            verbatim = None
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
            elif low == 'page' and val.lower() in ('question', 'questions'):
                d['page'] = 'questions'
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
        shown = BLOCK.match(text) if d.get('page') == 'questions' else None
        inside = attr is not None and indent > attr[1]
        if shown and inside and attr[0] != 'option':
            refuse(f'The block "{shown.group(1)}:" stands deeper than "{attr[0]}:" of item {item["id"]}.', 'It would be shown as a sentence of that part.',
                   f'Indent it as far as "{attr[0]}:". For a sentence, start with another word.', n)
        if shown:
            lines = []
            start_block(item['options'][-1] if inside else item, shown.group(1), shown.group(2).strip(), lines, n)
            verbatim = (indent, lines)
            attr = attr if inside else None
            continue
        if inside and attr[0] == 'option' and re.match(r'why:\s*\S', text) and 'why' not in item['options'][-1]:
            item['options'][-1]['why'] = text[4:].strip()
            continue
        if inside and attr[0] == 'option':
            refuse(f'A line under an option of item {item["id"]} starts no block: "{text[:80]}"', 'Under an option stand only one line "why:" and the blocks it shows.',
                   'Write the whole text of the option on its line and the whole reason on the line "why:", or start a block with code:, tree:, table:, before:, after: or picture:.', n)
        if inside:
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
        if name == 'option' and d.get('page') == 'questions':
            if isinstance(item.setdefault('options', []), str):
                refuse(f'Item {item["id"]} has both "options:" and "option:".', 'The page would have to leave one of the two out.', 'Give every option a line "option:" of its own.', n)
            item['options'].append({'text': val})
            attr = (name, indent)
            continue
        asked = QUESTION if d.get('page') == 'questions' else ()
        if name not in ATTRS and name not in asked:
            # any other word is a fact: a short label and value shown on the face of the item
            if not val:
                refuse(f'The line "{name}:" under item {item["id"]} has no text.', 'A fact is a word and what it says.', f'Write the text after "{name}:", or remove the line.', n)
            if any(f['k'] == name for f in item.get('facts', [])):
                refuse(f'Item {item["id"]} has two "{name}:" lines.', 'An item takes one of each.', 'Join them, or indent the second deeper to continue the first.', n)
            item.setdefault('facts', []).append({'k': name, 'value': val})
            if not asked and name not in d['fact_labels'] and name not in alike:
                near = next((a for a in ATTRS + ('note',) if difflib.SequenceMatcher(None, name, a).ratio() >= 0.75), None)
                if near:
                    alike[name] = (item['id'], near)
            attr = ('fact', indent)
            blanks = 0
            continue
        if name in ONCE + asked and name in item:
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


class Written(dict):
    """A block, or one side of a comparison, as the text form holds it: its lines and the number of its line are still in it."""


def start_block(owner, word, val, lines, n):
    """Puts a block of the text form on its question or option. Its lines are still to come."""
    blocks = owner.setdefault('blocks', [])
    if word == 'after':
        if not blocks or blocks[-1]['type'] != 'compare' or 'after' in blocks[-1]:
            refuse('An "after:" with no "before:" right above it.', 'The page shows the two beside each other.', 'Write "before:" first, as deep as "after:".', n)
        blocks[-1]['after'] = Written(name=val, _lines=lines)
    elif word == 'before':
        blocks.append(Written(type='compare', before=Written(name=val, _lines=lines), _line=n))
    else:
        blocks.append(Written(type=word, name=val, _lines=lines, _line=n))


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
    # options written one on each line reach this with " | " before the first, and that is a form of its own
    if val.startswith('|') or re.search(r'\|\s*$', val):
        refuse(f'The options of item {item_id} begin or end with a |: "{one_line(val)[:60]}"', 'It stands only between two options, so one of them may be missing.', OPTIONS_FORM, line)
    for i, part in enumerate(p.strip() for p in val.split('|') if p.strip()):
        pick = bool(PICK.search(part))
        part = PICK.sub(' ', part).strip()
        m = re.match(r'^([A-Za-z0-9]{1,3})\)\s+(.+)$', part)
        key, text = (m.group(1), m.group(2).strip()) if m else (chr(ord('a') + i), part)
        opts.append({'key': key, 'text': text, **({'pick': True} if pick else {})})
    told = [o['text'] for o in opts]
    if len(told) > 1 and all(re.match(r'(?:[A-Za-z]|[0-9])[.:]\s', t) for t in told):
        refuse(f'The options of item {item_id} have a letter with another sign than ): "{told[0][:60]}"', 'The letter would stand there twice, once as a word of the option.', OPTIONS_FORM, line)
    if len(told) == 1 and re.search(r'[,;/]\s*b\)\s', told[0]):
        refuse(f'The options of item {item_id} are read as one: "{told[0][:60]}"', 'Only a | parts them, so the reader could not pick between them.', OPTIONS_FORM, line)
    return opts


def picture_of(val, base, whose):
    path, _, alt = val.partition('|')
    path, alt = path.strip(), alt.strip()
    if path.startswith('data:image/'):
        return {'src': path, 'alt': alt}
    try:
        f = (base / path).resolve()
        there = f.is_file()
    except (OSError, ValueError):
        refuse(f'The picture of {whose} has a name that no file can have: {path[:60]!r}', 'The page carries its pictures inside itself.', 'Give the name of a file beside the data file.')
    kind = IMAGES.get(f.suffix.lower())
    if not kind:
        refuse(f'The picture of {whose} is not a png, jpg, gif, webp or svg file: {path}', 'A page can only show these.', 'Save the picture in one of these forms.')
    if not there:
        refuse(f'The picture of {whose} is not there: {path}', 'The page carries its pictures inside itself.', f'Put the file beside the data file, or correct the path. Looked at {f}.')
    return {'src': f'data:{kind};base64,' + base64.b64encode(f.read_bytes()).decode('ascii'), 'alt': alt}


def link_of(val, item_id):
    href, _, label = val.partition('|')
    href, label = href.strip(), label.strip()
    if not href.startswith('https://'):
        refuse(f'The link of item {item_id} does not start with https://: {href[:60]}', 'A page links only to https addresses.', 'Give the full https address.')
    return {'href': href, 'label': label}


# ---------------------------------------------------------------- blocks: code, a folder tree, a table, before beside after, a picture
def lines_of(b, whose, line):
    """The text of a block without the blank lines around it and the indentation that all its lines share in the text form."""
    text = b.get('text', '')
    if isinstance(b, Written):
        lead = min((len(x) - len(x.lstrip(' ')) for x in b['_lines'] if x), default=0)
        text = '\n'.join(x[lead:] for x in b['_lines'])
    if not isinstance(text, str) or not text.strip():
        refuse(f'A block of {whose} has no lines.', 'It would show an empty box.', 'Write its lines under it, deeper than its word. What stands after the colon is its name.', line)
    return re.sub(r'^(?:[ \t]*\n)+', '', text.replace('\r\n', '\n')).rstrip()


def tree_of(text, whose, line):
    """One name on each line, two spaces deeper for each level."""
    out, above, names = [], [], [x for x in text.split('\n') if x.strip()]
    if any(map(DRAWN.match, names)) and COUNT.fullmatch(names[-1].strip()):
        names.pop()
    for x in names:
        drawn = DRAWN.match(x)
        deep, name = (len(drawn.group(1)) + 4, x[drawn.end():]) if drawn else (len(x) - len(x.lstrip()), x)
        back = bool(above) and above[-1] > deep
        while above and above[-1] > deep:
            above.pop()
        if back and (not above or above[-1] != deep) or '\t' in x[:len(x) - len(x.lstrip())]:
            refuse(f'The line "{x.strip()[:60]}" in a folder tree of {whose} is indented like no line above it.', 'The indentation says which folder a name is in.',
                   'Indent it with spaces, as far as the names beside it.', line)
        if not above or above[-1] < deep:
            above.append(deep)
        out.append('  ' * (len(above) - 1) + name.strip())
    return '\n'.join(out)


def rows_of(text):
    """The rows of a table in the text form. A row may stand between two |, and a line of dashes under the first is left out."""
    rows = []
    for x in (x.strip() for x in text.split('\n') if x.strip()):
        x = x[1:-1] if len(x) > 1 and x[0] == '|' and x[-1] == '|' and x[-2] != '\\' else x
        rows.append([c.strip().replace('\\|', '|') for c in re.split(r'(?<!\\)\|', x)])
    if len(rows) > 1 and all(re.fullmatch(r':?-{2,}:?', c) for c in rows[1]):
        del rows[1]
    return rows


def blocks_of(val, base, whose):
    """The blocks of a question or an option in the form that template/blocks.js shows, checked. Nothing in them is read as markup."""
    if not isinstance(val or [], list):
        refuse(f'The blocks of {whose} are not a list.', 'They are shown one after another.', 'Write "blocks": [{"type": "code", ...}].')
    keys = {'code': {'name', 'text'}, 'tree': {'name', 'text'}, 'table': {'name', 'head', 'rows'}, 'compare': {'before', 'after'}, 'picture': {'name', 'src'}}
    out = []
    for b in val or []:
        kind, line = b.get('type') if isinstance(b, dict) else None, b.get('_line') if isinstance(b, Written) else None
        if not isinstance(kind, str) or kind not in keys:
            refuse(f'A block of {whose} is of no known type: {json.dumps(b, ensure_ascii=False)[:80]}', 'The page knows how to show only some.', 'Use one of: ' + ', '.join(keys) + '.')
        parts = [(f'block "{kind}"', b, keys[kind] | {'type'})] + [(f'"{k}" side of a comparison', b[k], {'name', 'text'}) for k in ('before', 'after') if kind == 'compare' and isinstance(b.get(k), dict)]
        for what, x, own in parts:
            odd = sorted(k for k in x if k not in own and not (isinstance(x, Written) and k in ('_lines', '_line')))
            if odd:
                refuse(f'The {what} of {whose} has the part "{odd[0]}", which is not shown.', 'A part that is not shown would be lost without a sign.', 'Use only: ' + ', '.join(sorted(own)) + '.', line)
            if not isinstance(x.get('name', ''), str):
                refuse(f'The name of the {what} of {whose} is not a text.', 'It stands above the block.', 'Write "name": "the name".', line)
        o, name = {'type': kind}, one_line(b.get('name'))
        if name:
            o['name'] = name
        if kind == 'compare':
            for k in ('before', 'after'):
                if not isinstance(b.get(k), dict):
                    refuse(f'A comparison of {whose} has no "{k}:".', 'The page shows the two beside each other.', 'Write "before:" and right under its lines "after:", equally deep.', line)
                side = one_line(b[k].get('name'))
                o[k] = {**({'name': side} if side else {}), 'text': lines_of(b[k], whose, line)}
        elif kind == 'picture':
            if isinstance(b, Written):
                src, _, name = ' '.join([b['name'], *(x.strip() for x in b['_lines'] if x)]).partition('|')
            else:
                src, name = b.get('src', ''), name
            src, name = str(src).strip(), one_line(name)
            if not name:
                refuse(f'A picture of {whose} does not say what it shows.', 'A reader who cannot see it has only these words.', 'Write "picture: menu.png | The menu with the new entry".', line)
            if not src.startswith('data:'):
                src = picture_of(src, base, whose)['src']
            if not IMAGE_DATA.fullmatch(src):
                refuse(f'A picture of {whose} is not one that the page can show.', 'It takes png, jpg, gif, webp and svg pictures in base64.', 'Give the name of the file.', line)
            o.update(name=name, src=src)
        elif kind == 'table':
            rows = rows_of(lines_of(b, whose, line)) if isinstance(b, Written) else [b.get('head'), *(b['rows'] if isinstance(b.get('rows'), list) else [])]
            if len(rows) < 2 or not all(isinstance(r, list) and r and len(r) == len(rows[0]) and all(isinstance(c, (str, int, float)) for c in r) for r in rows):
                refuse(f'A table of {whose} has no row under its heads, or a row with another number of cells.', 'A cell would stand under the wrong head.',
                       'Write the heads in the first line and one row on each further line, with cells split by " | " and as many in every row.', line)
            rows = [[one_line(c) for c in r] for r in rows]
            o.update(head=rows[0], rows=rows[1:])
        else:
            if kind == 'code' and not name:
                refuse(f'A code block of {whose} has no name.', 'The reader has to know which file it is.', 'Write the file name after "code:", or what it is, such as "code: The command".', line)
            text = lines_of(b, whose, line)
            o['text'] = tree_of(text, whose, line) if kind == 'tree' else text
        out.append(o)
    return out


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
    loose = head.get('as-written')         # the text form names the section of the ledger, the JSON form marks it
    for s in d.get('sections', []):
        as_written = s.get('as_written') is True
        if loose and s.get('name') == loose:
            as_written, loose = True, None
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
                grp['items'].append(item_of(soft(it, base) if as_written else it, base, out['approve'], seen, slugs, labels, words, texts))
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


def is_picture(src):
    """Whether the page shows this address as a picture: in base64, and with the start that the files of its kind have."""
    if not IMAGE_DATA.fullmatch(src):
        return False
    kind, _, held = src[len('data:'):].partition(';base64,')
    try:
        return bool(re.match(BEGINS[kind], base64.b64decode(held), re.S))
    except ValueError:
        return False


def soft(it, base):
    """A row of the ledger, which is a note of a session and no record. A link, a picture or options that the page cannot show stand there as text, and stop nothing."""
    it, told = dict(it), []
    for k in ('options', 'picture', 'link'):
        good, held = [], it.pop(k, [])
        for x in [held] if isinstance(held, str) else held:
            try:
                read = item_of({'id': 'x', 'kind': 'x', 'text': 'x', k: x if k == 'options' else [x]}, base, (), {}, {}, {}, {}, {})
                if all(is_picture(p['src']) for p in read.get('pictures', [])):
                    good.append(x)
                    continue
            except (Refusal, OSError):
                pass
            # the letters of a picture that stands in the line itself say nothing to a reader
            told.append(f'{k}: ' + re.sub(r'^(data:[^|]{80})[^|]+', r'\1... ', x))
        if good:
            it[k] = good[0] if k == 'options' else good
    if told:
        it['more'] = '\n'.join([x for x in (it.get('more'),) if x] + told)
    return it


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
        odd = next((x['text'] for x in opts if ODD_PICK.search(x['text'])), '')
        if odd:
            refuse(f'An option of item {iid} marks the pick in a form that is not read: "{odd[:60]}"', 'The mark would stand there as words of the option, and no option would be shown as yours.', OPTIONS_FORM, line)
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
    pics = [picture_of(p, base, f'item {iid}') if isinstance(p, str) else p for p in ([pics] if isinstance(pics, str) else pics)]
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
    c.update({k: o[k] for k in ('why', 'changed', 'full', 'sources') if o.get(k)})
    return hashlib.sha256(json.dumps(c, ensure_ascii=False, sort_keys=True, separators=(',', ':')).encode('utf-8')).hexdigest()[:12]


# ---------------------------------------------------------------- the questions of a design
# The section of the data file that holds what a yes closes, as the engine names it. The sections before it are the engine's own too.
OPEN_LIST = 'Open list'
CONTRADICTION = 'contradiction'
# The parts of an item that say how it was settled.
SETTLED = ('answer', 'picked')


def stands_of(data):
    """How each question and each contradiction of the data stands, by its id: `asks` for a question, `answer` with the words that settled it, and `open` while it
    has none. A question is an item of the kind question or one with options, but no promise and nothing of the engine's own sections, such as the open list. A
    contradiction in the data of a gate over a moved run stands in those too: an engine up to v0.1.5 wrote its proposal beside it and said that a yes takes it, so it is `taken` and not open.
    One that a record holds is open. What the engine folds away is settled: an answered contradiction, or one that the later text decides."""
    out, names = {}, [s['name'] for s in data['sections']]
    own = names.index(OPEN_LIST) + 1 if OPEN_LIST in names else 0
    for at, s in enumerate(data['sections']):
        for it in (it for g in s['groups'] for it in g['items']):
            kind = it['kind'].lower()
            asks = at >= own and bool(it.get('options') or kind == 'question')
            if it.get('approve') or not (asks or (kind == CONTRADICTION and at != own - 1)):
                continue
            answer = next((f['value'] for f in it.get('facts', []) if f['k'].lower() in SETTLED), '')
            out[it['id']] = {**({'asks': True} if asks else {}), **({'answer': answer} if answer else {} if s.get('folded') else {'taken': True} if kind == CONTRADICTION and at < own else {'open': True})}
    return out


def open_ones(data, stands):
    """The open questions and undecided contradictions, each with the start of its words."""
    items = {it['id']: it for s in data['sections'] for g in s['groups'] for it in g['items']}
    return [f'{i} "{one_line(items[i]["text"])[:70]}"' for i, x in stands.items() if x.get('open')]


ASK_FIRST = 'Ask first, on a question page or in the question box, change the design by the answer, and open the gate again. An item that was answered says so in the part "answer:", or "picked:" for a contradiction.'


# ---------------------------------------------------------------- versions
PARTS = ('kind', 'text', 'facts', 'quote', 'more', 'problem', 'options', 'undo', 'state', 'code')


def snapshot(data):
    items = {}
    for s in data['sections']:
        for g in s['groups']:
            for it in g['items']:
                items[it['id']] = {k: it[k] for k in ('h',) + PARTS if k in it}
    return {'version': data['version'], 'date': data.get('date', ''), 'changes': data.get('changes', []), 'items': items}


def history_in(hist_file, page):
    try:
        hist = json.loads(hist_file.read_text(encoding='utf-8'))
        whole = isinstance(hist, dict) and (isinstance(hist.get('numbers'), dict) and isinstance(hist.get('now'), list) and isinstance(hist.get('version'), int)
                                            if hist.get('page') == 'questions' else isinstance(hist.get('versions'), list))
    except ValueError:
        whole = False
    if not whole:
        refuse(f'The history of this page is damaged: {hist_file}', 'It is the only memory of what earlier versions said.',
               'Put back a good copy of it. When there is none, ' + ('build with --new-history.' if page == 'questions' else 'remove it to start the history again.'))
    if hist.get('page', 'design') != page:
        refuse(f'The folder of this page holds a page of the other sort: {hist_file.parent}', 'A design page and a question page keep different histories.', 'Pass another --name.')
    return hist


def with_history(data, hist_file):
    """Marks on every item the version that brought its present content, keeps what it said before, and lists what each
    version changed. The history file is the only memory of earlier versions: without it nothing is marked as changed,
    while the read marks still work, because they compare what the reader read with what the item says now."""
    hist = {'versions': []}
    if hist_file.is_file():
        hist = history_in(hist_file, 'design')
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


# ---------------------------------------------------------------- the buttons of a gate
SENTENCE = 'I {what} the {gate}, content {content}.'
# the yes to a design that lets its build wait
LATER = 'I approve the {gate}, content {content}, and the build waits for my word.'
# what stands before the note to a no, as the engine writes it
NOTE = 'Note:'


# the form of what a page sends
SENT = ('sendHead', 'sendPart', 'sendTyped', 'sendMore')


def sent_words():
    """The form of what a page sends, which the engine knows: the same on every page."""
    asked = json.loads((TEMPLATE / 'questions.json').read_text(encoding='utf-8'))
    return {k: asked[k] for k in SENT}


def strings_named(keys):
    return ', '.join(f'"string.{k}:"' for k in keys)


def content_of(d):
    """The content that the engine gives the data of a gate: the hash of all of it, but for the content and the sentences that name it."""
    asked = {k: v for k, v in d['press'].items() if k not in ('content', 'approve', 'reject')}
    shown = json.dumps({**d, 'press': asked}, ensure_ascii=False, separators=(',', ':'))
    return hashlib.sha256(shown.encode('utf-8')).hexdigest()[:8]


def press_of(d):
    """What the buttons send, which `bf gate open` writes for the page of the gate it opened. For a design it also says whether the page has
    the one that lets the build wait. Nothing else in the data
    can send to Claude or change what a button says: all of it is shown as text, and words of its own for them are refused."""
    own = d.get('strings') or {}
    words = {**json.loads((TEMPLATE / 'strings.json').read_text(encoding='utf-8')), **sent_words()}
    touched = sorted(k for k in own if re.match(r'^(press|send)', str(k)) and own[k] != words.get(k))      # data.json holds the template's own
    if touched:
        refuse(f'The data sets words of the buttons or of what they send: {", ".join(touched)}', 'A button that says something else than it sends would take an approval that nobody gave.',
               f'Take {strings_named(touched)} out of the records or the data file.')
    p = d.get('press')
    if p is None or '_text' in d:
        return None
    whole = isinstance(p, dict) and all(isinstance(p.get(k), str) and p[k].strip() for k in ('gate', 'content', 'approve', 'reject', 'note')) and type(p.get('promises')) is int
    right = whole and all(p[k] == SENTENCE.format(what=k, gate=p['gate'], content=p['content']) for k in ('approve', 'reject'))
    one_each = whole and p['note'] == NOTE and len(p['gate'].splitlines()) == 1      # the engine reads each line that a press sends as the human's
    if not right or not one_each or not p['gate'].endswith(f', round {d.get("version")}') or p['content'] != content_of(d):
        refuse('The part "press" of the data does not belong to this page.', 'Its buttons would answer for a page that says something else, or for another gate or round.',
               'Open the gate again and build from the file that `bf gate open` names, without an edit. The data.json of a built page is not that file.')
    # What a yes starts, shown beside the buttons: the line of the gate's data for this kind of gate where it has one, else the usual one.
    # It is the only words of the data near the buttons. The content above covers it, and no sentence that is sent changes with it.
    kind = p['gate'].split(' ')[0]
    said = own.get(f'yesStarts{kind.capitalize()}')
    starts = said.strip() if isinstance(said, str) and said.strip() else words.get(f'press_starts_{kind}', '')
    later = {'approve_later': LATER.format(gate=p['gate'], content=p['content']), 'starts_later': words['press_starts_later']} if kind == 'design' and p.get('build_later') is True else {}
    return {**{k: p[k] for k in ('gate', 'content', 'promises', 'note', 'approve', 'reject')}, 'starts': starts, **later}


def removed_in(d, data):
    """The promises that a yes to this gate lets go, by the entry that says that each is gone. The engine names them, and a yes covers one only because the
    page shows what it said, so an entry without those words is refused."""
    out = {str(r['item']): str(r['id']) for r in d.get('removed') or []}
    items = {it['id']: it for s in data['sections'] for g in s['groups'] for it in g['items']}
    lack = [i for item, i in out.items() if not any(f['k'] == 'was' and f['value'].strip() for f in items.get(item, {}).get('facts', []))]
    if lack:
        refuse(f'The data file names promises that are gone, and does not show what they said: {", ".join(lack)}', 'A yes to the gate would let them go, and the reader would not know what goes.',
               'Open the gate again and build from the file that `bf gate open` names, without an edit.')
    return out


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


def name_of(d, opt, title):
    name = opt.get('name') or (d.get('head', {}).get('name') if isinstance(d.get('head'), dict) else None) or d.get('name') or d.get('key') or slug_of(title)
    if not re.match(r'^[a-z0-9][a-z0-9-]{0,60}$', name):
        refuse(f'The page name "{name}" is not made of small letters, digits and hyphens.', 'It names a folder and the place where the browser keeps your theme.', 'Pass --name with such a name.')
    return name


def words_of(strings, own, file):
    unknown = sorted(k for k in own if k not in strings)
    if unknown:
        refuse(f'The data sets words the template does not have: {", ".join(unknown)}', 'A word that no part of the page uses would never show.',
               f'Use the names of template/{file}.')
    return {**strings, **own}


def page_of(data, shell, styles, scripts):
    css, js = ('\n'.join((TEMPLATE / f).read_text(encoding='utf-8') for f in files) for files in (styles, scripts))
    for files, text, bad in ((styles, css, '</style'), (scripts, js, '</script')):
        if bad in text.lower():
            refuse(f'template/{" or ".join(files)} holds the text {bad}.', 'It would end that part of the page early.', 'Write it another way.')
    page = (TEMPLATE / shell).read_text(encoding='utf-8')
    page = fill(page, 'CSS', css)
    page = fill(page, 'JS', js)
    page = fill(page, 'TITLE', esc(data['title']))
    page = fill(page, 'SEARCH', esc(data['strings'].get('search', '')))
    return fill(page, 'DATA', json.dumps(data, ensure_ascii=False, separators=(',', ':')).replace('<', '\\u003c'))


# ---------------------------------------------------------------- the glossary: what an id is, for its tooltip
def one_line(v):
    return ' '.join(str(v if v is not None else '').split())


def entry_of(iid, e, line=None):
    e = e if isinstance(e, dict) else {}
    kind, title = one_line(e.get('kind')), one_line(e.get('title'))
    if not kind or not title:
        refuse(f'The glossary entry {iid} has no kind or no title.', 'The tooltip of an id says its kind and its title.', 'Give both: "- ID | kind | title", or "kind" and "title" in JSON.', line)
    o = {'kind': kind, 'label': one_line(e.get('label')) or kind[0].upper() + kind[1:], 'title': title}
    if one_line(e.get('run')):
        o['run'] = one_line(e['run'])
    return o


def glossary_of(g):
    """The ids of a glossary in the shape `glossary/1`, checked. Any page of the tool can carry one."""
    if not g:
        return {}
    if not isinstance(g, dict) or g.get('contract') != CONTRACT or not isinstance(g.get('ids'), dict):
        refuse('The glossary is not in the shape this tool reads.', 'A glossary read the wrong way would give an id a wrong tooltip.',
               f'Write {{"contract": "{CONTRACT}", "ids": {{"D-12": {{"kind": "decision", "label": "Decision", "title": "..."}}}}}}.')
    out = {}
    for iid, e in g['ids'].items():
        if not ID.match(iid):
            refuse(f'The glossary holds "{iid}", which is no id.', 'An id is found in a text by its exact letters.', 'An id holds letters, digits and _ - . ~ : @ +, at most 80.')
        out[iid] = entry_of(iid, e)
        also = [entry_of(iid, x) for x in (e.get('also') or [])]
        if also:
            out[iid]['also'] = also
    return out


def whole_letters(d):
    """JSON can hold half of a character (\\ud800 alone), which no file and no page can."""
    try:
        json.dumps(d, ensure_ascii=False).encode('utf-8')
    except UnicodeEncodeError as e:
        refuse(f'A text holds half of a character: ...{e.object[max(0, e.start - 40):e.start]}', 'It cannot be written into the page.', 'Write the whole character, or take the half out.')


def json_file(name):
    try:
        return json.loads(Path(name).read_text(encoding='utf-8'))
    except (OSError, ValueError) as e:
        refuse(f'The glossary cannot be read: {e}', 'It says what each id on the page stands for.', 'Give the file that `bf glossary --json` wrote.')


def glossary_section(section):
    """The section `## Glossary` of the text form, as the same content in JSON. An id written twice is one id of two things."""
    ids = {}
    for it in (it for g in section['groups'] for it in g['items']):
        facts = {f['k']: f['value'] for f in it.get('facts', [])}
        odd = sorted((set(facts) - {'label', 'run'}) | {k for k in it if k in ATTRS + QUESTION + ('blocks',)})
        if odd:
            refuse(f'The glossary entry {it["id"]} has the part "{odd[0]}:".', 'A tooltip shows a label, an id and a title.', 'Keep only "label:" and "run:" under an entry.', it['_line'])
        e = entry_of(it['id'], {'kind': it['kind'], 'title': it['text'], **facts}, it['_line'])
        if it['id'] in ids:
            ids[it['id']].setdefault('also', []).append(e)
        else:
            ids[it['id']] = e
    return {'contract': CONTRACT, 'ids': ids}


# ---------------------------------------------------------------- a question page
def same_question(a, b):
    """Whether b can be a rewording of a: a word of four letters or more is left of it, or its options are the same."""
    asks = {'what', 'which', 'when', 'where', 'does', 'should', 'have', 'will', 'with', 'this', 'that'}
    words = lambda q: set(re.findall(r'\w{4,}', q['text'].lower())) - asks
    return a['text'] == b['text'] or bool(words(a) & words(b)) or bool(a['options']) and sorted(a['options']) == sorted(b['options'])


def numbers_kept(data, hist_file, afresh):
    """The numbers of every build of this page, with this one in it. Refuses a number that moved to another question, because the
    reader's answers go by number."""
    version, now = data['version'], {q['id']: {'text': q['text'], 'options': [x['text'] for x in q.get('options', [])]} for g in data['sections'] for q in g['items']}
    if afresh:
        hist = {'version': 1, 'numbers': {}, 'now': []}
    elif hist_file.is_file():
        hist = history_in(hist_file, 'questions')
    elif version > 1:
        refuse(f'The data says version {version}, and the history of the earlier ones is not there: {hist_file}', 'Without it nobody can see that a number stood for another question.',
               'Put the file back, or build with the --name and --out of the version before. When it is lost, compare the numbers with the page yourself and add --new-history.')
    else:
        hist = {'version': 1, 'numbers': {}, 'now': []}
    if hist['version'] > version:
        refuse(f'The data says version {version}, and version {hist["version"]} was built before.', 'The reader would take an older page for the newest.', f'Give the data a version above {hist["version"]}.')
    was = hist['numbers']
    number = {q['text']: n for n, q in was.items()}
    draft = ' For a draft that nobody has seen, add --new-history.'
    for n, q in now.items():
        old = number.get(q['text'])
        if old and old != n and was.get(n, {}).get('text') != q['text']:
            refuse(f'Question {n} had the number {old} before.', 'The reader\'s answers go by number, so this one would lose its answer.', f'Give it the number {old} again.{draft}')
        if n in was and not (same_question(was[n], q) if n in hist['now'] else was[n]['text'] == q['text']):
            refuse(f'The number {n} stood for another question before: "{was[n]["text"]}"', 'An answer to that one would stand beside this one, and in the chat one number would mean two questions.',
                   f'Give the new question a number not used before, such as {max(map(int, [*was, *now])) + 1}.{draft}')
    for n, q in now.items():
        if n in was and was[n]['text'] != q['text']:
            print(f'note: question {n} was reworded, was: "{was[n]["text"]}"')
    if hist['version'] == version and hist['now'] and {n: was.get(n) for n in hist['now']} != now:
        print(f'note: version {version} was built before with other questions. If the reader has seen that page, raise the version.')
    return {'page': 'questions', 'version': version, 'numbers': {**was, **now}, 'now': list(now)}


def build_questions(d, opt, base, afresh=False):
    head = d.get('head') if isinstance(d.get('head'), dict) else {}
    title = str(d.get('title') or '').strip()
    if not title:
        refuse('The data has no title.', 'The title names the page and the artifact.', 'Start the text form with "# Title", or give "title" in the JSON form.')
    version = str(d.get('version', head.get('version', 1))).strip()
    if not NUMBER.match(version):
        refuse(f'The version is not a whole number above 0: "{version}"', 'The page shows which version the reader has open.', 'Write "version: 2".')
    data = {'page': 'questions', 'title': title, 'version': int(version), 'key': name_of(d, opt, title)}
    data['intro'] = str(d.get('intro', head.get('intro', ''))).strip()
    given = {f.get('k'): f.get('value', '') for f in d.get('facts', []) if f.get('k')}
    facts = [{'k': k, 'label': '', 'value': str(d.get(k, head.get(k, given.get(k, '')))).strip()} for k in ('date', 'author', 'source')]
    data['facts'] = [f for f in facts if f['value']] + [{'k': '', 'label': str(f.get('label', '')), 'value': str(f['value'])} for f in d.get('facts', []) if f.get('value') and not f.get('k')]
    words = json.loads((TEMPLATE / 'questions.json').read_text(encoding='utf-8'))
    touched = sorted(k for k, v in (d.get('strings') or {}).items() if re.match(r'send[A-Z]', str(k)) and v != words.get(k))
    if touched:
        refuse(f'The data sets words of what the page sends: {", ".join(touched)}', 'The engine knows the answers by their first line and reads each other line as the words of the reader, who did not write these.',
               f'Take {strings_named(touched)} out of the data file.')
    data['strings'] = words_of(words, dict(d.get('strings') or {}), 'questions.json')

    glossary, sections = d.get('glossary'), []
    for s in d.get('sections', []):
        if str(s.get('name', '')).strip().lower() == 'glossary' and '_text' in d:
            if glossary:
                refuse('The data has two sections named Glossary.', 'An id has one place that says what it is.', 'Join them into one.')
            glossary = glossary_section(s)
        else:
            sections.append(s)
    ids = glossary_of(glossary)

    seen, groups = {}, []
    for s in sections:
        name = str(s.get('name', '')).strip()
        if not name:
            refuse('A group has no name.', 'The questions stand in groups, and the name is the heading.', 'Give every group a name: "## Group name".')
        for g in s.get('groups') or []:
            if g.get('name') or g.get('id'):
                refuse(f'The group "{name}" holds a group of its own, "{g.get("name") or g.get("id")}".', 'A question page has one level of groups.', 'Make it a "## Group name" of its own.')
        items = list(s.get('items') or []) + [it for g in s.get('groups') or [] for it in g.get('items') or []]
        if items:
            groups.append({'name': name, 'note': str(s.get('note', '')).strip(), 'items': followed([question_of(it, ids, seen, base) for it in items], seen)})
    if not seen:
        refuse('The data has no question.', 'A question page gathers answers.', 'Add a group "## Group name" and under it "- 1 | question | The question?" with its parts.')
    data['sections'] = groups

    # only the entries that the page can show go into it, so a page never carries the titles of everything the project holds
    items = [q for g in groups for q in g['items']]
    shows = [x['blocks'] for q in items for x in [q] + q.get('options', []) if x.get('blocks')]
    said = re.sub(r'"src": "data:[^"]*"', '', json.dumps([data['title'], data['intro'], data['facts'], groups], ensure_ascii=False))
    used = {k: v for k, v in ids.items() if k in said}
    if used:
        data['glossary'] = {'contract': CONTRACT, 'ids': used}
    page = page_of(data, 'questions.html', ('system.css', 'page.css', 'tips.css', 'blocks.css', 'questions.css'), ('tips.js', 'blocks.js', 'send.js', 'store.js', 'answers.js', 'questions.js'))

    out = Path(opt.get('out') or 'out').resolve() / data['key']
    hist = numbers_kept(data, out / 'history.json', afresh)
    out.mkdir(parents=True, exist_ok=True)
    (out / 'index.html').write_text(page, encoding='utf-8')
    (out / 'data.json').write_text(json.dumps(data, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
    (out / 'history.json').write_text(json.dumps(hist, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
    (out / 'preview.html').write_text(f'{SKELETON}{page}</body></html>', encoding='utf-8')

    print(f'{title} · version {version} · {len(groups)} groups · {len(items)} questions · {sum(1 for q in items if q.get("free-form"))} free-form · '
          + (f'{sum(1 for q in items if q.get("follows"))} follow-ups · ' if any(q.get('follows') for q in items) else '') + (f'{sum(map(len, shows))} blocks · ' if shows else '') +
          f'{len(used)} ids with a tooltip · {len(page) / 1000:.0f} KB')
    without = [q['id'] for q in items if not q.get('context')]
    if without:
        print(f'note: no context in question {", ".join(without)}; add "context:"')
    unknown = sorted(set(re.findall(r'(?<![A-Za-z0-9-])[A-Z]{1,4}-[0-9][0-9a-z]*(?:\.[0-9]+)*', said)) - set(ids))
    if unknown:
        print(f'note: ids with no tooltip, because the glossary does not hold them: {", ".join(unknown[:12])}')
    if re.search('[\u2014\u2013]', said):
        print('note: a long dash stands in the texts; the house wording has none')
    print(f'page: {out / "index.html"}')
    print('publish it with the capabilities {"db": {}, "comments": {}}: without them no answer is stored and Done cannot send')
    return 0


def names(text, iid, e):
    """Whether a text names an id, by the rule of tips.js: one that is an ordinary word counts only after its label or as code."""
    plain = re.fullmatch(r'(?!(?:[A-Z]{1,3}-[0-9a-f]{6,}|(?:chg|fix)-.+|[a-z]+\..+|since-promises|lines-skipped)$)(?:[0-9]{1,4}|[^0-9]+)', iid)
    before = '(?:' + '|'.join(re.escape(x['label']) + r'\s' for x in [e] + e.get('also', [])) + '|`)' if plain else ''
    return bool(re.search(rf'(?<![A-Za-z0-9_-]){before}{re.escape(iid)}' + r'(?![A-Za-z0-9_]|[.-][A-Za-z0-9])', text, re.I if plain else 0))


def gate_named(texts, ids):
    """The gate of the glossary that one of the texts of a question names, or nothing."""
    return next((x for x, e in ids.items() if any(y['kind'].lower() == GATE for y in [e] + e.get('also', [])) and any(names(t, x, e) for t in texts)), None)


def question_of(it, ids, seen, base):
    iid, line = str(it.get('id', '')).strip(), it.get('_line')
    kind, text = str(it.get('kind') or 'question').strip().lower(), str(it.get('text', '')).strip()
    about = it.get('about') or []
    about = [a.strip() for a in (about.split(',') if isinstance(about, str) else map(str, about)) if a.strip()]
    for x in [iid] + about:
        e = ids.get(x)
        if (x == iid and kind == GATE) or (e and any(y['kind'].lower() == GATE for y in [e] + e.get('also', []))):
            refuse(f'Question {iid} is about the gate {x}.' if x != iid else f'The question {iid} is a gate.',
                   'The answer to a gate is an approval, and nothing on a page or sent from it is one.', 'Take it off the page and ask it apart, in the question box.', line)
    if kind != 'question':
        refuse(f'The item {iid} is of the kind "{kind}".', 'A question page holds questions only, and an item of another kind would get no answer.', 'Write "- 1 | question | The question?", or take the item out.', line)
    if not NUMBER.match(iid):
        refuse(f'The id of a question is not a plain number: "{iid}"', 'It is sent with the answer, and an id of a record in the message could name that record.',
               'Number the questions 1, 2, 3, and name the record in "about:".', line)
    several = says_yes(it, 'several', iid, line)
    opts = choices_of(it.get('options'), iid, line, base, several)
    x = gate_named([text] + [o['text'] for o in opts], ids)
    if x:
        refuse(f'Question {iid} names the gate {x}.', 'The answer to a gate is an approval, and nothing on a page or sent from it is one.', 'Take it off the page and ask it apart, in the question box.', line)
    if iid in seen:
        refuse(f'The number {iid} is used twice.', 'Answers are kept by number, so two questions with one number would share their answer.', 'Give one of them another number.', line)
    seen[iid] = line
    if not text:
        refuse(f'Question {iid} has no text.', 'The reader has to know what is asked.', 'Write "- 1 | question | The question?".', line)
    known = {'id', 'kind', 'text', 'options', 'blocks', '_line'} | set(QUESTION)
    odd = sorted([k for k in it if k not in known and k != 'facts'] + [str(f.get('k') or f.get('label')) for f in it.get('facts') or []])
    if odd:
        refuse(f'Question {iid} has the part "{odd[0]}", which a question page does not show.', 'A part that is not shown would be lost without a sign.',
               'Use one of: ' + ', '.join(f'{a}:' for a in QUESTION[:4] + ('options', 'option') + QUESTION[4:]) + ', or a block: code:, tree:, table:, before:, after:, picture:.', line)
    o = {'id': iid, 'text': text}
    for k in QUESTION[:4]:
        v = str(it.get(k) or '').strip()
        if v:
            o[k] = v
    blocks = blocks_of(it.get('blocks'), base, f'question {iid}')
    if blocks:
        o['blocks'] = blocks
    if about:
        o['about'] = about
    free = says_yes(it, 'free-form', iid, line)
    if several and not opts:
        refuse(f'Question {iid} says "several: yes" and has no options.', 'There is nothing to pick more than one of.', 'Add "options:", or remove "several:".', line)
    if opts and free:
        refuse(f'Question {iid} has options and says that it is free-form.', 'The page would have to leave one of the two out.', 'Remove "free-form:" or "options:". The page adds Other to options by itself.', line)
    if not opts and not free:
        refuse(f'Question {iid} has no options and does not say that it is free-form.', 'Options are easier to answer, so leaving them out has to be on purpose.',
               'Add "options: The first [advised] | The second", or "free-form: yes" when there are no real options.', line)
    if opts and not (o.get('advice') and o.get('reason')):
        refuse(f'Question {iid} has options, and its advice gives no {"reason" if o.get("advice") else "text"}.', 'The reader can weigh an advised option only by its reason.',
               'Write "advice:" and "reason:" under the question.', line)
    if opts:
        o['options'] = opts
    else:
        o['free-form'] = True
    if several:
        o['several'] = True
    follows = it.get('follows')
    if follows:
        of, _, text = follows.partition('|') if isinstance(follows, str) else (follows.get('question', ''), '', follows.get('option', '')) if isinstance(follows, dict) else ('', '', '')
        o['follows'] = {'question': str(of).strip(), 'option': one_line(ADVISED.sub(' ', str(text)))}
    return o


def says_yes(it, part, iid, line):
    """Whether a question says yes to a part that is either there or not."""
    val = it.get(part)
    if isinstance(val, str) and val.strip().lower() not in ('yes', 'true', 'no', 'false', ''):
        refuse(f'Question {iid} says "{part}: {val}".', f'It is either {part} or it is not.', f'Write "{part}: yes", or remove the line.', line)
    return val is True or str(val).strip().lower() in ('yes', 'true')


def followed(items, lines):
    """The questions of a group, each follow-up tied to the whole text of its option. It stands under the question it follows, so that it opens where the reader has just picked."""
    by_id = {}
    for at, q in enumerate(items):
        if 'follows' in q:
            iid, option, line = q['follows']['question'], q['follows']['option'], lines.get(q['id'])
            above, x = [], items[at - 1]['id'] if at else ''
            while x:
                above.append(x)
                x = by_id[x].get('follows', {}).get('question', '')
            if iid not in above:
                refuse(f'Question {q["id"]} follows question "{iid}", which does not stand right above it.', 'It opens when an option is picked, and the reader looks there.',
                       'Write "follows: 1 | The text of the option", and put it in the same group right under that question or under its other follow-ups.', line)
            texts = [o['text'] for o in by_id[iid].get('options', [])]
            fits = [t for t in texts if t.lower() == option.lower()] or [t for t in texts if option and t.lower().startswith(option.lower())]
            if len(fits) != 1:
                refuse(f'Question {q["id"]} follows the option "{option[:60]}", and {len(fits) or "no"} options of question {iid} {"begin" if len(fits) > 1 else "begins"} with it.'.replace('no options', 'no option'),
                       'It would never show, or at the wrong pick.', 'Write the text of one option as it stands there' + (': ' + ' | '.join(texts) if texts else '. A question without options has none to follow') + '.', line)
            q['follows']['option'] = fits[0]
        by_id[q['id']] = q
    return items


def choices_of(val, iid, line, base, several=False):
    """The options of a question, the advised one first. A letter written before a text is left out: the page gives the letters."""
    out = []
    for x in (val.split('|') if isinstance(val, str) else val or []):
        text = str(x.get('text', '') if isinstance(x, dict) else x).strip()
        if not text and isinstance(val, str):
            continue
        advised = bool(ADVISED.search(text)) or (isinstance(x, dict) and (x.get('advised') is True or x.get('pick') is True))
        text = one_line(re.sub(r'^[A-Za-z]\)\s+', '', ADVISED.sub(' ', text).strip()))
        if not text:
            refuse(f'An option of question {iid} has no text.', 'An option is something the reader can choose.', 'Write a text for every option, split by " | ".', line)
        if text.lower().rstrip('.:') == 'other':
            refuse(f'Question {iid} lists "Other" as an option.', 'The page adds Other to every question with options.', 'Take it out of "options:".', line)
        blocks = blocks_of(x.get('blocks'), base, f'option "{text[:40]}" of question {iid}') if isinstance(x, dict) else []
        why = one_line(x.get('why')) if isinstance(x, dict) else ''
        out.append({'text': text, **({'advised': True} if advised else {}), **({'why': why} if why else {}), **({'blocks': blocks} if blocks else {})})
    if not out:
        return []
    if len({x['text'].lower() for x in out}) != len(out):
        refuse(f'Two options of question {iid} have the same text.', 'The answer is kept by the text of the option.', 'Give each option a text of its own.', line)
    if len(out) > 26:
        refuse(f'Question {iid} has {len(out)} options.', 'The options are lettered A to Z.', 'Offer fewer, or split the question.', line)
    picks = sum(1 for x in out if x.get('advised'))
    if several and not picks:
        refuse(f'Question {iid} marks no option as advised.', 'The reader sees what you would pick first, and your reason for it.', 'Write "[advised]" after each one you advise.', line)
    if not several and picks != 1:
        refuse(f'Question {iid} does not mark exactly one option as advised.', 'The page shows the advised option first.', 'Write "[advised]" after the one you advise. When more than one can be picked, add "several: yes".', line)
    return sorted(out, key=lambda x: not x.get('advised'))


def build(argv):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter, usage='python3 build.py DATA [--name NAME] [--out DIR] [--glossary FILE] [--new-history]')
    ap.add_argument('data')
    ap.add_argument('--name')
    ap.add_argument('--out')
    ap.add_argument('--glossary')
    ap.add_argument('--new-history', action='store_true')
    got = ap.parse_args(argv)
    opt = {k: v for k, v in (('name', got.name), ('out', got.out)) if v}
    src = Path(got.data).resolve()
    if not src.is_file():
        refuse(f'The data file is not there: {src}', 'One template and one data file make a page.', 'Give the path of the data file.')
    try:
        raw = src.read_text(encoding='utf-8')
        d = json.loads(raw) if src.suffix == '.json' else parse_text(raw, src)
    except ValueError as e:
        refuse(f'The data file cannot be read: {e}', 'A part that is read the wrong way would be missing on the page.', 'Save it as UTF-8, and when its name ends in .json, mend the JSON at that place.')
    whole_letters(d)
    if not isinstance(d, dict) or not isinstance(d.get('strings') or {}, dict) or d.get('strings') in ([], '', False, 0):
        refuse('The words of the page ("strings") are not an object of names and texts.', 'Another form would get past the check of the words that the buttons use.', 'Write "strings": {"name": "text"}, or leave it out.')
    press = press_of(d) if d.get('page') != 'questions' else None
    if got.glossary:
        d['glossary'] = json_file(got.glossary)
        whole_letters(d['glossary'])
    if d.get('page') == 'questions':
        return build_questions(d, opt, src.parent, got.new_history)
    base_words = json.loads((TEMPLATE / 'strings.json').read_text(encoding='utf-8'))
    base_words.update(d.get('strings') if isinstance(d.get('strings'), dict) else {})
    words = {k[4:].lower(): v.strip() for k, v in base_words.items() if re.match(r'^fact[A-Z]', k) and isinstance(v, str) and v.strip()}
    data = shape(d, src.parent, words)
    if press:
        data['yesStarts'] = press.pop('starts')
        if 'starts_later' in press:
            data['yesStartsLater'] = press.pop('starts_later')
        data['press'] = press
    data['stands'] = stands_of(data)
    removed_in(d, data)
    if press:
        for shown, given in zip(data['sections'], d['sections']):
            if given.get('engine'):
                shown['engine'] = True
    if press and press['gate'].startswith('final gate') and isinstance(d.get('final'), dict):
        answered = next((n for n, s in enumerate(d['sections']) if s.get('answered')), None)
        data['engine'] = [n for n, s in enumerate(d['sections']) if s.get('engine')]
        mend(data, d['final'], answered, base_words)
        del data['engine']
        data['which'] = d.get('which', [])
        for it in (it for s in data['sections'] for g in s['groups'] for it in g['items']):
            it['h'] = item_hash(it)
    elif press:
        tidy_engine(data)
    ids = glossary_of(d.get('glossary'))
    name = data['key'] = name_of(d, opt, data['title'])
    out = Path(opt.get('out') or 'out').resolve() / name
    out.mkdir(parents=True, exist_ok=True)
    hist = with_history(data, out / 'history.json')

    strings = {**json.loads((TEMPLATE / 'strings.json').read_text(encoding='utf-8')), **sent_words()}
    data['strings'] = words_of(strings, data['strings'], 'strings.json')
    said = json.dumps(data, ensure_ascii=False)
    ids = {k: v for k, v in ids.items() if k in said}
    if ids:
        data['glossary'] = {'contract': CONTRACT, 'ids': ids}
    page = page_of(data, 'shell.html', ('system.css', 'page.css', 'tips.css'), ('tips.js', 'times.js', 'send.js', 'store.js', 'page.js'))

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
    waits = open_ones(data, data['stands']) if press and not press['gate'].startswith('final gate') else []
    if waits:
        print(f'note: the page of a gate holds no open question, and this one has {len(waits)}: {"; ".join(waits)}. The page takes no answer to them and says so. {ASK_FIRST}')
    print(f'page: {out / "index.html"}')
    if press:
        print('publish it with the capabilities {"db": {}, "comments": {}}: without them no mark is stored and Approve and Reject cannot send')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(build(sys.argv[1:]))
    except Refusal as e:
        print(e, file=sys.stderr)
        sys.exit(1)
