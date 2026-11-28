import contextlib
import unittest
from pathlib import Path

from collect.build_cache import BuildRecord
from collect.builder import build
from collect.outcome import Normalizer
from collect.revision import BuildDirs
from collect.toolchain import BuiltToolchain, FailedToolchain, RunSettings
from collect.workdir import WorkDir
from tests import help_samples as h
from tests.stubs import StubRunner, ok

SETTINGS = RunSettings(10.0, Normalizer("/work"))
BUILT = BuildRecord(True, Path("/target/debug/nospace20"), Path("/target/debug/whitespace20"))
CACHED = BuildRecord(True, Path("/bin/nospace20"), Path("/bin/whitespace20"))


class Recorder:
    """build_dirs・cargo・キャッシュの呼び出しの順を記録する"""

    def __init__(self) -> None:
        self.events: list[str] = []


class RecordingRevision:
    """build_dirs の出入りを記録する Revision の一部"""

    label = "v4.2.0"

    def __init__(self, recorder: Recorder) -> None:
        self._r = recorder

    @contextlib.contextmanager
    def build_dirs(self, work: WorkDir):
        self._r.events.append("enter")
        yield BuildDirs(Path("/src"), Path("/target"))
        self._r.events.append("exit")


class RecordingCargo:
    """build の呼び出しを記録する CargoRunner"""

    def __init__(self, recorder: Recorder, record: BuildRecord) -> None:
        self._r = recorder
        self._record = record

    def build(self, source: Path, target: Path) -> BuildRecord:
        self._r.events.append("cargo")
        return self._record


class RecordingCache:
    """load の結果を決められ、store を記録する BuildCache"""

    def __init__(self, recorder: Recorder, loaded: BuildRecord | None) -> None:
        self._r = recorder
        self._loaded = loaded

    def load(self) -> BuildRecord | None:
        return self._loaded

    def store(self, record: BuildRecord) -> BuildRecord:
        self._r.events.append("store")
        return CACHED if record.ok else record


class StubHelpProbe:
    """バイナリの名前から v4.2.0 の help を返す HelpProbe"""

    def help(self, binary: Path | None) -> str:
        if binary is None:
            return ""
        return h.NOSPACE20_V4_2_0 if binary.name == "nospace20" else h.WHITESPACE20_V4_2_0


def run_build(loaded: BuildRecord | None, built: BuildRecord = BUILT):
    recorder = Recorder()
    toolchain = build(
        RecordingRevision(recorder),
        WorkDir(Path("/work")),
        RecordingCache(recorder, loaded),
        RecordingCargo(recorder, built),
        StubHelpProbe(),
        StubRunner(lambda c, s: ok()),
        SETTINGS,
    )
    return recorder.events, toolchain


class BuildTest(unittest.TestCase):
    """キャッシュの有無によるビルドの流れ"""

    def test_cache_hit_does_not_build(self):
        events, toolchain = run_build(CACHED)
        self.assertEqual(events, [])
        self.assertIsInstance(toolchain, BuiltToolchain)

    def test_cache_miss_stores_before_leaving_build_dirs(self):
        # build_dirs を抜けると target が消えるので、その前にコピーする
        events, toolchain = run_build(None)
        self.assertEqual(events, ["enter", "cargo", "store", "exit"])
        self.assertIsInstance(toolchain, BuiltToolchain)

    def test_build_failure(self):
        events, toolchain = run_build(None, BuildRecord(False, None, None, "error[E0308]"))
        self.assertIsInstance(toolchain, FailedToolchain)
        self.assertEqual(toolchain.describe().build.log_tail, "error[E0308]")


if __name__ == "__main__":
    unittest.main()
