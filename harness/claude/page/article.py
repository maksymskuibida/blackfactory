#!/usr/bin/env python3
"""Puts the kit into an article, a page that a session writes itself in free HTML to show a design, and checks it against the data of its gate.

usage: python3 article.py ARTICLE.html [GATE.json] --name NAME [--out DIR] [--glossary FILE] [--report FILE] [--added] [--draft]

  ARTICLE  the page as it was written, a whole document or only what stands in its body, with a <title>
  GATE     the data file that `bf gate open` names. The exact words of promises, questions and entries come from it.
           Without it the kit keeps read marks and notes, and no words can be opened
  NAME     the folder of the page under DIR. The browser keeps its copy of the marks under it, so keep it in the next version
  DIR      where the page folders live (default: a folder named out in the current folder)
  FILE     what `bf glossary --json` printed: the tooltips of ids that the data file of the gate does not hold

  --report FILE  what a reader who wrote neither the page nor the records found, as plain text. It stands on the page at data-kit="report"
  --added  the article of an approved design or look, with something new that changes no promise. GATE is the data file that the yes was about. The page has no
           buttons and says under its first heading when it was approved and in which version this came. Its marks are against the article of that yes
  --draft  only a local look at a page that is not finished: it writes preview.html alone and prints what is still missing

Writes DIR/NAME/index.html, the file to publish, and DIR/NAME/preview.html, the same page for a local look. The article stays as it is.
With GATE it also writes DIR/NAME/manifest.json: what was checked. It names the gate, the hash of the data file it was built from (the
page_data_hash of the engine), the hash of index.html, and for each point its id, its hash, its words and the ids that it is tied to.
`bf page set gate-NAME URL --built DIR/NAME` hands that to the engine, and the article is then the page of the gate.
The data file also names the last versions that the reader was shown, each with its manifest. Then every new and gone word has the colour of the version with which it
came or went, a legend switches the marks of each, and a point says in which versions it changed. data-version="2" on a decision names the version in which it came.
The engine keeps the manifest of the article that a yes was given on, and names it in the data file of the next round. Then each point that differs from it
is marked: its new and gone words where it kept its shape, else what it said before in a fold, a new point as new, and a point that is gone by its name near
the top. A point that stands as it was then counts as seen. Edits of promises that the judge called a fix change no point: one line gives their number.
What the article marks by hand with <ins>, <del> or data-was stays, and only what these marks do not tell is added. A mark that stood on the article
of the yes already is not shown.
Publish it with the capability {"db": {}}. Without it the marks and notes stay in one browser. A page on which questions are answered needs
{"db": {}, "comments": {}}: the second lets Done send.

The marks that an article may carry, all of them or none, stand in the head of template/kit.js, with the names to restyle.
The kit has no layout. It sends two things, each only from a page that asks for it: the answers to questions of the data file with data-kit="answer", as
template/answers.js does it on a question page, and Approve or Reject with data-kit="gate". The sentence of these two names the round, the content of the
data file and this built page, so the engine takes it only while this very page is the one that `bf page set --built` recorded last. A draft has no buttons.
That guards against an old article, and one that was edited and built again, and no more: whoever writes the code of a page can send any message from it.

A refusal says what is wrong, why it matters and how to fix it. Nothing is written after a refusal. Refused are:
  - an id of a point that cannot name a stored mark or is used twice, a point inside a point, and a point that is not closed
  - a promise, a question or an entry that the data file does not hold, and a place for something that the kit does not have
  - with a data file: a promise or a question of it that no point is tied to, and an entry that a yes would close and that the page does not show.
    data-kit="everything" shows every entry, and the page of a design has to have it: all of the data file, word for word, in a closed fold. A promise and a question need a point of their own choice, by data-promise, data-question or data-item
  - with a data file: a promise that is gone since the last yes, when no point has its entry of the open list (data-item="chg-P-1" on an empty element). A yes lets go only
    what the page said is gone, with the words that it had
  - for a final gate, where the fold data-kit="promises" stands for a point of each promise and nothing asks for data-kit="everything": edits of promises
    without data-kit="edits", the one fold that shows all of them, that place without the link to the article of the design or the word that there is none, an entry that a yes
    would close and that the page does not show, no data-kit="cautions" in the open while the top of the engine's own page says something or a promise did not pass, no data-kit="checks" while a check did not hold, did not run or was asked for and not made, and a data file that an engine up to 0.1.6 wrote (final.py)
  - a link inside the page that leads nowhere, and anything that the page would load from outside itself. A picture file beside the article goes into the page by itself
    (pictures.py). Refused is one outside its folder, one that is no picture, one of more than 2 MB and more than 8 MB together
  - the exact words of a promise typed anywhere, a quotation under data-promise, and anything inside an element with data-item: they would stay when the promise changes
  - what looks like an answer to a gate: its sentence, the content that the sentence names, or a button or a link that says
    Approve or Reject and no more, or goes on with the gate, the plan, a round or the gate's own name. "Approve leave" and an option "Reject the second booking" are free.
    Words that a style writes (content: "...") are read too
  - a script that sends. On a page that answers questions, all that can run beside Done or carry off what is typed: a script, a handler, a javascript: address, a page
    inside the page, a form. What Done sends is then the reader's own
  - a place for answers with no question, with more than one, or with one of another kind, a second place for one question, and answers with no Done
  - a question that names a gate, or an option that says what the buttons of a gate say
  - the two buttons at more than one place, without the data file, and beside anything that runs in the page itself
  - beside the two buttons: a place for an answer, an open question of the data file, and a contradiction in a record that nobody decided. An answered one is shown with its answer, and one that an engine up to v0.1.5 put before the open list with the proposal that a yes takes
  - data-unread-only with another word than "off", and data-version with a number that is no version after the first
  - a report with no place, a place with no report, and a report that holds the answer to a gate
An example to try, data-kit="example" data-file="try.html" title="...", is a page of its own from a file beside the article. The kit shows it in a frame with
sandbox="allow-scripts" alone and under a policy that loads nothing, so its scripts run and reach nothing of the page. In such a file is refused what is
refused in an article (loads, the answer to a gate, a script that sends, the exact words of a promise), and also a form, a page inside it, a link that leads
out of it, a script that posts messages, and a button with the words of the kit beside answers.
This reads the text of the article. What a script of the article puts together or loads while the page is open is not seen. It sees that a promise is
named, not that the sentence beside it is true, so it prints the points that carry the most promises and the sentences that nearly say a promise: read those again, and have the page read.
What a style or the attribute hidden hides is taken as shown.
"""
import argparse
import difflib
import hashlib
import json
import os
import re
import sys
from datetime import datetime, timezone
from html import unescape
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from build import ASK_FIRST, GATE, ID, LATER, OPEN_LIST, SENTENCE, SKELETON, TEMPLATE, Refusal, gate_named, glossary_of, json_file, name_of, one_line, open_ones, press_of, refuse, removed_in, shape, stands_of, whole_letters  # noqa: E402
import final  # noqa: E402
import pictures  # noqa: E402
from own_final import FIX  # noqa: E402
from ids import VOID, before_end, listed, look, used, with_block  # noqa: E402

# What an open tag of these ends, as a browser does it when the closing tag is left out, and the tags it cannot reach out of.
ENDS = {'li': ({'li'}, {'ul', 'ol', 'menu'}), 'dt': ({'dt', 'dd'}, {'dl'}), 'dd': ({'dt', 'dd'}, {'dl'}), 'tr': ({'tr'}, {'table'}), 'td': ({'td', 'th'}, {'tr', 'table'}),
        'th': ({'td', 'th'}, {'tr', 'table'}), 'option': ({'option'}, {'select'}), 'tbody': ({'thead', 'tbody'}, {'table'}), 'tfoot': ({'tbody'}, {'table'})}
MAY_STAY_OPEN = {'p', 'li', 'dt', 'dd', 'tr', 'td', 'th', 'option', 'thead', 'tbody', 'tfoot', 'html', 'head', 'body'}
# Between the words of two of these stands a space, also when the markup has none. template/kit.js holds the same list.
BLOCK_TAGS = {'address', 'article', 'aside', 'blockquote', 'br', 'caption', 'dd', 'details', 'dialog', 'div', 'dl', 'dt', 'figcaption', 'figure', 'footer', 'form', 'h1', 'h2',
              'h3', 'h4', 'h5', 'h6', 'header', 'hr', 'li', 'main', 'nav', 'ol', 'option', 'p', 'pre', 'section', 'summary', 'table', 'tbody', 'td', 'text', 'tfoot', 'th',
              'thead', 'tr', 'ul'}
ENDS_P = BLOCK_TAGS - {'br', 'caption', 'option', 'summary', 'tbody', 'td', 'text', 'tfoot', 'th', 'thead', 'tr', 'figcaption', 'li', 'dt', 'dd'}
UNSEEN = {'script', 'style', 'template', 'noscript'}
# The marks that tie a point to what the data file holds.
TIES = ('data-promise', 'data-question', 'data-item')
# The words of template/strings.json that the kit shows with an entry of the data file.
LABELS = ('quote', 'problem', 'options', 'proposed', 'state', 'undo', 'beside')
# Words from which on a sentence of a promise is taken as copied, and promises from which on a point is named as crowded.
COPIED, CROWDED = 5, 4
# The attributes whose words a reader meets.
SAID_IN = ('data-title', 'data-part', 'title', 'alt', 'aria-label', 'aria-description', 'placeholder', 'value', 'label')
# Words from which on a quotation under data-promise is refused, and how much of a sentence is that of a promise when it is named as a near copy.
QUOTED, NEAR = 3, 0.7
# The part of the data file that names the manifest of the article approved last, and how much of a title a list takes. template/kit.js cuts in the same way.
APPROVED, TITLE = 'approved_page', 70
# The part that names the versions which the reader was shown before this one.
VERSIONS = 'versions_before'
# What an article that was built with --added has in the field `checked` of its manifest. The engine knows it too.
ADDED = 'added/1'
# What stands in a point and is none of its words when two versions are compared, but for what is struck out. template/kit.js leaves out the same.
NO_WORDS = {'textarea', 'input', 'select', 'del'}
# What holds the words of a table: what stands in one of these belongs to no text beside it.
IN_TABLE = {'table', 'td', 'th'}
# How deep elements may stand in each other. A browser flattens what is deeper than about 500.
DEEP = 400
# What a page loads by itself, by the tag and the attribute that names it.
LOADS = {'script': ('src',), 'link': ('href',), 'img': ('src',), 'source': ('src',), 'video': ('src', 'poster'), 'audio': ('src',), 'track': ('src',), 'iframe': ('src',),
         'embed': ('src',), 'object': ('data',), 'input': ('src',), 'frame': ('src',)}
# The attributes that take a style, those of a drawing among them.
STYLED = {'style', 'fill', 'stroke', 'filter', 'mask', 'clip-path', 'cursor', 'marker', 'marker-start', 'marker-mid', 'marker-end'}
CSS_LOADS = re.compile(r'(?:url|src)\(\s*(?:"([^"]*)|\'([^\']*)|([^"\')]*))|@import\s*["\']([^"\']*)', re.I)
# What data-kit can name.
SLOTS = ('bar', 'progress', 'next', 'unread', 'changes', 'parts', 'back', 'undo', 'saved', 'news', 'key', 'everything', 'decisions', 'state', 'read', 'note', 'answer', 'done', 'gate', 'report', 'example', *final.PLACES)
KIT_WORDS = 'kit-words'
# What stands before the page of an example, with template/example.js: the policy lets its scripts and styles run and loads nothing. The frame takes everything
# else from it (template/kit.js).
EXAMPLE_HEAD = ('<!doctype html><meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\'; '
                'style-src \'unsafe-inline\'; img-src data: blob:; font-src data:; media-src data: blob:; form-action \'none\'">')
