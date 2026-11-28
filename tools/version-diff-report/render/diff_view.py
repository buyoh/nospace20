"""difflib による差分と、長い出力の省略（表示用のデータを返す。HTML はテンプレートが作る）。"""

from __future__ import annotations

import difflib
from dataclasses import dataclass

MAX_LINES = 200  # これを超える出力は先頭と末尾だけを表示する


@dataclass(frozen=True)
class Excerpt:
    """長いテキストの表示用の抜粋（MAX_LINES 行を超えたら先頭と末尾だけ）"""

    head: str  # 省略しないときは元のテキスト全体
    omitted_lines: int = 0  # 0 なら省略なし
    tail: str = ""


@dataclass(frozen=True)
class DiffLine:
    """unified diff の 1 行と、その種類（CSS クラス名: hdr | add | del | hunk | ctx）"""

    css: str
    text: str


def excerpt(text: str) -> Excerpt:
    lines = text.splitlines()
    if len(lines) <= MAX_LINES:
        return Excerpt(text)
    half = MAX_LINES // 2
    return Excerpt("\n".join(lines[:half]), len(lines) - MAX_LINES, "\n".join(lines[-half:]))


def _line_css(line: str) -> str:
    if line.startswith(("+++", "---", "\\")):
        return "hdr"
    if line.startswith("+"):
        return "add"
    if line.startswith("-"):
        return "del"
    if line.startswith("@@"):
        return "hunk"
    return "ctx"


def unified_diff(old: str, new: str, old_label: str, new_label: str) -> tuple[DiffLine, ...]:
    """行単位の unified diff。差が無ければ空のタプル"""
    # 末尾の改行だけの違いも見えるよう、改行を含めて比べる
    diff = difflib.unified_diff(
        old.splitlines(keepends=True), new.splitlines(keepends=True), fromfile=old_label, tofile=new_label
    )
    lines = []
    for line in diff:
        if line.endswith("\n"):
            lines.append(line[:-1])
        else:
            lines.append(line)
            lines.append("\\ No newline at end of text")
    if len(lines) > MAX_LINES:
        omitted = len(lines) - MAX_LINES
        lines = lines[:MAX_LINES] + [f"... {omitted} diff lines omitted ..."]
    return tuple(DiffLine(_line_css(line), line) for line in lines)
