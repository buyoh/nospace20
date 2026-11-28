"""IndexData → index.html の文字列。"""

from __future__ import annotations

from html import escape

from report_schema.model import IndexData, VersionInfo

from .layout import build_cell, page, pair_html_name, short_commit


def render_index(index: IndexData) -> str:
    versions = {v.name: v for v in index.versions}
    rows = []
    for pair in reversed(index.pairs):  # 新しいペアが上
        new = versions.get(pair.new)
        old = versions.get(pair.old)
        t = pair.summary.tests
        b = pair.summary.behavior
        if t.added + t.modified + t.deleted + t.moved == 0:
            changes = '<td class="muted" colspan="4">(no test changes)</td>'
            behavior = '<td colspan="5"></td>'
        else:
            changes = "".join(
                f'<td class="num">{_signed(sign, n)}</td>'
                for sign, n in (("+", t.added), ("~", t.modified), ("-", t.deleted), ("→", t.moved))
            )
            behavior = "".join(
                f'<td class="num">{v}</td>'
                for v in (b.now_passes, b.now_fails, b.changed, b.same, b.error)
            )
        rows.append(
            "<tr>"
            f'<td><a href="{escape(pair_html_name(pair.old, pair.new))}">'
            f"{escape(pair.old)} → {escape(pair.new)}</a></td>"
            f"<td>{escape(new.date) if new else ''}</td>"
            f"{changes}{behavior}"
            f"<td>{_build(old, new)}</td>"
            "</tr>"
        )
    body = (
        "<h1>nospace20 test behavior across versions</h1>"
        f'<p class="muted">Generated {escape(index.generated_at)} / commits up to '
        f"{escape(short_commit(index.repo_head))}</p>"
        "<table><thead>"
        '<tr><th rowspan="2">Pair</th><th rowspan="2">Date</th>'
        '<th colspan="4">Tests changed</th><th colspan="5">Behavior</th><th rowspan="2">Build</th></tr>'
        "<tr><th>add</th><th>mod</th><th>del</th><th>moved</th>"
        "<th>now ✓</th><th>now ✗</th><th>changed</th><th>same</th><th>error</th></tr>"
        "</thead><tbody>" + "".join(rows) + "</tbody></table>"
    )
    return page("nospace20 test behavior across versions", body)


def _build(old: VersionInfo | None, new: VersionInfo | None) -> str:
    failed = [v for v in (old, new) if v is not None and v.build.status != "ok"]
    if failed:
        return " ".join(f"{escape(v.name)}: {build_cell(v)}" for v in failed)
    return "ok"


def _signed(sign: str, count: int) -> str:
    return f"{sign}{count}" if count else '<span class="muted">0</span>'
