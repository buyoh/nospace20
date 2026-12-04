"""表示するペアの選択: 公開用の出力から WIP（作業ツリー）のペアを外す。"""

from __future__ import annotations

from dataclasses import replace

from report_schema.model import WIP_VERSION_NAME, IndexData


def without_wip(index: IndexData) -> IndexData:
    """WIP を含むペアと WIP のバージョンを除いた目次"""
    return replace(
        index,
        versions=tuple(v for v in index.versions if v.name != WIP_VERSION_NAME),
        pairs=tuple(p for p in index.pairs if WIP_VERSION_NAME not in (p.old, p.new)),
    )
