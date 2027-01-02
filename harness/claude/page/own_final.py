"""The engine's own page of a final gate, made readable: build.py calls this on the data it shaped, when the data file of the gate holds the facts "final".

A row that shows an edit of a promise shows the changed words alone, after the reason, and both whole texts stand in one fold. The words are those of the net
edit that the facts hold, from the text approved first to the one now, so that this page says what an article of the gate says. changed.py finds them. An edit
that no row is about gets a row in the closed section of what was answered. Who did a thing, the pins that a move wrote and the pointers beside them stand in a
fold of their own, and a row whose id holds a hash shows no id."""
import re

from changed import POINTERS, once, texts_of

SHOWS = ('change', 'fix')
TEXTS = ('was', 'was-part', 'now', 'now-part')
# An id that the engine made of a hash: of a fix, and of a row whose own id was too long.
FIX = re.compile(r'^fix-(.+)-[0-9a-f]{12}$')
# The first line of an item as the log keeps it starts with its id and kind, which say nothing here.
LEAD = re.compile(r'^- \S+ \| [^|]+ \| ')
# A record id that ends in a hash, as a move gives to what was written by hand.
HASHED = re.compile(r'[0-9a-f]{8}')
HERE = 'edit.'


def mend(data, facts, answered, words):
    """`data` is changed in place. `facts` is the part "final" of the data file, `answered` the number of the section of what was answered, or None."""
    edits = {str(e['id']): e for e in facts.get('edits', [])}
    seen, shown = {}, set()
    for item, by_engine in rows_of(data):
        promise = promise_of(item)
        if item['kind'] in SHOWS and any(f['k'] in TEXTS for f in item.get('facts', [])):
            show(item, promise, edits.get(promise), seen, shown, words)
        tidy(item, by_engine)
    left = [e for i, e in edits.items() if i not in shown]
    if left:
        if answered is None:
            data['sections'].insert(1, {'name': words['chgSection'], 'note': '', 'folded': True, 'groups': []})
            answered = 1
        section = data['sections'][answered]
        section['note'] = ''
        items = []
        for e in left:
            item = {'id': HERE + e['id'], 'kind': 'change', 'text': words['chg' + e['what'].capitalize()].replace('{id}', e['id']), 'label': e['id']}
            if e.get('was_known'):
                show(item, e['id'], e, seen, shown, words)
            else:
                item.update(changed={'title': words['chgUnknown'], 'rows': [], 'also': []}, full={'was': [], 'now': e['now']})
            items.append(item)
        if not section['groups']:
            section['groups'] = [{'id': '', 'name': '', 'note': '', 'items': []}]
        section['groups'][-1]['items'] += items


def rows_of(data):
    """The items in the order of the page, so that a change is shown where it is met first, each with whether the engine wrote it."""
    return [(it, n in data['engine']) for n, s in enumerate(data['sections']) for g in s['groups'] for it in g['items']]


def promise_of(item):
    own = next((f['value'] for f in item.get('facts', []) if f['k'] == 'id'), item['id'])
    fix = FIX.match(own)
    return fix.group(1) if fix else re.sub(r'^(chg-|answer\.)', '', own)


def show(item, promise, edit, seen, shown, words):
    """Puts the changed words on a row in place of its two texts."""
    # the log does not hold the approved text, so nobody can say which words changed: the row keeps what it has
    if edit and not edit.get('was_known'):
        shown.add(promise)
        return
    was, now = (edit['was'], edit['now']) if edit else ([LEAD.sub('', x) for x in side] for side in texts_of(item))
    if not was and not now:
        return
    item['facts'] = [f for f in item.get('facts', []) if f['k'] not in TEXTS]
    # the reason first: the changed words stand right under it
    why = [f for f in item['facts'] if f['k'] == 'why']
    item['why'] = why
    item['facts'] = [f for f in item['facts'] if f['k'] != 'why']
    # only a net edit says of two rows that they show the same: without one, such as of a text put back, each row shows its own two texts
    again = bool(edit) and promise in shown
    shown.add(promise)
    # a step between two texts, of which the later one was not kept: against nothing it would read as a promise taken out
    if not edit and not now:
        item['changed'] = {'title': words['chgStepGone'], 'rows': [], 'also': []}
        return
    if again:
        item['changed'] = {'title': '', 'rows': [], 'also': [], 'again': True}
        return
    got = once([(promise, was, now)], seen if edit else {})[0]
    item['changed'] = {'title': got['title'], 'rows': got['rows'], 'also': got['also']}
    item['full'] = {'was': was, 'now': now}


def tidy_engine(data):
    """The same for the page of any other gate: who did a thing stands in a fold. The hash of a row stays, because it says the same as before."""
    for s in data['sections']:
        for item in (it for g in s['groups'] for it in g['items'] if s.get('engine')):
            tidy(item, True)


def tidy(item, by_engine):
    """Takes out of the open text what only the engine wrote there to keep track: who, pins and pointers. All of it stays in a fold."""
    facts = item.get('facts', [])
    moved = any(f['k'] == 'pins' for f in facts)
    # a `who` that an author wrote in a record is covered by a yes, so it stays in the open
    own_who = by_engine and not item.get('approve')
    hidden = [f for f in facts if (f['k'] == 'who' and own_who) or f['k'] == 'pins' or (f['k'] == 'from' and (moved or HASHED.search(f['value'])))]
    item['facts'] = [f for f in facts if f not in hidden]
    kept = [f'{f["label"]}: {f["value"]}' for f in hidden]
    if moved:
        for key in ('text', 'more', 'state'):
            if key in item and POINTERS.search(item[key]):
                kept.append(item[key])
                item[key] = POINTERS.sub('', item[key])
        for f in item['facts']:
            if POINTERS.search(f['value']):
                kept.append(f'{f["label"]}: {f["value"]}')
                f['value'] = POINTERS.sub('', f['value'])
    if kept:
        item['sources'] = kept
    if FIX.match(item['id']):
        item['label'] = FIX.match(item['id']).group(1)
    elif '~' in item['id']:
        item['label'] = ''
    elif item['kind'] in SHOWS and promise_of(item) != item['id']:
        item['label'] = promise_of(item)
