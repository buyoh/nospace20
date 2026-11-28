import unittest

from collect.outcome import RunOutcome
from collect.test_kinds import TEST_KINDS, CaseInput, ManifestEntry, TestInput
from collect.verdict import (
    CLASSIFICATION_RULES,
    CaseComparison,
    JudgedRun,
    classify,
    evaluate_input,
    heaviest,
    judge,
)
from report_schema.model import TestSpec, Verdict
from tests.stubs import StubRevision

PASS = Verdict("pass")
FAIL = Verdict("fail", ("x",))


def compile_error_input(contains=("expected",)) -> TestInput:
    kind = TEST_KINDS["compile_error"]
    spec = TestSpec("t", "compile_error", kind.base_path("p"))
    return TestInput(StubRevision("v1"), ManifestEntry(spec, kind), "src", {"contains": list(contains)})


def comparison(old: RunOutcome, new: RunOutcome, old_v: Verdict, new_v: Verdict, self_check: Verdict):
    return CaseComparison(JudgedRun(old, old_v), JudgedRun(new, new_v), self_check)


class GateTest(unittest.TestCase):
    """照合の前の関門"""

    def test_unjudgeable_statuses_do_not_reach_the_kind(self):
        test_input = compile_error_input()
        case = CaseInput(None, "", None)
        self.assertEqual(judge(test_input, case, RunOutcome("build_failed")).result, "n/a")
        for status in ("timeout", "crash", "arg_error"):
            self.assertEqual(judge(test_input, case, RunOutcome(status)).result, "fail")


class ClassificationTest(unittest.TestCase):
    """旧新の差の分類の規則と順序"""

    def test_order(self):
        ok_a = RunOutcome("ok", stdout="a")
        ok_b = RunOutcome("ok", stdout="b")
        both_timeout = comparison(RunOutcome("timeout"), RunOutcome("timeout"), FAIL, FAIL, FAIL)
        self.assertEqual(classify(both_timeout), "error")  # 同じでも error が先
        self.assertEqual(classify(comparison(ok_a, ok_a, PASS, PASS, PASS)), "same")
        self.assertEqual(classify(comparison(ok_a, ok_b, FAIL, PASS, PASS)), "now_passes")
        self.assertEqual(classify(comparison(ok_a, ok_b, PASS, FAIL, PASS)), "now_fails")
        self.assertEqual(classify(comparison(ok_a, ok_b, PASS, PASS, PASS)), "changed")

    def test_self_check_failure_flip_is_changed(self):
        ok_a, ok_b = RunOutcome("ok", stdout="a"), RunOutcome("ok", stdout="b")
        self.assertEqual(classify(comparison(ok_a, ok_b, FAIL, PASS, FAIL)), "changed")

    def test_last_rule_always_matches(self):
        c = comparison(RunOutcome("ok"), RunOutcome("ok"), PASS, PASS, PASS)
        self.assertTrue(CLASSIFICATION_RULES[-1].matches(c))

    def test_heaviest(self):
        self.assertEqual(heaviest(["same", "now_passes", "changed"]), "now_passes")
        self.assertEqual(heaviest(["now_passes", "error"]), "error")


