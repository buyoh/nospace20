"""タグの列挙・semver ソート・隣接ペア、Revision の実装を選ぶ唯一の場所。"""

from __future__ import annotations

import datetime
import re
from pathlib import Path
from typing import Callable, Sequence, TypeVar

from .git_repo import GitRepo
from .revision import Revision, TagRevision, WorkTreeFiles, WorkTreeRevision

_SEMVER_TAG = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")

T = TypeVar("T")


class PairSelectionError(Exception):
    """--pair の指定が隣接ペアでない"""


def parse_semver(tag: str) -> tuple[int, int, int] | None:
    m = _SEMVER_TAG.match(tag)
    return None if m is None else (int(m[1]), int(m[2]), int(m[3]))


def release_tags(tags: Sequence[str]) -> list[str]:
    """vX.Y.Z 形式のタグだけを数値の組でソートする"""
    versioned = [(v, t) for t in tags if (v := parse_semver(t)) is not None]
    return [t for _, t in sorted(versioned)]


def version_sort_key(label: str) -> tuple:
    """表示の並び（タグは semver 順、wip は最後）"""
    semver = parse_semver(label)
    return (1,) if semver is None else (0, semver)


def adjacent_pairs(items: Sequence[T]) -> list[tuple[T, T]]:
    return list(zip(items, items[1:]))


def pair_label(old: str, new: str) -> str:
    return f"{old}..{new}"


def select_pairs(
    pairs: Sequence[tuple[Revision, Revision]], requested: Sequence[str]
) -> list[tuple[Revision, Revision]]:
    """--pair A..B で指定された隣接ペアだけ。指定が無ければ全ペア"""
    if not requested:
        return list(pairs)
    by_label = {pair_label(a.label, b.label): (a, b) for a, b in pairs}
    unknown = [r for r in requested if r not in by_label]
    if unknown:
        raise PairSelectionError(
            f"not an adjacent pair: {', '.join(unknown)} (adjacent: {', '.join(by_label)})"
        )
    return [by_label[r] for r in dict.fromkeys(requested)]


def make_revisions(
    git: GitRepo,
    files: WorkTreeFiles,
    root: Path,
    clock: Callable[[], datetime.date],
    include_wip: bool,
    keep_build_dirs: bool,
) -> list[Revision]:
    """タグごとに TagRevision、--include-wip のときだけ末尾に WorkTreeRevision"""
    revisions: list[Revision] = [
        TagRevision(git, tag, git.rev_parse(tag), keep_build_dirs) for tag in release_tags(git.tags())
    ]
    if include_wip:
        revisions.append(WorkTreeRevision(git, files, root, clock))
    return revisions

