"""The command line: unitconv VALUE FROM TO, or unitconv --list."""

import sys
from decimal import Decimal, InvalidOperation

from . import convert

USAGE = "usage: unitconv VALUE FROM TO | unitconv --list"


def main(argv, out=None, err=None):
    out = out or sys.stdout
    err = err or sys.stderr
    if argv == ["--list"]:
        for unit in convert.units():
            print(unit, file=out)
        return 0
    if len(argv) != 3:
        print(USAGE, file=err)
        return 2
    raw, src, dst = argv
    try:
        value = Decimal(raw)
    except InvalidOperation:
        print("not a number: " + raw, file=err)
        return 2
    try:
        result = convert.convert(value, src, dst)
    except convert.UnknownUnit as exc:
        print("unknown unit: " + str(exc), file=err)
        return 2
    except convert.MixedKinds as exc:
        print("cannot convert between kinds: " + str(exc), file=err)
        return 2
    print(convert.render(result), file=out)
    return 0