# The form of the manifest, which the engine knows too.
CONTRACT = 'article/1'
# The words of template/questions.json that an article shows where questions are answered, and what Done sends. The second are nobody's to change.
ASKED = re.compile(r'(?:save|sent|why|copied)|(?:saved|saving|options|advised|other|note|answer|noteLabel|changed|wasAsked|wasAnswered|done|copy|sending|started|copyFailed|handTitle)$')
SENDS = re.compile(r'send[A-Z]')
# The words of template/strings.json that the two buttons use. They are nobody's to change, because a button has to say what it sends.
PRESSES = re.compile(r'press[A-Z_]')
# What stands for the page in the sentences while its hash is taken. The engine takes the hash in the same way.
NO_PAGE = '0' * 8
# Every place where a browser could see a tag begin, whatever stands around it, and the attributes behind it.
OPENS = re.compile(r'<([a-zA-Z][^\t\n\f\r />]*)')
ATTRIBUTE = re.compile(r'[\t\n\f\r /]*([^\t\n\f\r />][^\t\n\f\r />=]*)(?:[\t\n\f\r ]*=[\t\n\f\r ]*(?:"([^"]*)"|\'([^\']*)\'|([^\t\n\f\r >]*)))?')
RUNS = {'iframe', 'frame', 'frameset', 'object', 'embed', 'applet', 'portal', 'fencedframe', 'form', 'base'}
CARRIES_OFF = {'action', 'formaction', 'ping', 'srcdoc'}
SENDING = re.compile(r'sendToClaude', re.I)
POSTING = re.compile(r'postMessage')
KEEPING = re.compile(r'\b(localStorage|sessionStorage|indexedDB|document\.cookie)\b')
# The elements whose name or id a browser puts in the place of what `document` has under it, and what the scripts of the kit use of that.
NAMED_ON_PAGE = {'img', 'form', 'embed', 'object', 'iframe'}
PAGE_HAS = {'currentScript', 'querySelector', 'querySelectorAll', 'getElementById', 'createElement', 'createTextNode', 'createTreeWalker', 'createDocumentFragment', 'body',
            'documentElement', 'activeElement', 'dispatchEvent', 'addEventListener', 'execCommand', 'readyState'}
# What keeps a script inside it from running as one of the page, and the words by which the script of the kit is known.
KEEPS_ASIDE = {'style', 'textarea', 'title', 'template', 'noscript', 'svg', 'math', 'select', 'iframe', 'xmp', 'noembed', 'noframes'}
KIT_STARTS = '/* The kit of an article'
# What the controls of an answer cannot stand in: a press on them would be one on this too, or they would not be shown.
NO_CONTROL_IN = {'a', 'button', 'label', 'summary', 'select', 'textarea', 'option', 'svg', 'math', 'title', 'audio', 'video', 'canvas'}
ANSWER = re.compile(r'\bI\s+(?:approve|reject)\s+the\s+\S+\s+gate\b', re.I)
# The words of the gate's own buttons, alone or about the gate: "Approve", "Reject the plan of shop". "Approve leave" is something of the project.
OF_GATE = r'(?:(?:design|look|final)\s+gate|gate|plan|round\s+[0-9]+)\b'
FILL = r'(?:(?:the|this|that|my|your|our|whole|of|for|to)\s+)*'
ANSWER_BUTTON = re.compile(r'\W*(?:(?:approve|reject)(?:[\s,]+(?:the|this|that|it|all|my|design|look|final|gate|plan|page|promises|everything|and|send|build|later))*|send\s+(?:the|my)\s+(?:approval|rejection))\W*', re.I)
ABOUT_GATE = re.compile(r'\W*(?:(?:yes|i)\b\W*)?(?:approve|reject|send\s+(?:the|my)\s+(?:approval|rejection))\s+' + FILL + OF_GATE, re.I)


class Node:
    def __init__(self, tag, attrs, line):
        self.tag, self.attrs, self.line, self.kids, self.closed, self.example, self.written, self.hidden = tag, attrs, line, [], True, None, None, False

    def get(self, name):
        return self.attrs.get(name)

    def all(self):
        """Everything inside, in the order of the page."""
        left = [k for k in reversed(self.kids) if isinstance(k, Node)]
        while left:
            n = left.pop()
            yield n
            left += [k for k in reversed(n.kids) if isinstance(k, Node)]

    def seen(self):
        """What a reader can meet: nothing of what a browser keeps aside, and nothing that is struck out."""
        left = [k for k in reversed(self.kids) if isinstance(k, Node)]
        while left:
            n = left.pop()
            if n.tag not in UNSEEN | {'del', 'title'}:
                yield n
                left += [k for k in reversed(n.kids) if isinstance(k, Node)]


class Tree(HTMLParser):
    """The elements of a page, near enough to what a browser makes of it to say what stands in what."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.top = Node('', {}, 0)
        self.open, self.first_style, self.pictures = [self.top], None, []

    def end(self, tags, within):
        for i in range(len(self.open) - 1, 0, -1):
            if self.open[i].tag in tags:
                del self.open[i:]
                return
            if self.open[i].tag in within:
                return

    def add(self, tag, attrs):
        if tag in ('style', 'link', 'script') and self.first_style is None and not any(n.tag in ('template', 'noscript', 'svg') for n in self.open):
            self.first_style = self.getpos()
        if tag in ENDS_P:
            self.end({'p'}, {'button', 'td', 'th', 'table', 'svg'})
        if tag in ENDS:
            self.end(*ENDS[tag])
        n = Node(tag, {k: v or '' for k, v in reversed(attrs)}, self.getpos()[0])
        if len(self.open) > DEEP:
            refuse(f'More than {DEEP} elements stand inside one another.', 'A browser takes such a page apart in its own way, so the points would hold other words than here.', 'Close the elements that are still open, or nest them less.', n.line)
        self.open[-1].kids.append(n)
        if tag in pictures.NAMES:
            self.pictures.append((tag, self.getpos(), len(self.get_starttag_text())))
        return n

    def handle_starttag(self, tag, attrs):
        n = self.add(tag, attrs)
        if tag not in VOID:
            self.open.append(n)

    def handle_startendtag(self, tag, attrs):
        # outside a drawing a browser takes <div/> as <div>
        if tag in VOID or any(n.tag in ('svg', 'math') for n in self.open) or tag in ('svg', 'math'):
            self.add(tag, attrs)
        else:
            self.handle_starttag(tag, attrs)

    def handle_endtag(self, tag):
        for i in range(len(self.open) - 1, 0, -1):
            if self.open[i].tag == tag:
                for n in self.open[i + 1:]:
                    n.closed = n.tag in MAY_STAY_OPEN
                del self.open[i:]
                return

    def handle_data(self, data):
        self.open[-1].kids.append(data)


def tree_of_page(page):
    t = Tree()
    try:
        t.feed(page)
        t.close()
    except (AssertionError, ValueError, RecursionError) as e:
        refuse(f'The article cannot be read as HTML: {e}', 'Nobody could tell which words belong to which point.', 'Mend the markup near the line that a browser or an editor names.', t.getpos()[0])
    for n in t.open[1:]:
        n.closed = n.tag in MAY_STAY_OPEN
    return t


def text_of(node, skip=(), live=True):
    """The words of an element as the reader gets them now: what is struck out with <del> is no longer said. Without `live` what a script fills is left out."""
    out = []

    def walk(n):
        for k in n.kids:
            if isinstance(k, str):
                out.append(k)
            elif k.tag not in UNSEEN and k.tag not in skip and (live or k.get('data-live') is None):
                gap = k.tag in BLOCK_TAGS
                out.append(' ' if gap else '')
                walk(k)
                out.append(' ' if gap else '')

    walk(node)
    return ' '.join(''.join(out).split())


def drawn(node):
    """What of an element is seen and is no word: pictures and drawings, by what they are made of."""
    out = []
    for n in [node, *node.all()]:
        if n.example is not None:
            out.append(['example', n.example])
        if n.written is not None:
            out.append([n.get('data-kit'), n.written])
    for n in node.all():
        if n.tag in ('img', 'source', 'video', 'audio'):
            out.append([n.tag, n.get('src') or n.get('srcset') or '', n.get('alt') or ''])
        elif n.tag == 'iframe':
            out.append([n.tag, n.get('srcdoc') or n.get('src') or ''])
        elif n.tag == 'svg':
            out.append([[x.tag, sorted((k, v) for k, v in x.attrs.items() if k not in ('class', 'id', 'style'))] for x in [n, *n.all()]])
    return out


def ties_of(node):
    """The ids of the data file that an element or something in it is tied to, by the mark that says so."""
    return {a: list(dict.fromkeys(i for n in [node, *node.all()] for i in (n.get(a) or '').split())) for a in TIES}


def hash_of(o):
    return hashlib.sha256(json.dumps(o, ensure_ascii=False, sort_keys=True, separators=(',', ':')).encode('utf-8')).hexdigest()[:12]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def compared(n):
    """The words of a point as template/kit.js compares them."""
    return text_of(n, NO_WORDS, live=False)


def cells_of(node):
    """Which words of a point stand in a table, as `3-5 9-12`: places among the words of `compared`, the first is 0. template/kit.js writes the same of what it reads."""
    spans, at = [], 0

    def walk(n, inside):
        nonlocal at
        words = []

        def flush():
            nonlocal at
            count = len(''.join(words).split())
            if inside and count:
                spans.append([at, at + count - 1])
            at += count
            words.clear()

        def read(n):
            for k in n.kids:
                if isinstance(k, str):
                    words.append(k)
                elif k.tag not in UNSEEN and k.tag not in NO_WORDS and k.get('data-live') is None:
                    if k.tag in BLOCK_TAGS:
                        flush()
                        walk(k, inside or k.tag in IN_TABLE)
                    else:
                        read(k)
        read(n)
        flush()

    walk(node, node.tag == 'table')
    out = []
    for a, b in spans:
        if out and out[-1][1] + 1 == a:
            out[-1][1] = b
        else:
            out.append([a, b])
    return ' '.join(f'{a}-{b}' for a, b in out)


def marks_of(n):
    """The marks of a change that a point carries by hand, each with its words."""
    out = []
    for x in [n, *n.all()]:
        out += [[x.tag, compared(x)]] if x.tag in ('ins', 'del') else []
        out += [['del', one_line(x.get('data-was'))], ['ins', compared(x)]] if x.get('data-was') is not None else []
    return out


def title_of(n):
    """The name of a point in a list: the one that it gives itself, else its first heading, else its first words."""
    head = next((x for x in n.all() if re.fullmatch('h[1-6]', x.tag)), None)
    name = n.get('data-title') or (head and compared(head)) or compared(n)
    return name if len(name) <= TITLE else re.sub(r'\s+\S*$', '', name[:TITLE - 3]) + '...'


def points_of(tree, items):
    """Each point of the article by its id. Its hash moves when its words move, or a picture in it, or anything of an entry it is tied to."""
    out, marked = {}, [n for n in tree.top.seen() if n.get('data-point') is not None]
    drawings = {id(x) for n in tree.top.seen() if n.tag == 'svg' for x in n.all()}
    for n in marked:
        pid = n.get('data-point').strip()
        if not ID.match(pid) or pid != n.get('data-point'):
            refuse(f'The id "{n.get("data-point")}" of a point cannot name a stored mark.', 'A mark is stored under the id of its point, and a stored name may hold letters, digits and _ - . ~ : @ + only, at most 80.',
                   'Give the point an id that says what it is about, such as data-point="reminders".', n.line)
        if n.tag == 'svg' or id(n) in drawings:
            refuse(f'The point "{pid}" is a drawing or a part of one.', 'A read mark, a note and the sign of a change cannot stand inside a drawing.', 'Put the drawing inside an element, such as <figure>, and make that the point.', n.line)
        if pid in out:
            refuse(f'The id "{pid}" stands on two points, in line {out[pid]["line"]} and line {n.line}.', 'They would share one read mark and one note.', 'Give one of them an id of its own.')
        inner = next((x for x in n.seen() if x.get('data-point') is not None), None)
        if inner:
            refuse(f'The point "{inner.get("data-point")}" stands inside the point "{pid}".', 'A reader who marks the outer one as read would hide the inner one unread.',
                   'Put them beside each other. For a group of points use data-part.', inner.line)
        if n.tag in VOID or not n.closed:
            refuse(f'The point "{pid}" is not closed.', 'Nobody can tell which words belong to it, so every later change would bring it back as unread.', f'Write </{n.tag}> where it ends.', n.line)
        ties = ties_of(n)
        ids = sorted({i for l in ties.values() for i in l})
        out[pid] = {'line': n.line, 'title': title_of(n), 'text': compared(n), 'cells': cells_of(n), 'drawn': hash_of(drawn(n)), 'marks': marks_of(n), 'ids': ids, 'ties': ties, 'shown': counted(n),
                    'h': hash_of({'text': text_of(n, {'del'}), 'drawn': drawn(n), 'ties': [[i, items[i]['h'] if i in items else ''] for i in ids]})}
    return out


def decided_in(tree, items):
    """Each decision that names its version, as [hash, words]. The hash moves when its words move, its version, a picture in it, or anything of an entry it is tied to."""
    out = []
    for n in (n for n in tree.top.seen() if n.get('data-version') is not None):
        ids = sorted({i for l in ties_of(n).values() for i in l})
        out.append([hash_of({'v': n.get('data-version'), 'text': compared(n), 'drawn': drawn(n), 'ties': [[i, items[i]['h'] if i in items else ''] for i in ids]}), compared(n)])
    return out


def says_answer(gate):
    """Whether the words of a control could be those of the gate's buttons. `gate` is its name as they send it: "design gate plan of shop, round 1"."""
    m = re.fullmatch(r'\S+ gate (.+) of (.+), round [0-9]+', gate or '')
    names = '|'.join(re.escape(x) for x in (m.groups() if m else ()))
    own = re.compile(r'\W*(?:approve|reject)\s+' + FILL + rf'(?:{names})\s*(?:$|[^\w\s-]|(?:of|gate|round)\b)', re.I) if names else None

    def says(text):
        text = one_line(text)
        return bool(ANSWER_BUTTON.fullmatch(text) or ABOUT_GATE.match(text) or (own and own.match(text)) or (gate and gate.lower() in text.lower() and re.search(r'approv|reject', text, re.I)))
    return says


