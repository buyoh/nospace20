"""入力の JSON の文字列 → プロファイルの dict（純粋。ファイルの読み込みは main.py が行う）。"""

from __future__ import annotations

import json


class InputError(Exception):
    """入力の JSON を使えない（想定される失敗。main.py がメッセージを出して終了する）"""


def parse_profile(text: str, path: str) -> dict:
    """期待する形: {"profiles": [...]}。path はメッセージに使うだけ"""
    try:
        data = json.loads(text)
    except json.JSONDecodeError as e:
        raise InputError(f"JSON parse error ({path}): {e}") from None
    if not isinstance(data, dict):
        raise InputError(f"Unexpected JSON ({path}): the top level must be an object")
    return data
