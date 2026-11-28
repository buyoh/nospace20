"""PairData → ペアのページのビューモデル（純粋。04-html-report.md）。

分類・照合の結果は JSON の値をそのまま使う。ここで行うのは並べ替え・差分・省略と、
表示する記号・注記・ラベルの決定だけ。マークアップはテンプレート（templates/pair.html.j2）が持つ。
"""

from __future__ import annotations

import json
from dataclasses import dataclass

from report_schema.model import (
    CaseResult,
    InputResult,
    MovedTest,
    PairData,
    RunResult,
    SummaryRun,
    TestResult,
    TestSpec,
    UnsupportedEntry,
    VersionInfo,
)

from .diff_view import DiffLine, Excerpt, excerpt, unified_diff
from .display import (
    build_label,
    classification_label,
    cli_title,
    kind_label,
    pair_title,
    result_symbol,
    short_commit,
)
from .ordering import ordered_tests

SELF_CHECK_NOTE = (
    "The expectation of this test does not hold on the CLI path even with the input's own version"
)
DIFFED_FIELDS = ("stdout", "compile_diagnostics", "run_error", "run_log")
OUTPUT_FIELDS = (
    ("compile_diagnostics", "compile diagnostics"),
    ("stdout", "stdout"),
    ("run_error", "run error"),
    ("run_log", "run log"),
)
KIND_CHIPS = ("added", "modified", "deleted")
CLASSIFICATION_CHIPS = ("now_passes", "now_fails", "changed", "same", "error")
TESTS_PREFIX = "resources/tests/"
SELF_TARGET = "whitespace-self"

Diff = tuple[DiffLine, ...]


@dataclass(frozen=True)
class VersionHeader:
    """ページの先頭のバージョンの表示"""

    name: str
    short_commit: str
    date: str
    cli_title: str


@dataclass(frozen=True)
class BuildFailureBox:
    """ビルドに失敗した側と、そのログの末尾"""

    version: str
    label: str  # "failed (cargo)"
    log: Excerpt


@dataclass(frozen=True)
class Chip:
    """フィルタのボタン 1 つ"""

    axis: str  # kind | cls
    value: str
    label: str
    count: int


@dataclass(frozen=True)
class Chips:
    """要約のボタンの 2 段（種類・分類）"""

    kinds: tuple[Chip, ...]
    classifications: tuple[Chip, ...]
    moved_count: int


@dataclass(frozen=True)
class ReleaseNotesView:
    """VERSION.md の該当セクション"""

    heading: str
    rev_name: str
    body: Excerpt


@dataclass(frozen=True)
class ResultCell:
    """一覧の旧・新のセル"""

    symbol: str  # 自己照合の失敗は "△" が付く
    css: str  # "pass" / "fail weak" など
    title: str
    status: str
    note: str | None


@dataclass(frozen=True)
class LabeledOutput:
    """実行結果の 1 つの出力"""

    label: str
    truncated: bool
    text: Excerpt


@dataclass(frozen=True)
class RunBox:
    """1 ケースを 1 バイナリで実行した結果の箱"""

    version: str
    symbol: str
    css: str
    verdict: str
    status: str
    elapsed_ms: int
    reasons: str | None
    unverified: str | None
    traced: str | None  # "{1: 2, 3: 4}"（波括弧を含めてここで作る）
    outputs: tuple[LabeledOutput, ...]  # 空の出力は含めない
    total_steps: int | None
    commands: Excerpt | None


@dataclass(frozen=True)
class CaseHeader:
    """ケース名と入出力の期待値（success_io などのときだけ）"""

    name: str
    classification_label: str
    stdin: Excerpt | None
    expected_stdout: Excerpt | None


@dataclass(frozen=True)
class CaseView:
    """入力の 1 ケース"""

    header: CaseHeader | None
    old_run: RunBox
    new_run: RunBox
    output_diffs: tuple[Diff, ...]  # 差のあった出力ごとの差分（空でないものだけ）


@dataclass(frozen=True)
class InputSectionView:
    """1 つの入力（あるリビジョンの .ns と check.json）"""

    rev_name: str
    role: str  # primary | secondary
    self_check_note: str | None  # 自己照合の失敗の理由
    source: Excerpt
    source_truncated: bool
    check: Excerpt
    cases: tuple[CaseView, ...]


@dataclass(frozen=True)
class InputChangesView:
    """modified のテストの入力の差分"""

    diffs: tuple[Diff, ...]  # 空なら「(no content changes)」


@dataclass(frozen=True)
class TestBodyView:
    """一覧の行を開いたときの中身"""

    __test__ = False

    base_path: str
    kind: str
    changed_parts: str  # " — changed: source, check" / ""
    name: str
    comment: str
    std_ext: str
    exclude_std_ext: str
    exclude_targets: str
    input_changes: InputChangesView | None  # modified で入力が 2 つのときだけ
    inputs: tuple[InputSectionView, ...]


