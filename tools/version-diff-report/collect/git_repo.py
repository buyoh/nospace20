"""git コマンドのラッパ（外部とのやりとり）。テストでは GitRepo のスタブを渡す。"""

from __future__ import annotations

import subprocess
from pathlib import Path
from typing import Protocol


class GitError(Exception):
    """git コマンドの失敗"""


class GitRepo(Protocol):
    """リポジトリから読む操作"""

    def tags(self) -> list[str]: ...
    def rev_parse(self, rev: str) -> str: ...
    def head(self) -> str: ...
    def commit_date(self, commit: str) -> str: ...  # YYYY-MM-DD
    def show(self, commit: str, path: str) -> bytes | None: ...  # 無ければ None
    def ls_tree(self, commit: str, prefix: str) -> dict[str, str]: ...  # path → blob sha
    def archive_to(self, commit: str, dest: Path) -> None: ...


class SubprocessGitRepo:
    """git コマンドを実行する GitRepo の本物の実装"""

    def __init__(self, root: Path) -> None:
        self._root = root

    def _git(self, *args: str) -> bytes:
        proc = subprocess.run(["git", *args], cwd=self._root, capture_output=True)
        if proc.returncode != 0:
            message = proc.stderr.decode("utf-8", "replace").strip()
            raise GitError(f"git {' '.join(args)}: {message}")
        return proc.stdout

    def tags(self) -> list[str]:
        return self._git("tag", "--list").decode().split()

    def rev_parse(self, rev: str) -> str:
        return self._git("rev-parse", f"{rev}^{{commit}}").decode().strip()

    def head(self) -> str:
        return self.rev_parse("HEAD")

    def commit_date(self, commit: str) -> str:
        return self._git("log", "-1", "--format=%cs", commit).decode().strip()

    def show(self, commit: str, path: str) -> bytes | None:
        proc = subprocess.run(
            ["git", "show", f"{commit}:{path}"], cwd=self._root, capture_output=True
        )
        return proc.stdout if proc.returncode == 0 else None

    def ls_tree(self, commit: str, prefix: str) -> dict[str, str]:
        out = self._git("ls-tree", "-r", "-z", commit, "--", prefix)
        table: dict[str, str] = {}
        for record in out.split(b"\0"):
            if not record:
                continue
            meta, path = record.split(b"\t", 1)
            _mode, obj_type, sha = meta.split()
            if obj_type == b"blob":
                table[path.decode()] = sha.decode()
        return table

    def archive_to(self, commit: str, dest: Path) -> None:
        # git archive <commit> | tar -x -C <dest>
        dest.mkdir(parents=True, exist_ok=True)
        archive = subprocess.Popen(
            ["git", "archive", "--format=tar", commit], cwd=self._root, stdout=subprocess.PIPE
        )
        extract = subprocess.run(["tar", "-x", "-C", str(dest)], stdin=archive.stdout)
        if archive.stdout is not None:
            archive.stdout.close()
        if archive.wait() != 0 or extract.returncode != 0:
            raise GitError(f"git archive {commit} | tar -x failed")

