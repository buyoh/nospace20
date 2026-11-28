"""PairData → ペアのページの文字列（04-html-report.md）。

分類・照合の結果は JSON の値をそのまま使う。表示側で行うのは並べ替え・差分・省略・フィルタだけ。
"""

from __future__ import annotations

import json
from html import escape

from report_schema.model import (
    CaseResult,
    InputResult,
    PairData,
    RunResult,
    SummaryRun,
    TestResult,
    TestSpec,
    VersionInfo,
)

from .diff_view import pre_block, unified_diff
from .layout import (
    CLASSIFICATION_LABELS,
    KIND_LABELS,
    build_cell,
    cli_title,
    page,
    short_commit,
)
from .ordering import ordered_tests

RESULT_SYMBOLS = {"pass": ("✓", "pass"), "fail": ("✗", "fail"), "n/a": ("–", "na")}
SELF_CHECK_NOTE = (
    "The expectation of this test does not hold on the CLI path even with the input's own version"
)
DIFFED_FIELDS = ("stdout", "compile_diagnostics", "run_error", "run_log")


def render_pair(pair: PairData) -> str:
    old, new = pair.old.name, pair.new.name
    title = f"{old} → {new}"
    parts = [
        f"<h1>{escape(title)}</h1>",
        f"<p>{_version_header(pair.old)} → {_version_header(pair.new)}</p>",
        _build_failures(pair),
    ]
    has_changes = bool(pair.tests or pair.moved)
    if has_changes:
        parts.append(_summary_chips(pair))
    parts.append(_release_notes(pair))
    if not has_changes:
        parts.append(f"<p>No test changes between {escape(old)} and {escape(new)}</p>")
    else:
        parts.append(_legend())
        parts.append(_test_list(pair))
        parts.append(_moved(pair))
    parts.append(_unsupported(pair))
    return page(title, "\n".join(p for p in parts if p), with_script=has_changes)


def _version_header(v: VersionInfo) -> str:
    return (
        f'<span title="{escape(cli_title(v))}">{escape(v.name)} '
        f'<span class="muted">({escape(short_commit(v.commit))}, {escape(v.date)})</span></span>'
    )


def _build_failures(pair: PairData) -> str:
    blocks = []
    for v in (pair.old, pair.new):
        if v.build.status != "ok":
            blocks.append(
                f"<div class=\"box\"><h4>{escape(v.name)}: build {build_cell(v)}</h4>"
                f"{pre_block(v.build.log_tail or '')}</div>"
            )
    return "".join(blocks)


def _chip(axis: str, value: str, label: str, count: int) -> str:
    return (
        f'<button class="chip" data-axis="{axis}" data-value="{escape(value)}">'
        f"{escape(label)} {count}</button>"
    )


def _summary_chips(pair: PairData) -> str:
    t = pair.summary.tests
    b = pair.summary.behavior
    kinds = "".join(
        _chip("kind", k, KIND_LABELS[k], getattr(t, k)) for k in ("added", "modified", "deleted")
    )
    classes = "".join(
        _chip("cls", c, CLASSIFICATION_LABELS[c], getattr(b, c))
        for c in ("now_passes", "now_fails", "changed", "same", "error")
    )
    moved = f'<span class="muted">(+ {t.moved} moved)</span>' if t.moved else ""
    return f'<div class="chips">{kinds}</div><div class="chips">{classes} {moved}</div>'


def _release_notes(pair: PairData) -> str:
    notes = pair.release_notes
    if notes is None:
        return ""
    return (
        f"<details><summary>Release notes (VERSION.md &quot;{escape(notes.heading)}&quot; "
        f"at {escape(pair.new.name)})</summary>{pre_block(notes.body)}</details>"
    )


def _legend() -> str:
    return (
        '<div class="legend">✓ pass / ✗ fail / – not applicable (build failed). '
        "△ marks a test whose expectation does not hold on the CLI path even with its own "
        "version (self-check failed); its pass/fail flips are reported as <b>changed</b>, "
        "not as now passes / now fails. "
        "&quot;unverified&quot; lists expectations the CLI cannot check (e.g. the phase of "
        "a syntax error; semantic errors also pass as syntax errors).</div>"
    )


def _test_list(pair: PairData) -> str:
    head = (
        '<div class="head-row"><span>Kind</span><span>Behavior</span><span>Test</span>'
        f"<span>Type</span><span>{escape(pair.old.name)}</span><span>{escape(pair.new.name)}</span></div>"
    )
    rows = [_test_row(pair, t) for t in ordered_tests(pair.tests)]
    return "<h2>Tests</h2>" + head + "".join(rows)


