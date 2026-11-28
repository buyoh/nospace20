"""実行する入力の .ns の書き出し（外部とのやりとり）。"""

from __future__ import annotations

from .toolchain import PreparedInput
from .workdir import WorkDir


class InputWriter:
    """inputs/<pair>/<input-rev>/<base_path>.ns に入力を書き出す"""

    def __init__(self, work: WorkDir) -> None:
        self._work = work

    def write(self, pair: str, input_rev: str, base_path: str, source: str) -> PreparedInput:
        path = self._work.inputs(pair, input_rev) / f"{base_path}.ns"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
        return PreparedInput(path)
