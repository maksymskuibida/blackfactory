"""What an article has to show when it is the page of a final gate, and what the kit writes there from the data of the gate.

The engine writes the facts into the part "final" of the data file: the lines of the top of its own page, each promise with its result and what was seen,
what became of each promise since the design was approved first, and the checks. Nothing here reads a sentence to find one of them out. article.py calls this, and kit.js shows what it gives.

  data-kit="cautions"             the lines of the top and each promise that did not pass, in the open
  data-kit="promises"             a fold with all promises, each with what was seen
  data-kit="edits" data-design="https://..."   one fold with the changed words of every edit, and above it the link to the article of the design
  data-kit="checks"               each check with what it proves and its result. Its name and its command stand in a fold
"""
import hashlib
import json
import re

from build import refuse
from changed import once
from ids import VOID

FORM = 'final/1'
PLACES = ('cautions', 'promises', 'edits', 'checks')
DESIGN = 'data-design'
# What DESIGN says where the design has no article that a link could lead to.
NO_ARTICLE = 'none'
PLACE = f'<div data-kit="edits" {DESIGN}="https://..."></div>'
IN_WORDS = f'Where the design has no article, write {DESIGN}="{NO_ARTICLE}", and let the sentence of each decision say what was approved and what is so now.'
# It named the edits of one decision, when each had a fold of its own.
OLD = 'data-edit'
# What a check shows that a reader has to know of: it did not hold, it did not run in this verification, or it is not there.
BAD = ('failed', 'none', 'contested', 'asked')
ASIDE = {'script', 'style', 'template', 'noscript', 'del', 'title'}
HIDES = re.compile(r'display\s*:\s*none|visibility\s*:\s*(?:hidden|collapse)|content-visibility\s*:\s*hidden|opacity\s*:\s*0(?:\.0*)?\s*(?:;|!|$)', re.I)


def facts_of(d, press):
    """The facts of a final gate, or None for the data of another one."""
    if not (press and press['gate'].startswith('final gate')):
        return None
    f = d.get('final')
    if not isinstance(f, dict) or f.get('form') != FORM:
        refuse('The data file of this final gate does not say what an article of it has to show.', 'An engine up to 0.1.6 wrote it, and nobody could tell which edit or which line of the top is missing on the page.',
               'Open the gate again with the engine that belongs to this page tool, and build from the file that it names. `bf harness check` says whether the two belong together.')
    text = lambda o, *keys: {k: str(o[k]) for k in keys}
    return {'which': [text(w, 'under', 'lines', 'of') for w in f.get('which', [])], 'lines': [str(x) for x in f['lines'] if str(x).strip()], 'promises': [text(p, 'id', 'result', 'seen', 'steps') for p in f['promises']],
            'edits': [{**text(e, 'id', 'what'), 'was_known': e['was_known'] is True, **{k: [str(x) for x in e[k]] for k in ('was', 'now')}} for e in f['edits']], 'checks': [text(c, 'proves', 'result', 'said', 'state') for c in f['checks']]}


def shut_by(n):
    """What keeps a reader from seeing what stands in this element until they do something, or at all."""
    word = next((a for a in ('hidden', 'popover', 'aria-hidden') if n.get(a) is not None and (a != 'aria-hidden' or n.get(a) == 'true')), '')
    if word:
        return f'<{n.tag}> with {word}'
    if HIDES.search(n.get('style') or ''):
        return f'<{n.tag}> with a style that hides it'
    return f'<{n.tag}>' if n.tag in ('details', 'dialog') else ''


def found_in(tree, is_final):
    """Each place of these on the page: the element, the elements that shut it, the point that it stands in, and all that stands around it.
    On the way each element of a final page is told whether it is hidden other than in a fold, where a reader does not find it."""
    out, left = [], [(tree.top, (), None, ())]
    while left:
        n, shut, point, around = left.pop()
        by = shut_by(n)
        shut, point = shut + ((by,) if by else ()), n if n.get('data-point') is not None else point
        n.hidden = is_final and any(x != '<details>' for x in shut)
        if is_final and n.get(OLD) is not None:
            refuse(f'{OLD}="{n.get(OLD)}" stands on the page, and the kit does not know it any more.', 'The changed words of all edits stand in one fold, and not in one for each decision.', f'Take it out everywhere. Write one sentence for each decision, and once {PLACE}.', n.line)
        if n.get('data-kit') in PLACES:
            out.append((n, shut, point, around + (n.tag,)))
        elif n.get(DESIGN) is not None:
            refuse(f'{DESIGN}="{n.get(DESIGN)}" stands on an element without data-kit="edits".', 'The link would stand nowhere.', f'Write {PLACE}.' if is_final else 'Take it out or rename it. Only the page of a final gate has that place.', n.line)
        left += [(k, shut, point, around + (n.tag,)) for k in reversed(n.kids) if not isinstance(k, str) and k.tag not in ASIDE]
    return out


