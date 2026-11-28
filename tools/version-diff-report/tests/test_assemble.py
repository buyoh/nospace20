import unittest

from collect import assemble
from collect.changes import PairChanges, TestChange
from collect.outcome import RunOutcome
from collect.test_kinds import TEST_KINDS, CaseInput, ManifestEntry, TestInput
from collect.toolchain import ToolchainDescription
from collect.verdict import evaluate_input
from report_schema.model import TEXT_LIMIT_BYTES, BuildInfo, TestSpec
from tests.stubs import StubRevision


def entry(name: str = "t") -> ManifestEntry:
    kind = TEST_KINDS["compile_error"]
    return ManifestEntry(TestSpec(name, "compile_error", kind.base_path(name)), kind)


def evaluation(old: RunOutcome, new: RunOutcome, input_rev: str = "new"):
    e = entry()
    test_input = TestInput(StubRevision("v1"), e, "src", {"contains": ["want"]})
    return evaluate_input(test_input, input_rev, (CaseInput(None, "", None),), (old,), (new,))


class AssembleTest(unittest.TestCase):
    """判定の結果から JSON の形への組み立て"""

    def test_text_fields_are_truncated_and_recorded(self):
        big = "x" * (TEXT_LIMIT_BYTES + 10)
        ev = evaluation(RunOutcome("ok", stdout=big), RunOutcome("compile_error", compile_diagnostics="want"))
        result = assemble.to_input_result(ev, "primary", big, None)
        run = result.cases[0].runs.old
        self.assertEqual(run.truncated, ("stdout",))
        self.assertEqual(len(run.stdout), TEXT_LIMIT_BYTES)
        self.assertEqual(result.truncated, ("source",))

    def test_summary_counts(self):
        e = entry()
        now_passes = assemble.to_input_result(
            evaluation(RunOutcome("ok"), RunOutcome("compile_error", compile_diagnostics="want")), "primary", "", None
        )
        same = assemble.to_input_result(evaluation(RunOutcome("ok"), RunOutcome("ok")), "primary", "", None)
        tests = [
            assemble.to_test_result(TestChange("b", "added", None, e), [now_passes]),
            assemble.to_test_result(TestChange("a", "deleted", e, None), [same]),
        ]
        summary = assemble.summarize(tests, moved_count=2)
        self.assertEqual((summary.tests.added, summary.tests.deleted, summary.tests.moved), (1, 1, 2))
        self.assertEqual((summary.behavior.now_passes, summary.behavior.same), (1, 1))

    def test_release_notes(self):
        md = "# Version\n\n## x.x.x (WIP)\n\nwip\n\n## 4.2.0\n\nMAJOR\n- a\n\n## 4.1.0\n\nold\n"
        notes = assemble.extract_release_notes(md, "## 4.2.0")
        self.assertEqual((notes.heading, notes.body), ("## 4.2.0", "MAJOR\n- a\n"))
        self.assertEqual(assemble.extract_release_notes(md, "## x.x.x (WIP)").body, "wip\n")
        self.assertIsNone(assemble.extract_release_notes(md, "## 9.9.9"))
        self.assertIsNone(assemble.extract_release_notes(None, "## 4.2.0"))

    def test_index_from_pairs(self):
        def pair(old: str, new: str, generated_at: str):
            info = lambda n: assemble.version_info(n, f"sha-{n}", "2026-01-01", ToolchainDescription(BuildInfo("ok"), None))  # noqa: E731
            return assemble.build_pair_data(generated_at, info(old), info(new), None, PairChanges((), (), ()), [])

        index = assemble.build_index("now", "head", [pair("v1.1.0", "wip", "t2"), pair("v1.0.0", "v1.1.0", "t1")])
        self.assertEqual([v.name for v in index.versions], ["v1.0.0", "v1.1.0", "wip"])
        self.assertEqual([(p.old, p.new) for p in index.pairs], [("v1.0.0", "v1.1.0"), ("v1.1.0", "wip")])
        self.assertEqual(index.pairs[0].file, "pairs/v1.0.0..v1.1.0.json")


if __name__ == "__main__":
    unittest.main()