def is_control(n):
    return n.tag in ('button', 'a') or n.get('role') in ('button', 'link', 'menuitem') or (n.tag == 'input' and n.get('type') in ('button', 'submit', 'image', 'reset'))


def answers_no_gate(tree, page, words, press):
    """An article cannot answer a gate: the two buttons stand on the gate's own page, and what they send is known by its words."""
    why = 'An approval counts only from the buttons on the page of the gate, and one from here would be a yes to a page that the reader does not see.'
    fix = 'Take it out, and link the page of the gate instead.'
    flat, content, says = ' '.join(unescape(page).split()), press and press['content'], says_answer(press and press['gate'])
    if ANSWER.search(flat):
        refuse(f'The article holds the sentence that answers a gate: "{ANSWER.search(flat).group(0)} ..."', why, fix)
    if content and re.search(rf'(?<![0-9A-Za-z]){re.escape(content)}(?![0-9A-Za-z])', flat):
        refuse(f'The article holds the content {content}, which only the answer to the gate names.', why, fix)
    for n in tree.top.all():
        said = is_control(n) and next((s for s in (text_of(n), n.get('value'), n.get('aria-label'), n.get('title')) if s and says(s)), '')
        if said:
            refuse(f'A control of the article says "{one_line(said)[:60]}".', why, fix, n.line)
    for n in tree.top.all():
        for style in [n.get('style') or ''] + [k for k in n.kids if n.tag == 'style' and isinstance(k, str)]:
            said = next((s for s in css_says(style) if says(s) or ANSWER.search(one_line(s))), '')
            if said:
                refuse(f'A style of the article writes "{one_line(said)[:60]}" on the page.', why, fix, n.line)
    said = next((v for v in words.values() if says(v)), '')
    if said:
        refuse(f'A word of the kit is set to "{said[:60]}".', why, 'Give that control another word.')


def frames(tree):
    """The page and every page that stands inside it as text (srcdoc)."""
    yield tree
    for n in tree.top.all():
        if n.tag == 'iframe' and n.get('srcdoc'):
            yield from frames(tree_of_page(n.get('srcdoc')))


def css_plain(css):
    """A style without its comments, and with every escape such as \\75 as the letter that it stands for."""
    css = re.sub(r'/\*.*?\*/', '', css, flags=re.S)
    return re.sub(r'\\([0-9a-fA-F]{1,6})\s?|\\(.)', lambda m: m.group(2) or (chr(int(m.group(1), 16)) if 0 < int(m.group(1), 16) < 0xD800 else ' '), css)


def css_says(css):
    """The words that a style writes on the page, one text for each `content`."""
    return [''.join(a or b for a, b in re.findall(r'"([^"]*)"|\'([^\']*)\'', m)) for m in re.findall(r'\bcontent\s*:((?:"[^"]*"|\'[^\']*\'|[^;}"\'])*)', css_plain(css), re.I)]


def css_loads(css):
    """The addresses that a style names, also behind an escape such as \\75rl."""
    css = re.sub(r'@namespace\b[^;]*;', '', css_plain(css), flags=re.I)
    found = [next((x for x in m if x), '') for m in CSS_LOADS.findall(css)]
    # the pictures of image-set("a.png" 1x, "b.png" 2x), without the kinds in type("image/png")
    for m in re.finditer(r'image-set\(', css, re.I):
        deep, end = 1, m.end()
        while deep and end < len(css):
            deep += {'(': 1, ')': -1}.get(css[end], 0)
            end += 1
        found += re.findall(r'["\']([^"\']*)["\']', re.sub(r'type\([^)]*\)', '', css[m.end():end], flags=re.I))
    return found


def pictures_of(srcset):
    """The addresses of a srcset, read as a browser reads it: an address ends at a blank, and what follows it at a comma."""
    out, left = [], srcset
    while left := left.lstrip(', \t\r\n\f'):
        url = re.match(r'\S+', left).group(0)
        left = left[len(url):]
        if not url.endswith(','):
            left = left.partition(',')[2]
        out.append(url.rstrip(','))
    return out


def loads_nothing(tree):
    """A page carries all that it shows: what it loads from elsewhere can change or be missing, and tells others that it was opened."""
    fix = 'Put it into the page itself: a style or a script as text, and a picture as <img src="shot.png"> with the file beside the article, which this tool puts in.'
    drawings = {id(x) for n in tree.top.all() if n.tag == 'svg' for x in n.all()}
    for n in tree.top.all():
        found = [n.get(a) for a in LOADS.get(n.tag, ()) + ('background',)] + [u for a in ('srcset', 'imagesrcset') for u in pictures_of(n.get(a) or '')]
        if n.tag == 'link' and not set((n.get('rel') or '').lower().split()) & {'stylesheet', 'icon', 'apple-touch-icon', 'mask-icon', 'preload', 'preconnect', 'modulepreload', 'prefetch', 'dns-prefetch', 'manifest'}:
            found = []
        if id(n) in drawings and n.tag != 'a':
            found += [n.get('href'), n.get('xlink:href')]
        found += css_loads(''.join(k for k in n.kids if isinstance(k, str))) if n.tag == 'style' else []
        found += [u for a, v in n.attrs.items() if a in STYLED for u in css_loads(v)]
        away = next((v.strip() for v in found if v and v.strip() and not re.match(r'(?:data:|#|about:blank$)', v.strip(), re.I)), '')
        if away or n.tag == 'base' or (n.tag == 'meta' and (n.get('http-equiv') or '').lower() == 'refresh'):
            refuse(f'The page loads something that it does not carry: {away[:80] or "<" + n.tag + ">"}', 'It could change after you checked it, or be missing for the reader.', fix, n.line)


def tags_in(page):
    """Every place where a tag could begin, inside comments, texts and attributes too, so it does not matter how a browser reads what stands
    around it: the name of the tag, its attributes, where it begins and where it ends."""
    for m in OPENS.finditer(page):
        at, attrs = m.end(), {}
        while (a := ATTRIBUTE.match(page, at)) and a.end() > at:
            attrs.setdefault(a.group(1).lower(), unescape(next((x for x in a.groups()[1:] if x is not None), '')))
            # a quotation with no end takes all that follows
            at = len(page) if (a.group(4) or '')[:1] in ('"', "'") and a.group(4) else a.end()
        yield m.group(1).lower(), attrs, m.start(), at


def bare(v):
    """An address without the blanks and control characters that a browser leaves out of it."""
    return re.sub(r'[\x00-\x20]', '', v)


def runs(tag, attrs):
    """Whether a tag is a script that a browser runs, and not only data."""
    return tag.rpartition(':')[2] == 'script' and not re.fullmatch(r'application/(?:ld\+)?json', attrs.get('type', '').strip(), re.I)


def no_name_hides(page):
    """Refuses a name that hides a part of the page's own from every script: the kit would not start, and the build would say that all is well."""
    for tag, attrs, start, _ in tags_in(page):
        hides = next((attrs[k] for k in ('name', 'id') if tag in NAMED_ON_PAGE and attrs.get(k) in PAGE_HAS), '')
        if hides:
            refuse(f'<{tag}> has the name "{hides}".', 'A browser would give it to scripts in place of what the page itself has under that name, and the kit would not start.', 'Give it another name.', page.count('\n', 0, start) + 1)


def kit_stands(page):
    """Refuses a built page in which the kit's two scripts do not stand as scripts of their own, because something above them is left open."""
    left, found = [(tree_of_page(page).top, '')], []
    while left:
        n, inside = left.pop()
        if n.tag == 'script' and (n.get('id') == 'kit-data' or KIT_STARTS in ''.join(k for k in n.kids if isinstance(k, str))):
            found.append(inside)
        inside = inside or (n.tag if n.tag in KEEPS_ASIDE else '')
        left += [(k, inside) for k in n.kids if isinstance(k, Node)]
    if len(found) != 2 or any(found):
        what = next((f'<{x}>' for x in found if x), 'a comment, a quotation or an element')
        refuse(f'The kit would not start, because {what} above the end of the article is left open.', 'It would swallow the scripts of the kit, which go in at the end.', 'Close it.')


def nothing_sends(page):
    """No script of the article sends to Claude: only Done of the kit does, with the reader's own answers. The word in a sentence is no script."""
    last = page.lower().rfind('</script')
    for tag, attrs, start, end in tags_in(page):
        if tag.rpartition(':')[2] == 'script' and any(bare(attrs.get(k, '')).lower().startswith('data:') for k in ('src', 'href', 'xlink:href')):
            refuse('A script of the article stands in an address, data:.', 'Nobody who reads the article could tell what it does, and it could send to Claude.', 'Write the script into the page as text.', page.count('\n', 0, start) + 1)
        said = [v for k, v in attrs.items() if k == 'srcdoc' or re.match(r'on[a-z]', k)] + [unquote(v) for v in map(bare, attrs.values()) if 'javascript:' in v.lower()]
        # a browser can read on behind the first </script, so all up to the last one is taken for the script
        said += [page[end:last if last > end else None]] if runs(tag, attrs) else []
        if not any(SENDING.search(t) for t in said):
            continue
        refuse('The article holds a script that sends to Claude.', 'What a page sends counts as the words of the reader, and nobody could tell what this script puts there.',
               'Take it out. For questions put data-kit="answer" where each stands and data-kit="done" or the bar on the page.')


def nothing_runs(page, does='answers questions', out='take every data-kit="answer" out and ask the questions on a question page'):
    """Refuses, on a page that sends for the reader, all that could press or fill in for the reader, change what is sent, or carry it off."""
    def no(what, at):
        refuse(f'The article {does} and holds {what}.', 'What it sends counts as the words of the reader, so nothing else on that page may run, press for them or take what they typed.',
               f'Take it out, or {out}.', page.count('\n', 0, at) + 1)
    for tag, attrs, start, _ in tags_in(page):
        if runs(tag, attrs):
            no('a script', start)
        if tag in RUNS:
            no(f'<{tag}>', start)
        for k, v in attrs.items():
            if re.match(r'on[a-z]', k):
                no(f'a handler, {k}', start)
            if k in ('id', 'name', 'for') and v.startswith('bf-'):
                no(f'the name "{v[:40]}", which could be one of a control of the kit', start)
            if k in CARRIES_OFF:
                no(f'the attribute {k}', start)
            if k not in SAID_IN and not k.startswith('data-') and 'javascript:' in bare(v).lower():
                no('a javascript: address', start)


