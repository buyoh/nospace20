"""collect の全体の流れ: ペアごとに検出 → ビルド → 実行 → 組み立て → JSON の書き出し。"""

from __future__ import annotations

import datetime
import json
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Protocol

from report_schema import codec
from report_schema.model import PairData, TestResult, VersionInfo, pair_file_name

from . import assemble
from .build_cache import BuildCache, RefreshingBuildCache
from .builder import CargoRunner, HelpProbe, SubprocessCargo, SubprocessHelpProbe, build
from .changes import RevisionSnapshot, TestChange, detect_changes, inputs_to_run
from .git_repo import GitRepo
from .input_writer import InputWriter
from .manifest import MANIFEST_PATH, parse_manifest
from .outcome import Normalizer
from .process import ProcessRunner
from .revision import LocalWorkTreeFiles, Revision, WorkTreeFiles
from .test_kinds import TestInput, check_shape_error
from .toolchain import PreparedInput, RunSettings, Toolchain
from .verdict import evaluate_input
from .versions import adjacent_pairs, make_revisions, pair_label, select_pairs
from .workdir import WorkDir

TESTS_PREFIX = "resources/tests"


@dataclass(frozen=True)
class CollectOptions:
    """collect のオプション"""

    repo_root: Path
    work_dir: Path
    data_dir: Path
    pairs: tuple[str, ...] = ()
    include_wip: bool = False
    timeout_sec: float = 10.0
    rebuild: bool = False
    keep_build_dirs: bool = False


class InputSink(Protocol):
    """実行する入力の .ns を書き出す手段（本物は InputWriter）"""

    def write(self, pair: str, input_rev: str, base_path: str, source: str) -> PreparedInput: ...


@dataclass(frozen=True)
class CollectDeps:
    """収集が外部とやりとりする手段（テストではスタブを渡す）"""

    git: GitRepo
    runner: ProcessRunner
    cargo: CargoRunner
    help_probe: HelpProbe
    work_tree_files: WorkTreeFiles
    inputs: InputSink
    clock: Callable[[], datetime.datetime]
    progress: Callable[[str], None]


def make_build_cache(rev: Revision, work: WorkDir, rebuild: bool) -> BuildCache:
    cache = rev.build_cache(work)
    return RefreshingBuildCache(cache) if rebuild else cache  # --rebuild の判断はここだけ


