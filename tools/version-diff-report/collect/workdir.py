"""作業ディレクトリ（既定 reports/version-diff/var）の中のパスの決め方。"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class WorkDir:
    """作業ディレクトリの構成（02 の「ビルドとキャッシュ」）"""

    root: Path

    def source(self, build_id: str) -> Path:
        return self.root / "src" / build_id

    def target(self, build_id: str) -> Path:
        return self.root / "target" / build_id

    def bin(self, build_id: str) -> Path:
        return self.root / "bin" / build_id

    def inputs(self, pair: str, input_rev: str) -> Path:
        return self.root / "inputs" / pair / input_rev
