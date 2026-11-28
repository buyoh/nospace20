import unittest

from report_schema import codec
from report_schema.model import (
    BehaviorSummary,
    BuildInfo,
    CaseResult,
    CheckSummary,
    CliInfo,
    IndexData,
    IndexPair,
    InputResult,
    MovedTest,
    PairData,
    PairSummary,
    ReleaseNotes,
    RunPair,
    RunResult,
    SummaryRun,
    SummaryRunPair,
    TestResult,
    TestSpec,
    TestsSummary,
    UnsupportedEntry,
    Verdict,
    VersionInfo,
)


def sample_run(status: str = "ok", traced=None) -> RunResult:
    return RunResult(
        status=status,
        compile_exit_code=0,
        run_exit_code=0,
        compile_diagnostics="",
        stdout="<out & more>",
        run_error="",
        run_log="",
        traced=traced,
        total_steps=12,
        commands=("nospace20 a.ns -o a.ws",),
        elapsed_ms=3,
        verdict=Verdict("pass", (), ("trace",)),
    )


def sample_pair() -> PairData:
    version = VersionInfo("v1.0.0", "abc", "2026-01-01", BuildInfo("ok"), CliInfo("direct", "unbounded"))
    failed = VersionInfo("v1.1.0", "def", "2026-02-01", BuildInfo("failed", "cargo", "log"), None)
    case = CaseResult(
        name=None,
        stdin="",
        expected_stdout=None,
        self_check=CheckSummary("pass"),
        classification="same",
        differing_fields=(),
        runs=RunPair(sample_run(traced={0: 1, 3: 2}), sample_run()),
    )
    input_result = InputResult(
        rev="new",
        role="primary",
        source="func: __main() {}",
        check={"trace_hit_counts": [1]},
        self_check=CheckSummary("pass"),
        classification="same",
        summary_runs=SummaryRunPair(SummaryRun("pass", "ok", None), SummaryRun("pass", "ok", None)),
        cases=(case,),
    )
    test = TestResult(
        base_path="resources/tests/passes/a",
        kind="added",
        changed_parts=(),
        old_spec=None,
        new_spec=TestSpec("test_a", "success", "resources/tests/passes/a", std_ext=("alloc",)),
        classification="same",
        inputs=(input_result,),
    )
    return PairData(
        generated_at="2026-11-29T00:00:00+09:00",
        old=version,
        new=failed,
        release_notes=ReleaseNotes("## 1.1.0", "PATCH\n"),
        summary=PairSummary(TestsSummary(added=1), BehaviorSummary(same=1)),
        tests=(test,),
        moved=(MovedTest("t", "a", "b"),),
        unsupported=(UnsupportedEntry("new", "t2", "bench"),),
    )


class SchemaCodecTest(unittest.TestCase):
    """dataclass と JSON の往復、版の検査、切り詰め"""

    def test_pair_round_trip(self):
        pair = sample_pair()
        self.assertEqual(codec.loads(PairData, codec.dumps(pair)), pair)

    def test_index_round_trip(self):
        index = IndexData(
            "now", "head", (sample_pair().old,), (IndexPair("v1.0.0", "v1.1.0", "pairs/x.json", PairSummary()),)
        )
        self.assertEqual(codec.loads(IndexData, codec.dumps(index)), index)

    def test_schema_version_is_first_key(self):
        self.assertTrue(codec.dumps(sample_pair()).startswith('{\n "schema_version": 1,'))

    def test_traced_keys_become_strings_and_back(self):
        text = codec.dumps(sample_pair())
        self.assertIn('"traced": {\n', text)
        self.assertIn('"0": 1', text)
        traced = codec.loads(PairData, text).tests[0].inputs[0].cases[0].runs.old.traced
        self.assertEqual(traced, {0: 1, 3: 2})

    def test_unknown_schema_version_is_rejected(self):
        text = codec.dumps(sample_pair()).replace('"schema_version": 1', '"schema_version": 2')
        with self.assertRaises(codec.SchemaVersionError):
            codec.loads(PairData, text)

    def test_unknown_fields_are_ignored(self):
        data = codec.to_dict(sample_pair())
        data["future_field"] = {"x": 1}
        data["old"]["extra"] = 1
        self.assertEqual(codec.from_dict(PairData, data), sample_pair())

    def test_missing_required_field_is_an_error(self):
        data = codec.to_dict(sample_pair())
        del data["old"]["commit"]
        with self.assertRaises(codec.SchemaDecodeError):
            codec.from_dict(PairData, data)

    def test_non_integer_traced_key_is_a_decode_error(self):
        text = codec.dumps(sample_pair()).replace('"3": 2', '"x": 2')
        with self.assertRaises(codec.SchemaDecodeError):
            codec.loads(PairData, text)

    def test_truncate_text(self):
        self.assertEqual(codec.truncate_text("abc", 10), ("abc", False))
        self.assertEqual(codec.truncate_text("abcdef", 4), ("abcd", True))
        # マルチバイト文字の途中では切らない
        self.assertEqual(codec.truncate_text("あい", 4), ("あ", True))


if __name__ == "__main__":
    unittest.main()
