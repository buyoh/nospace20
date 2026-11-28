#!/bin/bash
# プロファイルレポートを venv の Python で実行する（venv が無ければ作る）
# -o を省くと HTML を標準出力に書くので、venv の作成と pip の出力は全て標準エラーへ出す
set -eu
DIR="$(cd "$(dirname "$0")" && pwd)"
VENV="$DIR/.venv"
python3 -c 'import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)' \
  || { echo "error: Python 3.10 or later is required" >&2; exit 1; }
if [ ! -x "$VENV/bin/python" ] || [ "$DIR/requirements.txt" -nt "$VENV/.installed" ]; then
  python3 -m venv "$VENV" >&2 \
    || { echo "error: failed to create venv (on Debian/Ubuntu: apt install python3-venv)" >&2; exit 1; }
  "$VENV/bin/python" -m pip install -q -r "$DIR/requirements.txt" >&2
  touch "$VENV/.installed"
fi
exec "$VENV/bin/python" "$DIR/main.py" "$@"
