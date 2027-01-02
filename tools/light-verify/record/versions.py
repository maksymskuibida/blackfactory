"""Builds the articles that versions.js reads. Each case is a row of versions, with the one that got a yes. Usage: versions.py ARTICLE.PY SCRATCH_DIR [VERSION DESIGN.MD]"""
import hashlib
import json
import random
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

tool, work = sys.argv[1], Path(sys.argv[2])
TAIL = ' The desk is open on every working day of the week, and who comes late is still helped.'
STYLE = '<style>:root{--bg:#fbf8f3;--fg:#22201c}@media (prefers-color-scheme:dark){:root{--bg:#171513;--fg:#ece7df}}body{margin:0 auto;max-width:720px;padding:16px;background:var(--bg);color:var(--fg);font:17px/1.6 Georgia,serif}</style>'


TURNED = ['You see the name of the tool, its picture and the day on which it is due.', 'You see the picture of the tool, its name and the day on which it is due.', 'You see the day on which it is due, the picture of the tool and its name.']
BACK = ['When a tool comes back, the next member on the list gets an e-mail within ten minutes.', 'The next member on the list gets an e-mail within ten minutes when a tool comes back.', 'Within ten minutes after a tool comes back, an e-mail goes to the next member on the list.']
DECISIONS = ['', '<li data-version="2">Nine.</li>', '<li data-version="3">A clock.</li>', '<li data-version="4">A card.</li>']


# A sample screen of three columns: two cells change, then the yes, then names stand in the cells, and then a row goes.
SCREEN = [f'<h2>The week</h2><table><tr><th></th><th>1</th><th>2</th></tr>{rows}</table><p>The desk prints it.{TAIL}</p>' for rows in (
    '<tr><th>17</th><td>free</td><td>free</td></tr><tr><th>18</th><td>taken</td><td>free</td></tr>',
    '<tr><th>17</th><td>taken</td><td>free</td></tr><tr><th>18</th><td>taken</td><td>taken</td></tr>',
    '<tr><th>17</th><td>Anna K.</td><td>free</td></tr><tr><th>18</th><td>Cleo M.</td><td>Dan W.</td></tr>',
    '<tr><th>17</th><td>Anna K.</td><td>free</td></tr>')]
HEAD = '<div data-kit="key"></div><div data-kit="news"></div>'


def page(points, head=HEAD):
    body = '\n'.join(f'<div data-point="{i}"{f" data-promise={chr(34)}{p}{chr(34)}" if p else ""}>{t}</div>' for i, (t, p) in points.items())
    return f'<title>Bookings</title>{STYLE}<h1>Bookings</h1><div data-kit="bar"></div>{head}\n{body}\n<p data-point="rest" data-promise="P-1">The rest.</p><div data-kit="everything"></div>'


