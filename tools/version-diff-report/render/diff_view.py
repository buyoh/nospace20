"""difflib による差分と、長い出力の省略の HTML 断片。"""

from __future__ import annotations

import difflib
from html import escape

MAX_LINES = 200  # これを超える出力は先頭と末尾だけを表示する


def pre_block(text: str, css_class: str = "out") -> str:
    """テキストを <pre> にする。MAX_LINES 行を超えたら先頭と末尾だけ"""
    lines = text.splitlines()
    if len(lines) > MAX_LINES:
        half = MAX_LINES // 2
        omitted = len(lines) - MAX_LINES
        body = (
            escape("\n".join(lines[:half]))
            + f'\n<span class="omit">... {omitted} lines omitted ...</span>\n'
            + escape("\n".join(lines[-half:]))
        )
    else:
        body = escape(text)
    return f'<pre class="{css_class}">{body}</pre>'


def unified_diff(old: str, new: str, old_label: str, new_label: str) -> str:
    """行単位の unified diff を色付きの <pre> にする。差が無ければ空文字列"""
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
    if not lines:
        return ""
    if len(lines) > MAX_LINES:
        omitted = len(lines) - MAX_LINES
        lines = lines[:MAX_LINES] + [f"... {omitted} diff lines omitted ..."]
    rendered = []
    for line in lines:
        if line.startswith(("+++", "---", "\\")):
            css = "hdr"
        elif line.startswith("+"):
            css = "add"
        elif line.startswith("-"):
            css = "del"
        elif line.startswith("@@"):
            css = "hunk"
        else:
            css = "ctx"
        rendered.append(f'<span class="{css}">{escape(line)}</span>')
    # 各行の span は display: block なので、改行を挟むと空行が入る
    return '<pre class="diff">' + "".join(rendered) + "</pre>"
