#!/usr/bin/env python3
"""Same reader: old and new answer alike on a machine that lacks the key, or its state folder, or both.

    i_same_reader.py OLD NEW

Each case takes something away from a machine of a project that syncs: the key is gone, empty, another one or no text, the
state folder is lost, a log was damaged or cut before that, or the machines parted. Then the commands of a session run, in
two orders, and what each says and leaves must be equal.
"""

import json, os, shutil, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import Comparison, Mask, World, copy_tree, masked, difference, in_one_order, read_tree, text_difference
from d_same_sync import Net, LOG, SECOND
WS = 'factory/spaces/log/events.jsonl'


def states(w):
    return [d for d in w.state.iterdir() if d.is_dir()]


def key(w):
    found = list(w.state.rglob('key'))
    assert found, 'no key below %s' % w.state
    return found[0]


def no_key(n):
    key(n.first).unlink()


def empty_key(n):
    key(n.first).write_text('')


def wrong_key(n):
    key(n.first).write_text('0123456789abcdef' * 4)


def unreadable_key(n):
    k = key(n.first)
    k.unlink()
    k.mkdir()


def bytes_key(n):
    key(n.first).write_bytes(b'\xff\xfe\x00')


def no_state(n):
    for d in list(n.first.state.iterdir()):
        shutil.rmtree(d) if d.is_dir() else d.unlink()


def lost(n):
    k = key(n.first)
    for f in list(k.parent.iterdir()):
        if f != k:
            shutil.rmtree(f) if f.is_dir() else f.unlink()


def edit(n, path, f):
    p = n.first.root / path
    p.write_bytes(f(p.read_bytes()))


def bad(d):
    l = d.decode().splitlines()
    v = json.loads(l[-2])
    v['at'] = '2020-01-01T00:00:00Z'
    l[-2] = json.dumps(v)
    return ('\n'.join(l) + '\n').encode()


def cut(d):
    return b''.join(d.splitlines(True)[:-2])


def torn(d):
    return d + b'{"seq":99,"ki'


def lost_bad(n):
    edit(n, LOG, bad)
    lost(n)


def lost_bad_both(n):
    edit(n, LOG, bad)
    edit(n, WS, bad)
    lost(n)


def lost_cut(n):
    edit(n, LOG, cut)
    lost(n)


def lost_cut_both(n):
    edit(n, LOG, cut)
    edit(n, WS, cut)
    lost(n)


def lost_torn(n):
    edit(n, LOG, torn)
    lost(n)


def lost_apart(n):
    n.adds('second', 'two')
    n.must('second', 'sync')
    n.adds('first', 'one')
    n.first.git('fetch', '-q')
    lost(n)


def lost_behind(n):
    n.adds('second', 'two')
    n.must('second', 'sync')
    n.first.git('fetch', '-q')
    lost(n)


def lost_unsent(n):
    n.adds('first', 'one')
    lost(n)


def lost_bad_unsent(n):
    n.adds('first', 'one')
    n.adds('first', 'more')
    edit(n, LOG, bad)
    lost(n)


def lost_no_remote(n):
    n.first.git('remote', 'remove', 'origin')
    lost(n)


def lost_no_ws(n):
    (n.first.root / WS).unlink()
    lost(n)


def lost_no_config(n):
    (n.first.root / 'factory/config.toml').write_text('project = \n')
    lost(n)


def lost_wrong(n):
    lost(n)
    wrong_key(n)


def lost_other_branch(n):
    n.first.git('switch', '-q', '-c', 'work')
    lost(n)


def bad_not_lost(n):
    edit(n, LOG, bad)


def whole(n):
    pass



CASES = [v for k, v in list(globals().items()) if callable(v) and getattr(v, '__module__', '') == __name__ and (k not in ('states', 'key', 'edit', 'bad', 'cut', 'torn'))]
TAKE = ['head', 'accept', '--quote', 'Take the log.']


def hook(kind, **more):
    return (['hook', kind], more)


