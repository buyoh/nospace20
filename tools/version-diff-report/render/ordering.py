"""一覧の並び順（04「テストの一覧」）。「壊れた・消えた」を先に見せる。"""

from __future__ import annotations

from typing import Sequence

from report_schema.model import TestResult

KIND_ORDER = ("deleted", "modified", "added")
CLASSIFICATION_ORDER = ("now_fails", "now_passes", "changed", "error", "same")


def _rank(order: Sequence[str], value: str) -> int:
    return order.index(value) if value in order else len(order)


def ordered_tests(tests: Sequence[TestResult]) -> list[TestResult]:
    return sorted(
        tests,
        key=lambda t: (
            _rank(KIND_ORDER, t.kind),
            _rank(CLASSIFICATION_ORDER, t.classification),
            t.base_path,
        ),
    )
