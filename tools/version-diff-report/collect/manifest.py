"""manifest（test-manifest.yaml）の文字列 → ManifestEntry の列と未対応のエントリ。

PyYAML を使うのはこのモジュールだけ。type 名から TestKind を引くのもここだけ。
"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import PurePosixPath

import yaml

from report_schema.model import TestSpec

from .test_kinds import TEST_KINDS, ManifestEntry

MANIFEST_PATH = "resources/tests/test-manifest.yaml"


@dataclass(frozen=True)
class UnsupportedManifestEntry:
    """未知の type のエントリ（base_path を作れないので実行しない）"""

    name: str
    type: str
    reason: str  # unknown type | unsafe path | invalid entry


@dataclass(frozen=True)
class ParsedManifest:
    """manifest を読んだ結果"""

    entries: tuple[ManifestEntry, ...]
    unsupported: tuple[UnsupportedManifestEntry, ...]


class ManifestError(Exception):
    """manifest を読めない"""


def parse_manifest(text: str | None) -> ParsedManifest:
    if text is None:
        return ParsedManifest((), ())
    try:
        data = yaml.safe_load(text) or {}
    except yaml.YAMLError as e:
        raise ManifestError(f"invalid manifest: {e}") from e
    if not isinstance(data, dict):
        raise ManifestError("invalid manifest: the top level must be a mapping")
    tests = data.get("tests") or []
    if not isinstance(tests, list):
        raise ManifestError("invalid manifest: 'tests' must be a list")
    entries = []
    unsupported = []
    for raw in tests:
        if not isinstance(raw, dict):
            unsupported.append(UnsupportedManifestEntry(str(raw), "", "invalid entry"))
            continue
        name = str(raw.get("name", ""))
        type_name = str(raw.get("type", ""))
        kind = TEST_KINDS.get(type_name)
        if kind is None:
            unsupported.append(UnsupportedManifestEntry(name, type_name, "unknown type"))
            continue
        if not _is_safe_relative_path(raw.get("path")):
            unsupported.append(UnsupportedManifestEntry(name, type_name, "unsafe path"))
            continue
        spec = TestSpec(
            name=name,
            type=type_name,
            base_path=kind.base_path(str(raw["path"])),
            exclude_targets=_strings(raw.get("exclude_targets")),
            std_ext=_strings(raw.get("std_ext")),
            exclude_std_ext=_strings(raw.get("exclude_std_ext")),
            comment=raw["comment"] if isinstance(raw.get("comment"), str) else None,
        )
        entries.append(ManifestEntry(spec, kind))
    return ParsedManifest(tuple(entries), tuple(unsupported))


def _is_safe_relative_path(path: object) -> bool:
    """作業ディレクトリの外を指さない相対パス（入力を書き出す先になるため）"""
    if not isinstance(path, str) or not path:
        return False
    parts = PurePosixPath(path).parts
    return not PurePosixPath(path).is_absolute() and ".." not in parts


def _strings(value: object) -> tuple[str, ...]:
    if value is None:
        return ()
    if isinstance(value, (list, tuple)):
        return tuple(str(v) for v in value)
    return (str(value),)
