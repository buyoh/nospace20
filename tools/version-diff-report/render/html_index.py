"""IndexData → index.html の文字列。"""

from __future__ import annotations

from report_schema.model import IndexData

from .index_view import index_view
from .templating import render


def render_index(index: IndexData) -> str:
    return render("index.html.j2", view=index_view(index))
