"""照合の関門、自己照合、旧新の差の分類、ケースの集約（02-build-and-run.md）。"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Callable, Sequence

from report_schema.model import CheckSummary, SummaryRun, Verdict

from .outcome import RunOutcome
from .test_kinds import CaseInput, TestInput

# 照合できない status は TestKind.judge に届けずに決まった結果にする
UNJUDGEABLE: dict[str, Verdict] = {
    "build_failed": Verdict("n/a", ("build failed",)),
    "timeout": Verdict("fail", ("timeout",)),
    "crash": Verdict("fail", ("crash",)),
    "arg_error": Verdict("fail", ("argument error",)),
}


def judge(test_input: TestInput, case: CaseInput, outcome: RunOutcome) -> Verdict:
    fixed = UNJUDGEABLE.get(outcome.status)
    if fixed is not None:
        return fixed
    if test_input.check_error is not None:
        # check.json が無い・読めないときは期待値を照合できない
        return Verdict("fail", (test_input.check_error,))
    return test_input.entry.kind.judge(test_input, case, outcome)


@dataclass(frozen=True)
class JudgedRun:
    """1 ケースの 1 バイナリでの実行結果と照合結果"""

    outcome: RunOutcome
    verdict: Verdict


@dataclass(frozen=True)
class CaseComparison:
    """1 ケースを旧・新で実行した結果と、そのケースの自己照合"""

    old: JudgedRun
    new: JudgedRun
    self_check: Verdict  # 入力のリビジョン自身のバイナリでの照合結果


def differing_fields(a: RunOutcome, b: RunOutcome) -> tuple[str, ...]:
    return tuple(f for f in RunOutcome.COMPARED_FIELDS if getattr(a, f) != getattr(b, f))


@dataclass(frozen=True)
class ClassificationRule:
    """旧新の差の分類の規則 1 行"""

    classification: str
    matches: Callable[[CaseComparison], bool]


def _either_uncompared(c: CaseComparison) -> bool:
    # 比べられない status の集合は照合の関門（UNJUDGEABLE）と同じものを使う
    return c.old.outcome.status in UNJUDGEABLE or c.new.outcome.status in UNJUDGEABLE


def _flipped(c: CaseComparison, old_result: str, new_result: str) -> bool:
    return (
        c.old.verdict.result == old_result
        and c.new.verdict.result == new_result
        and c.self_check.result == "pass"
    )


# 上から順に判定し、最初に当てはまったものにする
CLASSIFICATION_RULES: tuple[ClassificationRule, ...] = (
    ClassificationRule("error", _either_uncompared),
    ClassificationRule("same", lambda c: not differing_fields(c.old.outcome, c.new.outcome)),
    ClassificationRule("now_passes", lambda c: _flipped(c, "fail", "pass")),
    ClassificationRule("now_fails", lambda c: _flipped(c, "pass", "fail")),
    ClassificationRule("changed", lambda c: True),  # 最後は常に真
)

CLASSIFICATION_WEIGHT = {"error": 4, "now_fails": 3, "now_passes": 2, "changed": 1, "same": 0}


def classify(comparison: CaseComparison) -> str:
    return next(r.classification for r in CLASSIFICATION_RULES if r.matches(comparison))


def heaviest(classifications: Sequence[str]) -> str:
    return max(classifications, key=lambda c: CLASSIFICATION_WEIGHT[c])


@dataclass(frozen=True)
class CaseEvaluation:
    """1 ケースの判定の結果"""

    case: CaseInput
    comparison: CaseComparison
    classification: str
    differing: tuple[str, ...]


@dataclass(frozen=True)
class InputEvaluation:
    """1 つの入力の判定の結果（ケースの集約を含む）"""

    rev: str  # old | new
    cases: tuple[CaseEvaluation, ...]
    self_check: CheckSummary
    classification: str
    summary_old: SummaryRun
    summary_new: SummaryRun


def evaluate_input(
    test_input: TestInput,
    input_rev: str,
    cases: Sequence[CaseInput],
    old_outcomes: Sequence[RunOutcome],
    new_outcomes: Sequence[RunOutcome],
) -> InputEvaluation:
    evaluations = []
    for case, old_outcome, new_outcome in zip(cases, old_outcomes, new_outcomes):
        old_run = JudgedRun(old_outcome, judge(test_input, case, old_outcome))
        new_run = JudgedRun(new_outcome, judge(test_input, case, new_outcome))
        self_check = new_run.verdict if input_rev == "new" else old_run.verdict
        comparison = CaseComparison(old_run, new_run, self_check)
        evaluations.append(
            CaseEvaluation(
                case,
                comparison,
                classify(comparison),
                differing_fields(old_outcome, new_outcome),
            )
        )
    return InputEvaluation(
        rev=input_rev,
        cases=tuple(evaluations),
        self_check=aggregate_self_check(evaluations),
        classification=heaviest([e.classification for e in evaluations]),
        summary_old=summarize_side(evaluations, lambda c: c.old),
        summary_new=summarize_side(evaluations, lambda c: c.new),
    )


def aggregate_self_check(evaluations: Sequence[CaseEvaluation]) -> CheckSummary:
    """どれかのケースが fail なら fail、全ケースが n/a なら n/a、それ以外は pass"""
    checks = [(e.case.name, e.comparison.self_check) for e in evaluations]
    failed = [(name, v) for name, v in checks if v.result == "fail"]
    if failed:
        prefix = len(checks) > 1
        reasons = tuple(
            f"{name or 'default'}: {r}" if prefix else r for name, v in failed for r in v.reasons
        )
        return CheckSummary("fail", reasons)
    if all(v.result == "n/a" for _, v in checks):
        return CheckSummary("n/a")
    return CheckSummary("pass")


def summarize_side(
    evaluations: Sequence[CaseEvaluation], side: Callable[[CaseComparison], JudgedRun]
) -> SummaryRun:
    """一覧の 1 セル: fail のケースがあればその中で、無ければ全ケースの中で、最も重い分類のケースを代表にする"""
    runs = [(e, side(e.comparison)) for e in evaluations]
    failed = [(e, r) for e, r in runs if r.verdict.result == "fail"]
    if failed:
        result = "fail"
    else:
        result = "n/a" if all(r.verdict.result == "n/a" for _, r in runs) else "pass"
    # max は同じ重さなら先のケースを返す
    _, chosen = max(failed or runs, key=lambda er: CLASSIFICATION_WEIGHT[er[0].classification])
    reasons = chosen.verdict.reasons
    return SummaryRun(result, chosen.outcome.status, reasons[0] if reasons else None)
