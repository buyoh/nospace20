"""比較の一方の側になるソースの状態（タグ / 作業ツリー）。

タグと WIP の違いは TagRevision / WorkTreeRevision の実装の違いとして表し、
呼ぶ側では WIP かどうかを分岐しない（07-version-polymorphism.md）。
"""

from __future__ import annotations

import contextlib
import datetime
import hashlib
import shutil
from contextlib import AbstractContextManager
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Iterator, Protocol

from report_schema.model import WIP_VERSION_NAME

from .build_cache import BuildCache, DirectoryBuildCache, NoBuildCache
from .git_repo import GitRepo
from .workdir import WorkDir


@dataclass(frozen=True)
class BuildDirs:
    """ビルドに使うソースとターゲットのディレクトリ"""

    source: Path
    target: Path  # CARGO_TARGET_DIR


class Revision(Protocol):
    """比較の一方の側になるソースの状態"""

    @property
    def label(self) -> str: ...  # "v4.2.0" / "wip"
    @property
    def commit(self) -> str: ...
    def date(self) -> str: ...
    def read_text(self, path: str) -> str | None: ...
    def blob_table(self, prefix: str) -> dict[str, str]: ...
    def release_notes_heading(self) -> str: ...
    def build_dirs(self, work: WorkDir) -> AbstractContextManager[BuildDirs]: ...
    def build_cache(self, work: WorkDir) -> BuildCache: ...


class TagRevision:
    """リリースタグ。ファイルは git から読み、ソースは git archive で展開する"""

    def __init__(self, git: GitRepo, tag: str, commit: str, keep_build_dirs: bool = False) -> None:
        self._git = git
        self._tag = tag
        self._commit = commit
        self._keep_build_dirs = keep_build_dirs

    @property
    def label(self) -> str:
        return self._tag

    @property
    def commit(self) -> str:
        return self._commit

    def date(self) -> str:
        return self._git.commit_date(self._commit)

    def read_text(self, path: str) -> str | None:
        data = self._git.show(self._commit, path)
        return None if data is None else data.decode("utf-8", "replace")

    def blob_table(self, prefix: str) -> dict[str, str]:
        return self._git.ls_tree(self._commit, prefix)

    def release_notes_heading(self) -> str:
        return "## " + self._tag.removeprefix("v")

    @contextlib.contextmanager
    def build_dirs(self, work: WorkDir) -> Iterator[BuildDirs]:
        source = work.source(self._commit)
        target = work.target(self._commit)
        shutil.rmtree(source, ignore_errors=True)
        try:
            self._git.archive_to(self._commit, source)
            yield BuildDirs(source, target)
        finally:
            if not self._keep_build_dirs:
                shutil.rmtree(source, ignore_errors=True)
                shutil.rmtree(target, ignore_errors=True)

    def build_cache(self, work: WorkDir) -> BuildCache:
        return DirectoryBuildCache(work.bin(self._commit), self._tag, self._commit)


class WorkTreeFiles(Protocol):
    """作業ツリーのファイルの読み取り"""

    def read_bytes(self, path: str) -> bytes | None: ...  # リポジトリ相対。無ければ None
    def list_files(self, prefix: str) -> list[str]: ...  # prefix 以下のファイル（リポジトリ相対）


class LocalWorkTreeFiles:
    """ファイルシステムから読む WorkTreeFiles の本物の実装"""

    def __init__(self, root: Path) -> None:
        self._root = root

    def read_bytes(self, path: str) -> bytes | None:
        try:
            return (self._root / path).read_bytes()
        except OSError:
            return None

    def list_files(self, prefix: str) -> list[str]:
        base = self._root / prefix
        return sorted(
            p.relative_to(self._root).as_posix() for p in base.rglob("*") if p.is_file()
        )


class WorkTreeRevision:
    """作業ツリー（未コミットの変更を含む）。ファイルは作業ツリーから読み、キャッシュしない"""

    def __init__(
        self,
        git: GitRepo,
        files: WorkTreeFiles,
        root: Path,
        clock: Callable[[], datetime.date],
    ) -> None:
        self._git = git
        self._files = files
        self._root = root
        self._clock = clock

    @property
    def label(self) -> str:
        return WIP_VERSION_NAME

    @property
    def commit(self) -> str:
        return self._git.head()

    def date(self) -> str:
        return self._clock().isoformat()

    def read_text(self, path: str) -> str | None:
        data = self._files.read_bytes(path)
        return None if data is None else data.decode("utf-8", "replace")

    def blob_table(self, prefix: str) -> dict[str, str]:
        table = {}
        for path in self._files.list_files(prefix):
            data = self._files.read_bytes(path)
            if data is not None:
                table[path] = git_blob_sha(data)
        return table

    def release_notes_heading(self) -> str:
        return "## x.x.x (WIP)"

    @contextlib.contextmanager
    def build_dirs(self, work: WorkDir) -> Iterator[BuildDirs]:
        yield BuildDirs(self._root, work.target(WIP_VERSION_NAME))

    def build_cache(self, work: WorkDir) -> BuildCache:
        return NoBuildCache()


def git_blob_sha(data: bytes) -> str:
    """git hash-object と同じ blob の sha1"""
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()
