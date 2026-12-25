"""Conversion by a table of factors to one base unit for each kind."""

from decimal import ROUND_HALF_EVEN, Decimal

LENGTH = {
    "m": Decimal("1"),
    "km": Decimal("1000"),
    "mi": Decimal("1609.344"),
    "ft": Decimal("0.3048"),
}
MASS = {
    "kg": Decimal("1"),
    "g": Decimal("0.001"),
    "lb": Decimal("0.45359237"),
}
KINDS = {"length": LENGTH, "mass": MASS}

PLACES = 3


class UnknownUnit(ValueError):
    """The unit is not in any table."""


class MixedKinds(ValueError):
    """The two units measure different things."""


def kind_of(unit):
    for kind, table in KINDS.items():
        if unit in table:
            return kind
    raise UnknownUnit(unit)


def units():
    """Every supported unit, sorted."""
    return sorted(u for table in KINDS.values() for u in table)


def convert(value, src, dst):
    """Convert a Decimal from one unit to another of the same kind."""
    if kind_of(src) != kind_of(dst):
        raise MixedKinds(src + " and " + dst)
    table = KINDS[kind_of(src)]
    return value * table[src] / table[dst]


def render(value, places=PLACES):
    """The number as text with a fixed count of decimals."""
    step = Decimal(1).scaleb(-places)
    return str(value.quantize(step, rounding=ROUND_HALF_EVEN))