def examples_of(tree, folder):
    """The pages to try that stand in the article, by the name of their file. Each comes from a file beside it and is checked by example_is_safe."""
    found, left = {}, [(tree.top, None)]
    while left:
        n, inside = left.pop()
        inside = n if n.tag in NO_CONTROL_IN | VOID else inside
        if n.get('data-kit') == 'example':
            name = n.get('data-file') or ''
            if inside:
                refuse(f'data-kit="example" stands on or in <{inside.tag}>.', 'A press in the example would press that too, or it would not be shown.', 'Put it on an empty element of its own, such as <div>.', n.line)
            if text_of(n) or any(n.all()):
                refuse(f'The element with data-kit="example" holds something already: "{text_of(n)[:60]}"', 'It would look like a part of the example.', 'Leave that element empty, and put your own words beside it.', n.line)
            mark = next((a for a in ('data-point',) + TIES if n.get(a) is not None), '')
            if mark:
                refuse(f'data-kit="example" and {mark} stand on one element.', 'The kit puts its own controls or words into that element, and they would mix with the example.', f'Put the example on an empty element inside the one with {mark}.' if mark == 'data-point' else 'Give each an element of its own.', n.line)
            if not (n.get('title') or '').strip():
                refuse('An example has no title.', 'Who cannot see the frame hears only its title.', 'Add title="..." and say what can be tried there.', n.line)
            src = (folder / name).resolve()
            if not name or not src.is_file() or folder not in src.parents:
                refuse(f'The file of an example is not there: "{name[:80]}"', 'The example is a page of its own, and its file goes into the article.', 'Write data-file="try.html" and put that file into the folder of the article.', n.line)
            if name not in found:
                try:
                    found[name] = src.read_bytes().decode('utf-8')
                except (OSError, UnicodeDecodeError) as e:
                    refuse(f'The example {name} cannot be read: {e}', 'It goes into the article.', 'Save it as UTF-8.', n.line)
            n.example = found[name]
        left += [(k, inside) for k in reversed(n.kids) if isinstance(k, Node) and k.tag not in UNSEEN]
    return found


def example_is_safe(page, items, press, words):
    """Refuses in the page of an example what could be taken for a part of the article or its answers, and what does nothing in its frame. The frame itself
    keeps it from the article. `words` are those of the kit's own buttons, where questions are answered."""
    tree = tree_of_page(page)
    answers_no_gate(tree, page, {}, press)
    loads_nothing(tree)
    nothing_sends(page)
    none_copied(tree, items)
    for n in tree.top.all():
        scripts = [k for k in n.kids if isinstance(k, str)] if n.tag == 'script' else []
        scripts += [v for k, v in n.attrs.items() if re.match(r'on[a-z]', k)]
        if any(POSTING.search(x) for x in scripts):
            refuse('A script posts messages (postMessage).', 'It could reach the page or the app around the example, and an example speaks to neither.', 'Take it out, and let the example keep to itself.', n.line)
        if n.tag in RUNS:
            why = 'Its frame lets no form be sent, and the event "submit" does not come either.' if n.tag == 'form' else 'An example is one page, and nothing is shown in a frame inside it.'
            refuse(f'It holds <{n.tag}>.', why, 'Take the element out. For a form use plain fields and a button with a click.', n.line)
        href = (n.get('href') or '').strip() if n.tag in ('a', 'area') else ''
        if href and not href.startswith('#') and not bare(href).lower().startswith('javascript:'):
            refuse(f'A link leads out of it: {href[:80]}', 'Nothing opens there, and the example would be gone.', 'Link only to places inside it, or put the link into the article.', n.line)
        if words and is_control(n) and plain(text_of(n) or n.get('value') or n.get('aria-label') or '') in words:
            refuse(f'A control has the words of the kit: "{text_of(n)[:40]}".', 'The reader could press it and believe that their answers are sent.', 'Give it another word, such as Finish.', n.line)


def manifest_in(src, file, sha256):
    """What stood on an earlier article, from the file beside the data: its points and entries by their id. None, with what the file holds, when it is not the one that is meant."""
    try:
        held = (src.parent / file).read_bytes() if re.fullmatch(r'[A-Za-z0-9._-]+', file) else b''
        m = json.loads(held.decode('utf-8'))
    except (OSError, ValueError, RecursionError):
        held, m = b'', None
    if not isinstance(m, dict) or m.get('contract') != CONTRACT or sha(held) != sha256:
        return None, m
    whole_letters(m)
    try:
        texts = lambda o, ks: {k: one_line(o.get(k)) for k in ks}
        return {'points': {str(p['id']): {**texts(p, ('h', 'title', 'text', 'cells', 'drawn')), 'ids': [str(i) for i in p['ids']], 'marks': [[str(k), str(t)] for k, t in p.get('marks', [])]} for p in m['points']},
                'entries': {str(i): texts(e, ('h', 'text', 'fp')) for i, e in m['entries'].items()}, 'decided': [str(h) for h in m.get('decided', [])]}, m
    except (AttributeError, KeyError, TypeError, ValueError):
        return None, m


def approved_in(d, src):
    """The manifest of the article that the last yes was about, or None, then what to say here when there was a yes and no manifest, and which
    of the words of template/kit.json the page says it with. The engine names the manifest by its hash, or says why there is none."""
    named = d.get(APPROVED)
    if not isinstance(named, dict):
        return None, '', ''
    lost = 'note: the manifest of the article that the last yes was about is not there as it was then, so nothing is marked as changed since. Put the file back from git'
    file = str(named.get('file') or f'approved-{src.name}')
    was, m = manifest_in(src, file, named.get('sha256'))
    if was:
        return was, '', ''
    # the data was written before the yes to its own round, whose article stands in the file now
    if isinstance(m, dict) and m.get('contract') == CONTRACT and m.get('page_data_hash') == sha(src.read_bytes()):
        return None, 'note: the last yes came to this very round, so nothing is marked as changed since. Open the gate again for the next one', ''
    if named.get('none') == 'no_article':
        return None, 'note: no article of this gate was recorded when the last yes came, so there is nothing to compare with. The page says so', 'noArticle'
    return None, lost, 'noManifest'


def versions_in(d, src):
    """The versions that the reader was shown before this one, the oldest first, each with what stood on its article or None. The engine lists the last few."""
    rows = []
    for r in d.get(VERSIONS) or []:
        held = manifest_in(src, str(r['file']), r.get('sha256'))[0] if r.get('file') else None
        rows.append({'v': int(r['version']), 'at': str(r['at']), 'yes': r.get('yes'), 'none': r.get('none'), 'sha256': r.get('sha256') if held else None, 'held': held, 'lost': bool(r.get('file')) and not held})
    return rows


# What Rust takes for white space. Python would take four more signs for it.
BLANKS = '\t\n\x0b\x0c\r \x85\xa0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200a\u2028\u2029\u202f\u205f\u3000'


def promises_in(folder):
    """The fingerprint of each promise of the records as they are now, as the engine takes it (fingerprint.rs). What does not read there, `bf` refuses itself."""
    prints, flat = {}, lambda t: ' '.join(re.split(f'[{BLANKS}]+', t.strip(BLANKS)))
    low = lambda t: re.sub('[A-Z]+', lambda m: m[0].lower(), t)
    field = lambda t: f'{len(t.encode("utf-8"))}:{t}\n'
    files = (Path(d, f) for d, _, names in os.walk(folder, followlinks=True) if not re.search(r'[/\\]\.', d[len(str(folder)):]) for f in names if f.endswith('.md') and not f.startswith('.'))
    for file in files:
        kinds, items, item, part, deep, head, changes = {'promise'}, [], None, False, 0, True, False
        for line in file.read_bytes().decode('utf-8').split('\n'):
            text, indent = line.strip(BLANKS), len(line) - len(line.lstrip(' '))
            if not text:
                changes = False
            elif indent and item:
                m = re.fullmatch(r'([a-z][a-z0-9-]{0,19}):(.*)', text, re.S)
                if part and indent > deep:
                    item[1][-1][1] += '\n' + text
                else:
                    item[1].append([m[1], m[2]] if m else ['', text])
                    part, deep = True, indent
            elif not indent and re.match('##?#? ', line):
                head, item = head and not line.startswith('## '), None
                changes = changes and head
            elif not indent and line.startswith('- '):
                cells = [c.strip(BLANKS) for c in line[2:].split('|', 2)]
                if len(cells) == 3 and not (head and changes):
                    item, part = (cells, []), False
                    items.append(item)
            elif not indent:
                m = re.match(r'([A-Za-z][A-Za-z0-9.-]*):(.*)', line) if head else None
                changes = low(m[1]) == 'changes' if m else changes
                kinds |= {low(k.strip(BLANKS)) for k in m[2].split(',')} if m and low(m[1]) == 'approve' else set()
                item = None
        for (i, kind, text), parts in items:
            if low(kind) in kinds:
                said = sorted((n, flat(t)) for n, t in parts if n != 'state')
                prints[i] = sha(('bf-promise-1\n' + ''.join(map(field, [flat(i), flat(kind), flat(text), *(x for p in said for x in p)]))).encode('utf-8'))
    return prints


def promises_moved(now, then, gate, log):
    """The promises of now that are others than those of the data file of the yes, as the engine finds them (built.rs). An edit that the judge called a fix is none while the
    judge is not strict, and neither is a promise whose text has a yes through another gate."""
    judged = {(l.get('id'), l.get('from'), l.get('to')): l.get('verdict') for l in log if l.get('kind') == 'verdict.given'}
    modes = [m for l in log if (m := l.get('mode') if l.get('kind') == 'mode.set' else l.get('judge_mode')) in ('normal', 'strict')]
    strict = modes[-1:] == ['strict']
    same = lambda i, fp: i in now and (now[i] == fp or not strict and judged.get((i, fp, now[i])) == 'fix')
    opened, held = {}, set()
    for l in log:
        if l.get('kind') == 'gate.opened' and l.get('gate') != gate:
            opened[l['gate']] = (l['snapshot'], None)
        for a in l.get('acts', []) if l.get('kind') == 'word.recorded' else []:
            if a.get('act') == 'approve_gate' and a.get('gate') in opened:
                opened[a['gate']] = (opened[a['gate']][0], a.get('except') or [])
    for snapshot, left in opened.values():
        held |= {s['id'] for s in snapshot if left is not None and s['id'] not in left and same(s['id'], s['fp'])}
    return [i for i, fp in then.items() if not same(i, fp)] + [i for i in sorted(now) if i not in then and i not in held]


def added_to(src, data, facts):
    """For --added: what stood on the article that the yes to this very data file was about, and when the human gave it. The versions in `data` get that article and each
    one that was linked after it. The log beside the data file names them and the time. It is only read, and it learns no number of a version."""
    why, page, log = 'The page says when it was approved, and marks what is new since.', sha(src.read_bytes()), []
    if facts:
        refuse('--added was given for the page of a final gate.', why, 'Add to the article of the design, or open the final gate again.')
    try:
        file = f'approved-{src.name}'
        approved = sha((src.parent / file).read_bytes())
        for line in (src.parent.parent / 'log' / 'events.jsonl').read_text(encoding='utf-8').splitlines():
            if re.search(r'"(?:human\.turn|word\.recorded|page\.published|gate\.opened|verdict\.given|mode\.set|judge_mode)"', line):
                log.append(json.loads(line))
        now = promises_in(src.parent.parent / 'records')
    except (OSError, ValueError, RecursionError):
        file = approved = ''
    was, m = manifest_in(src, file, approved)
    yes = next((l for l in reversed(log) if l.get('kind') == 'word.recorded' and l.get('manifest') == approved), None)
    if not was or not yes or m.get('page_data_hash') != page:
        refuse('No yes to an article of this data file is kept beside it.', why, 'Before the yes, build without --added. After it, give the data file that `bf gate show NAME` names, and run `bf sync` first when '
               'they answered on another machine. When their yes was about no article, build without --added and mark by hand what is new.')
    moved = promises_moved(now, data['prints'], src.stem.removeprefix('gate-'), log)
    if moved:
        refuse(f'These promises differ from what the yes was about: {", ".join(moved)}', 'The page would say that it changes no promise.', 'When an edit only mends the wording, let the judge say so: `bf verdict ask`. Else open '
               'the gate again with `bf gate open` and build without --added, or put the promises back as they were approved.')
    links = [l for l in log if l.get('kind') == 'page.published' and l.get('shows') == page and l.get('manifest')]
    at = next((l['at'] for l in reversed(links) if l['manifest'] == approved and l['seq'] < yes['turn']), yes['at'])
    said = next((l['at'] for l in log if l.get('seq') == yes['turn']), yes['at'])
    row = lambda h, at, held, yes=None: {'v': (data['before'][-1]['v'] if data['before'] else 0) + 1, 'at': at, 'yes': yes, 'none': None, 'sha256': h, 'held': held, 'lost': False}
    data['before'].append(row(approved, at, was, 'this'))
    # a link of the same words, as with another report, is the same version
    for l in (l for l in links if l['seq'] > yes['turn']):
        held, last = was if l['manifest'] == approved else manifest_in(src, f'shown-{src.stem}-{l["manifest"][:16]}.json', l['manifest'])[0], data['before'][-1]
        if l['manifest'] != last['sha256'] and not (held and last['held'] and says(held['points']) == says(last['held']['points'])):
            data['before'].append(row(l['manifest'], l['at'], held))
    data['yes_sha'] = approved
    return was, said