def _spec(test: TestResult) -> TestSpec:
    spec = test.new_spec or test.old_spec
    assert spec is not None
    return spec


def _cell(summary: SummaryRun, primary: InputResult, other_status: str | None, side: str) -> str:
    symbol, css = RESULT_SYMBOLS.get(summary.result, ("?", "na"))
    weak = primary.self_check.result == "fail"
    title_parts = [summary.first_reason] if summary.first_reason else []
    if weak:
        symbol = "△" + symbol
        title_parts.append(SELF_CHECK_NOTE)
        title_parts.extend(primary.self_check.reasons)
    notes = []
    if side == "new" and other_status == summary.status:
        differing = sorted({f for c in primary.cases for f in c.differing_fields} - {"status"})
        if differing:
            notes.append(", ".join(differing) + " differs")
    unverified = sorted(
        {u for c in primary.cases for u in getattr(c.runs, side).verdict.unverified}
    )
    if unverified:
        notes.append(", ".join(unverified) + " unverified")
    note = f' <span class="muted">({escape("; ".join(notes))})</span>' if notes else ""
    return (
        f'<span class="{css}{" weak" if weak else ""}" title="{escape(" / ".join(title_parts))}">'
        f"{symbol} {escape(summary.status)}</span>{note}"
    )


def _test_row(pair: PairData, test: TestResult) -> str:
    spec = _spec(test)
    primary = test.inputs[0]
    excluded = (
        '<span class="badge">excluded: whitespace-self</span>'
        if "whitespace-self" in spec.exclude_targets
        else ""
    )
    short_path = spec.base_path.removeprefix("resources/tests/")
    summary = (
        f'<summary><span>{escape(KIND_LABELS.get(test.kind, test.kind))}</span>'
        f"<span>{escape(CLASSIFICATION_LABELS.get(test.classification, test.classification))}</span>"
        f'<span class="path">{escape(short_path)}{excluded}</span>'
        f"<span>{escape(spec.type)}</span>"
        f"<span>{_cell(primary.summary_runs.old, primary, None, 'old')}</span>"
        f"<span>{_cell(primary.summary_runs.new, primary, primary.summary_runs.old.status, 'new')}</span>"
        "</summary>"
    )
    return (
        f'<details class="test" data-kind="{escape(test.kind)}" data-cls="{escape(test.classification)}">'
        f"{summary}<div class=\"body\">{_test_body(pair, test)}</div></details>"
    )


def _test_body(pair: PairData, test: TestResult) -> str:
    spec = _spec(test)
    changed = f" — changed: {', '.join(test.changed_parts)}" if test.changed_parts else ""
    meta = (
        f"<p><b>{escape(spec.base_path)}</b> ({escape(test.kind)}{escape(changed)}) "
        f'<span class="muted">name: {escape(spec.name)}</span><br>'
        f'<span class="muted">comment: {escape(spec.comment or "-")} / '
        f"std_ext: {escape(', '.join(spec.std_ext) or '-')} / "
        f"exclude_std_ext: {escape(', '.join(spec.exclude_std_ext) or '-')} / "
        f"exclude_targets: {escape(', '.join(spec.exclude_targets) or '-')}</span></p>"
    )
    parts = [meta]
    if test.kind == "modified" and len(test.inputs) > 1:
        parts.append(_input_changes(pair, test.inputs[1], test.inputs[0]))
    for input_result in test.inputs:
        parts.append(_input_section(pair, input_result))
    return "".join(parts)


def _rev_name(pair: PairData, rev: str) -> str:
    return pair.old.name if rev == "old" else pair.new.name


def _check_text(check: dict | None) -> str:
    return "(missing)" if check is None else json.dumps(check, ensure_ascii=False, indent=1)


def _input_changes(pair: PairData, old_input: InputResult, new_input: InputResult) -> str:
    a, b = pair.old.name, pair.new.name
    diffs = unified_diff(old_input.source, new_input.source, f"{a}/.ns", f"{b}/.ns") + unified_diff(
        _check_text(old_input.check), _check_text(new_input.check), f"{a}/check.json", f"{b}/check.json"
    )
    return f'<h4>Input changes</h4>{diffs or "<p class=muted>(no content changes)</p>"}'


