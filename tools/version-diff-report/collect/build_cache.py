"""ビルドの結果の保存と読み出し。

- DirectoryBuildCache: bin/<commit>/ にバイナリと build.json を置く（タグ）
- NoBuildCache: 保存しない（WIP）
- RefreshingBuildCache: 読まずに保存だけを内側に委ねる（--rebuild）
"""

from __future__ import annotations

import json
import shutil
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Protocol

BINARY_NAMES = ("nospace20", "whitespace20")


@dataclass(frozen=True)
class BuildRecord:
    """1 リビジョンのビルドの結果。build.json（ok = status == "ok"）とバイナリの位置から作る"""

    ok: bool
    nospace20: Path | None  # ok のときのバイナリの位置
    whitespace20: Path | None
    log_tail: str | None = None  # 失敗したときのビルドログの末尾


class BuildCache(Protocol):
    """ビルドの結果の保存と読み出し"""

    def load(self) -> BuildRecord | None: ...  # 使える成功の記録があれば返す
    def store(self, record: BuildRecord) -> BuildRecord: ...  # 保存先のバイナリを指す記録を返す


class NoBuildCache:
    """保存しないキャッシュ（WIP 用）。load は常に None、store は受け取った記録を返す"""

    def load(self) -> BuildRecord | None:
        return None

    def store(self, record: BuildRecord) -> BuildRecord:
        return record


class RefreshingBuildCache:
    """--rebuild 用の Decorator。キャッシュを読まずにビルドさせ、結果で内側のキャッシュを更新する"""

    def __init__(self, inner: BuildCache) -> None:
        self._inner = inner

    def load(self) -> BuildRecord | None:
        return None

    def store(self, record: BuildRecord) -> BuildRecord:
        return self._inner.store(record)


class DirectoryBuildCache:
    """bin/<commit>/ にバイナリと build.json を置くキャッシュ（外部とのやりとり）"""

    def __init__(self, directory: Path, tag: str, commit: str) -> None:
        self._dir = directory
        self._tag = tag
        self._commit = commit

    def _manifest_path(self) -> Path:
        return self._dir / "build.json"

    def load(self) -> BuildRecord | None:
        try:
            meta = json.loads(self._manifest_path().read_text())
        except (OSError, ValueError):
            return None
        binaries = [self._dir / name for name in BINARY_NAMES]
        # 失敗の記録は返さず、次回ビルドし直す
        if meta.get("status") != "ok" or not all(b.is_file() for b in binaries):
            return None
        return BuildRecord(True, binaries[0], binaries[1])

    def store(self, record: BuildRecord) -> BuildRecord:
        self._dir.mkdir(parents=True, exist_ok=True)
        # 書き換えの途中で止まっても古い ok の記録が残らないよう、先に消して最後に書く
        self._manifest_path().unlink(missing_ok=True)
        stored = record
        if record.ok and record.nospace20 is not None and record.whitespace20 is not None:
            copies = []
            for src in (record.nospace20, record.whitespace20):
                dest = self._dir / src.name
                shutil.copy2(src, dest)
                copies.append(dest)
            stored = replace(record, nospace20=copies[0], whitespace20=copies[1])
        meta = {
            "tag": self._tag,
            "commit": self._commit,
            "status": "ok" if record.ok else "failed",
            "log_tail": record.log_tail,
        }
        self._manifest_path().write_text(json.dumps(meta, indent=1) + "\n")
        return stored
