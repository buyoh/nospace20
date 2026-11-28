"""コマンドラインの解析（出力・終了はしない。結果を戻り値で返し、main.py が表示する）。"""

from __future__ import annotations

import os
from dataclasses import dataclass
from typing import Sequence

USAGE = """usage: tools/profile-report/run.sh [-h] [-o OUTPUT] [--label LABEL] input [input ...]

positional arguments:
  input          Profile JSON file(s) (one or more)

optional arguments:
  -h, --help     Show this help message
  -o OUTPUT      Output HTML file path (default: stdout)
  --label LABEL  Label for the immediately following input file (default: filename)
"""


@dataclass(frozen=True)
class ParsedArgs:
    """解析できた引数"""

    inputs: tuple[tuple[str, str], ...]  # (ラベル, パス)
    output: str | None  # None は標準出力


@dataclass(frozen=True)
class HelpRequested:
    """-h / --help"""


@dataclass(frozen=True)
class ArgError:
    """引数の誤り（main.py が標準エラーへ出し、終了コード 1 で終わる）"""

    message: str
    show_usage: bool = False  # 引数が 1 つも無いときは、メッセージの代わりに usage を出す


def parse_args(argv: Sequence[str]) -> ParsedArgs | HelpRequested | ArgError:
    """--label LABEL は直後の位置引数に付く。末尾の --label に入力が続かなければ無視する"""
    if not argv:
        return ArgError("no arguments", show_usage=True)
    inputs: list[tuple[str, str]] = []
    output = None
    pending_label = None
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in ("-h", "--help"):
            return HelpRequested()
        if arg in ("-o", "--output", "--label"):
            i += 1
            if i >= len(argv):
                return ArgError(f"{'--label' if arg == '--label' else '-o'} requires an argument")
            if arg == "--label":
                pending_label = argv[i]
            else:
                output = argv[i]
        else:
            inputs.append((pending_label or os.path.basename(arg), arg))
            pending_label = None
        i += 1
    if not inputs:
        return ArgError("Please specify at least one input file.")
    return ParsedArgs(tuple(inputs), output)
