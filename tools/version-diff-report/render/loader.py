"""data ディレクトリ → IndexData / PairData（ファイルの読み込みだけ）。"""

from __future__ import annotations

from pathlib import Path

from report_schema import codec
from report_schema.model import IndexData, PairData


def load_index(data_dir: Path) -> IndexData:
    return codec.loads(IndexData, (data_dir / "index.json").read_text(encoding="utf-8"))


def load_pair(data_dir: Path, relative_file: str) -> PairData:
    path = (data_dir / relative_file).resolve()
    if not path.is_relative_to(data_dir.resolve()):
        raise ValueError(f"pair file outside the data directory: {relative_file}")
    return codec.loads(PairData, path.read_text(encoding="utf-8"))
