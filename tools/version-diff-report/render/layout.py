"""ページの共通の枠と、表示用の小さな整形。"""

from __future__ import annotations

from html import escape

from report_schema.model import VersionInfo

from .assets import CSS, JS

CLASSIFICATION_LABELS = {
    "now_passes": "now passes",
    "now_fails": "now fails",
    "changed": "changed",
    "same": "same",
    "error": "error",
}
KIND_LABELS = {"added": "+add", "modified": "~mod", "deleted": "-del"}


def page(title: str, body: str, with_script: bool = False) -> str:
    script = f"<script>{JS}</script>" if with_script else ""
    return (
        "<!DOCTYPE html>\n"
        '<html lang="en">\n<head>\n<meta charset="utf-8">\n'
        '<meta name="viewport" content="width=device-width, initial-scale=1">\n'
        f"<title>{escape(title)}</title>\n<style>{CSS}</style>\n</head>\n"
        f"<body>\n{body}\n{script}\n</body>\n</html>\n"
    )


def pair_html_name(old: str, new: str) -> str:
    return f"{old}..{new}.html"


def short_commit(commit: str) -> str:
    return commit[:7]


def build_cell(version: VersionInfo) -> str:
    if version.build.status == "ok":
        return "ok"
    stage = f" ({version.build.stage})" if version.build.stage else ""
    return f'<span class="failed">failed{escape(stage)}</span>'


def cli_title(version: VersionInfo) -> str:
    if version.cli is None:
        return "cli: unknown"
    return f"compiler: {version.cli.compiler} / vm: {version.cli.vm}"
