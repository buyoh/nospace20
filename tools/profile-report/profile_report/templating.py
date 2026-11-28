"""Jinja2 の Environment と描画（docs-ai/task/html-template-engine/01-common-policy.md）。"""

from __future__ import annotations

import functools
from pathlib import Path

from jinja2 import Environment, FileSystemLoader, StrictUndefined
from markupsafe import Markup

TEMPLATES_DIR = Path(__file__).parent / "templates"
ASSETS_DIR = TEMPLATES_DIR / "assets"


def _asset(name: str) -> Markup:
    """CSS・JS をそのまま埋め込む（Jinja2 の構文として解釈させないため include しない）"""
    return Markup((ASSETS_DIR / name).read_text(encoding="utf-8"))


@functools.cache
def environment() -> Environment:
    env = Environment(
        loader=FileSystemLoader(TEMPLATES_DIR),
        autoescape=True,  # 全てのテンプレートが HTML
        undefined=StrictUndefined,  # フィールド名の誤りを空文字列にせずエラーにする
        trim_blocks=True,
        lstrip_blocks=True,
        keep_trailing_newline=True,
    )
    env.globals["asset"] = _asset
    return env


def render(template_name: str, **context: object) -> str:
    return environment().get_template(template_name).render(**context)
