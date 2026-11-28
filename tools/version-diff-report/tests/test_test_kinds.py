import unittest

from collect.outcome import RunOutcome
from collect.test_kinds import (
    ALLOC_EXT,
    DEBUG_EXT,
    TEST_KINDS,
    CaseInput,
    ManifestEntry,
    TestInput,
)
from report_schema.model import TestSpec
from tests.stubs import StubRevision

DEFAULT_CASE = CaseInput(None, "", None)


def make_input(type_name: str, check: dict, rev: StubRevision | None = None, **spec_fields) -> TestInput:
    kind = TEST_KINDS[type_name]
    spec = TestSpec("t", type_name, kind.base_path("p"), **spec_fields)
    return TestInput(rev or StubRevision("v1.0.0"), ManifestEntry(spec, kind), "src", check)


def judge(test_input: TestInput, outcome: RunOutcome, case: CaseInput = DEFAULT_CASE):
    return test_input.entry.kind.judge(test_input, case, outcome)


class StdExtTest(unittest.TestCase):
    """type ごとの拡張の付け方"""

    def test_manifest_driven_kinds(self):
        for type_name in ("success", "success_io", "runtime_error"):
            kind = TEST_KINDS[type_name]
            spec = TestSpec("t", type_name, "b")
            self.assertEqual(kind.std_exts(spec), (DEBUG_EXT,))
            self.assertEqual(kind.std_exts(TestSpec("t", type_name, "b", std_ext=("alloc",))), (DEBUG_EXT, ALLOC_EXT))
            self.assertEqual(kind.std_exts(TestSpec("t", type_name, "b", exclude_std_ext=("debug",))), ())

    def test_error_kinds_have_no_extensions(self):
        for type_name in ("syntax_error", "compile_error"):
            spec = TestSpec("t", type_name, "b", std_ext=("alloc",))
            self.assertEqual(TEST_KINDS[type_name].std_exts(spec), ())


class SuccessTest(unittest.TestCase):
    """success の照合"""

    def test_trace(self):
        test_input = make_input("success", {"trace_hit_counts": [1, 2]})
        self.assertEqual(judge(test_input, RunOutcome("ok", traced={0: 1, 1: 2, 5: 9})).result, "pass")
        failed = judge(test_input, RunOutcome("ok", traced={0: 1}))
        self.assertEqual(failed.result, "fail")
        self.assertIn("trace(1)", failed.reasons[0])

    def test_legacy_trace_key(self):
        test_input = make_input("success", {"trace": [3]})
        self.assertEqual(judge(test_input, RunOutcome("ok", traced={0: 3})).result, "pass")

    def test_trace_is_unverified_without_debug(self):
        test_input = make_input("success", {"trace_hit_counts": [1]}, exclude_std_ext=("debug",))
        verdict = judge(test_input, RunOutcome("ok", traced=None))
        self.assertEqual((verdict.result, verdict.unverified), ("pass", ("trace",)))

    def test_status(self):
        verdict = judge(make_input("success", {}), RunOutcome("compile_error"))
        self.assertEqual((verdict.result, verdict.reasons), ("fail", ("status=compile_error",)))


class SuccessIoTest(unittest.TestCase):
    """success_io のケースと照合"""

    def test_legacy_single_case(self):
        test_input = make_input("success_io", {"stdin": "1\n", "stdout": "1"})
        (case,) = test_input.entry.kind.cases(test_input)
        self.assertEqual(case, CaseInput(None, "1\n", "1"))
        self.assertEqual(judge(test_input, RunOutcome("ok", stdout="1"), case).result, "pass")
        self.assertEqual(judge(test_input, RunOutcome("ok", stdout="2"), case).reasons, ("stdout differs",))

    def test_cases_and_files(self):
        base = TEST_KINDS["success_io"].base_path("p")
        rev = StubRevision("v1.0.0", {f"{base}.in": "from file\n", f"{base}.out": "expected\n"})
        check = {"cases": [{"name": "a", "stdin": "x"}, {"name": "b", "stdin_file": "in", "stdout_file": "out"}]}
        test_input = make_input("success_io", check, rev)
        self.assertEqual(
            test_input.entry.kind.cases(test_input),
            (CaseInput("a", "x", None), CaseInput("b", "from file\n", "expected\n")),
        )

    def test_empty_cases_become_one_case(self):
        test_input = make_input("success_io", {"cases": []})
        self.assertEqual(test_input.entry.kind.cases(test_input), (CaseInput(None, "", None),))
        test_input = make_input("success_io", {"cases": ["not a dict"]})
        self.assertEqual(len(test_input.entry.kind.cases(test_input)), 1)

    def test_unsafe_stdin_file_is_not_read(self):
        base = TEST_KINDS["success_io"].base_path("p")
        rev = StubRevision("v1.0.0", {f"{base}./../secret": "x"})
        test_input = make_input("success_io", {"stdin_file": "/../secret", "stdout": ""}, rev)
        self.assertEqual(test_input.entry.kind.cases(test_input), (CaseInput(None, "", ""),))

    def test_missing_expected_stdout_fails(self):
        test_input = make_input("success_io", {})
        verdict = judge(test_input, RunOutcome("ok"), CaseInput(None, "", None))
        self.assertEqual(verdict.reasons, ("no expected stdout",))


class ErrorKindsTest(unittest.TestCase):
    """エラー系の type の照合"""

    def test_compile_error_contains(self):
        test_input = make_input("compile_error", {"contains": ["undefined", "x"]})
        self.assertEqual(
            judge(test_input, RunOutcome("compile_error", compile_diagnostics="undefined x")).result, "pass"
        )
        verdict = judge(test_input, RunOutcome("compile_error", compile_diagnostics="undefined"))
        self.assertEqual(verdict.reasons[0], "missing keyword 'x'")
        self.assertEqual(judge(test_input, RunOutcome("ok")).reasons, ("status=ok",))

    def test_syntax_error_does_not_check_contains(self):
        test_input = make_input("syntax_error", {"phase": "tree", "contains": ["never"]})
        verdict = judge(test_input, RunOutcome("compile_error"))
        self.assertEqual((verdict.result, verdict.unverified), ("pass", ("phase",)))

    def test_runtime_error_checks_run_error_only(self):
        test_input = make_input("runtime_error", {"contains": ["assertion failed"]})
        passed = RunOutcome("runtime_error", run_error="Runtime error: assertion failed: 0")
        self.assertEqual(judge(test_input, passed).result, "pass")
        in_log = RunOutcome("runtime_error", run_log="assertion failed", run_error="other")
        self.assertEqual(judge(test_input, in_log).result, "fail")


if __name__ == "__main__":
    unittest.main()