def build(name, versions, yes=0, kept=5, lost=(), chat=0):
    """`versions`: (article, text of P-1) of each. `yes`: the version that was approved. `kept`: how many rows the data has. `lost`: versions without a text.
    `chat`: a version of which only the gate's own page was shown, and that got the yes."""
    at = work / name
    at.mkdir(parents=True, exist_ok=True)
    rows = []
    for n, (html, promise) in enumerate(versions, 1):
        promise = promise if isinstance(promise, dict) else {'P-1': promise}
        d = {'title': 'Bookings', 'version': n, 'sections': [{'name': 'Promises', 'items': [{'id': i, 'kind': 'promise', 'approve': True, 'text': t} for i, t in promise.items()]}],
             'press': {'gate': f'design gate plan of shop, round {n}', 'note': 'Note:', 'promises': len(promise)}}
        gone = {i: t for i, t in promise.items() if i.startswith('chg-')}
        if gone:
            d['sections'][0]['items'] = [x for x in d['sections'][0]['items'] if x['id'] not in gone]
            d['sections'].insert(0, {'name': 'Open list', 'items': [{'id': i, 'kind': 'change', 'text': f'{i[4:]} is gone since you last approved.', 'facts': [{'k': 'was', 'label': 'Approved text', 'value': t}]} for i, t in gone.items()]})
            d['removed'] = [{'id': i[4:], 'item': i} for i in gone]
        if chat and n > chat:
            rows[chat - 1].update(none='no_article', yes='this')
            d['approved_page'] = {'none': 'no_article'}
        if rows:
            d['versions_before'] = [{k: v for k, v in r.items() if k in ('version', 'round', 'at') or (r['version'] not in lost and k != 'none') or (r['version'] in lost and k == 'none')} for r in rows[-kept:]]
        if yes and n > yes:
            d['approved_page'] = {'file': rows[yes - 1]['file'], 'sha256': rows[yes - 1]['sha256']}
        c = hashlib.sha256(json.dumps(d, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest()[:8]
        d['press'].update({w: f"I {w} the {d['press']['gate']}, content {c}." for w in ('approve', 'reject')}, content=c)
        (at / f'{n}.json').write_text(json.dumps(d, ensure_ascii=False))
        (at / f'{n}.html').write_text(html)
        o = subprocess.run([sys.executable, '-I', tool, str(at / f'{n}.html'), str(at / f'{n}.json'), '--name', 'page', '--out', str(at / f'v{n}')], capture_output=True, text=True)
        (at / f'said{n}.txt').write_text(o.stdout + o.stderr)
        if o.returncode:
            sys.exit(f'{name} {n}: {o.stderr}')
        m = (at / f'v{n}/page/manifest.json').read_bytes()
        h = hashlib.sha256(m).hexdigest()
        (at / f'shown-{h[:16]}.json').write_bytes(m)
        rows.append({'version': n, 'round': n, 'at': f'2026-12-{10 + n}T12:00:00Z', 'file': f'shown-{h[:16]}.json', 'sha256': h, 'points': {p['id']: p['h'] for p in json.loads(m)['points']}, 'none': 'not_kept', **({'yes': 'this'} if n == yes else {})})


def four(n):
    """One article in its four versions. The second is approved."""
    pick = lambda *l: l[n - 1]
    p = {
        'keep': (f'<h2>A slot is kept</h2><p>We keep it for {pick("an hour", "an evening", "two days", "one week")}.{TAIL}</p>', ''),
        'early': (f'<p>The list opens at {pick("eight", "nine", "nine", "nine")} in the morning.{TAIL}</p>', ''),
        'back': (f'<p>A visit lasts {pick("ten", "ten", "twelve", "ten")} minutes.{TAIL}</p>', ''),
        'same': (f'<p>One slot goes to one person.</p>', 'P-1'),
        'both': (f'<p>The clock {pick(*["stays"] * 3, "runs down")}.{TAIL}</p>', 'P-1'),
        'drawn': (f'<p>The desk: <svg width="20" height="20"><circle r="{pick(4, 4, 4, 8)}"/></svg></p>', ''),
        'anew': ('<p>' + pick(*['Old bookings move to a list.'] * 2, *['The search finds each visit by its name.'] * 2) + '</p>', ''),
        'by-hand': (f'<p>It costs {pick("five", "five", "six", "<del>five</del> <ins>six</ins>")} euros{pick("", "", "", " <ins>at most</ins>")}.{TAIL}</p>', ''),
        'quiet': ('<p>Nothing here ever changes.</p>', ''),
    }
    if n > 2:
        p['came'] = (f'<p>Who has no phone gets a {pick("", "", "letter", "card")}.{TAIL}</p>', '')
    if n < 3:
        p['went'] = ('<p>The list can be saved.</p>', '')
    return p


def approved_or_not(n):
    """What must never read as approved, in four versions of which the second got the yes: the article and its promises."""
    pick = lambda *l: l[n - 1]
    later = pick('', '', ' We lend ladders, hoses and old saws to members. We sell it.', ' We lend ladders to members. We sell it.')
    p = {
        'middle': (f'<p>The shelf is open.{TAIL}{later}</p>', 'P-2'),
        'rests': (f'<p>A tool is clean.{TAIL}</p>', pick('P-1', 'P-1', 'P-1 P-3', 'P-1 P-3')),
        'returns': (f'<p>A {pick("red", "red", "", "blue")} label shows the number.{TAIL}</p>', ''),
    }
    if n == 3:
        del p['returns']
    if n > 2:
        p['newer'] = ('<p>Who is late pays nothing.</p>', 'P-4')
    said = {'P-1': 'Two people cannot book the same slot.', 'P-2': f'The shelf is open on every working day of the week, also while the desk is closed, and who comes late is helped on the next day.{later}'}
    if n > 2:
        said.update({'P-3': f'A tool is cleaned {pick("", "", "once a month", "once a week")} by the desk.', 'P-4': f'A late member gets a {pick("", "", "letter", "card")} and pays nothing.'})
    items = ''.join(f'<li data-version="2">{t}</li>' for t in ('The label has a number.', f'The shelf opens {pick("", "early", "late", "late")}.')) + ('<li data-version="3">Late is free.</li>' if n > 2 else '')
    return page(p, HEAD + (f'<h2 class="n"><span data-kit="decisions"></span></h2><ol>{items}</ol>' if n > 1 else '')), said


def tables(seed, versions, columns):
    """A sample screen that is a table, with a sentence on each side. By chance cells get other words, and rows come, go and are emptied. The same seed gives the same."""
    r = random.Random(seed)
    some = lambda: ' '.join(r.choice('taken free yours Anna Ben K S 17 18'.split()) for _ in range(r.choice([0, 1, 2, 4, 4])))
    rows, ends, out = [[some() for _ in range(columns)] for _ in range(4)], ['You see the week', 'They press free and then Book'], []
    for _ in range(versions):
        cells = ''.join('<tr>' + ''.join(f'<td>{c}</td>' for c in row) + '</tr>' for row in rows)
        out.append((page({'x': (f'<p>{ends[0]}.{TAIL}</p><table>{cells}</table><p>{ends[1]}.{TAIL}</p>', '')}), P1.format('')))
        rows = [row[:] for row in rows]
        how = r.random()
        if how < .15:
            rows.insert(r.randrange(len(rows) + 1), [some() for _ in range(columns)])
        elif how < .3 and len(rows) > 2:
            del rows[r.randrange(len(rows))]
        elif how < .7:
            for _ in range(r.choice([1, 1, 1, 3])):
                row, at = r.choice(rows), r.randrange(columns)
                words = row[at].split()
                row[at] = ' '.join([*words[:1], r.choice(['late', 'Cleo']), *words[2:]]) if r.random() < .8 else some()
        if r.random() < .5:
            ends[r.randrange(2)] = r.choice(['You see one day', 'They press taken and then Book', 'You see the week'])
    return out


def by_chance(seed, versions):
    """Points and promises whose words are put in, taken out, replaced and moved by chance from one version to the next. The same seed gives the same."""
    r = random.Random(seed)
    some = lambda n: [r.choice('the a desk tool member loan day week list card red blue open late early sells lends and or not , . one two'.split()) for _ in range(n)]

    def edit(words):
        words = words[:]
        for _ in range(r.choice([0, 0, 1, 1, 2, 3])):
            how, i, n = r.random(), r.randrange(len(words) + 1), r.randint(1, 7)
            taken = words[i:i + n]
            if how < .4:
                words[i:i] = some(n)
            else:
                words[i:i + n] = [] if how < .7 or how >= .9 else some(r.randint(1, 4))
            if how >= .9:
                at = r.randrange(len(words) + 1)
                words[at:at] = taken
        return words or ['one']
    count = 30
    texts, said, ties, out = [some(r.randint(12, 50)) for _ in range(count)], [some(r.randint(8, 24)) for _ in range(count)], [{i} for i in range(count)], []
    for v in range(versions):
        if v:
            texts, said = [edit(t) for t in texts], [edit(t) for t in said]
            ties = [t ^ {r.randrange(count)} if r.random() < .3 else t for t in ties]
        there = [i for i in range(count) if not v or r.random() > .12]
        points = {f'p{i}': (f'<p>{" ".join(texts[i])}</p>', ' '.join(f'P-{t + 10}' for t in sorted(ties[i]))) for i in there}
        points['others'] = ('<p>Others.</p>', ' '.join(f'P-{t + 10}' for t in range(count) if not any(t in ties[i] for i in there)))
        out.append((page(points), {'P-1': 'Nobody waits.', **{f'P-{i + 10}': ' '.join(t) for i, t in enumerate(said)}}))
    return out


P1 = 'Two people cannot book the same slot{}.'
promises = [P1.format(x) for x in ('', '', ' on one day', ' in one week')]
SMALL = lambda said, **k: (page({'x': (f'<p>It is open {said}.{TAIL}</p>', '')}, **k), P1.format(''))
DAYS = ['on Monday', 'on Monday and Tuesday', 'on Monday and Tuesday, also late', 'on Monday and Tuesday, also late at night', 'on Monday and Tuesday, also very late at night', 'on Monday and Tuesday, also very late at night by phone',
        'each Monday and Tuesday, also very late at night by phone', 'each Monday and Tuesday, also very late at night by phone or letter']
cases = {
    'four': ([(page(four(n), HEAD + (f'<h2 class="n"><span data-kit="decisions"></span></h2><ol>{"".join(DECISIONS[:n])}</ol>' if n > 1 else '')), promises[n - 1]) for n in (1, 2, 3, 4)], {'yes': 2}),
    'no-yes': ([SMALL(x) for x in DAYS[:3]], {}),
    'no-place': ([SMALL(x, head='') for x in DAYS[:2]], {'yes': 1}),
    'many': ([SMALL(x) for x in DAYS], {'yes': 1}),
    'blocks': ([approved_or_not(n) for n in (1, 2, 3, 4)], {'yes': 2}),
    **{f'chance{k}': (by_chance(k, n), {'yes': yes}) for k, n, yes in ((1, 3, 1), (2, 4, 2), (3, 5, 3), (4, 4, 1), (5, 5, 2))},
    **{f'table{k}': (tables(k, 2 + k % 3, 2 + k % 2), {'yes': 1 + k % 2}) for k in range(1, 25)},
    'screen': ([(page({'x': (SCREEN[n], '')}), P1.format('')) for n in range(4)], {'yes': 2}),
    'some-by-hand': ([(page({'x': (t, '')}), P1.format('')) for t in (SCREEN[1], SCREEN[2].replace('<td>Anna', '<td data-was="taken">Anna'))], {'yes': 1}),
    'chat': ([SMALL(x) for x in DAYS[:4]], {'chat': 3, 'lost': (3,)}),
    'turned': ([(page({'x': (f'<p>{t}</p>', ''), 'y': (f'<p>{u}</p>', '')}), P1.format('')) for t, u in zip(TURNED, BACK)], {'yes': 1}),
    'gap': ([SMALL(x) for x in DAYS[:4]], {'yes': 1, 'lost': (2,)}),
    'gone': ([(page({'x': (f'<p>There is {"a" if n < 2 else "no"} clock.{TAIL}</p>' + ('<div data-item="chg-P-2"></div>' if n > 1 else ''), 'P-1 P-2' if n < 2 else 'P-1')}), {'P-1': P1.format(''), 'P-2' if n < 2 else 'chg-P-2': 'The clock stays.'}) for n in (1, 2, 3)], {'yes': 1}),
    'twice': ([SMALL(x) for x in ('early', 'early late', 'early late late')], {'yes': 1}),
}
if len(sys.argv) > 3:
    # for versions-engine.sh: one version of the case "blocks" as an article and the records of a design
    html, said = approved_or_not(int(sys.argv[3]))
    (work / 'article.html').write_text(html)
    Path(sys.argv[4]).write_text('# Bookings\n\n## 1. Promises\n\n' + ''.join(f'- {i} | promise | {t}\n' for i, t in said.items()))
    sys.exit()
with ThreadPoolExecutor(4) as pool:
    list(pool.map(lambda kv: build(kv[0], kv[1][0], **kv[1][1]), cases.items()))
