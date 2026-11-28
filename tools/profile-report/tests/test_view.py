import unittest

from profile_report.metrics import all_names, compute_diff
from profile_report.report import ComparisonReport, SingleReport, make_report
from profile_report.view import (
    DiffDisplay,
    comparison_report_view,
    diff_display,
    single_report_view,
)


def entry(name: str, steps: int | None = None, counts: dict | None = None, **ex) -> dict:
    execution = {"result": "Ok", **ex}
    if steps is not None:
        execution["total_steps"] = steps
    if counts is not None:
        execution["instruction_counts"] = counts
    return {"name": name, "execution": execution}


class DiffDisplayTest(unittest.TestCase):
    """差の表示（N/A・±0・増加・減少・0 からの増加）"""

    def test_cases(self):
        self.assertEqual(diff_display(compute_diff(None, 3)), DiffDisplay("N/A", None))
        self.assertEqual(diff_display(compute_diff(4, 4)), DiffDisplay("±0", None))
        self.assertEqual(diff_display(compute_diff(10, 11)), DiffDisplay("+1 (+10.0%) ▲", "worse"))
        self.assertEqual(diff_display(compute_diff(10, 5)), DiffDisplay("-5 (-50.0%) ▼", "better"))
        self.assertEqual(diff_display(compute_diff(0, 2)), DiffDisplay("+2 (+∞%) ▲", "worse"))


class SingleViewTest(unittest.TestCase):
    """単体のレポート: 実行結果の無い行、合計の欠け、詳細"""

    def test_rows_and_totals(self):
        data = {"profiles": [entry("a", 3), {"name": "b", "error": "boom"}, {"name": "c"}]}
        view = single_report_view("x.json", data, "T")
        a, b, c = view.rows
        self.assertEqual((a.execution.result, a.execution.cells[0].value, a.execution.cells[1].value), ("Ok", 3, None))
        self.assertFalse(a.error_row)
        self.assertEqual((b.error_row, b.error, b.execution), (True, "boom", None))
        self.assertEqual((c.error_row, c.error), (False, "compile error"))
        self.assertEqual(view.error_colspan, len(view.metric_names) + 1)
        self.assertIsNone(view.totals[0])  # b・c が欠けている

    def test_totals_when_all_present(self):
        view = single_report_view("x", {"profiles": [entry("a", 3), entry("b", 4)]}, "T")
        self.assertEqual(view.totals[0], 7)

    def test_details(self):
        data = {"profiles": [entry("a", 3, {"push": 4, "add": 2}), {"name": "b", "error": "e"}, entry("c", 1, {})]}
        a, b, c = single_report_view("x", data, "T").details
        bars = {bar.label: (bar.width_pct, bar.value) for bar in a.execution.bars}
        self.assertEqual((bars["push"], bars["add"], bars["swap"]), ((100, 4), (50, 2), (0, 0)))
        self.assertEqual((b.execution, b.error), (None, "e"))
        self.assertEqual(c.execution.bars, ())  # "No instruction counts"

    def test_empty_execution(self):
        # 表では実行結果が無い扱い、詳細では実行結果として表示する（以前の実装と同じ）
        view = single_report_view("x", {"profiles": [{"name": "e", "execution": {}}]}, "T")
        self.assertIsNone(view.rows[0].execution)
        self.assertEqual(view.details[0].execution.result, "?")


class ComparisonViewTest(unittest.TestCase):
    """比較のレポート: テストケース名の和集合、片方に無いテスト、詳細の列の状態"""

    def inputs(self):
        a = {"profiles": [entry("t1", 10, {"push": 1}), entry("t2", 5)]}
        b = {"profiles": [entry("t3", 1), entry("t1", 12), {"name": "t2", "error": "x"}]}
        return [("A", a), ("B", b)]

    def test_names_and_cells(self):
        self.assertEqual(all_names(self.inputs()), ["t1", "t2", "t3"])
        view = comparison_report_view(self.inputs(), "T")
        steps = view.tables[0]
        self.assertEqual(steps.diff_header, "Diff (B vs A)")
        self.assertEqual([[c.value for c in r.cells] for r in steps.rows], [[10, 12], [5, None], [None, 1]])
        self.assertEqual(steps.rows[0].diff.text, "+2 (+20.0%) ▲")
        self.assertEqual(steps.rows[1].diff.text, "N/A")
        self.assertEqual(steps.totals, (None, None))
        self.assertEqual([r.detail_id for r in steps.rows], ["detail-0", "detail-1", "detail-2"])

    def test_detail_columns(self):
        t1, t2, t3 = comparison_report_view(self.inputs(), "T").details
        self.assertEqual([c.bars is not None for c in t1.columns], [True, True])
        self.assertEqual(t1.columns[1].bars, ())  # 実行結果はあるが命令数が無い
        self.assertIsNone(t2.columns)  # どの入力にも命令数が無い
        self.assertIsNone(t3.columns)

    def test_detail_column_states(self):
        a = {"profiles": [entry("t", 1, {"push": 1})]}
        b = {"profiles": [{"name": "t", "execution": {}, "error": "bad"}]}
        c = {"profiles": []}
        (t,) = comparison_report_view([("A", a), ("B", b), ("C", c)], "T").details
        bars, error, missing = t.columns
        self.assertEqual((bars.missing, len(bars.bars), bars.error), (False, 24, None))
        self.assertEqual((error.missing, error.bars, error.error), (False, None, "bad"))
        self.assertEqual((missing.missing, missing.bars, missing.error), (True, None, None))

    def test_same_label_inputs_are_separate_columns(self):
        # 以前は同じラベルの入力で後の入力が前の入力を上書きしていた（view.py のコメント）
        a = {"profiles": [entry("t", 10, {"push": 1})]}
        b = {"profiles": [entry("t", 20, {"push": 2})]}
        view = comparison_report_view([("p.json", a), ("p.json", b)], "T")
        self.assertEqual([c.value for c in view.tables[0].rows[0].cells], [10, 20])
        self.assertEqual(len(view.details[0].columns), 2)
        self.assertEqual(view.sources, "p.json vs p.json")


class MakeReportTest(unittest.TestCase):
    """入力の数でレポートの種類を選ぶ"""

    def test_kinds(self):
        self.assertIsInstance(make_report([("a", {})]), SingleReport)
        self.assertIsInstance(make_report([("a", {}), ("b", {})]), ComparisonReport)


if __name__ == "__main__":
    unittest.main()