class EvaluateInputTest(unittest.TestCase):
    """入力ごとの判定（自己照合・ケースの集約・一覧のセル）"""

    def test_new_input_cannot_be_now_fails(self):
        # B の入力で B が fail すると self_check も fail なので now_fails にならない
        test_input = compile_error_input()
        case = CaseInput(None, "", None)
        old = RunOutcome("compile_error", compile_diagnostics="expected")
        new = RunOutcome("ok")
        ev = evaluate_input(test_input, "new", (case,), (old,), (new,))
        self.assertEqual(ev.classification, "changed")
        self.assertEqual(ev.self_check.result, "fail")
        # 同じ組み合わせを A の入力とみなすと now_fails
        ev_old = evaluate_input(test_input, "old", (case,), (old,), (new,))
        self.assertEqual(ev_old.classification, "now_fails")

    def test_differing_fields_and_summary_runs(self):
        test_input = compile_error_input()
        case = CaseInput(None, "", None)
        old = RunOutcome("ok", stdout="1")
        new = RunOutcome("compile_error", compile_diagnostics="expected here")
        ev = evaluate_input(test_input, "new", (case,), (old,), (new,))
        self.assertEqual(ev.classification, "now_passes")
        self.assertEqual(ev.cases[0].differing, ("status", "compile_diagnostics", "stdout"))
        self.assertEqual((ev.summary_old.result, ev.summary_old.status, ev.summary_old.first_reason),
                         ("fail", "ok", "status=ok"))
        self.assertEqual((ev.summary_new.result, ev.summary_new.status), ("pass", "compile_error"))

    def test_cases_are_aggregated(self):
        kind = TEST_KINDS["success_io"]
        spec = TestSpec("t", "success_io", kind.base_path("p"))
        test_input = TestInput(StubRevision("v1"), ManifestEntry(spec, kind), "src", {})
        cases = (CaseInput("a", "", "1"), CaseInput("b", "", "2"))
        old = (RunOutcome("ok", stdout="1"), RunOutcome("ok", stdout="x"))
        new = (RunOutcome("ok", stdout="1"), RunOutcome("ok", stdout="2"))
        ev = evaluate_input(test_input, "new", cases, old, new)
        self.assertEqual([c.classification for c in ev.cases], ["same", "now_passes"])
        self.assertEqual(ev.classification, "now_passes")
        self.assertEqual(ev.summary_old.result, "fail")
        self.assertEqual(ev.self_check.result, "pass")

    def test_self_check_reasons_are_prefixed_with_case_names(self):
        kind = TEST_KINDS["success_io"]
        spec = TestSpec("t", "success_io", kind.base_path("p"))
        test_input = TestInput(StubRevision("v1"), ManifestEntry(spec, kind), "src", {})
        cases = (CaseInput("a", "", "1"), CaseInput("b", "", "2"))
        outcomes = (RunOutcome("ok", stdout="1"), RunOutcome("ok", stdout="x"))
        ev = evaluate_input(test_input, "new", cases, outcomes, outcomes)
        self.assertEqual(ev.self_check.result, "fail")
        self.assertEqual(ev.self_check.reasons, ("b: stdout differs",))

    def test_summary_cell_uses_the_heaviest_failed_case(self):
        kind = TEST_KINDS["success_io"]
        spec = TestSpec("t", "success_io", kind.base_path("p"))
        test_input = TestInput(StubRevision("v1"), ManifestEntry(spec, kind), "src", {})
        cases = (CaseInput("a", "", "1"), CaseInput("b", "", "2"))
        old = (RunOutcome("ok", stdout="x"), RunOutcome("ok", stdout="2"))
        new = (RunOutcome("ok", stdout="y"), RunOutcome("timeout"))
        ev = evaluate_input(test_input, "new", cases, old, new)
        self.assertEqual(ev.classification, "error")
        self.assertEqual((ev.summary_new.result, ev.summary_new.status), ("fail", "timeout"))

    def test_check_error_fails_every_run(self):
        kind = TEST_KINDS["syntax_error"]
        spec = TestSpec("t", "syntax_error", kind.base_path("p"))
        test_input = TestInput(StubRevision("v1"), ManifestEntry(spec, kind), "src", {}, "invalid check.json")
        verdict = judge(test_input, CaseInput(None, "", None), RunOutcome("compile_error"))
        self.assertEqual((verdict.result, verdict.reasons), ("fail", ("invalid check.json",)))

    def test_build_failure_of_the_input_revision(self):
        test_input = compile_error_input()
        case = CaseInput(None, "", None)
        ev = evaluate_input(test_input, "new", (case,), (RunOutcome("compile_error"),), (RunOutcome("build_failed"),))
        self.assertEqual(ev.classification, "error")
        self.assertEqual(ev.self_check.result, "n/a")
        self.assertEqual(ev.summary_new.result, "n/a")


if __name__ == "__main__":
    unittest.main()
