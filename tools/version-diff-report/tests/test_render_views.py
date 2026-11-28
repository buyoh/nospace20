import unittest
from dataclasses import replace

from render.index_view import CountCell, index_view
from render.pair_view import SELF_CHECK_NOTE, pair_view, result_cell, run_box
from report_schema.model import (
    BuildInfo,
    CheckSummary,
    IndexData,
    IndexPair,
    PairData,
    PairSummary,
    SummaryRun,
    TestsSummary,
)
from tests.test_schema_codec import sample_pair, sample_run


class PairViewTest(unittest.TestCase):
    """ペアのページのビューモデル（セルの注記・自己照合・入力の差分・要約の有無）"""

    def with_input(self, pair: PairData, **changes) -> PairData:
        test = pair.tests[0]
        inp = replace(test.inputs[0], **changes)
        return replace(pair, tests=(replace(test, inputs=(inp,)),))

    def primary(self, pair: PairData):
        return pair.tests[0].inputs[0]

    def test_differing_note_only_on_the_new_side_with_the_same_status(self):
        pair = sample_pair()
        case = replace(self.primary(pair).cases[0], differing_fields=("status", "stdout", "run_log"))
        primary = self.primary(self.with_input(pair, cases=(case,)))
        ok = SummaryRun("pass", "ok", None)
        new_cell = result_cell(ok, primary, "new", "ok")
        self.assertEqual(new_cell.note, "run_log, stdout differs; trace unverified")
        old_cell = result_cell(ok, primary, "old", "ok")
        self.assertEqual(old_cell.note, "trace unverified")
        # status が変わったときは differing を出さない（status の違いはセル自体で見える）
        changed = result_cell(SummaryRun("fail", "crash", "x"), primary, "new", "ok")
        self.assertEqual(changed.note, "trace unverified")
        self.assertEqual((changed.symbol, changed.css, changed.title), ("✗", "fail", "x"))

    def test_self_check_failure_marks_the_cell(self):
        primary = self.primary(self.with_input(sample_pair(), self_check=CheckSummary("fail", ("why",))))
        cell = result_cell(SummaryRun("pass", "ok", "r"), primary, "old")
        self.assertEqual(cell.symbol, "△✓")
        self.assertEqual(cell.css, "pass weak")
        self.assertEqual(cell.title, f"r / {SELF_CHECK_NOTE} / why")

    def test_input_changes_only_for_modified_with_two_inputs(self):
        pair = sample_pair()
        test = pair.tests[0]
        old_input = replace(test.inputs[0], rev="old", role="secondary", source="func: old() {}")
        modified = replace(test, kind="modified", inputs=(test.inputs[0], old_input))
        view = pair_view(replace(pair, tests=(modified,)))
        changes = view.tests[0].body.input_changes
        self.assertIsNotNone(changes)
        self.assertEqual(len(changes.diffs), 1)  # .ns だけが違う
        self.assertIsNone(pair_view(pair).tests[0].body.input_changes)

    def test_no_changes_has_no_chips(self):
        view = pair_view(replace(sample_pair(), tests=(), moved=()))
        self.assertFalse(view.has_changes)
        self.assertIsNone(view.chips)
        with_changes = pair_view(sample_pair())
        self.assertTrue(with_changes.has_changes)
        self.assertEqual([c.count for c in with_changes.chips.kinds], [1, 0, 0])

    def test_run_box_traced_and_outputs(self):
        box = run_box("v1", replace(sample_run(traced={3: 2, 0: 1}), truncated=("stdout",)))
        self.assertEqual(box.traced, "{0: 1, 3: 2}")
        self.assertEqual([(o.label, o.truncated) for o in box.outputs], [("stdout", True)])
        self.assertEqual(box.unverified, "trace")
        self.assertIsNone(box.reasons)
        self.assertIsNone(run_box("v1", sample_run()).traced)

    def test_build_failures(self):
        view = pair_view(sample_pair())
        self.assertEqual([(f.version, f.label) for f in view.build_failures], [("v1.1.0", "failed (cargo)")])


class IndexViewTest(unittest.TestCase):
    """目次のビューモデル（件数のセル、変更の無いペア、ビルドの失敗）"""

    def test_rows(self):
        pair = sample_pair()
        index = IndexData(
            "now",
            "0123456789",
            (pair.old, pair.new, replace(pair.old, name="v1.2.0", build=BuildInfo("ok"))),
            (
                IndexPair("v1.0.0", "v1.1.0", "a", PairSummary(TestsSummary(added=2, moved=1))),
                IndexPair("v1.1.0", "v1.2.0", "b", PairSummary()),
            ),
        )
        view = index_view(index)
        self.assertEqual(view.head_commit, "0123456")
        newest, oldest = view.rows
        self.assertEqual(newest.label, "v1.1.0 → v1.2.0")
        self.assertIsNone(newest.test_counts)
        self.assertEqual(
            oldest.test_counts,
            (CountCell("+2", False), CountCell("0", True), CountCell("0", True), CountCell("→1", False)),
        )
        self.assertEqual([(f.version, f.label) for f in oldest.build_failures], [("v1.1.0", "failed (cargo)")])
        self.assertEqual(oldest.date, "2026-02-01")


if __name__ == "__main__":
    unittest.main()
