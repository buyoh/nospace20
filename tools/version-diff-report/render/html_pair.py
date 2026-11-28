"""PairData → ペアのページの文字列。"""

from __future__ import annotations

from report_schema.model import PairData

from .pair_view import pair_view
from .templating import render


def render_pair(pair: PairData) -> str:
    return render("pair.html.j2", view=pair_view(pair))
