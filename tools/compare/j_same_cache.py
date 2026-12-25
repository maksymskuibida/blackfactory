#!/usr/bin/env python3
"""Same cache: each engine goes on with the caches that the other one wrote, and writes caches of the same shape.

    j_same_cache.py OLD NEW

One session of commands runs four times: with one engine, with the other, and with the two in turn, in both orders.
"""

import json, os, re, sys
from pathlib import Path
sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import Comparison, Mask, World, copy_tree, masked, difference, read_tree, text_difference
from d_same_sync import Net


def caches(w):
    out = {}
    for p in sorted(w.state.rglob('*')):
        if p.is_file() and re.search('cache|memo|replay', str(p.relative_to(w.state))):
            t = p.read_text(errors='replace')
            docs = []
            for line in t.splitlines():
                try:
                    docs.append(json.loads(line))
                except ValueError:
                    pass
            out[re.sub('[0-9a-f]{12,}', 'ID', str(p.relative_to(w.state)))] = docs
    return out


def shape(v):
    if isinstance(v, dict):
        return {k: shape(x) for k, x in sorted(v.items())}
    if isinstance(v, list):
        return [shape(x) for x in v]
    return type(v).__name__


def steps(n):
    say = lambda t: ('human', t)
    yield say('I have looked at it.')
    yield ['status']
    yield ['next']
    yield ['cleanup', 'add', 'copy', '/tmp/a', '--why', 'x']
    yield ['gate', 'list']
    yield say('I am away now, go on alone.')
    yield ['gate', 'open', 'plan', '--kind', 'design']
    yield ['page', 'set', 'gate-plan', 'https://pages.example.invalid/plan']
    yield say('Yes, the design is right, approved.')
    yield ['gate', 'approve', 'plan', '--quote', 'Yes, the design is right, approved.']
    yield ['status']
    yield say('Please make an intent named second.')
    yield ['intent', 'new', 'second', '--quote', 'make an intent named second']
    yield ['intent', 'list']
    yield ['status']
    yield ['decision', 'list']
    yield ['audit']
    yield ['sync']
    yield ['status']


def main():
    c = Comparison('Same cache')
    place, start = (c.work / 'place', c.work / 'start')
    n = Net(place, c.old)
    n.make()
    copy_tree(place, start)
    now = n.first.now
    engines = {'old only': lambda i: c.old, 'new only': lambda i: c.new, 'old, new': lambda i: (c.old, c.new)[i % 2], 'new, old': lambda i: (c.new, c.old)[i % 2]}
    got = {}
    for name, pick in engines.items():
        copy_tree(start, place)
        m = Net(place, c.old)
        m.first.now = now
        first = read_tree(place)
        mask = Mask()
        [mask(k + first[k]) for k in sorted(first)]
        said = []
        for i, step in enumerate(steps(m)):
            m.first.engine = pick(i)
            m.first.now += 1
            r = m.first.human(step[1]) if step[0] == 'human' else m.first.bf(*step)
            cs = caches(m.first)
            c.count('caches seen', len(cs))
            said.append((' '.join(step), mask('%s\n%s\n%s' % r), json.dumps({k: shape(v) for k, v in cs.items()}, indent=1), r[0]))
        got[name] = (said, masked(read_tree(place), mask))
    base = got['old only']
    print('codes', [s[3] for s in base[0]])
    print('caches', list(json.loads(base[0][-1][2])))
    for name in list(engines)[1:]:
        for a, b in zip(base[0], got[name][0]):
            c.count('commands')
            if a[1] != b[1]:
                c.differs(name + ': ' + a[0], text_difference(a[1], b[1]))
            if a[2] != b[2]:
                c.differs(name + ': the shape of a cache after ' + a[0], text_difference(a[2], b[2]))
        d = difference(base[1], got[name][1])
        if d:
            c.differs(name + ': the files', d)
    c.end({'commands': 50, 'caches seen': 100})


main()
