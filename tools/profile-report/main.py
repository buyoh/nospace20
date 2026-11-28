"""Whitespace VM のプロファイルの HTML レポート。

`ws_profiler --json` の出力（JSON）を 1 つ以上受け取り、単体のレポート（1 つ）か
比較のレポート（2 つ以上）を HTML で出力する。

    tools/profile-report/run.sh tmp/profile.json -o tmp/report.html
    tools/profile-report/run.sh --label before tmp/a.json --label after tmp/b.json -o tmp/compare.html
"""

from __future__ import annotations

import sys

if sys.version_info < (3, 10):
    sys.exit("error: Python 3.10 or later is required")

import datetime  # noqa: E402

from profile_report.cli import USAGE, ArgError, HelpRequested, parse_args  # noqa: E402
from profile_report.loader import InputError, parse_profile  # noqa: E402


def load_profile(path: str) -> dict:
    """ファイルを読み、parse_profile に渡す。読めないときも InputError にする"""
    try:
        with open(path, encoding="utf-8") as f:
            text = f.read()
    except FileNotFoundError:
        raise InputError(f"File not found: {path}") from None
    except (OSError, UnicodeDecodeError) as e:
        raise InputError(f"Cannot read {path}: {e}") from None
    return parse_profile(text, path)


def main(argv: list[str]) -> int:
    parsed = parse_args(argv)
    if isinstance(parsed, HelpRequested):
        print(USAGE, file=sys.stderr)
        return 0
    if isinstance(parsed, ArgError):
        print(USAGE if parsed.show_usage else f"Error: {parsed.message}", file=sys.stderr)
        return 1
    try:
        from profile_report.report import generate_html
    except ModuleNotFoundError as e:
        # テンプレートに Jinja2 を使う。venv の外の python3 で実行したときに案内する
        if e.name not in ("jinja2", "markupsafe"):
            raise
        print("error: Jinja2 is not installed; run tools/profile-report/run.sh", file=sys.stderr)
        return 1
    try:
        inputs = [(label, load_profile(path)) for label, path in parsed.inputs]
    except InputError as e:
        print(f"Error: {e}", file=sys.stderr)
        return 1
    generated_at = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    html = generate_html(inputs, generated_at)
    if parsed.output:
        with open(parsed.output, "w", encoding="utf-8") as f:
            f.write(html)
        print(f"Report written to: {parsed.output}", file=sys.stderr)
    else:
        sys.stdout.write(html)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