def edits_at(n, point, facts):
    """What the one fold shows: every edit of the data file, and the link to the article of the design."""
    if not facts['edits']:
        refuse('data-kit="edits" stands on the page, and the data file holds no edit.', 'The reader would look for changes that there are not.', 'Take it out. No promise differs from the design as it was approved first.', n.line)
    if point is None:
        refuse('The changed words stand in no point.', 'They are read and marked with the point that they stand in, and it comes back when one of them changes.', 'Put the element inside a point, such as the one that says how many edits there are.', n.line)
    design = (n.get(DESIGN) or '').strip()
    if design != NO_ARTICLE and not re.fullmatch(r'https://[^\s"<>]+', design):
        refuse(f'{DESIGN} names no link: "{design[:80]}".' if design else f'data-kit="edits" does not say where the article of the design is.', 'The changes are marked there where they stand, so this page does not tell them a second time.',
               f'Write {DESIGN}="https://..." with the link of that article. {IN_WORDS}', n.line)
    shown, seen = [], {}
    for e in facts['edits']:
        # the log does not hold the text that was approved, so nobody can say which words changed
        if not e['was_known']:
            shown.append({'id': e['id'], 'what': 'unknown', 'title': '', 'rows': [[['same', x]] for x in e['now']], 'also': []})
        else:
            shown += [{**x, 'what': e['what']} for x in once([(e['id'], e['was'], e['now'])], seen)]
    return {'design': '' if design == NO_ARTICLE else design, 'all': shown}


def places_of(tree, facts, no_control_in):
    """What the kit writes at each place, and what of the facts is on the page. Each element keeps the hash of what stands there, so that its point comes
    back when that changes."""
    out, on = {}, set()
    for n, shut, point, around in found_in(tree, bool(facts)):
        kind = n.get('data-kit')
        if not facts:
            refuse(f'data-kit="{kind}" stands on the page, and the data is not that of a final gate.', 'It shows how a finished work was checked and what changed on the way, and only a final gate knows that.', 'Take it out, or give the data file that `bf gate open` names for the final gate.', n.line)
        inside = next((t for t in around if t in no_control_in | VOID), '')
        if inside:
            refuse(f'data-kit="{kind}" stands on or in <{inside}>.', 'It would not be shown, or a press in it would press that too.', 'Put it on an empty element of its own, such as <div>.', n.line)
        if any(not isinstance(k, str) or k.strip() for k in n.kids):
            refuse(f'The element with data-kit="{kind}" holds something already.', 'It would stand there as if it came from the data of the gate.', 'Leave that element empty, and put your own words beside it.', n.line)
        if kind in on:
            refuse(f'data-kit="{kind}" stands at two places.', 'Nothing has to be read twice.', 'Keep one, and link to it.', n.line)
        on.add(kind)
        # a fold is opened with a press. What is hidden in another way nobody finds
        hidden = next((x for x in shut if x != '<details>'), '')
        if hidden and kind != 'cautions':
            refuse(f'data-kit="{kind}" stands in {hidden}.', 'The reader would not know that it is there.', 'Put it into the page as it opens. It has a fold of its own.', n.line)
        if kind == 'cautions':
            if shut:
                refuse(f'data-kit="cautions" stands in {shut[0]}.', 'It holds what the reader has to know before they answer, so it stands in the open.', 'Put it outside of it, near the top.', n.line)
            out[kind] = {'lines': facts['lines'], 'which': facts['which'], 'promises': not_passed(facts)}
        elif kind == 'edits':
            out[kind] = edits_at(n, point, facts)
        else:
            out[kind] = facts[kind]
        n.written = hashlib.sha256(json.dumps(out[kind], ensure_ascii=False, sort_keys=True).encode('utf-8')).hexdigest()[:12]
    return out, on


def not_passed(facts):
    return [p for p in facts['promises'] if p['result'] != 'pass']


def missing(facts, on):
    """What of these the page does not show, as article.py lists it: what, which, and how to mend it."""
    edits = [] if 'edits' in on else [e['id'] for e in facts['edits']]
    bad = [c['said'].split(':')[0] for c in facts['checks'] if c['result'] in BAD]
    failed = [p['id'] for p in not_passed(facts)]
    top = [f'{len(facts["lines"])} lines'] * bool(facts['lines']) + failed
    return [
        ('edits of promises whose changed words stand nowhere', edits, f'Add {PLACE} once, inside a point: one fold with the words of all of them. Tell each decision behind them in one sentence. {IN_WORDS}'),
        ('place for what the reader has to know first: the lines of the top and each promise that did not pass', [] if 'cautions' in on else top, 'Add <div data-kit="cautions"></div> in the open, near the top.'),
        ('checks that did not hold, did not run or were not made', [] if 'checks' in on else bad, 'Add <div data-kit="checks"></div>.')]
