"""レポートの種類（単体 / 比較）と、それを選ぶ唯一の場所。"""

from __future__ import annotations

from dataclasses import dataclass
from typing import ClassVar, Protocol, Sequence

from .templating import render
from .view import ComparisonReportView, SingleReportView, comparison_report_view, single_report_view


class Report(Protocol):
    """レポートの種類: 使うテンプレートと、それに渡すビューモデル"""

    template_name: ClassVar[str]

    def view(self, generated_at: str) -> object: ...


@dataclass(frozen=True)
class SingleReport:
    """1 つの JSON のサマリ表と詳細"""

    label: str
    data: dict
    template_name: ClassVar[str] = "single.html.j2"

    def view(self, generated_at: str) -> SingleReportView:
        return single_report_view(self.label, self.data, generated_at)


@dataclass(frozen=True)
class ComparisonReport:
    """2 つ以上の JSON の指標ごとの比較表と詳細"""

    inputs: tuple[tuple[str, dict], ...]
    template_name: ClassVar[str] = "comparison.html.j2"

    def view(self, generated_at: str) -> ComparisonReportView:
        return comparison_report_view(self.inputs, generated_at)


def make_report(inputs: Sequence[tuple[str, dict]]) -> Report:
    """入力が 1 つなら単体、2 つ以上なら比較（種類を選ぶ唯一の場所）"""
    if len(inputs) == 1:
        return SingleReport(*inputs[0])
    return ComparisonReport(tuple(inputs))


def generate_html(inputs: Sequence[tuple[str, dict]], generated_at: str) -> str:
    report = make_report(inputs)
    return render(report.template_name, view=report.view(generated_at))
