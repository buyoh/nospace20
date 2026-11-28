"""プロファイルの JSON からの指標の取り出しと、差の計算（純粋）。"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Callable, Sequence

Metric = Callable[[dict], "int | None"]

# (列の名前, execution → 値)
METRICS: tuple[tuple[str, Metric], ...] = (
    ("Steps", lambda e: e.get("total_steps")),
    ("Instructions", lambda e: e.get("program", {}).get("instruction_count")),
    ("WS Size", lambda e: e.get("program", {}).get("whitespace_size")),
    ("Heap Addrs", lambda e: e.get("memory", {}).get("heap_unique_addresses")),
    ("Max Stack", lambda e: e.get("stack", {}).get("max_data_stack_depth")),
    ("Max Call", lambda e: e.get("stack", {}).get("max_call_stack_depth")),
)

INSTRUCTION_FIELDS = (
    "push", "duplicate", "copy", "slide", "swap", "discard",
    "add", "sub", "mul", "div", "modulo",
    "store", "retrieve",
    "label", "call", "jump", "jump_if_zero", "jump_if_negative",
    "return", "exit",
    "output_char", "output_number", "input_char", "input_number",
)  # fmt: skip


@dataclass(frozen=True)
class Diff:
    """2 つの値の差と変化率"""

    before: int
    after: int
    diff: int
    pct: float  # 0 からの増加は +inf


def get_execution(entry: dict) -> dict | None:
    """プロファイルの 1 エントリの execution（無ければ None）"""
    return entry.get("execution")


def get_metric(entry: dict | None, metric: Metric) -> int | None:
    if entry is None:
        return None
    ex = get_execution(entry)
    return None if ex is None else metric(ex)


def compute_diff(before: int | None, after: int | None) -> Diff | None:
    if before is None or after is None:
        return None
    diff = after - before
    if before != 0:
        pct = diff / before * 100
    elif diff != 0:
        pct = float("inf")
    else:
        pct = 0.0
    return Diff(before, after, diff, pct)


def column_total(values: Sequence[int | None]) -> int | None:
    """列の合計。1 つでも欠けていれば None"""
    if any(v is None for v in values):
        return None
    return sum(v for v in values if v is not None)


def profiles(data: dict) -> list[dict]:
    return data.get("profiles", [])


def all_names(inputs: Sequence[tuple[str, dict]]) -> list[str]:
    """全入力のテストケース名の和集合（入力の順に、初出の順）"""
    names: list[str] = []
    seen: set[str] = set()
    for _, data in inputs:
        for entry in profiles(data):
            name = entry.get("name", "")
            if name not in seen:
                names.append(name)
                seen.add(name)
    return names


def entries_by_name(data: dict) -> dict[str, dict]:
    return {e.get("name", ""): e for e in profiles(data)}
