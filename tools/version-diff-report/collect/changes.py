"""2 つのリビジョンの manifest と blob の表 → テストの変更の列（01-change-detection.md）。"""

from __future__ import annotations

from dataclasses import dataclass, field

from .manifest import ParsedManifest, UnsupportedManifestEntry
from .test_kinds import ManifestEntry, is_safe_file_suffix


@dataclass(frozen=True)
class RevisionSnapshot:
    """変更検出に使う、あるリビジョンのテストの情報"""

    manifest: ParsedManifest
    blobs: dict[str, str]  # path → blob sha
    checks: dict[str, dict | None] = field(default_factory=dict)  # base_path → check.json
    check_errors: dict[str, str] = field(default_factory=dict)  # base_path → 無い・読めない理由


@dataclass(frozen=True)
class TestChange:
    """あるペアでの 1 テストの変更"""

    __test__ = False

    base_path: str
    kind: str  # added | deleted | modified
    old: ManifestEntry | None
    new: ManifestEntry | None
    changed_parts: tuple[str, ...] = ()  # source | check | stdin | manifest


@dataclass(frozen=True)
class MovedChange:
    """内容を変えずにパスだけが変わったテスト"""

    name: str
    old_base_path: str
    new_base_path: str


@dataclass(frozen=True)
class PairChanges:
    """ペアの変更の一覧"""

    changes: tuple[TestChange, ...]  # base_path の昇順
    moved: tuple[MovedChange, ...]
    unsupported: tuple[tuple[str, UnsupportedManifestEntry], ...]  # (old | new, エントリ)


@dataclass(frozen=True)
class PlannedInput:
    """実行する 1 つの入力（01 の「実行する入力」）"""

    input_rev: str  # old | new
    role: str  # primary | secondary
    entry: ManifestEntry


def inputs_to_run(change: TestChange) -> tuple[PlannedInput, ...]:
    """added → B の入力、deleted → A の入力、modified → B（主表示）と A（副表示）。主表示が先頭"""
    planned = []
    if change.new is not None:
        planned.append(PlannedInput("new", "primary", change.new))
    if change.old is not None:
        planned.append(PlannedInput("old", "primary" if change.new is None else "secondary", change.old))
    return tuple(planned)


def related_files(base_path: str, check: dict | None) -> dict[str, str]:
    """テストの関連ファイル: 役割 → パス。stdin_file / stdout_file は <base_path>.<file>"""
    files = {"source": f"{base_path}.ns", "check": f"{base_path}.check.json"}
    if check is None:
        return files
    for case in [check, *(check.get("cases") or [])]:
        for key in ("stdin_file", "stdout_file"):
            name = case.get(key) if isinstance(case, dict) else None
            if is_safe_file_suffix(name):
                files[f"io:{name}"] = f"{base_path}.{name}"
    return files


def _part_of(role: str) -> str:
    return "stdin" if role.startswith("io:") else role


def _fingerprint(snapshot: RevisionSnapshot, entry: ManifestEntry) -> dict[str, str | None]:
    base = entry.spec.base_path
    files = related_files(base, snapshot.checks.get(base))
    return {role: snapshot.blobs.get(path) for role, path in files.items()}


def _conditions(entry: ManifestEntry) -> tuple:
    s = entry.spec
    return (s.type, s.exclude_targets, s.std_ext, s.exclude_std_ext)


def _changed_parts(
    old_snap: RevisionSnapshot, old: ManifestEntry, new_snap: RevisionSnapshot, new: ManifestEntry
) -> tuple[str, ...]:
    a = _fingerprint(old_snap, old)
    b = _fingerprint(new_snap, new)
    parts = {_part_of(role) for role in a.keys() | b.keys() if a.get(role) != b.get(role)}
    if _conditions(old) != _conditions(new):
        parts.add("manifest")
    order = ("source", "check", "stdin", "manifest")
    return tuple(p for p in order if p in parts)


def _move_key(snapshot: RevisionSnapshot, entry: ManifestEntry) -> tuple:
    return (_conditions(entry), tuple(sorted(_fingerprint(snapshot, entry).items(), key=str)))


def detect_changes(old: RevisionSnapshot, new: RevisionSnapshot) -> PairChanges:
    old_entries = {e.spec.base_path: e for e in old.manifest.entries}
    new_entries = {e.spec.base_path: e for e in new.manifest.entries}

    changes: list[TestChange] = []
    for base in sorted(old_entries.keys() & new_entries.keys()):
        parts = _changed_parts(old, old_entries[base], new, new_entries[base])
        if parts:
            changes.append(TestChange(base, "modified", old_entries[base], new_entries[base], parts))

    # 既知の type から未知の type に変わったテストは deleted にしない（unsupported だけに載せる）
    newly_unsupported = {u.name for u in new.manifest.unsupported}
    deleted = [
        old_entries[b]
        for b in sorted(old_entries.keys() - new_entries.keys())
        if old_entries[b].spec.name not in newly_unsupported
    ]
    added = [new_entries[b] for b in sorted(new_entries.keys() - old_entries.keys())]

    # 関連ファイルの内容と実行条件が完全に一致する deleted + added は moved にまとめる
    added_by_key: dict[tuple, list[ManifestEntry]] = {}
    for entry in added:
        added_by_key.setdefault(_move_key(new, entry), []).append(entry)
    moved: list[MovedChange] = []
    moved_added: set[str] = set()
    remaining_deleted = []
    for entry in deleted:
        candidates = added_by_key.get(_move_key(old, entry))
        if candidates:
            target = candidates.pop(0)
            moved.append(MovedChange(target.spec.name, entry.spec.base_path, target.spec.base_path))
            moved_added.add(target.spec.base_path)
        else:
            remaining_deleted.append(entry)

    changes += [TestChange(e.spec.base_path, "deleted", e, None) for e in remaining_deleted]
    changes += [
        TestChange(e.spec.base_path, "added", None, e)
        for e in added
        if e.spec.base_path not in moved_added
    ]
    changes.sort(key=lambda c: c.base_path)

    # 両方にあるものは新しい側だけを載せる
    new_names = {u.name for u in new.manifest.unsupported}
    unsupported = tuple(("new", u) for u in new.manifest.unsupported) + tuple(
        ("old", u) for u in old.manifest.unsupported if u.name not in new_names
    )
    return PairChanges(tuple(changes), tuple(moved), unsupported)
