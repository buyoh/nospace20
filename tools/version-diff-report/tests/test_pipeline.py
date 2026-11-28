import datetime
import unittest
from pathlib import Path

from collect.build_cache import BuildRecord
from collect.changes import TestChange, inputs_to_run
from collect.manifest import parse_manifest
from collect.pipeline import CollectDeps, CollectOptions, Collector, _parse_check, select_index_files
from collect.process import ProcessResult
from collect.toolchain import PreparedInput
from tests import help_samples as h
from tests.stubs import StubGitRepo, StubRevision, StubRunner, StubWorkTreeFiles

P = "resources/tests/passes/"
F = "resources/tests/fails/compile/"


class StubCargo:
    """常に成功し、/target/<label> のバイナリを返す CargoRunner"""

    def build(self, source: Path, target: Path) -> BuildRecord:
        return BuildRecord(True, Path("/bin/nospace20"), Path("/bin/whitespace20"))


class StubHelpProbe:
    """v4.2.0 の help を返す HelpProbe"""

    def help(self, binary: Path | None) -> str:
        return h.NOSPACE20_V4_2_0 if binary and binary.name == "nospace20" else h.WHITESPACE20_V4_2_0


class StubInputSink:
    """書き出さずに PreparedInput を返す"""

    def __init__(self) -> None:
        self.written: list[tuple[str, str, str]] = []

    def write(self, pair: str, input_rev: str, base_path: str, source: str) -> PreparedInput:
        self.written.append((pair, input_rev, base_path))
        return PreparedInput(Path(f"/work/inputs/{pair}/{input_rev}/{base_path}.ns"))


def respond(command: list[str], stdin: str) -> ProcessResult:
    """ソースのパスに "new" を含む入力だけ、新しいバイナリでコンパイルエラーになる処理系"""
    if "whitespace20" in command[0]:
        return ProcessResult(0, "", "Total steps: 1\n")
    source = command[-3]
    if "v2.ws" in command[-1] and "broken" in source:
        return ProcessResult(1, "", "error: undefined 'x'\n")
    return ProcessResult(0, "", "")


MANIFEST_OLD = """tests:
  - {name: test_kept, type: success, path: kept}
  - {name: test_gone, type: success, path: gone}
"""
MANIFEST_NEW = """tests:
  - {name: test_kept, type: success, path: kept}
  - {name: test_broken, type: compile_error, path: broken}
  - {name: test_nocheck, type: success, path: nocheck}
"""
OLD_FILES = {
    "resources/tests/test-manifest.yaml": MANIFEST_OLD,
    f"{P}kept.ns": "old", f"{P}kept.check.json": '{"trace_hit_counts": []}',
    f"{P}gone.ns": "gone", f"{P}gone.check.json": '{"trace_hit_counts": []}',
    "VERSION.md": "# Version\n",
}
NEW_FILES = {
    "resources/tests/test-manifest.yaml": MANIFEST_NEW,
    f"{P}kept.ns": "new", f"{P}kept.check.json": '{"trace_hit_counts": []}',
    f"{F}broken.ns": "x", f"{F}broken.check.json": '{"contains": ["undefined"]}',
    f"{P}nocheck.ns": "n",
    "VERSION.md": "# Version\n\n## 2\n\nnotes\n",
}


class CollectPairTest(unittest.TestCase):
    """ペアの収集の流れ（入力の決定・実行・照合・組み立て）をスタブだけで確かめる"""

    def setUp(self):
        self.sink = StubInputSink()
        deps = CollectDeps(
            git=StubGitRepo(),
            runner=StubRunner(respond),
            cargo=StubCargo(),
            help_probe=StubHelpProbe(),
            work_tree_files=StubWorkTreeFiles({}),
            inputs=self.sink,
            clock=lambda: datetime.datetime(2026, 11, 29, tzinfo=datetime.timezone.utc),
            progress=lambda m: None,
        )
        options = CollectOptions(Path("/repo"), Path("/work"), Path("/work/data"))
        self.collector = Collector(options, deps)

    def test_collect_pair(self):
        pair = self.collector.collect_pair(StubRevision("v1", OLD_FILES), StubRevision("v2", NEW_FILES))
        by_path = {t.base_path.split("/")[-1]: t for t in pair.tests}
        self.assertEqual(
            {k: (t.kind, t.classification) for k, t in by_path.items()},
            {
                "broken": ("added", "now_passes"),
                "gone": ("deleted", "same"),
                "kept": ("modified", "same"),
                "nocheck": ("added", "same"),
            },
        )
        kept = by_path["kept"]
        self.assertEqual([(i.rev, i.role) for i in kept.inputs], [("new", "primary"), ("old", "secondary")])
        self.assertEqual([(i.rev, i.role) for i in by_path["gone"].inputs], [("old", "primary")])
        # check.json が無いテストは照合が fail
        nocheck = by_path["nocheck"].inputs[0]
        self.assertEqual(nocheck.cases[0].runs.new.verdict.reasons, ("check.json not found",))
        self.assertIsNone(nocheck.check)
        self.assertEqual(pair.release_notes.body, "notes\n")
        self.assertEqual(pair.summary.tests.added, 2)
        self.assertEqual(pair.generated_at, "2026-11-29T00:00:00+00:00")
        self.assertIn(("v1..v2", "old", P + "kept"), self.sink.written)
        self.assertEqual(pair.new.cli.compiler, "direct")


class SelectIndexFilesTest(unittest.TestCase):
    """index に載せるペアのファイルの選択"""

    def test_stale_pairs_are_skipped(self):
        files = [Path("/d/v1..v2.json"), Path("/d/v2..wip.json")]
        selected, skipped = select_index_files(files, {"v1..v2", "v2..v3"})
        self.assertEqual((selected, skipped), ([Path("/d/v1..v2.json")], [Path("/d/v2..wip.json")]))


class ParseCheckTest(unittest.TestCase):
    """check.json の読み込みと型の検査"""

    def test_parse_check(self):
        self.assertEqual(_parse_check(None), (None, "check.json not found"))
        self.assertEqual(_parse_check("{"), (None, "invalid check.json"))
        self.assertEqual(_parse_check('{"contains": ["a"]}'), ({"contains": ["a"]}, None))
        for bad in ('{"cases": 5}', '{"contains": 1}', '{"contains": [1]}', '{"trace_hit_counts": 3}',
                    '{"stdin": 1}', '{"cases": [{"stdout": 2}]}'):
            check, error = _parse_check(bad)
            self.assertIsNone(check, bad)
            self.assertTrue(error.startswith("invalid check.json"), bad)


class InputsToRunTest(unittest.TestCase):
    """01 の「実行する入力」"""

    def test_plan(self):
        entry = parse_manifest("tests:\n  - {name: a, type: success, path: a}\n").entries[0]
        plan = lambda c: [(p.input_rev, p.role) for p in inputs_to_run(c)]  # noqa: E731
        self.assertEqual(plan(TestChange("a", "added", None, entry)), [("new", "primary")])
        self.assertEqual(plan(TestChange("a", "deleted", entry, None)), [("old", "primary")])
        self.assertEqual(
            plan(TestChange("a", "modified", entry, entry)), [("new", "primary"), ("old", "secondary")]
        )


if __name__ == "__main__":
    unittest.main()
