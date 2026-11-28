"""プロファイルの JSON → 単体・比較のレポートのビューモデル（純粋。HTML はテンプレートが作る）。"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Sequence

from .metrics import (
    INSTRUCTION_FIELDS,
    METRICS,
    Diff,
    Metric,
    all_names,
    column_total,
    compute_diff,
    entries_by_name,
    get_execution,
    get_metric,
    profiles,
)

@dataclass(frozen=True)
class DiffDisplay:
    """差の表示（"+5 (+10.0%) ▲" / "±0" / "N/A"）"""

    text: str
    css: str | None  # worse | better | None


@dataclass(frozen=True)
class MetricCell:
    """指標の値のセル（None は N/A）"""

    value: int | None

    @property
    def data_v(self) -> str:
        """ソートに使う値（data-v 属性）"""
        return "" if self.value is None else str(self.value)


@dataclass(frozen=True)
class InstrBar:
    """命令の棒グラフの 1 本"""

    label: str
    width_pct: int
    value: int


@dataclass(frozen=True)
class Stat:
    """統計の 1 項目（None は N/A）"""

    label: str
    value: str | None


@dataclass(frozen=True)
class RowExecution:
    """サマリ表の行の、実行結果のある部分"""

    result: str
    cells: tuple[MetricCell, ...]


@dataclass(frozen=True)
class SingleRow:
    """単体のサマリ表の 1 行"""

    name: str
    detail_id: str
    error_row: bool  # 実行結果が無く error がある行（赤字の斜体）
    execution: RowExecution | None  # None は実行結果が無い（error を colspan のセルに出す）
    error: str


@dataclass(frozen=True)
class DetailExecution:
    """詳細の、実行結果のある部分"""

    result: str
    total_steps: str
    stats: tuple[Stat, ...]
    bars: tuple[InstrBar, ...]  # 空なら "No instruction counts"


@dataclass(frozen=True)
class SingleDetail:
    """単体の詳細の 1 テストケース"""

    name: str
    detail_id: str
    execution: DetailExecution | None  # None は execution が無い（error を出す）
    error: str


@dataclass(frozen=True)
class SingleReportView:
    """単体レポートのページ"""

    source_label: str
    generated_at: str
    metric_names: tuple[str, ...]
    error_colspan: int  # 実行結果の無い行で Result と指標の列をまとめる数
    rows: tuple[SingleRow, ...]
    totals: tuple[int | None, ...]  # None は "—"
    details: tuple[SingleDetail, ...]


@dataclass(frozen=True)
class ComparisonRow:
    """比較の表の 1 行"""

    name: str
    detail_id: str
    cells: tuple[MetricCell, ...]  # 入力の順
    diff: DiffDisplay  # 最後の入力 vs 最初の入力


@dataclass(frozen=True)
class ComparisonTable:
    """1 つの指標の比較の表"""

    metric_name: str
    labels: tuple[str, ...]
    diff_header: str
    rows: tuple[ComparisonRow, ...]
    totals: tuple[int | None, ...]
    totals_diff: DiffDisplay


@dataclass(frozen=True)
class DetailColumn:
    """比較の詳細の 1 入力分の列。missing → bars → error の順に見て、最初に当てはまるものを表示する"""

    label: str
    missing: bool = False  # その入力にこのテストケースが無い（"No data"）
    bars: tuple[InstrBar, ...] | None = None  # 実行結果がある。空なら "No instruction counts"
    error: str | None = None  # 実行結果が無い・空


@dataclass(frozen=True)
class ComparisonDetail:
    """比較の詳細の 1 テストケース"""

    name: str
    detail_id: str
    columns: tuple[DetailColumn, ...] | None  # どの入力にも命令数が無ければ None


@dataclass(frozen=True)
class ComparisonReportView:
    """比較レポートのページ"""

    sources: str  # "A vs B"
    generated_at: str
    tables: tuple[ComparisonTable, ...]
    details: tuple[ComparisonDetail, ...]


def diff_display(diff: Diff | None) -> DiffDisplay:
    """増加（悪化）は赤、減少（改善）は緑"""
    if diff is None:
        return DiffDisplay("N/A", None)
    d = diff.diff
    if d == 0:
        return DiffDisplay("±0", None)
    sign = "+" if d > 0 else ""
    pct = "+∞%" if diff.pct == float("inf") else f"{sign}{diff.pct:.1f}%"
    arrow = "▲" if d > 0 else "▼"
    return DiffDisplay(f"{sign}{d} ({pct}) {arrow}", "worse" if d > 0 else "better")


def instr_bars(counts: dict) -> tuple[InstrBar, ...]:
    if not counts:
        return ()
    max_val = max((counts.get(f, 0) for f in INSTRUCTION_FIELDS), default=1) or 1
    return tuple(
        InstrBar(f, int(counts.get(f, 0) / max_val * 100), counts.get(f, 0)) for f in INSTRUCTION_FIELDS
    )


def _range(r: list | None) -> str | None:
    return f"{r[0]}..{r[1]}" if r else None


def _str_or_none(value: object) -> str | None:
    return None if value is None else str(value)


def _stats(ex: dict) -> tuple[Stat, ...]:
    mem = ex.get("memory", {})
    stk = ex.get("stack", {})
    prog = ex.get("program", {})
    return (
        Stat("Instructions (static)", _str_or_none(prog.get("instruction_count"))),
        Stat("Whitespace Size", _str_or_none(prog.get("whitespace_size"))),
        Stat("Heap Unique Addr", _str_or_none(mem.get("heap_unique_addresses"))),
        Stat("Heap Store Count", _str_or_none(mem.get("heap_store_count"))),
        Stat("Heap Retrieve Count", _str_or_none(mem.get("heap_retrieve_count"))),
        Stat("Heap Store Range", _range(mem.get("heap_store_range"))),
        Stat("Heap Retrieve Range", _range(mem.get("heap_retrieve_range"))),
        Stat("Max Data Stack", _str_or_none(stk.get("max_data_stack_depth"))),
        Stat("Max Call Stack", _str_or_none(stk.get("max_call_stack_depth"))),
    )


def _error_text(entry: dict, default: str) -> str:
    return str(entry.get("error", default))


def _single_row(i: int, entry: dict) -> SingleRow:
    ex = get_execution(entry)
    name = entry.get("name", f"#{i}")
    execution = None
    if ex:  # 空の execution（{}）は実行結果が無い扱い（以前の実装と同じ）
        execution = RowExecution(str(ex.get("result", "?")), tuple(MetricCell(fn(ex)) for _, fn in METRICS))
    return SingleRow(
        name, f"detail-{i}", execution is None and bool(entry.get("error")), execution, _error_text(entry, "compile error")
    )


def _single_detail(i: int, entry: dict) -> SingleDetail:
    ex = get_execution(entry)
    execution = None
    if ex is not None:  # 詳細は空の execution も実行結果として表示する（以前の実装と同じ）
        execution = DetailExecution(
            result=str(ex.get("result", "?")),
            total_steps=str(ex.get("total_steps", "N/A")),
            stats=_stats(ex),
            bars=instr_bars(ex.get("instruction_counts", {})),
        )
    return SingleDetail(entry.get("name", f"entry-{i}"), f"detail-{i}", execution, _error_text(entry, "Unknown error"))


def single_report_view(label: str, data: dict, generated_at: str) -> SingleReportView:
    entries = profiles(data)
    rows = tuple(_single_row(i, e) for i, e in enumerate(entries))
    columns = [[r.execution.cells[j].value if r.execution else None for r in rows] for j in range(len(METRICS))]
    return SingleReportView(
        source_label=label,
        generated_at=generated_at,
        metric_names=tuple(name for name, _ in METRICS),
        error_colspan=len(METRICS) + 1,
        rows=rows,
        totals=tuple(column_total(c) for c in columns),
        details=tuple(_single_detail(i, e) for i, e in enumerate(entries)),
    )


def _comparison_table(
    metric_name: str, metric: Metric, labels: tuple[str, ...], names: list[str], by_label: list[dict[str, dict]]
) -> ComparisonTable:
    rows = []
    for i, name in enumerate(names):
        values = [get_metric(entries.get(name), metric) for entries in by_label]
        rows.append(
            ComparisonRow(
                name, f"detail-{i}", tuple(MetricCell(v) for v in values), diff_display(compute_diff(values[0], values[-1]))
            )
        )
    totals = tuple(column_total([r.cells[k].value for r in rows]) for k in range(len(labels)))
    return ComparisonTable(
        metric_name=metric_name,
        labels=labels,
        diff_header=f"Diff ({labels[-1]} vs {labels[0]})",
        rows=tuple(rows),
        totals=totals,
        totals_diff=diff_display(compute_diff(totals[0], totals[-1])),
    )


def _detail_column(label: str, entry: dict | None) -> DetailColumn:
    if entry is None:
        return DetailColumn(label, missing=True)
    ex = get_execution(entry)
    if ex:
        return DetailColumn(label, bars=instr_bars(ex.get("instruction_counts", {})))
    return DetailColumn(label, error=_error_text(entry, "Unknown error"))


def _comparison_detail(i: int, name: str, labels: tuple[str, ...], by_label: list[dict[str, dict]]) -> ComparisonDetail:
    entries = [by[name] if name in by else None for by in by_label]
    has_counts = any(
        e is not None and (ex := get_execution(e)) and ex.get("instruction_counts") for e in entries
    )
    columns = tuple(_detail_column(l, e) for l, e in zip(labels, entries)) if has_counts else None
    return ComparisonDetail(name, f"detail-{i}", columns)


def comparison_report_view(inputs: Sequence[tuple[str, dict]], generated_at: str) -> ComparisonReportView:
    labels = tuple(label for label, _ in inputs)
    names = all_names(inputs)
    # 以前の実装は「ラベル → テストケースの表」の辞書を作っていたため、同じラベルの入力
    # （--label を省いた a/p.json と b/p.json など）があると後の入力が前の入力を上書きし、
    # 両方の列に後の入力の値が出ていた。入力の順の列にして、入力ごとに別の列として表示する
    by_label = [entries_by_name(data) for _, data in inputs]
    return ComparisonReportView(
        sources=" vs ".join(labels),
        generated_at=generated_at,
        tables=tuple(_comparison_table(n, fn, labels, names, by_label) for n, fn in METRICS),
        details=tuple(_comparison_detail(i, n, labels, by_label) for i, n in enumerate(names)),
    )
