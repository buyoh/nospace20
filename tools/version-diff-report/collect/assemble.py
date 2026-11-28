"""判定の結果 → report_schema の PairData / IndexData（件数の集計を含む）。"""

from __future__ import annotations

from typing import Sequence

from report_schema.codec import truncate_text
from report_schema.model import (
    BehaviorSummary,
    CaseResult,
    CheckSummary,
    IndexData,
    IndexPair,
    InputResult,
    MovedTest,
    PairData,
    PairSummary,
    ReleaseNotes,
    RunPair,
    RunResult,
    SummaryRunPair,
    TestResult,
    TestsSummary,
    UnsupportedEntry,
    VersionInfo,
    pair_file_name,
)

from .changes import PairChanges, TestChange
from .toolchain import ToolchainDescription
from .verdict import CaseEvaluation, InputEvaluation, JudgedRun
from .versions import version_sort_key

TEXT_FIELDS = ("compile_diagnostics", "stdout", "run_error", "run_log")


def to_run_result(run: JudgedRun) -> RunResult:
    o = run.outcome
    texts = {}
    truncated = []
    for name in TEXT_FIELDS:
        text, cut = truncate_text(getattr(o, name))
        texts[name] = text
        if cut:
            truncated.append(name)
    return RunResult(
        status=o.status,
        compile_exit_code=o.compile_exit_code,
        run_exit_code=o.run_exit_code,
        traced=o.traced,
        total_steps=o.total_steps,
        commands=o.commands,
        elapsed_ms=o.elapsed_ms,
        verdict=run.verdict,
        truncated=tuple(truncated),
        **texts,
    )


def to_case_result(ev: CaseEvaluation) -> CaseResult:
    self_check = ev.comparison.self_check
    return CaseResult(
        name=ev.case.name,
        stdin=ev.case.stdin,
        expected_stdout=ev.case.expected_stdout,
        self_check=CheckSummary(self_check.result, self_check.reasons),
        classification=ev.classification,
        differing_fields=ev.differing,
        runs=RunPair(to_run_result(ev.comparison.old), to_run_result(ev.comparison.new)),
    )


def to_input_result(ev: InputEvaluation, role: str, source: str, check: dict | None) -> InputResult:
    text, cut = truncate_text(source)
    return InputResult(
        rev=ev.rev,
        role=role,
        source=text,
        check=check,
        self_check=ev.self_check,
        classification=ev.classification,
        summary_runs=SummaryRunPair(ev.summary_old, ev.summary_new),
        cases=tuple(to_case_result(c) for c in ev.cases),
        truncated=("source",) if cut else (),
    )


def to_test_result(change: TestChange, inputs: Sequence[InputResult]) -> TestResult:
    return TestResult(
        base_path=change.base_path,
        kind=change.kind,
        changed_parts=change.changed_parts,
        old_spec=None if change.old is None else change.old.spec,
        new_spec=None if change.new is None else change.new.spec,
        classification=inputs[0].classification,
        inputs=tuple(inputs),
    )


def summarize(tests: Sequence[TestResult], moved_count: int) -> PairSummary:
    kinds = {k: sum(1 for t in tests if t.kind == k) for k in ("added", "modified", "deleted")}
    behavior = {
        k: sum(1 for t in tests if t.classification == k)
        for k in ("now_passes", "now_fails", "changed", "same", "error")
    }
    return PairSummary(TestsSummary(**kinds, moved=moved_count), BehaviorSummary(**behavior))


def extract_release_notes(version_md: str | None, heading: str) -> ReleaseNotes | None:
    """VERSION.md の heading の行から次の "## " の行の手前まで"""
    if version_md is None:
        return None
    lines = version_md.splitlines()
    try:
        start = next(i for i, line in enumerate(lines) if line.strip() == heading)
    except StopIteration:
        return None
    end = next(
        (i for i in range(start + 1, len(lines)) if lines[i].startswith("## ")), len(lines)
    )
    return ReleaseNotes(heading, "\n".join(lines[start + 1 : end]).strip("\n") + "\n")


def version_info(name: str, commit: str, date: str, description: ToolchainDescription) -> VersionInfo:
    return VersionInfo(name, commit, date, description.build, description.cli)


def build_pair_data(
    generated_at: str,
    old: VersionInfo,
    new: VersionInfo,
    release_notes: ReleaseNotes | None,
    changes: PairChanges,
    tests: Sequence[TestResult],
) -> PairData:
    return PairData(
        generated_at=generated_at,
        old=old,
        new=new,
        release_notes=release_notes,
        summary=summarize(tests, len(changes.moved)),
        tests=tuple(sorted(tests, key=lambda t: t.base_path)),
        moved=tuple(MovedTest(m.name, m.old_base_path, m.new_base_path) for m in changes.moved),
        unsupported=tuple(
            UnsupportedEntry(rev, u.name, u.type, u.reason) for rev, u in changes.unsupported
        ),
    )


def build_index(generated_at: str, repo_head: str, pairs: Sequence[PairData]) -> IndexData:
    """pairs/ にある全ペアから目次を作る。versions は各ペアの写しから（新しい収集を優先）"""
    ordered = sorted(pairs, key=lambda p: version_sort_key(p.new.name))
    versions: dict[str, VersionInfo] = {}
    for p in sorted(pairs, key=lambda p: p.generated_at):
        versions[p.old.name] = p.old
        versions[p.new.name] = p.new
    return IndexData(
        generated_at=generated_at,
        repo_head=repo_head,
        versions=tuple(versions[n] for n in sorted(versions, key=version_sort_key)),
        pairs=tuple(
            IndexPair(
                p.old.name,
                p.new.name,
                f"pairs/{pair_file_name(p.old.name, p.new.name)}.json",
                p.summary,
            )
            for p in ordered
        ),
    )

