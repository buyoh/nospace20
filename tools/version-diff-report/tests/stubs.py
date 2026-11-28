"""Unit テスト用のスタブ（ファイル・プロセス・git を使わない。AGENTS.md の規約）。"""

from __future__ import annotations

import contextlib
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable, Iterator, Mapping, Sequence

from collect.build_cache import BuildCache, NoBuildCache
from collect.process import ProcessResult
from collect.revision import BuildDirs, git_blob_sha
from collect.workdir import WorkDir


class StubGitRepo:
    """リビジョン → ファイルの内容の辞書で振る舞う GitRepo"""

    def __init__(
        self,
        files: Mapping[str, Mapping[str, str]] | None = None,
        tags: Sequence[str] = (),
        dates: Mapping[str, str] | None = None,
        head: str = "headsha",
    ) -> None:
        self._files = {rev: dict(f) for rev, f in (files or {}).items()}
        self._tags = list(tags)
        self._dates = dict(dates or {})
        self._head = head

    def tags(self) -> list[str]:
        return list(self._tags)

    def rev_parse(self, rev: str) -> str:
        return f"sha-{rev}"

    def head(self) -> str:
        return self._head

    def commit_date(self, commit: str) -> str:
        return self._dates.get(commit, "2026-01-01")

    def show(self, commit: str, path: str) -> bytes | None:
        content = self._files.get(commit, {}).get(path)
        return None if content is None else content.encode()

    def ls_tree(self, commit: str, prefix: str) -> dict[str, str]:
        return {
            p: git_blob_sha(c.encode())
            for p, c in self._files.get(commit, {}).items()
            if p.startswith(prefix)
        }

    def archive_to(self, commit: str, dest: Path) -> None:
        raise AssertionError("archive_to must not be called in unit tests")


class StubWorkTreeFiles:
    """パス → 内容の辞書で振る舞う WorkTreeFiles"""

    def __init__(self, files: Mapping[str, str]) -> None:
        self._files = dict(files)

    def read_bytes(self, path: str) -> bytes | None:
        content = self._files.get(path)
        return None if content is None else content.encode()

    def list_files(self, prefix: str) -> list[str]:
        return sorted(p for p in self._files if p.startswith(prefix))


@dataclass
class StubRunner:
    """コマンドラインに応じた結果を返し、受け取った呼び出しを記録する ProcessRunner"""

    respond: Callable[[list[str], str], ProcessResult]
    calls: list[tuple[list[str], str]] = field(default_factory=list)
    envs: list[dict[str, str]] = field(default_factory=list)

    def run(
        self,
        command: Sequence[str],
        *,
        stdin: str = "",
        timeout_sec: float,
        cwd: Path | None = None,
        env: Mapping[str, str] | None = None,
    ) -> ProcessResult:
        self.calls.append((list(command), stdin))
        self.envs.append(dict(env or {}))
        return self.respond(list(command), stdin)


class StubRevision:
    """ファイルの辞書で振る舞う Revision"""

    def __init__(self, label: str, files: Mapping[str, str] | None = None) -> None:
        self._label = label
        self._files = dict(files or {})

    @property
    def label(self) -> str:
        return self._label

    @property
    def commit(self) -> str:
        return f"sha-{self._label}"

    def date(self) -> str:
        return "2026-01-01"

    def read_text(self, path: str) -> str | None:
        return self._files.get(path)

    def blob_table(self, prefix: str) -> dict[str, str]:
        return {
            p: git_blob_sha(c.encode()) for p, c in self._files.items() if p.startswith(prefix)
        }

    def release_notes_heading(self) -> str:
        return "## " + self._label.removeprefix("v")

    @contextlib.contextmanager
    def build_dirs(self, work: WorkDir) -> Iterator[BuildDirs]:
        yield BuildDirs(Path("/src"), Path("/target"))

    def build_cache(self, work: WorkDir) -> BuildCache:
        return NoBuildCache()


def ok(stdout: str = "", stderr: str = "", exit_code: int = 0) -> ProcessResult:
    return ProcessResult(exit_code, stdout, stderr)
