"""表示用の文字列: 分類・種類のラベル、結果の記号、短いコミット、ページのファイル名、CLI の世代の説明。"""

from __future__ import annotations

from report_schema.model import VersionInfo

CLASSIFICATION_LABELS = {
    "now_passes": "now passes",
    "now_fails": "now fails",
    "changed": "changed",
    "same": "same",
    "error": "error",
}
KIND_LABELS = {"added": "+add", "modified": "~mod", "deleted": "-del"}
# 照合の結果 → (記号, CSS クラス)
RESULT_SYMBOLS = {"pass": ("✓", "pass"), "fail": ("✗", "fail"), "n/a": ("–", "na")}
UNKNOWN_RESULT = ("?", "na")


def classification_label(classification: str) -> str:
    return CLASSIFICATION_LABELS.get(classification, classification)


def kind_label(kind: str) -> str:
    return KIND_LABELS.get(kind, kind)


def result_symbol(result: str) -> tuple[str, str]:
    return RESULT_SYMBOLS.get(result, UNKNOWN_RESULT)


def pair_title(old: str, new: str) -> str:
    return f"{old} → {new}"


def pair_html_name(old: str, new: str) -> str:
    return f"{old}..{new}.html"


def short_commit(commit: str) -> str:
    return commit[:7]


def build_label(version: VersionInfo) -> str:
    """ビルドの結果の表示（"ok" / "failed (cargo)"）"""
    if version.build.status == "ok":
        return "ok"
    stage = f" ({version.build.stage})" if version.build.stage else ""
    return f"failed{stage}"


def cli_title(version: VersionInfo) -> str:
    if version.cli is None:
        return "cli: unknown"
    return f"compiler: {version.cli.compiler} / vm: {version.cli.vm}"
