import unittest
from dataclasses import replace

from render.diff_view import MAX_LINES, DiffLine, excerpt, unified_diff
from render.html_index import render_index
from render.html_pair import render_pair
from report_schema import codec
from report_schema.model import (
    BuildInfo,
    CheckSummary,
    IndexData,
    IndexPair,
    PairData,
    PairSummary,
    TestsSummary,
)
from tests.test_schema_codec import sample_pair


class RenderHtmlTest(unittest.TestCase):
    """HTML の内容・エスケープ・決定性"""

    def pair(self) -> PairData:
        # JSON の文字列から読み込んだものを使う（表示は JSON だけを入力にする）
        pair = sample_pair()
        test = pair.tests[0]
        inp = replace(test.inputs[0], source='func: __main() { __puti(1 < 2 && 3); } <script>')
        return codec.loads(PairData, codec.dumps(replace(pair, tests=(replace(test, inputs=(inp,)),))))

    def test_pair_page_escapes_and_contains_the_test(self):
        html = render_pair(self.pair())
        self.assertIn("passes/a", html)
        self.assertIn("1 &lt; 2 &amp;&amp; 3", html)
        self.assertNotIn("<script>func", html)
        self.assertNotIn("} <script>", html)
        self.assertIn("&lt;out &amp; more&gt;", html)
        self.assertIn('data-cls="same"', html)
        self.assertIn("Release notes", html)
        self.assertIn("Moved (content unchanged, not executed)", html)
        self.assertIn("Unsupported manifest entries", html)
        self.assertIn("unknown type (type: bench)", html)
        # v1.1.0 はビルドに失敗している
        self.assertIn("failed (cargo)", html)

    def test_self_check_failure_is_marked(self):
        pair = self.pair()
        test = pair.tests[0]
        inp = replace(test.inputs[0], self_check=CheckSummary("fail", ("stdout differs",)))
        html = render_pair(replace(pair, tests=(replace(test, inputs=(inp,)),)))
        self.assertIn("△✓", html)
        self.assertIn("self-check failed: stdout differs", html)

    def test_no_test_changes(self):
        pair = replace(self.pair(), tests=(), moved=(), unsupported=())
        html = render_pair(pair)
        self.assertIn("No test changes between v1.0.0 and v1.1.0", html)
        self.assertNotIn("<script>", html)

    def test_rendering_is_deterministic(self):
        self.assertEqual(render_pair(self.pair()), render_pair(self.pair()))

    def test_index_page(self):
        pair = self.pair()
        index = IndexData(
            "2026-11-29T00:00:00+09:00",
            "922c2350000",
            (pair.old, replace(pair.new, build=BuildInfo("ok"))),
            (
                IndexPair("v1.0.0", "v1.1.0", "pairs/v1.0.0..v1.1.0.json", PairSummary()),
                IndexPair("v1.1.0", "v1.2.0", "pairs/x.json", PairSummary(TestsSummary(added=3))),
            ),
        )
        html = render_index(index)
        self.assertIn('href="v1.0.0..v1.1.0.html"', html)
        self.assertIn("(no test changes)", html)
        self.assertIn("922c235", html)
        # 新しいペアが上
        self.assertLess(html.index("v1.2.0.html"), html.index("v1.0.0..v1.1.0.html"))

    def test_long_output_is_shortened(self):
        text = "\n".join(str(i) for i in range(MAX_LINES + 50))
        e = excerpt(text)
        self.assertEqual(e.omitted_lines, 50)
        self.assertTrue(e.head.endswith("\n99"))
        self.assertTrue(e.tail.startswith("150\n"))
        self.assertEqual(excerpt("a\nb\n").head, "a\nb\n")

    def test_long_output_is_shortened_in_the_page(self):
        pair = self.pair()
        test = pair.tests[0]
        long_source = "\n".join(str(i) for i in range(MAX_LINES + 50))
        inp = replace(test.inputs[0], source=long_source)
        html = render_pair(replace(pair, tests=(replace(test, inputs=(inp,)),)))
        self.assertIn('99\n<span class="omit">... 50 lines omitted ...</span>\n150\n', html)

    def test_unified_diff(self):
        self.assertEqual(unified_diff("a\n", "a\n", "x", "y"), ())
        lines = unified_diff("a\nb\n", "a\n<c>\n", "old", "new")
        self.assertIn(DiffLine("del", "-b"), lines)
        self.assertIn(DiffLine("add", "+<c>"), lines)
        self.assertEqual(lines[0], DiffLine("hdr", "--- old"))

    def test_diff_lines_have_no_newline_between_them(self):
        pair = self.pair()
        test = pair.tests[0]
        case = replace(test.inputs[0].cases[0], differing_fields=("stdout",))
        runs = replace(case.runs, new=replace(case.runs.new, stdout="other\n"))
        inp = replace(test.inputs[0], cases=(replace(case, runs=runs),))
        html = render_pair(replace(pair, tests=(replace(test, inputs=(inp,)),)))
        start = html.index('<pre class="diff">')
        block = html[start: html.index("</pre>", start)]
        self.assertIn('<span class="add">+other</span>', block)
        # 各行は display: block の span なので、間に改行を入れない（空行になる）
        self.assertNotIn("\n", block)

    def test_trailing_newline_difference_is_visible(self):
        lines = unified_diff("a", "a\n", "old", "new")
        self.assertIn(DiffLine("hdr", "\\ No newline at end of text"), lines)

    def test_moved_only_pair(self):
        pair = replace(self.pair(), tests=())
        self.assertIn("Moved (content unchanged", render_pair(pair))
        index = IndexData("now", "head", (pair.old, pair.new),
                          (IndexPair("v1.0.0", "v1.1.0", "f", PairSummary(TestsSummary(moved=1))),))
        self.assertNotIn("(no test changes)", render_index(index))

    def test_cell_notes(self):
        pair = self.pair()
        test = pair.tests[0]
        case = replace(test.inputs[0].cases[0], differing_fields=("run_log",))
        inp = replace(test.inputs[0], cases=(case,))
        html = render_pair(replace(pair, tests=(replace(test, inputs=(inp,)),)))
        self.assertIn("(run_log differs; trace unverified)", html)
        self.assertIn('data-kind="added"', html)


if __name__ == "__main__":
    unittest.main()
