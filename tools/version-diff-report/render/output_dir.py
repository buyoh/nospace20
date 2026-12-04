"""HTML の出力先の決め方: WIP（作業ツリー）のペアを公開される場所に書かない。

公開される場所は deploy-webstatic-to-git.sh がコピーする範囲（reports/ の下で、var/ の下でないところ）。
"""

from __future__ import annotations

from pathlib import Path

# 公開されない作業用ディレクトリの名前（deploy-webstatic-to-git.sh が除外する）
PRIVATE_DIR_NAME = "var"


class OutDirError(Exception):
    """HTML の出力先の指定が不正（WIP を公開される場所に書こうとした）"""


def is_published(path: Path, reports_root: Path) -> bool:
    """path が deploy でコピーされる場所か。パスは絶対パスで受け取る"""
    if not path.is_relative_to(reports_root):
        return False
    return PRIVATE_DIR_NAME not in path.relative_to(reports_root).parts


def resolve_out_dir(
    out: Path | None, include_wip: bool, work_dir: Path, publish_dir: Path, reports_root: Path
) -> Path:
    """HTML の出力先。WIP を含むときの既定は <work_dir>/report で、公開される場所なら拒否する。
    パスはすべて絶対パスで受け取る"""
    if out is None:
        out = work_dir / "report" if include_wip else publish_dir
    if include_wip and is_published(out, reports_root):
        raise OutDirError(f"--include-wip cannot write to {out}: it is published from {reports_root}")
    return out