@dataclass(frozen=True)
class TestRowView:
    """一覧の 1 行（テスト）"""

    __test__ = False

    kind: str  # data-kind
    classification: str  # data-cls
    kind_label: str
    classification_label: str
    short_path: str
    excluded_self: bool  # whitespace-self から除外されている
    type: str
    old_cell: ResultCell
    new_cell: ResultCell
    body: TestBodyView


@dataclass(frozen=True)
class MovedItem:
    """移動だけのテスト"""

    old_base_path: str
    new_base_path: str
    name: str


@dataclass(frozen=True)
class UnsupportedItem:
    """実行しない manifest のエントリ"""

    name: str
    reason: str
    type: str
    rev_name: str


@dataclass(frozen=True)
class PairView:
    """ペアのページ全体"""

    title: str
    old: VersionHeader
    new: VersionHeader
    build_failures: tuple[BuildFailureBox, ...]
    chips: Chips | None  # テストの変更が無ければ None
    release_notes: ReleaseNotesView | None
    has_changes: bool
    tests: tuple[TestRowView, ...]
    moved: tuple[MovedItem, ...]
    unsupported: tuple[UnsupportedItem, ...]


def _version_header(v: VersionInfo) -> VersionHeader:
    return VersionHeader(v.name, short_commit(v.commit), v.date, cli_title(v))


def _build_failures(pair: PairData) -> tuple[BuildFailureBox, ...]:
    return tuple(
        BuildFailureBox(v.name, build_label(v), excerpt(v.build.log_tail or ""))
        for v in (pair.old, pair.new)
        if v.build.status != "ok"
    )


def _chips(pair: PairData) -> Chips:
    t = pair.summary.tests
    b = pair.summary.behavior
    return Chips(
        kinds=tuple(Chip("kind", k, kind_label(k), getattr(t, k)) for k in KIND_CHIPS),
        classifications=tuple(
            Chip("cls", c, classification_label(c), getattr(b, c)) for c in CLASSIFICATION_CHIPS
        ),
        moved_count=t.moved,
    )


def _release_notes(pair: PairData) -> ReleaseNotesView | None:
    notes = pair.release_notes
    if notes is None:
        return None
    return ReleaseNotesView(notes.heading, pair.new.name, excerpt(notes.body))


def _spec(test: TestResult) -> TestSpec:
    spec = test.new_spec or test.old_spec
    assert spec is not None
    return spec


def _side_run(case: CaseResult, side: str) -> RunResult:
    return case.runs.old if side == "old" else case.runs.new


def result_cell(summary: SummaryRun, primary: InputResult, side: str, old_status: str | None = None) -> ResultCell:
    """一覧のセル。side は old | new、old_status は旧の側の status（新の側のセルで使う）"""
    symbol, css = result_symbol(summary.result)
    weak = primary.self_check.result == "fail"
    title_parts = [summary.first_reason] if summary.first_reason else []
    if weak:
        symbol = "△" + symbol
        title_parts.append(SELF_CHECK_NOTE)
        title_parts.extend(primary.self_check.reasons)
    notes = []
    if side == "new" and old_status == summary.status:
        differing = sorted({f for c in primary.cases for f in c.differing_fields} - {"status"})
        if differing:
            notes.append(", ".join(differing) + " differs")
    unverified = sorted({u for c in primary.cases for u in _side_run(c, side).verdict.unverified})
    if unverified:
        notes.append(", ".join(unverified) + " unverified")
    return ResultCell(
        symbol=symbol,
        css=css + (" weak" if weak else ""),
        title=" / ".join(title_parts),
        status=summary.status,
        note="; ".join(notes) if notes else None,
    )


def _rev_name(pair: PairData, rev: str) -> str:
    return pair.old.name if rev == "old" else pair.new.name


def _check_text(check: dict | None) -> str:
    return "(missing)" if check is None else json.dumps(check, ensure_ascii=False, indent=1)


def _non_empty(diffs: list[Diff]) -> tuple[Diff, ...]:
    return tuple(d for d in diffs if d)


def _input_changes(pair: PairData, old_input: InputResult, new_input: InputResult) -> InputChangesView:
    a, b = pair.old.name, pair.new.name
    return InputChangesView(
        _non_empty(
            [
                unified_diff(old_input.source, new_input.source, f"{a}/.ns", f"{b}/.ns"),
                unified_diff(
                    _check_text(old_input.check), _check_text(new_input.check), f"{a}/check.json", f"{b}/check.json"
                ),
            ]
        )
    )


def _join_or_none(items: tuple[str, ...], sep: str) -> str | None:
    return sep.join(items) if items else None


