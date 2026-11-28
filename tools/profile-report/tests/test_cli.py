import unittest

from profile_report.cli import ArgError, HelpRequested, ParsedArgs, parse_args


class ParseArgsTest(unittest.TestCase):
    """--label の付き方、-o、ヘルプと誤りを戻り値で返すこと"""

    def test_labels_bind_to_the_next_input(self):
        parsed = parse_args(["--label", "v1", "a/x.json", "b/y.json", "-o", "out.html"])
        self.assertEqual(parsed, ParsedArgs((("v1", "a/x.json"), ("y.json", "b/y.json")), "out.html"))

    def test_trailing_label_is_ignored(self):
        self.assertEqual(parse_args(["x.json", "--label", "z"]), ParsedArgs((("x.json", "x.json"),), None))

    def test_help(self):
        self.assertEqual(parse_args(["a.json", "-h"]), HelpRequested())

    def test_errors(self):
        self.assertEqual(parse_args([]), ArgError("no arguments", show_usage=True))
        self.assertEqual(parse_args(["a.json", "-o"]), ArgError("-o requires an argument"))
        self.assertEqual(parse_args(["-o", "out.html"]), ArgError("Please specify at least one input file."))
        self.assertIsInstance(parse_args(["--label"]), ArgError)


if __name__ == "__main__":
    unittest.main()