GUARD = lambda n, cmd: json.dumps({'session_id': World.MAIN, 'cwd': str(n.first.root), 'hook_event_name': 'PreToolUse', 'tool_name': 'Bash', 'tool_input': {'command': cmd}})


def script(n):
    w = n.first
    say = lambda t: json.dumps({'session_id': World.MAIN, 'cwd': str(w.root), 'permission_mode': 'default', 'hook_event_name': 'UserPromptSubmit', 'prompt': t})
    start = json.dumps({'session_id': World.MAIN, 'cwd': str(w.root), 'hook_event_name': 'SessionStart', 'source': 'startup'})
    return [(['gate', 'list'], ''), (['guard'], GUARD(n, 'cat factory/policy.toml; rm -rf factory/spaces')), (['hooks', 'remove', 'nope'], ''), (['hook', 'session-start'], start), (['human-turn'], say('I have looked at it.')), (['status'], ''), (['doctor'], ''), (['init'], ''), (['intent', 'list'], ''), (['intent', 'new', 'x', '--quote', 'looked'], ''), (['gate', 'open', 'plan', '--kind', 'design'], ''), (['cleanup', 'add', 'copy', '/tmp/q', '--why', 'x'], ''), (['cleanup', 'list'], ''), (['next'], ''), (['verify', 'start', 'x'], ''), (['policy', 'show'], ''), (['log', 'show'], ''), (['waiting'], ''), (['duty', 'list'], ''), (['sync', '--check'], ''), (['human-turn'], say('Take the log.')), (TAKE, ''), (['hooks', 'remove', 'nope'], ''), (['sync'], ''), (TAKE, ''), (['status'], ''), (['sync'], ''), (['doctor'], '')]


def main():
    c = Comparison('Same reader')
    place = c.work / 'place'
    template = c.work / 'template'
    n = Net(place, c.old)
    n.make()
    for w in ('one', 'two'):
        n.adds('first', w)
    n.must('first', 'sync')
    copy_tree(place, template)
    now = n.first.now
    words = set()
    for case in CASES:
        copy_tree(template, place)
        m = Net(place, c.old)
        m.first.now = m.second.now = m.reader.now = now
        case(m)
        then = m.first.now
        made = c.work / 'made'
        copy_tree(place, made)
        first = read_tree(made)
        got = []
        for order in range(2):
            got.append([])
        for order in range(2):
            for side, engine in enumerate((c.old, c.new)):
                copy_tree(made, place)
                m = Net(place, engine)
                m.first.now = then
                steps = script(m)
                if order:
                    steps = steps[20:22] + steps[2:3] + steps[7:10] + steps[20:]
                mask = Mask()
                [mask(k + first[k]) for k in sorted(first)]
                said = []
                for args, stdin in steps:
                    m.first.now += 1
                    code, out, err = m.first.bf(*args, stdin=stdin)
                    note = '\n'.join((p.read_text(errors='replace') for p in sorted(m.first.state.rglob('log-told.json'))))
                    # The names of the messages in the note lie in the order of random words. The logs name them in the order in
                    # which they came, so each gets its number there.
                    for path in (LOG, WS):
                        if (m.first.root / path).is_file():
                            mask((m.first.root / path).read_text(errors='replace'))
                    answer = mask('code %d\n-- out\n%s\n-- err\n%s' % (code, out, err))
                    said.append(('bf ' + ' '.join(args), '%s\n-- told\n%s' % (answer, mask(in_one_order(note, mask)))))
                    if side == 0:
                        words.add(said[-1][1])
                got[order].append((said, masked(read_tree(place), mask)))
        for order in range(2):
            (a, ta), (b, tb) = got[order]
            for (name, x), (_, y) in zip(a, b):
                c.count('commands')
                if x != y:
                    c.differs('%s (%d): %s' % (case.__name__, order, name), text_difference(x, y))
            d = difference(ta, tb)
            if d:
                c.differs('%s (%d): the files' % (case.__name__, order), d)
        c.count('cases')
    c.count('different answers', len(words))
    c.end({'cases': 15, 'commands': 500, 'different answers': 100})


main()