def run_box(version: str, run: RunResult) -> RunBox:
    symbol, css = result_symbol(run.verdict.result)
    traced = None
    if run.traced is not None:
        traced = "{" + ", ".join(f"{k}: {v}" for k, v in sorted(run.traced.items())) + "}"
    outputs = tuple(
        LabeledOutput(label, field in run.truncated, excerpt(getattr(run, field)))
        for field, label in OUTPUT_FIELDS
        if getattr(run, field)
    )
    commands = excerpt("\n".join("$ " + c for c in run.commands)) if run.commands else None
    return RunBox(
        version=version,
        symbol=symbol,
        css=css,
        verdict=run.verdict.result,
        status=run.status,
        elapsed_ms=run.elapsed_ms,
        reasons=_join_or_none(run.verdict.reasons, "; "),
        unverified=_join_or_none(run.verdict.unverified, ", "),
        traced=traced,
        outputs=outputs,
        total_steps=run.total_steps,
        commands=commands,
    )


def _case_view(pair: PairData, case: CaseResult) -> CaseView:
    header = None
    if case.name is not None or case.expected_stdout is not None or case.stdin:
        header = CaseHeader(
            name=case.name or "default",
            classification_label=classification_label(case.classification),
            stdin=excerpt(case.stdin) if case.stdin else None,
            expected_stdout=None if case.expected_stdout is None else excerpt(case.expected_stdout),
        )
    a, b = pair.old.name, pair.new.name
    diffs = _non_empty(
        [
            unified_diff(getattr(case.runs.old, f), getattr(case.runs.new, f), f"{a}/{f}", f"{b}/{f}")
            for f in DIFFED_FIELDS
            if f in case.differing_fields
        ]
    )
    return CaseView(header, run_box(a, case.runs.old), run_box(b, case.runs.new), diffs)


def _input_section(pair: PairData, input_result: InputResult) -> InputSectionView:
    self_check = input_result.self_check
    return InputSectionView(
        rev_name=_rev_name(pair, input_result.rev),
        role="primary" if input_result.role == "primary" else "secondary",
        self_check_note="; ".join(self_check.reasons) if self_check.result == "fail" else None,
        source=excerpt(input_result.source),
        source_truncated="source" in input_result.truncated,
        check=excerpt(_check_text(input_result.check)),
        cases=tuple(_case_view(pair, c) for c in input_result.cases),
    )


def _dash_join(items: tuple[str, ...]) -> str:
    return ", ".join(items) or "-"


def _test_body(pair: PairData, test: TestResult) -> TestBodyView:
    spec = _spec(test)
    show_changes = test.kind == "modified" and len(test.inputs) > 1
    return TestBodyView(
        base_path=spec.base_path,
        kind=test.kind,
        changed_parts=f" — changed: {', '.join(test.changed_parts)}" if test.changed_parts else "",
        name=spec.name,
        comment=spec.comment or "-",
        std_ext=_dash_join(spec.std_ext),
        exclude_std_ext=_dash_join(spec.exclude_std_ext),
        exclude_targets=_dash_join(spec.exclude_targets),
        input_changes=_input_changes(pair, test.inputs[1], test.inputs[0]) if show_changes else None,
        inputs=tuple(_input_section(pair, i) for i in test.inputs),
    )


def _test_row(pair: PairData, test: TestResult) -> TestRowView:
    spec = _spec(test)
    primary = test.inputs[0]
    runs = primary.summary_runs
    return TestRowView(
        kind=test.kind,
        classification=test.classification,
        kind_label=kind_label(test.kind),
        classification_label=classification_label(test.classification),
        short_path=spec.base_path.removeprefix(TESTS_PREFIX),
        excluded_self=SELF_TARGET in spec.exclude_targets,
        type=spec.type,
        old_cell=result_cell(runs.old, primary, "old"),
        new_cell=result_cell(runs.new, primary, "new", runs.old.status),
        body=_test_body(pair, test),
    )


def _moved(m: MovedTest) -> MovedItem:
    return MovedItem(m.old_base_path, m.new_base_path, m.name)


def _unsupported(pair: PairData, u: UnsupportedEntry) -> UnsupportedItem:
    return UnsupportedItem(u.name, u.reason, u.type, _rev_name(pair, u.rev))


def pair_view(pair: PairData) -> PairView:
    has_changes = bool(pair.tests or pair.moved)
    return PairView(
        title=pair_title(pair.old.name, pair.new.name),
        old=_version_header(pair.old),
        new=_version_header(pair.new),
        build_failures=_build_failures(pair),
        chips=_chips(pair) if has_changes else None,
        release_notes=_release_notes(pair),
        has_changes=has_changes,
        tests=tuple(_test_row(pair, t) for t in ordered_tests(pair.tests)),
        moved=tuple(_moved(m) for m in pair.moved),
        unsupported=tuple(_unsupported(pair, u) for u in pair.unsupported),
    )