class Collector:
    """収集の状態（ビルド済みの Toolchain と、リビジョンごとの変更検出の情報）を持つ"""

    def __init__(self, options: CollectOptions, deps: CollectDeps) -> None:
        self._options = options
        self._deps = deps
        self._work = WorkDir(options.work_dir)
        self._settings = RunSettings(options.timeout_sec, Normalizer(str(options.work_dir)))
        self._toolchains: dict[str, Toolchain] = {}
        self._snapshots: dict[str, RevisionSnapshot] = {}
        self._generated_at = deps.clock().isoformat()

    def revisions(self) -> list[Revision]:
        o = self._options
        return make_revisions(
            self._deps.git,
            self._deps.work_tree_files,
            o.repo_root,
            lambda: self._deps.clock().date(),
            o.include_wip,
            o.keep_build_dirs,
        )

    def run(self) -> None:
        all_pairs = adjacent_pairs(self.revisions())
        pairs_dir = self._options.data_dir / "pairs"
        pairs_dir.mkdir(parents=True, exist_ok=True)
        for old, new in select_pairs(all_pairs, self._options.pairs):
            data = self.collect_pair(old, new)
            path = pairs_dir / f"{pair_file_name(old.label, new.label)}.json"
            path.write_text(codec.dumps(data), encoding="utf-8")
            self._deps.progress(f"wrote {path}")
        self._write_index(pairs_dir, {pair_file_name(a.label, b.label) for a, b in all_pairs})

    def _toolchain(self, rev: Revision) -> Toolchain:
        if rev.label not in self._toolchains:
            self._deps.progress(f"preparing binaries of {rev.label} ({rev.commit[:7]})")
            self._toolchains[rev.label] = build(
                rev,
                self._work,
                make_build_cache(rev, self._work, self._options.rebuild),
                self._deps.cargo,
                self._deps.help_probe,
                self._deps.runner,
                self._settings,
            )
        return self._toolchains[rev.label]

    def _snapshot(self, rev: Revision) -> RevisionSnapshot:
        if rev.label not in self._snapshots:
            manifest = parse_manifest(rev.read_text(MANIFEST_PATH))
            checks: dict[str, dict | None] = {}
            errors: dict[str, str] = {}
            for e in manifest.entries:
                base = e.spec.base_path
                checks[base], error = _parse_check(rev.read_text(f"{base}.check.json"))
                if error is not None:
                    errors[base] = error
            self._snapshots[rev.label] = RevisionSnapshot(
                manifest, rev.blob_table(TESTS_PREFIX), checks, errors
            )
        return self._snapshots[rev.label]

    def _version_info(self, rev: Revision) -> VersionInfo:
        return assemble.version_info(
            rev.label, rev.commit, rev.date(), self._toolchain(rev).describe()
        )

    def collect_pair(self, old: Revision, new: Revision) -> PairData:
        label = pair_label(old.label, new.label)
        changes = detect_changes(self._snapshot(old), self._snapshot(new))
        self._deps.progress(f"{label}: {len(changes.changes)} changed tests")
        revs = {"old": old, "new": new}
        toolchains = (self._toolchain(old), self._toolchain(new))
        tests = [self._run_change(label, change, revs, toolchains) for change in changes.changes]
        release_notes = assemble.extract_release_notes(
            new.read_text("VERSION.md"), new.release_notes_heading()
        )
        return assemble.build_pair_data(
            self._generated_at,
            self._version_info(old),
            self._version_info(new),
            release_notes,
            changes,
            tests,
        )

    def _run_change(
        self,
        label: str,
        change: TestChange,
        revs: dict[str, Revision],
        toolchains: tuple[Toolchain, Toolchain],
    ) -> TestResult:
        old_tc, new_tc = toolchains
        inputs = []
        for planned in inputs_to_run(change):
            rev = revs[planned.input_rev]
            entry = planned.entry
            base = entry.spec.base_path
            snapshot = self._snapshot(rev)
            source = rev.read_text(f"{base}.ns") or ""
            check = snapshot.checks.get(base)
            test_input = TestInput(rev, entry, source, check or {}, snapshot.check_errors.get(base))
            cases = entry.kind.cases(test_input)
            exts = entry.kind.std_exts(entry.spec)
            prepared = self._deps.inputs.write(label, planned.input_rev, base, source)
            evaluation = evaluate_input(
                test_input,
                planned.input_rev,
                cases,
                old_tc.run_cases(prepared, exts, cases),
                new_tc.run_cases(prepared, exts, cases),
            )
            inputs.append(assemble.to_input_result(evaluation, planned.role, source, check))
        return assemble.to_test_result(change, inputs)

    def _write_index(self, pairs_dir: Path, current: set[str]) -> None:
        """index.json は pairs/ にある現在の隣接ペアのファイルの summary から作り直す"""
        selected, skipped = select_index_files(sorted(pairs_dir.glob("*.json")), current)
        for path in skipped:
            self._deps.progress(f"skipped {path} (not a current adjacent pair)")
        pairs = [codec.loads(PairData, p.read_text(encoding="utf-8")) for p in selected]
        index = assemble.build_index(self._generated_at, self._deps.git.head(), pairs)
        path = self._options.data_dir / "index.json"
        path.write_text(codec.dumps(index), encoding="utf-8")
        self._deps.progress(f"wrote {path}")


def select_index_files(files: list[Path], current: set[str]) -> tuple[list[Path], list[Path]]:
    """index に載せるペアのファイルと、外すファイル（以前の --include-wip の結果や、
    タグの追加で隣接でなくなったペア）"""
    selected = [f for f in files if f.stem in current]
    skipped = [f for f in files if f.stem not in current]
    return selected, skipped


def _parse_check(text: str | None) -> tuple[dict | None, str | None]:
    """check.json の文字列 → (内容, 無い・読めない理由)"""
    if text is None:
        return None, "check.json not found"
    try:
        value = json.loads(text)
    except ValueError:
        return None, "invalid check.json"
    if not isinstance(value, dict):
        return None, "invalid check.json"
    shape_error = check_shape_error(value)
    if shape_error is not None:
        return None, shape_error
    return value, None


def _now() -> datetime.datetime:
    return datetime.datetime.now().astimezone().replace(microsecond=0)


def collect(options: CollectOptions, git: GitRepo, runner: ProcessRunner) -> None:
    """本物の依存で収集する"""
    deps = CollectDeps(
        git=git,
        runner=runner,
        cargo=SubprocessCargo(runner),
        help_probe=SubprocessHelpProbe(runner),
        work_tree_files=LocalWorkTreeFiles(options.repo_root),
        inputs=InputWriter(WorkDir(options.work_dir)),
        clock=_now,
        progress=lambda m: print(m, file=sys.stderr),
    )
    Collector(options, deps).run()