def says(points):
    """What the points of an article say, by their ids."""
    return {i: p['h'] for i, p in points.items()}


def day_of_build():
    """When this version is built, to the quarter of an hour: the day is the same in every time zone, and a build that is repeated at once gives the same page."""
    now = datetime.now(timezone.utc)
    return now.replace(minute=now.minute // 15 * 15, second=0).strftime('%Y-%m-%dT%H:%M:%SZ')


def by_version(points, items, prints, rows, was, approved, fixes):
    """What came with which version, for the kit, and what the page is held against while there was no yes. A step leads from one article that is known to the next, and
    what differs between the two came with the version of the later one, also when versions without a text lie between them. What came before the first article that is
    known, and after an older yes, is the version 0: nobody knows its number. `approved` is the hash of the article of the last yes, and `fixes` are its entries whose edit
    is no change. That a point changed is taken from its hash, and the words say only what changed in it."""
    # A yes on the gate's own page or in the chat is none to an article, so it makes no version an approved one. Of a yes to another article of its round the text has to be known.
    last = next((r for r in reversed(rows) if r['yes'] and r['none'] != 'no_article'), None)
    upto = 0 if not last else last['v'] if last['yes'] == 'this' else last['v'] - 1 if was else 0
    snaps = [(r['v'], r['held']) for r in rows if r['held']]
    first = snaps[0][0] if snaps else 0
    older = was and approved not in [r['sha256'] for r in rows]
    if older:
        # the article of the yes is none of the listed ones: it stood in the same round as another one, or it is older than all
        at = next((n for n, (v, _) in enumerate(snaps) if v >= last['v']), len(snaps)) if last else 0
        snaps.insert(at, (last['v'] if last else -1, was))
        told = was
        beside = last and last['yes'] != 'this'
    else:
        beside = False
        told = next((r['held'] for r in rows if was and r['sha256'] == approved), None)
    n = rows[-1]['v'] + 1
    now = {'points': points, 'entries': {i: {'h': it['h'], 'text': it['text']} for i, it in items.items()}}
    known, steps, seen = {}, [], {}

    def keep(m):
        """What each point of an article said, with the hash of each entry that it was tied to. Of a point that leaves the page this stays, until an article without it is approved."""
        known.update(m['entries'])
        if m is told:
            seen.clear()
        seen.update({i: (p, {x: known.get(x, {}).get('h') for x in p['ids']}) for i, p in m['points'].items()})
    if snaps:
        keep(snaps[0][1])
    for (before, a), (v, b) in zip(snaps, [*snaps[1:], (n, now)]):
        step = {'v': 0 if before < 0 and v != n else v, 'new': [i for i in b['points'] if i not in seen], 'gone': [[i, p['title'] or i] for i, p in a['points'].items() if i not in b['points']], 'points': {}, 'entries': {}}
        moved = {i for i, e in b['entries'].items() if i in known and known[i]['h'] != e['h']}
        step['entries'] = {i: known[i]['text'] for i in moved}
        # an entry that no point was tied to before, and that is said for the first time
        step['entered'] = sorted({i for p in b['points'].values() for i in p['ids'] if i in b['entries'] and i not in known})
        for i, p in b['points'].items():
            o, had = seen.get(i, (None, {}))
            if not o or o['h'] == p['h']:
                continue
            c = said_before(o) if o['text'] != p['text'] else {}
            if o['drawn'] != p['drawn']:
                c['drawn'] = True
            lists = {'came': [x for x in p['ids'] if x not in o['ids']], 'went': [[x, known.get(x, {}).get('text', '')] for x in o['ids'] if x not in p['ids']],
                     'moved': [x for x in p['ids'] if x in o['ids'] and x in b['entries'] and had.get(x) not in (None, b['entries'][x]['h']) and (v <= upto or x not in fixes)]}
            c.update({k: l for k, l in lists.items() if l})
            if c or not any(x in b['entries'] and had.get(x) not in (None, b['entries'][x]['h']) for x in p['ids']):
                step['points'][i] = c or {'drawn': True}
        keep(b)
        # what led to an approved text that no listed version has is approved, and it came with no version that the page could name
        if not (beside and b is was):
            steps.append(step)
    days = {r['v']: r['at'] for r in rows} | {n: day_of_build()}
    base = None if was or not snaps else next((m for v, m in reversed(snaps) if v <= upto), snaps[0][1])
    return {'n': n, 'before': first + 1, 'days': [[v, at, v <= upto] for v, at in days.items()], 'steps': steps}, {**since_yes(points, items, base, {}), 'marks': {}} if base else None


def said_before(p):
    """What a point said on an earlier article, and which of these words stood in a table. An article from before 0.1.11 does not say that."""
    return {k: p[k] for k in ('text', 'cells') if k == 'text' or p[k]}


def since_yes(points, items, was, prints):
    """What differs from the article that was approved last, for the kit: the points that are new, those that say or show something else with what they said, and
    the names of those that are gone. The entries of the data file are compared by themselves. `marks` are those that stood on that
    article already, and `had` the hash that each point of `points` had there. `fixes` are the entries whose edits the judge called a fix and nothing else,
    and a point in which only such an entry changed is no changed one: it is named in `corrected`. `prints` has the fingerprint of each promise now."""
    out = {'new': [i for i in points if i not in was['points']], 'gone': [p['title'] or i for i, p in was['points'].items() if i not in points], 'points': {}, 'entries': {},
           'marks': {i: old for i, p in points.items() if i in was['points'] and (old := [m for m in was['points'][i]['marks'] if m in p['marks']])}, 'had': {}, 'fixes': [], 'corrected': []}
    for i, e in was['entries'].items():
        if i in items and items[i]['h'] != e['h']:
            out['entries'][i] = e['text']
    # An old fix stays in the data when a change that was approved later came after it. Only the one that leads from the text of the yes to the text now counts, with every
    # line under the sentence. The id of a fix ends in the start of both fingerprints. A manifest of an engine up to 0.1.7 has none, and then the edit is shown as a change.
    fixed = set()
    for x in items.values():
        m = FIX.match(x['id']) if x['kind'] == 'fix' else None
        before, now = (was['entries'].get(m.group(1), {}).get('fp'), prints.get(m.group(1))) if m else ('', '')
        if before and now and x['id'].endswith(f'-{before[:6]}{now[:6]}'):
            fixed.add(m.group(1))
    out['fixes'] = [i for i in out['entries'] if i in fixed and f'chg-{i}' not in items]
    for i, p in points.items():
        w = was['points'].get(i)
        if not w or w['h'] == p['h']:
            continue
        told = said_before(w) if w['text'] != p['text'] else {}
        lists = {'came': [x for x in p['ids'] if x not in w['ids']], 'went': [[x, was['entries'].get(x, {}).get('text', '')] for x in w['ids'] if x not in p['ids']],
                 'moved': [x for x in p['ids'] if x in w['ids'] and x in out['entries']]}
        told.update({k: v for k, v in lists.items() if v})
        if w['drawn'] != p['drawn']:
            told['drawn'] = True
        if set(told) == {'moved'} and set(told['moved']) <= set(out['fixes']):
            out['corrected'].append(i)
            continue
        out['had'][i] = w['h']
        # a point whose words only a script fills, or that nothing here tells apart, still says that it changed
        out['points'][i] = told or {'drawn': True}
    return out


def told_by_version(versions):
    """One line for each version that changed something, for the one who builds the page."""
    out = {}
    for s in versions['steps']:
        o = out.setdefault(s['v'], {'changed': [], 'new': [], 'gone': []})
        for k, l in (('changed', s['points']), ('new', s['new']), ('gone', [i for i, _ in s['gone']])):
            o[k] += l
    ok = {v for v, _, yes in versions['days'] if yes}
    return [(f'version {v}' if v else f'before version {versions["before"]}') + (', approved' if v in ok else '') + ': ' + ', '.join(f'{len(l)} {k}' for k, l in o.items() if l) for v, o in out.items() if any(o.values())]


def answers_of(tree, items, ids, press):
    """The questions that are answered on the page, each at one place."""
    found, dones, left = {}, [], [(tree.top, None, None)]
    while left:
        n, asks, inside = left.pop()
        kind, why = n.get('data-kit'), 'The kit puts the question there in the words of the data file, with its options.'
        asks = n if n.get('data-question') is not None else asks
        inside = n if n.tag in NO_CONTROL_IN | VOID else inside
        if kind in ('answer', 'done'):
            if inside:
                refuse(f'data-kit="{kind}" stands on or in <{inside.tag}>.', 'A press on its controls would press that too, or they would not be shown.', 'Put it on an empty element of its own, such as <div>.', n.line)
            if text_of(n) or any(n.all()):
                refuse(f'The element with data-kit="{kind}" holds something already: "{text_of(n)[:60]}"', 'It would stand among the controls as if it were a part of them.', 'Leave that element empty, and put your own words beside it.', n.line)
        if kind == 'done':
            dones.append(n)
        if kind == 'answer':
            named = (asks.get('data-question') or '').split() if asks else []
            if len(named) != 1:
                refuse(f'A place for an answer belongs to {len(named) or "no"} question{"s" if named else ""}.', why, 'Put it on the element with data-question="Q-3", or inside it, and name one question there.', n.line)
            it = items.get(named[0])
            if not it:
                refuse(f'{named[0]} is answered on the page, and no data file holds it.', why, 'Give the data file that `bf gate open` names, or take data-kit="answer" out.', n.line)
            if it.get('approve') or it['kind'].lower() == GATE or not (it.get('options') or it['kind'].lower() == 'question'):
                refuse(f'{it["id"]} is of the kind "{it["kind"]}" and asks nothing.', 'An answer to it would look like a yes, and a yes is given to the gate.', 'Name a question of the data file, or an entry with options.', n.line)
            if it['id'] in found:
                refuse(f'{it["id"]} is answered at two places, in line {found[it["id"]].line} and line {n.line}.', 'The two could say different things.', 'Keep one, and link to it.')
            texts, keys = [o['text'] for o in it.get('options', [])], [o['key'].upper() for o in it.get('options', [])]
            if not all(re.fullmatch(r'[A-Z0-9]{1,3}', k) for k in keys) or len(set(keys)) != len(keys):
                refuse(f'The options of {it["id"]} have no letters that tell them apart: {", ".join(keys)[:60]}', 'The answer is sent with its letter.', 'Start the options with a) b) c) in the records, and open the gate again.', n.line)
            says = says_answer(press and press['gate'])
            gate, said = gate_named([it['text']] + texts, ids), next((t for t in texts if says(t)), '')
            if gate or said:
                refuse(f'{it["id"]} names the gate {gate}.' if gate else f'An option of {it["id"]} says "{said[:60]}".', 'The answer to a gate is an approval, and nothing that Done sends is one.',
                       'Take data-kit="answer" out there and ask it apart, or reword it in the records and open the gate again.', n.line)
            found[it['id']] = n
        left += [(k, asks, inside) for k in reversed(n.kids) if isinstance(k, Node) and k.tag not in UNSEEN]
    if found and not dones and not any(n.get('data-kit') == 'bar' for n in tree.top.seen()):
        refuse('Questions are answered on the page, and it has no Done.', 'The reader would pick, and nobody would hear of it.', 'Add <div data-kit="done"></div>, or the bar, which has it.')
    if dones and not found:
        refuse('The page has a Done, and no question is answered on it.', 'It would have nothing to send.', 'Put data-kit="answer" where a question stands, or take data-kit="done" out.', dones[0].line)
    return list(found)


def asks_nothing(data, stands, tree, draft):
    """Refuses an open question on an article with the buttons of its gate: the answer could change the design that the yes is about. Gives the open ones for a draft."""
    why = 'A yes is about the design as the page shows it, and an answer that comes beside it could change that design.'
    place = next((n for n in tree.top.seen() if n.get('data-kit') == 'answer'), None)
    if place:
        refuse('The article has the buttons of a gate and a place that takes an answer, data-kit="answer".', why, 'Take the place out. ' + ASK_FIRST, place.line)
    waits = open_ones(data, stands)
    if waits and not draft:
        refuse(f'The article has the buttons of a gate, and {len(waits)} of its questions and contradictions {"is" if len(waits) == 1 else "are"} not settled: {"; ".join(waits)}', why, ASK_FIRST)
    return waits


def gate_buttons(tree, press, page):
    """Whether the page has the two buttons of its gate, at one place that can hold them."""
    found, left = [], [(tree.top, None)]
    while left:
        n, inside = left.pop()
        inside = n if n.tag in NO_CONTROL_IN | VOID else inside
        if n.get('data-kit') == 'gate':
            found.append(n)
            if inside:
                refuse(f'data-kit="gate" stands on or in <{inside.tag}>.', 'A press on its buttons would press that too, or they would not be shown.', 'Put it on an empty element of its own, such as <div>.', n.line)
            if text_of(n) or any(n.all()):
                refuse(f'The element with data-kit="gate" holds something already: "{text_of(n)[:60]}"', 'It would stand among the buttons as if it were a part of them.', 'Leave that element empty, and put your own words beside it.', n.line)
        left += [(k, inside) for k in reversed(n.kids) if isinstance(k, Node) and k.tag not in UNSEEN]
    if not found:
        return False
    if len(found) > 1:
        refuse(f'The buttons of the gate stand at {len(found)} places.', 'One yes is given once.', 'Keep one place, and link to it.', found[1].line)
    if not press:
        refuse('The article has the buttons of a gate, and no data file with their sentences was given.', 'A press would answer nothing.', 'Give the data file that `bf gate open` names, or take data-kit="gate" out.', found[0].line)
    nothing_runs(page, 'has the buttons of a gate', "take data-kit=\"gate\" out and link the gate's own page")
    return True


def report_of(name, tree, press, draft):
    """The report of the reader as plain text, when there is one and a place for it."""
    places = [n for n in tree.top.seen() if n.get('data-kit') == 'report']
    if not name:
        if places and not draft:
            refuse('The article has a place for the report of a reader, and no report was given.', 'The reader of the page would believe that somebody has checked it.', 'Give it with --report FILE, or take data-kit="report" out.', places[0].line)
        return ''
    if not places:
        refuse('A report was given, and the article has no place for it.', 'It is for the person who decides, so it has to be on the page.', 'Add <div data-kit="report"></div>.')
    try:
        text = Path(name).read_bytes().decode('utf-8').strip()
    except (OSError, UnicodeDecodeError) as e:
        refuse(f'The report cannot be read: {e}', 'It goes into the page.', 'Give the path of a text file, saved as UTF-8.')
    if not text:
        refuse('The report is empty.', 'An empty report says nothing of what was looked at.', 'Write what was found, or that nothing was, and what was not looked at.')
    whole_letters(text)
    flat = ' '.join(text.split())
    if ANSWER.search(flat) or (press and re.search(rf'(?<![0-9A-Za-z]){re.escape(press["content"])}(?![0-9A-Za-z])', flat)):
        refuse('The report holds the sentence that answers a gate, or its content.', 'It could be copied into the chat and count as a yes.', 'Take that sentence out of the report.')
    return text


def named_after_itself(page, press):
    """The page with its own name in the sentences of the buttons, and that name: the start of the hash of the page with NO_PAGE in its place."""
    page_id = sha(page.encode('utf-8'))[:8]
    for k in buttons_of(press):
        blank, own = (sentence_on(press, k, x) for x in (NO_PAGE, page_id))
        if page.count(blank) != 1:
            refuse('The sentence of a button does not stand once on the page.', 'The engine could not tell which page was pressed.', 'Take from the article what looks like it, and build again.')
        page = page.replace(blank, own)
    return page, page_id


def buttons_of(press):
    return ('approve', 'reject', *(['approve_later'] if 'approve_later' in press else []))


def sentence_on(press, what, page_id):
    form = LATER if what == 'approve_later' else SENTENCE
    return form.format(what=what, gate=f'{press["gate"]}, page {page_id}', content=press['content'])


def links_lead(tree, points):
    there = {n.get('id') for n in tree.top.seen()} | {n.get('name') for n in tree.top.seen() if n.tag == 'a'} | set(points) | {'', 'top'}
    for n in tree.top.all():
        href = (n.get('href') or '').strip() if n.tag in ('a', 'area') else ''
        if href.startswith('#') and unquote(href[1:]) not in there:
            refuse(f'The link {href} leads nowhere: "{text_of(n)[:60]}"', 'The reader presses it and stays where they are.', 'Give the place this id, or name the id of a point.', n.line)


def plain(text):
    return re.sub(r'\W+', ' ', text).strip().lower()


def none_copied(tree, items):
    """Refuses the exact words of a promise typed anywhere on the page, and gives the places that nearly say them."""
    why = 'A typed copy stays when the promise changes, and the reader would see two texts of one promise.'
    for n in tree.top.seen():
        ids = n.get('data-item')
        if ids is not None and (text_of(n) or any(n.seen())):
            refuse(f'The element with data-item="{ids}" holds something already: "{text_of(n)[:60]}"', 'It would stand beside the exact words as if it were a part of them.', 'Leave that element empty, and put your own words and controls beside it.', n.line)
        for q in [n, *n.seen()] if n.get('data-promise') else []:
            if q.tag in ('q', 'blockquote') and len(plain(text_of(q)).split()) >= QUOTED:
                refuse(f'A quotation stands under data-promise="{n.get("data-promise")}": "{text_of(q)[:60]}"', why, 'Say it in your own words. The reader opens the exact ones with the button, or show them with data-item on an empty element.', q.line)
    owns = {i: plain(it['text']) for i, it in items.items() if it.get('approve') and len(plain(it['text']).split()) >= COPIED}
    places = [(n, text_of(n, {'del', 'title'})) for n in tree.top.seen() if n.tag in BLOCK_TAGS or n.tag in ('q', 'main', 'body', 'button', 'span', 'a', 'label')]
    places.append((tree.top, text_of(tree.top, {'del', 'title'})))
    said = [(n, t, f' {plain(t)} ') for n, t in places if t]
    # words that stand in an attribute, and the title of the page or of a drawing
    aside = [(n, n.get(a)) for n in tree.top.seen() for a in SAID_IN if n.get(a)] + [(n, text_of(n)) for n in tree.top.all() if n.tag == 'title']
    said += [(n, t, f' {plain(t)} ') for n, t in aside]
    for i, own in owns.items():
        there = [(len(p), n) for n, _, p in said if f' {own} ' in p]
        if there:
            refuse(f'The exact words of {i} are typed into the article.', why, f'Say it in your own words, or show the exact ones with data-item="{i}" on an empty element.', min(there, key=lambda x: x[0])[1].line or None)
    near, sentences = [], {}
    for n, t in [(n, t) for n, t, _ in said if n.tag in BLOCK_TAGS | {'q'}] + aside:
        if t:
            for x in {t, *re.split(r'(?<=[.!?])\s+', t)}:
                b = plain(x).split()
                if x not in sentences and COPIED <= len(b) <= 120:
                    sentences[x] = (n.line, b, set(b))
    for i, own in owns.items():
        a, alike = own.split(), set(own.split())
        for x, (line, b, had) in sentences.items():
            if 2 * len(alike & had) >= len(alike) and difflib.SequenceMatcher(None, a, b, False).ratio() >= NEAR:
                near.append((i, line, x))
    return near


def shows_something(n):
    return bool(text_of(n, {'del'}) or drawn(n) or any(x.get('data-kit') == 'answer' for x in [n, *n.seen()]))


def counted(node):
    """The ties of a point that a reader can meet: not one that is struck out or kept aside, nor one on an element with nothing in it. On a final page
    one that is hidden other than in a fold is not met either (final.py)."""
    nodes = [n for n in [node, *node.seen()] if not n.hidden]
    return {a: list(dict.fromkeys(i for n in nodes if a == 'data-item' or n.get('data-item') or shows_something(n) for i in (n.get(a) or '').split())) for a in TIES}


def told_gone(tree, removed):
    """The promises that the article says are gone: an element in a point shows the entry of each, in the open or in a fold, and nothing else hides it."""
    out, left = set(), [(tree.top, False)]
    while left:
        n, in_point = left.pop()
        if final.shut_by(n) not in ('', '<details>'):
            continue
        in_point = in_point or n.get('data-point') is not None
        out |= {removed[i] for i in (n.get('data-item') or '').split() if in_point and i in removed}
        left += [(k, in_point) for k in n.kids if isinstance(k, Node) and k.tag not in final.ASIDE]
    return out


def missing(data, stands, points, tree, facts, on):
    """What of the data file the page does not show, one line for each kind. A final gate asks for less of the promises: the fold with all of them is enough,
    no question of a record waits there, and the exact words of the rest need no place. It asks for what final.py names."""
    tied = {a: {i for p in points.values() for i in p['shown'][a]} for a in TIES}
    whole = any(n.get('data-kit') == 'everything' and not n.hidden for n in tree.top.seen())
    outside = counted(tree.top)
    shown = set(outside['data-promise']) | set(outside['data-item'])
    names = [s['name'] for s in data['sections']]
    own = names.index(OPEN_LIST) + 1 if OPEN_LIST in names else len(names)
    promises, questions, entries = [], [], []
    for at, s in enumerate(data['sections']):
        for it in (it for g in s['groups'] for it in g['items']):
            if it.get('approve'):
                promises += [it['id']] if 'promises' not in on and it['id'] not in tied['data-promise'] | tied['data-item'] else []
            elif stands.get(it['id'], {}).get('asks'):
                questions += [it['id']] if not facts and it['id'] not in tied['data-question'] | tied['data-item'] else []
            elif at < own and not whole:
                entries += [it['id']] if it['id'] not in shown else []
    # tied, but by an element that shows nothing
    tied_to = {i for p in points.values() for l in p['ties'].values() for i in l}
    blank = [i for i in promises + questions if i in tied_to]
    promises, questions = [i for i in promises if i not in tied_to], [i for i in questions if i not in tied_to]
    told = told_gone(tree, data['removed'])
    gone = [item for item, i in data['removed'].items() if i not in told]
    return [(what, ids, how) for what, ids, how in (
        ('promises or questions tied only to an element with no words in it, or to one that is struck out', blank, 'Write the sentence that rests on each into that element, or add data-item="..." to it.'),
        ('promises that no point is tied to', promises, 'Put data-promise="..." on the sentence that rests on each, inside a point.' + (' Or add <div data-kit="promises"></div>, the fold with all of them.' if facts else '')),
        ('questions that stand in no point', questions, 'Put data-question="..." where each is asked, inside a point.'),
        ('promises that are gone, and no point shows that', gone, 'Put an empty <div data-item="..."></div> into the point that tells why it went: it says that the promise is gone and what it said. The fold with everything does not stand in for it.'),
        (('entry' if len(entries) == 1 else 'entries') + ' that a yes closes and the page does not show', entries, 'The fold with everything shows them, and data-item="..." shows one where it belongs.'),
        ('place for all of the data file, word for word', [] if whole or facts else ['data-kit="everything"'], 'Add <div data-kit="everything"></div>: the exact words count, and the cautions and notes of the data file stand there alone.'),
        *(final.missing(facts, on) if facts else [])) if ids]


def question_words():
    return json.loads((TEMPLATE / 'questions.json').read_text(encoding='utf-8'))


def words_in(tree):
    """The words of the kit, with those that the article sets in <script type="application/json" id="kit-words">, for example in another language."""
    words = json.loads((TEMPLATE / 'kit.json').read_text(encoding='utf-8'))
    strings = json.loads((TEMPLATE / 'strings.json').read_text(encoding='utf-8'))
    words.update({'entry' + k.capitalize(): strings[k] for k in LABELS})
    words.update({'ask' + k[0].upper() + k[1:]: v for k, v in question_words().items() if ASKED.match(k)})
    n = next((x for x in tree.top.all() if x.tag == 'script' and x.get('id') == KIT_WORDS), None)
    if not n:
        return words
    try:
        own = json.loads(''.join(k for k in n.kids if isinstance(k, str)))
    except (ValueError, RecursionError) as e:
        refuse(f'The words for the kit cannot be read: {e}', 'The kit would speak another language than the page.', 'Write {"read": "...", "note": "..."}.', n.line)
    if not isinstance(own, dict) or not all(isinstance(v, str) for v in own.values()):
        refuse('The words for the kit are not names with a text each.', 'The kit shows them as they stand.', 'Write {"read": "...", "note": "..."}.', n.line)
    unknown = sorted(set(own) - set(words))
    if unknown:
        refuse(f'The kit has no word named {", ".join(unknown)}.', 'A word that nothing shows would be missed by nobody.', 'Use the names of template/kit.json, entry and a capital for the labels of an entry, such as entryQuote, or ask and a capital for the words of an answer, such as askDone. What Done sends keeps its words.', n.line)
    whole_letters(own)
    return {**words, **own}


def places_in(page, tags):
    """Tags with the place where each begins and ends in the page, from the line and the column that the parser gives."""
    starts = [0, *(m.end() for m in re.finditer('\n', page))]
    return [(tag, line, starts[line - 1] + column, starts[line - 1] + column + length) for tag, (line, column), length in tags]


def gate_data(name):
    src = Path(name).resolve()
    if not src.is_file():
        refuse(f'The data file is not there: {src}', 'The exact words of the promises come from it.', 'Give the file that `bf gate open` names, or leave it out for a page without a gate.')
    try:
        d = json.loads(src.read_text(encoding='utf-8'))
    except (ValueError, RecursionError, OSError) as e:
        refuse(f'The data file cannot be read: {e}', 'The exact words of the promises come from it.', 'Give the file that `bf gate open` names, as it is.')
    whole_letters(d)
    if not isinstance(d, dict) or d.get('page') == 'questions':
        refuse('The data file is not that of a gate.', 'The exact words of the promises come from it.', 'Give the file that `bf gate open` names.')
    try:
        return read_gate(d, src)
    except (AttributeError, KeyError, IndexError, TypeError, ValueError, RecursionError) as e:
        refuse(f'The data file has another shape than that of a gate: {type(e).__name__}: {str(e)[:80]}', 'The exact words of the promises come from it.', 'Give the file that `bf gate open` names, as it is.')


def read_gate(d, src):
    press = press_of(d)
    strings = json.loads((TEMPLATE / 'strings.json').read_text(encoding='utf-8'))
    facts = {k[4:].lower(): v for k, v in strings.items() if re.match(r'^fact[A-Z]', k)}
    data = shape(d, src.parent, facts)
    return {**data, 'removed': removed_in(d, data), 'prints': {str(i): one_line(x) for i, x in (d.get('fingerprints') or {}).items()}, 'before': versions_in(d, src), 'yes_sha': (d.get(APPROVED) or {}).get('sha256')}, press, d.get('glossary'), *approved_in(d, src), final.facts_of(d, press)


def needed(data, tree, points, facts, on):
    """The part of the data file that a final page carries: the entries that it shows. The rest is most of the file and stands nowhere on it."""
    ids = {i for n in tree.top.all() for a in TIES for i in (n.get(a) or '').split()}
    ids |= {p['id'] for p in facts['promises']} if 'promises' in on else {p['id'] for p in final.not_passed(facts)}
    sections = [{**s, 'groups': [{**g, 'items': [it for it in g['items'] if it['id'] in ids]} for g in s['groups']]} for s in data['sections']]
    sections = [{**s, 'groups': groups} for s in sections if (groups := [g for g in s['groups'] if g['items']])]
    used_texts = {f.get('of') for s in sections for g in s['groups'] for it in g['items'] for f in it.get('folds', [])}
    return {**data, 'intro': '', 'facts': [], 'sections': sections, 'texts': {k: v for k, v in (data.get('texts') or {}).items() if k in used_texts}}


def kit_of(data):
    """The kit as it goes into the page: the data, then the script. The look goes in by itself, before the first style of the page."""
    js = '\n'.join((TEMPLATE / f).read_text(encoding='utf-8') for f in ('store.js', 'times.js', *(['send.js'] if 'send' in data or 'press' in data else []), *(['answers.js'] if 'send' in data else []), *(['gate.js'] if 'press' in data else []), 'kit.js'))
    held = json.dumps(data, ensure_ascii=False, separators=(',', ':')).replace('<', '\\u003c')
    return f'<script type="application/json" id="kit-data">{held}</script>\n<script>\n{js}\n</script>\n'


def build(argv):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter, usage='python3 article.py ARTICLE.html [GATE.json] --name NAME [--out DIR] [--glossary FILE] [--report FILE] [--added] [--draft]')
    ap.add_argument('article')
    ap.add_argument('gate', nargs='?')
    ap.add_argument('--name', required=True)
    ap.add_argument('--out', default='out')
    ap.add_argument('--glossary')
    ap.add_argument('--report')
    ap.add_argument('--added', action='store_true')
    ap.add_argument('--draft', action='store_true')
    got = ap.parse_args(argv)
    src = Path(got.article).resolve()
    try:
        page = src.read_bytes().decode('utf-8')
    except (OSError, UnicodeDecodeError) as e:
        refuse(f'The article cannot be read: {e}', 'The kit goes into a copy of it.', 'Give the path of the page, saved as UTF-8.')
    page_as_written, tree = page, tree_of_page(page)
    page, shown, weight = pictures.put_in(page, places_in(page, tree.pictures), src.parent)
    if shown:
        tree = tree_of_page(page)
    if any(attrs.get('id') == 'kit-data' for _, attrs, _, _ in tags_in(page)):
        refuse('The article holds the kit already.', 'With two of them every control would stand there twice.', 'Give the article as it was written, not the built page.')
    title = next((text_of(n) for n in tree.top.all() if n.tag == 'title' and text_of(n)), '')
    if not title:
        refuse('The article has no title.', 'The title names the page and the artifact.', 'Write <title>...</title> at its top.')
    key = name_of({}, {'name': got.name}, title)

    data, press, held, was, lost, why, facts = gate_data(got.gate) if got.gate else ({'sections': [], 'removed': {}}, None, None, None, '', '', None)
    if got.added:
        if not got.gate:
            refuse('--added was given without a data file.', 'Nobody could tell what was approved.', 'Give the data file that `bf gate show NAME` names.')
        (was, yes_at), lost, why = added_to(Path(got.gate).resolve(), data, facts), '', ''
    items = {it['id']: it for s in data['sections'] for g in s['groups'] for it in g['items']}
    words = words_in(tree)
    for t in frames(tree):
        answers_no_gate(t, page, words, press)
        loads_nothing(t)
    nothing_sends(page)
    no_name_hides(page)
    try:
        ids = {**glossary_of(json_file(got.glossary) if got.glossary else None), **glossary_of(held)}
    except (AttributeError, TypeError, RecursionError) as e:
        refuse(f'The glossary has another shape than the one this tool reads: {str(e)[:80]}', 'It says what each id on the page stands for.', 'Give the file that `bf glossary --json` wrote.')
    examples = examples_of(tree, src.parent)
    asks = any(n.get('data-kit') == 'answer' for n in tree.top.seen())
    for name, example in examples.items():
        try:
            example_is_safe(example, items, press, {plain(words[k]) for k in ('askDone', 'askCopy')} if asks else set())
        except Refusal as e:
            raise Refusal(str(e).replace('Refused. ', f'Refused. In the example {name}: ', 1)) from None
    written, on = final.places_of(tree, facts, NO_CONTROL_IN)
    points, decided = points_of(tree, items), decided_in(tree, items)
    for n in tree.top.all():
        for a in TIES:
            if a == 'data-question' and not got.gate:
                continue      # a page from before the gate has questions, and no data file yet
            lack = [i for i in (n.get(a) or '').split() if i not in items]
            if lack or (n.get(a) is not None and not n.get(a).split()):
                refuse(f'The mark {a}="{n.get(a)}" names ' + (f'{", ".join(lack)}, which the data file does not hold.' if got.gate and lack else 'nothing that can be opened.' if got.gate else 'something, and no data file was given.'),
                       'The reader would press for the exact words and find none.', 'Correct the id, or give the data file that `bf gate open` names.', n.line)

    rows = data.get('before') or []
    # the same words linked and built again are the same version
    if got.added and not rows[-1]['yes'] and rows[-1]['held'] and says(rows[-1]['held']['points']) == says(points):
        rows.pop()
    number = rows[-1]['v'] + 1 if rows else 1
    for n in tree.top.all():
        kind = n.get('data-kit')
        if kind is not None and kind not in SLOTS:
            refuse(f'The kit has nothing named "{kind}".', 'The place would stay empty.', 'Use one of: ' + ', '.join(SLOTS) + '.', n.line)
        if kind == 'decisions' and not any(x.get('data-version') is not None for x in tree.top.seen()):
            refuse('data-kit="decisions" counts decisions, and none has a version.', 'The heading would say 0.', 'Put data-version="2" on each decision of the list, or write the heading without the count.', n.line)
        if n.get('data-version') is not None and got.gate and n.get('data-version') not in [str(v) for v in range(2, number + 1)]:
            refuse(f'The mark data-version="{n.get("data-version")}" names no version that changed something. This page is version {number}.', 'It tells the reader with which version a decision came.',
                   'Version 1 is the first one that the reader was shown. ' + (f'Write a number from 2 to {number}.' if number > 1 else 'Take the mark out.'), n.line)
        if n.get('data-unread-only') not in (None, '', 'off'):
            refuse(f'data-unread-only="{n.get("data-unread-only")}" says nothing that the kit knows.', 'The page opens with only what is unread, and an article can only turn that off.', 'Write data-unread-only="off", or take it out.', n.line)
        if kind == 'everything' and not got.gate:
            refuse('The article shows everything of the data file, and no data file was given.', 'The fold would open empty.', 'Give the data file that `bf gate open` names, or take data-kit="everything" out.', n.line)

    stands = stands_of(data)
    buttons = gate_buttons(tree, press, page) and not got.added
    # the work of a final gate is done, so an open question of its records changes nothing in it, and it is only named below
    waits = asks_nothing(data, {} if facts else stands, tree, got.draft) if buttons else []
    answered = answers_of(tree, items, ids, press)
    if answered:
        nothing_runs(page)
        own = next((n for n in tree.top.all() if is_control(n) and plain(text_of(n) or n.get('value') or n.get('aria-label') or '') in {plain(words[k]) for k in ('askDone', 'askCopy')}), None)
        if own:
            refuse(f'A control of the article has the words of the kit: "{text_of(own)[:40]}".', 'The reader would press it and believe that the answers are sent.', 'Take it out. data-kit="done" is that button.', own.line)
    report = report_of(got.report, tree, press, got.draft)
    links_lead(tree, points)
    near = none_copied(tree, items)
    lack = missing(data, stands, points, tree, facts, on) if got.gate else []
    if lack and not got.draft:
        refuse('The page leaves something out: ' + '; '.join(f'{len(i)} {what} ({", ".join(i[:20])}{" ..." if len(i) > 20 else ""})' for what, i, _ in lack),
               'The reader would approve or close what the page never showed them.', ' '.join(how for _, _, how in lack) + ' For a look at an unfinished page add --draft.')

    labels = {k[4:].lower(): v for k, v in json.loads((TEMPLATE / 'strings.json').read_text(encoding='utf-8')).items() if re.match(r'^fact[A-Z]', k)}
    whole = any(n.get('data-kit') == 'everything' for n in tree.top.seen())
    if facts and not whole:
        data = needed(data, tree, points, facts, on)
    kit = {'key': key, 'build': hash_of({i: p['h'] for i, p in points.items()}), 'points': {i: p['h'] for i, p in points.items()},
           'head': {'title': data.get('title', ''), 'intro': data.get('intro', ''), 'facts': [{'label': f['label'] or labels.get(f['k'], f['k']), 'value': f['value']} for f in data.get('facts', [])]},
           'sections': data['sections'], 'stands': stands, 'texts': data.get('texts') or {}, 'words': words if answered else {k: v for k, v in words.items() if not re.match(r'ask[A-Z]', k)}}
    if data['removed']:
        kit['removed'] = data['removed']
    if answered:
        kit['send'] = {k: v for k, v in question_words().items() if SENDS.match(k)}
    if examples:
        head = f'{EXAMPLE_HEAD}<script>\n{(TEMPLATE / "example.js").read_text(encoding="utf-8")}</script>\n'
        kit['examples'] = {name: head + example for name, example in examples.items()}
    if buttons and not got.draft:
        said = json.loads((TEMPLATE / 'strings.json').read_text(encoding='utf-8'))
        kit['press'] = {'gate': press['gate'], 'promises': press['promises'], 'note': press['note'], 'starts': press['starts'], **({'starts_later': press['starts_later']} if 'starts_later' in press else {}), **{k: sentence_on(press, k, NO_PAGE) for k in buttons_of(press)},
                        'words': {**{k: v for k, v in said.items() if PRESSES.match(k)}, 'sendTyped': question_words()['sendTyped']}}
    if written:
        kit['final'] = written
    if report:
        kit['report'] = report
    if why:
        kit['noCompare'] = why
    since = since_yes(points, items, was, data.get('prints', {})) if was else None
    if since is not None:
        kit['yes'] = since
    if got.added:
        if not (since['new'] or since['points'] or since['gone']):
            refuse('No point of the page differs from the article that they approved.', 'The page would say that something was added.', 'Put what is new into a point, or leave the page as it is.')
        beside = lambda p: bool(set(p['ids']) & set(data['prints']))
        kit['added'] = {'at': yes_at, 'n': number, 'changed': [i for i in since['points'] if beside(points[i]) or beside(was['points'][i])],
                        'gone': [p['title'] or i for i, p in was['points'].items() if i not in points and beside(p)]}
    if rows:
        kit['versions'], base = by_version(points, items, data.get('prints', {}), rows, was, data.get('yes_sha'), since['fixes'] if since else [])
        if base:
            kit['since'] = base
        # the decisions that stood on the approved article as they stand here, by their words. Every other one is no approved one, whatever version it names
        kit['versions']['settled'] = sorted({t for h, t in decided if was and h in was['decided']} - {t for h, t in decided if not (was and h in was['decided'])})
    style = f'<style>\n{(TEMPLATE / "kit.css").read_text(encoding="utf-8")}</style>\n'
    if tree.first_style:
        line, column = tree.first_style
        at = sum(len(x) + 1 for x in page.split('\n')[:line - 1]) + column
        page = page[:at] + style + page[at:]
        style = ''
    page = before_end(page, style + kit_of(kit))
    page = with_block(page, used(page, ids))
    kit_stands(page)
    page_id = ''
    if 'press' in kit:
        page, page_id = named_after_itself(page, press)

    out = Path(got.out).resolve() / key
    if (out / 'data.json').is_file():
        refuse(f'The folder holds a page that build.py made: {out}', 'It would be overwritten, and the page of a gate is what a yes stands on.', 'Give the article a --name of its own.')
    try:
        out.mkdir(parents=True, exist_ok=True)
        manifest = out / 'manifest.json'
        # a draft leaves the page that was built before it as it is, with its manifest
        if not got.draft:
            (out / 'index.html').write_text(page, encoding='utf-8')
            manifest.unlink(missing_ok=True)
        if got.gate and not got.draft:
            held = {'contract': CONTRACT, 'name': key, 'title': title, 'gate': press['gate'] if press else '', 'page_data_hash': sha(Path(got.gate).read_bytes()), 'page': 'index.html', 'page_hash': sha(page.encode('utf-8')), 'answered': answered,
                    'entries': {i: {'h': items[i]['h'], 'text': items[i]['text'], **({'fp': data['prints'][i]} if i in data.get('prints', {}) else {})} for i in sorted({i for p in points.values() for i in p['ids']} & set(items))},
                    'points': [{'id': i, 'h': p['h'], 'title': p['title'], 'text': p['text'], **({'cells': p['cells']} if p['cells'] else {}), 'drawn': p['drawn'], 'marks': p['marks'], 'ids': p['ids'], 'promises': p['shown']['data-promise'], 'questions': p['shown']['data-question'], 'items': p['shown']['data-item']} for i, p in points.items()]}
            held.update({k: v for k, v in (('decided', [h for h, _ in decided]), ('removed', sorted(told_gone(tree, data['removed']))), ('press', page_id), ('checked', final.FORM if facts else ADDED if got.added else ''), ('report', sha(report.encode('utf-8')) if report else '')) if v})
            manifest.write_text(json.dumps(held, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
        is_document = any(n.tag in ('html', 'body') for n in tree.top.all())
        (out / 'preview.html').write_text(page if is_document else f'{SKELETON}{page}</body></html>', encoding='utf-8')
    except OSError as e:
        refuse(f'The page cannot be written: {e}', 'The page is a folder of its own under --out.', 'Give --out a folder that you may write into, and that is no file.')
    asked = {i for n in tree.top.all() for i in (n.get('data-question') or '').split()}
    print(f'{title} · {len(points)} points · {len({i for p in points.values() for i in p["shown"]["data-promise"]})} promises open from them · {len(asked)} questions · {len(page) / 1000:.0f} KB')
    if shown:
        print(f'{shown} picture{"s" if shown > 1 else ""} from files went into the page, {pictures.size(weight)}')
        blind = [str(n.line) for n in tree.top.seen() if n.tag == 'img' and not (n.get('alt') or '').strip()]
        if blind:
            print(f'note: a picture without alt="..." says nothing to who cannot see it: line {", ".join(blind)}')
    if facts:
        asked_still = [i for i, x in stands.items() if x.get('open')]
        if asked_still:
            print(f'note: these questions or contradictions of the records have no answer, and a yes settles none of them: {listed(asked_still)}')
        if 'edits' in on:
            shown = written['edits']
            print(f'the changed words of {len(shown["all"])} promises stand in one fold: {", ".join(e["id"] for e in shown["all"])}. Look yourself that a sentence of yours tells the decision behind each')
            if not shown['design']:
                print('note: the page links to no article of the design, so the sentence of each decision has to say what was approved and what is so now')
    if lost:
        print(lost)
    if was:
        told = [f'{len(l)} {what}: {listed(l)}' for l, what in ((list(since['points']), 'changed'), (since['new'], 'new'), (since['gone'], 'gone')) if l]
        print('since the last yes, marked by the tool: ' + ('; '.join(told) or 'no point changed'))
        if since['fixes']:
            print(f'edits that the judge called a fix, in one line of the page: {listed(since["fixes"])}')
        if press and press['gate'].startswith('design gate') and len(since['gone']) * 2 > len(was['points']):
            print(f'note: {len(since["gone"])} of the {len(was["points"])} points that stood on the approved article are gone. This looks like a page of changes. The reader wants the whole design with the changes marked on it. '
                  'Edit the article that was approved, and keep the ids of its points')
        if since['marks']:
            print(f'note: marks of a change stood there at the last yes already, so they are not shown. Take them out of the article: {listed(since["marks"])}')
    if rows:
        print(f'this is version {number} of the page. What came with which version, each in its own colour: ' + ('; '.join(told_by_version(kit['versions'])) or 'nothing that the tool can tell'))
        gap = [str(r['v']) for r in rows if r['lost']]
        if gap:
            print(f'note: what stood on version {", ".join(gap)} is not there as the data names it, so its changes count for the next version that is known. Put the file back from git')
    unended = next((start for _, _, start, end in tags_in(page_as_written) if end >= len(page_as_written.rstrip())), None)
    if unended is not None:
        print(f'note: line {page_as_written.count(chr(10), 0, unended) + 1} can hold a tag or a quotation with no end. If it does, the kit does not start: open the page and look')
    crowded = sorted(((len(p['ties']['data-promise']), i) for i, p in points.items() if len(p['ties']['data-promise']) >= CROWDED), reverse=True)[:3]
    if crowded:
        print('the most promises on one point: ' + ', '.join(f'{i} {n}' for n, i in crowded) + '. Can each be judged there?')
    # A promise that is gone has to stand in the open or in a fold of the article, whatever the sentence says: the yes covers it only so.
    twice = {}
    for i, p in points.items():
        told = [x for x in p['shown']['data-item'] if x not in data['removed'] and x not in p['shown']['data-question'] and not items[x].get('approve') and not stands.get(x, {}).get('asks') and not any(f['k'] == 'waits' for f in items[x].get('facts', []))]
        if told and len(plain(p['text']).split()) >= COPIED:
            twice[i] = told
    if twice:
        print('note: these entries stand in the open beside a sentence of yours: ' + listed([f'{", ".join(l)} at {i}' for i, l in twice.items()])
              + '. Where the sentence tells it already, name the entry with data-promise in place of data-item, and it opens with Exact words')
    for i, line, x in near[:12]:
        print(f'note: line {line} nearly says {i}, and not in its exact words: "{one_line(x)[:90]}". If it is a quotation, show the exact words with data-item="{i}"')
    if len(near) > 12:
        print(f'note: {len(near) - 12} more places nearly say a promise')
    for name, example in examples.items():
        kept = sorted(set(KEEPING.findall(example)))
        if kept:
            print(f'note: the example {name} names {", ".join(kept)}. Its frame has no storage, and a script that asks for it stops there: keep what it needs in a variable')
    if examples:
        print(f'{len(examples)} example{"s" if len(examples) > 1 else ""} to try: {listed(examples)}. Use each in preview.html, and look at it again once the page is published')
    _, without, unknown = look(page, ids)
    if without:
        print(f'note: these ids stand where no tooltip can be, so write the kind and the title beside each: {listed(without)}')
    if unknown:
        print(f'note: these look like ids and have no tooltip, so add --glossary or write what each is: {listed(unknown)}')
    if got.draft:
        if waits:
            print(f'open: {"; ".join(waits)}. {ASK_FIRST}')
        for what, i, how in lack:
            print(f'missing: {len(i)} {what}: {listed(i)}. {how}')
        print(f'draft: {out / "preview.html"}. It is not checked and not to be published')
        return 0
    print(f'page: {out / "index.html"}')
    if got.added:
        print(f'built with --added: approved at {yes_at}, and version {number} came after that yes. It has no buttons and asks for nothing')
        if kit['added']['changed'] or kit['added']['gone']:
            print(f'note: the page names these, because a promise stands or stood there. Look that none of them says something else than the promise: {listed([points[i]["title"] for i in kit["added"]["changed"]] + kit["added"]["gone"])}')
    if got.gate:
        print(f'checked against the data file: {manifest}')
        print(f'once it is published: bf page set gate-NAME URL --built {out}')
        if not report:
            print('note: no report of a reader is on it. Have it read by someone who wrote neither the page nor the records, and add --report FILE')
    if buttons:
        print('it has the buttons Approve and Reject. A press counts only for the page that was recorded last with --built, so publish and record it again after each build. '
              'Publish it with the capabilities {"db": {}, "comments": {}}: without the second they cannot send')
    if answered:
        print(f'{len(answered)} questions are answered on it: {listed(answered)}. Publish it with the capabilities {{"db": {{}}, "comments": {{}}}}: without them no answer is stored and Done cannot send')
        unmarked = [i for i in answered if items[i].get('options') and not any(o.get('pick') for o in items[i]['options'])]
        if unmarked:
            print(f'note: no option is marked as your pick in {listed(unmarked)}. In the records: "options: a) first | b) second [my pick]"')
    elif not buttons:
        print('publish it with the capability {"db": {}}: without it the marks and notes stay in one browser')
    print('A tool that publishes files may take no capabilities. Then declare them in a second call, once the page is up')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(build(sys.argv[1:]))
    except Refusal as e:
        print(e, file=sys.stderr)
        sys.exit(1)
    except Exception as e:  # noqa: BLE001
        print(f'Refused. The tool met something it does not know: {type(e).__name__}: {str(e)[:200]}\n  Why: That is a fault of the tool, and a page it did not check to the end is not to be published.\n'
              '  Fix: Take the last thing you changed out of the article and build again, and report the line above.', file=sys.stderr)
        sys.exit(1)