def _input_section(pair: PairData, input_result: InputResult) -> str:
    role = "primary" if input_result.role == "primary" else "secondary"
    self_check = input_result.self_check
    self_note = (
        f' <span class="fail">self-check failed: {escape("; ".join(self_check.reasons))}</span>'
        if self_check.result == "fail"
        else ""
    )
    head = (
        f"<h4>Input: {escape(_rev_name(pair, input_result.rev))} ({role}){self_note}</h4>"
        '<div class="cols">'
        f'<div class="box"><h4>source (.ns){" (truncated)" if "source" in input_result.truncated else ""}</h4>'
        f"{pre_block(input_result.source)}</div>"
        f'<div class="box"><h4>expected (check.json)</h4>{pre_block(_check_text(input_result.check))}</div>'
        "</div>"
    )
    cases = "".join(_case_section(pair, c) for c in input_result.cases)
    return head + cases


def _case_section(pair: PairData, case: CaseResult) -> str:
    parts = []
    if case.name is not None or case.expected_stdout is not None or case.stdin:
        parts.append(
            f'<div class="label">case: {escape(case.name or "default")} '
            f"— {escape(CLASSIFICATION_LABELS.get(case.classification, case.classification))}</div>"
        )
        if case.stdin:
            parts.append(f'<div class="label">stdin</div>{pre_block(case.stdin)}')
        if case.expected_stdout is not None:
            parts.append(f'<div class="label">expected stdout</div>{pre_block(case.expected_stdout)}')
    parts.append(
        '<div class="cols">'
        f"{_run_box(pair.old.name, case.runs.old)}{_run_box(pair.new.name, case.runs.new)}</div>"
    )
    diffs = "".join(
        unified_diff(
            getattr(case.runs.old, f), getattr(case.runs.new, f), f"{pair.old.name}/{f}", f"{pair.new.name}/{f}"
        )
        for f in DIFFED_FIELDS
        if f in case.differing_fields
    )
    if diffs:
        parts.append(f'<div class="label">output diff</div>{diffs}')
    return "".join(parts)


def _run_box(version: str, run: RunResult) -> str:
    symbol, css = RESULT_SYMBOLS.get(run.verdict.result, ("?", "na"))
    lines = [
        f'<h4>{escape(version)}: <span class="{css}">{symbol} {escape(run.verdict.result)}</span> '
        f"{escape(run.status)} <span class=\"muted\">{run.elapsed_ms} ms</span></h4>"
    ]
    if run.verdict.reasons:
        lines.append(f'<div class="label">reasons: {escape("; ".join(run.verdict.reasons))}</div>')
    if run.verdict.unverified:
        lines.append(f'<div class="label">unverified: {escape(", ".join(run.verdict.unverified))}</div>')
    if run.traced is not None:
        traced = ", ".join(f"{k}: {v}" for k, v in sorted(run.traced.items()))
        lines.append(f'<div class="label">traced: {{{escape(traced)}}}</div>')
    for field, label in (
        ("compile_diagnostics", "compile diagnostics"),
        ("stdout", "stdout"),
        ("run_error", "run error"),
        ("run_log", "run log"),
    ):
        text = getattr(run, field)
        if text:
            cut = " (truncated)" if field in run.truncated else ""
            lines.append(f'<div class="label">{label}{cut}</div>{pre_block(text)}')
    if run.total_steps is not None:
        lines.append(f'<div class="label">total steps: {run.total_steps}</div>')
    if run.commands:
        lines.append(pre_block("\n".join("$ " + c for c in run.commands), "cmd"))
    return f'<div class="box">{"".join(lines)}</div>'


def _moved(pair: PairData) -> str:
    if not pair.moved:
        return ""
    items = "".join(
        f"<li>{escape(m.old_base_path)} → {escape(m.new_base_path)} "
        f'<span class="muted">({escape(m.name)})</span></li>'
        for m in pair.moved
    )
    return f"<h2>Moved (content unchanged, not executed)</h2><ul>{items}</ul>"


def _unsupported(pair: PairData) -> str:
    if not pair.unsupported:
        return ""
    items = "".join(
        f"<li>{escape(u.name)} <span class=\"muted\">{escape(u.reason)} (type: {escape(u.type)}) at "
        f"{escape(_rev_name(pair, u.rev))}</span></li>"
        for u in pair.unsupported
    )
    return f"<h2>Unsupported manifest entries (not executed)</h2><ul>{items}</ul>"

