import io
import subprocess
import sys
import unittest
from decimal import Decimal

from unitconv import cli, convert


def run(*argv):
    out, err = io.StringIO(), io.StringIO()
    code = cli.main(list(argv), out, err)
    return code, out.getvalue(), err.getvalue()


class ConvertTests(unittest.TestCase):
    def test_km_to_miles_has_three_decimals(self):
        self.assertEqual(run("10", "km", "mi"), (0, "6.214\n", ""))

    def test_miles_to_km(self):
        self.assertEqual(run("1", "mi", "km")[1], "1.609\n")

    def test_kg_to_pounds(self):
        self.assertEqual(run("5", "kg", "lb")[1], "11.023\n")

    def test_same_unit_keeps_the_value(self):
        self.assertEqual(run("5", "km", "km")[1], "5.000\n")

    def test_unknown_unit_is_refused_with_exit_2(self):
        code, out, err = run("5", "km", "furlong")
        self.assertEqual((code, out), (2, ""))
        self.assertIn("furlong", err)

    def test_mixed_kinds_are_refused_with_exit_2(self):
        code, out, err = run("5", "km", "kg")
        self.assertEqual((code, out), (2, ""))
        self.assertTrue(err)

    def test_a_bad_number_is_refused_with_exit_2(self):
        self.assertEqual(run("many", "km", "mi")[0], 2)

    def test_list_prints_every_unit_on_its_own_line(self):
        code, out, _ = run("--list")
        self.assertEqual(code, 0)
        self.assertEqual(out.split(), convert.units())
        self.assertEqual(len(out.splitlines()), len(convert.units()))

    def test_the_module_runs_as_a_program(self):
        done = subprocess.run(
            [sys.executable, "-m", "unitconv", "10", "km", "mi"],
            capture_output=True,
            text=True,
        )
        self.assertEqual((done.returncode, done.stdout), (0, "6.214\n"))

    def test_render_rounds_half_even(self):
        self.assertEqual(convert.render(Decimal("0.0005")), "0.000")
        self.assertEqual(convert.render(Decimal("0.0015")), "0.002")


if __name__ == "__main__":
    unittest.main()
