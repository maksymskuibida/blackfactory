"""The changed words of an edited text, and nothing else: what two texts say alike is left out, or cut short where it stands beside a change.

It is the one place where a page of a gate compares what was approved with what is so now. It knows no page: it takes the lines of both texts
and gives rows, and the page that shows them writes the markup.

A row is one line that differs, as a list of pieces [kind, words]. The kinds are SAME, GONE and NEW, and a cut stands as CUT in the words of a SAME piece.
The words are those of the texts, but for pointers into an older record, such as [R-12 3-4], and the word "more:" before a detail, which say nothing to a reader.
"""
import difflib
import re

SAME, GONE, NEW, CUT = 'same', 'gone', 'new', '\u2026'
# The words that stay beside a change on each side.
AROUND = 9
# How much of two lines has to be alike before their words are held against each other. Below it both stand whole.
ALIKE = 0.35
# Of an equal stretch between two changes that is shorter than this, nobody reads that it is equal: it goes with the changes.
ISLAND = 3
TITLE = 140
POINTER = r'\[[A-Z]+-\d+ (?:[\d, -]+|field [^\]]+|all)\]'
POINTERS = re.compile(r'\s*' + POINTER)
# A part of an item that holds pointers and nothing else.
ONLY_POINTERS = re.compile(r'(?:pins|from|see):\s*(?:(?:' + POINTER + r'|[A-Z]+-\d+(?: [\d, -]+)?)[\s,;]*)+')


def told(lines):
    """The lines as a reader gets them: without pointers, without a line that held nothing else, and without the word that a record writes before a detail."""
    out = [re.sub(r'^more: ', '', ' '.join(POINTERS.sub('', x).split())) for x in lines if not ONLY_POINTERS.fullmatch(x.strip())]
    return [x for x in out if x]


def alike(a, b):
    return difflib.SequenceMatcher(None, a.split(), b.split(), False).ratio()


def short(words, ends):
    """An equal stretch: whole when it is short, else its first words and those before the next change. A line that starts with it is known by its first words.
    `ends` says whether the line ends with it."""
    left, right = AROUND, 0 if ends else AROUND
    if len(words) <= left + right + 1:
        return ' '.join(words)
    return ' '.join([*words[:left], CUT, *(words[-right:] if right else [])])


def pieces(was, now):
    """One line against another, as a row."""
    a, b = was.split(), now.split()
    match = difflib.SequenceMatcher(None, a, b, False)
    if not a or not b or match.ratio() < ALIKE:
        return [[kind, ' '.join(words)] for kind, words in ((GONE, a), (NEW, b)) if words]
    runs = []       # [is equal, gone or equal words, new words]
    ops = match.get_opcodes()
    for n, (op, i, j, k, l) in enumerate(ops):
        same = op == 'equal'
        beside = [max(x[2] - x[1], x[4] - x[3]) for x in ops[max(n - 1, 0):n] + ops[n + 1:n + 2]]
        island = same and 0 < n < len(ops) - 1 and j - i < ISLAND and min(beside) >= ISLAND
        if runs and not runs[-1][0] and (island or not same):
            runs[-1][1] += a[i:j]
            runs[-1][2] += b[k:l]
        else:
            runs.append([same, a[i:j], b[k:l]])
    row = []
    for n, (same, x, y) in enumerate(runs):
        if same:
            row.append([SAME, short(x, n == len(runs) - 1)])
        else:
            row += [[kind, ' '.join(words)] for kind, words in ((GONE, x), (NEW, y)) if words]
    return row


def pairs(was, now):
    """The lines of a stretch that differs, each with the one it became. A line that became none or came from none stands alone."""
    if len(was) == len(now) == 1:
        return [(was[0], now[0])]
    out, left = [], list(was)
    for y in now:
        at = next((n for n, x in enumerate(left) if alike(x, y) >= ALIKE), None)
        if at is not None:
            out += [(x, '') for x in left[:at]] + [(left[at], y)]
            del left[:at + 1]
        else:
            out.append(('', y))
    return out + [(x, '') for x in left]


def rows(was, now):
    """What differs between two texts, given as their lines. Equal lines are left out."""
    a, b = told(was), told(now)
    out = []
    for op, i, j, k, l in difflib.SequenceMatcher(None, a, b, False).get_opcodes():
        if op != 'equal':
            out += [pieces(x, y) for x, y in pairs(a[i:j], b[k:l])]
    return out


def texts_of(item):
    """Both texts of an item of the page data that shows a change: the sentence, then each part on a line of its own."""
    of = lambda key: [f['value'] for f in item.get('facts', []) if f['k'] in (key, key + '-part')]
    return of('was'), of('now')


def title_of(lines):
    name = (told(lines) or [''])[0]
    return name if len(name) <= TITLE else re.sub(r'\s+\S*$', '', name[:TITLE]) + ' ' + CUT


def once(edits, seen):
    """The edits as one place shows them. Each is (id, lines before, lines now). `seen` holds, for the whole page, each row that was shown and the id it
    was shown under: a row that stands there already is not shown again, and `also` names where it stands. `title` is the sentence that the text begins
    with, and it is empty where a row tells that sentence with its changed words."""
    out = []
    for iid, was, now in edits:
        new, also = [], []
        for row in rows(was, now):
            key = str(row)
            if key not in seen:
                seen[key] = iid
                new.append(row)
            elif seen[key] not in (iid, *also):
                also.append(seen[key])
        is_told = new and told(was)[:1] != told(now)[:1]
        out.append({'id': iid, 'title': '' if is_told else title_of(now or was), 'rows': new, 'also': also})
    return out
