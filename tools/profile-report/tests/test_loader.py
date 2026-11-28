import unittest

from profile_report.loader import InputError, parse_profile


class ParseProfileTest(unittest.TestCase):
    """入力の JSON の検査（構文の誤り、トップレベルが object でない）"""

    def test_ok(self):
        self.assertEqual(parse_profile('{"profiles": []}', "p.json"), {"profiles": []})

    def test_errors(self):
        with self.assertRaisesRegex(InputError, r"JSON parse error \(p.json\)"):
            parse_profile("{", "p.json")
        with self.assertRaisesRegex(InputError, "top level must be an object"):
            parse_profile("[1]", "p.json")


if __name__ == "__main__":
    unittest.main()
