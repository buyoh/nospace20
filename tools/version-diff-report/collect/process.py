"""サブプロセスの実行（外部とのやりとり）。テストでは ProcessRunner のスタブを渡す。"""

from __future__ import annotations

import os
import subprocess
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Mapping, Protocol, Sequence


@dataclass(frozen=True)
class ProcessResult:
    """1 プロセスの実行結果"""

    exit_code: int | None  # タイムアウト・起動の失敗では None
    stdout: str
    stderr: str
    timed_out: bool = False
    elapsed_ms: int = 0


class ProcessRunner(Protocol):
    """コマンドを実行する手段"""

    def run(
        self,
        command: Sequence[str],
        *,
        stdin: str = "",
        timeout_sec: float,
        cwd: Path | None = None,
        env: Mapping[str, str] | None = None,
    ) -> ProcessResult: ...


class SubprocessRunner:
    """subprocess による ProcessRunner の本物の実装。stdin は常にパイプで渡す（継承しない）"""

    def run(
        self,
        command: Sequence[str],
        *,
        stdin: str = "",
        timeout_sec: float,
        cwd: Path | None = None,
        env: Mapping[str, str] | None = None,
    ) -> ProcessResult:
        full_env = {**os.environ, **(env or {})}
        start = time.monotonic()
        try:
            proc = subprocess.run(
                list(command),
                input=stdin.encode("utf-8"),
                capture_output=True,
                timeout=timeout_sec,
                cwd=cwd,
                env=full_env,
            )
        except subprocess.TimeoutExpired as e:
            return ProcessResult(
                None,
                _decode(e.stdout),
                _decode(e.stderr),
                timed_out=True,
                elapsed_ms=_elapsed_ms(start),
            )
        except OSError as e:
            return ProcessResult(None, "", f"failed to start: {e}", elapsed_ms=_elapsed_ms(start))
        return ProcessResult(
            proc.returncode,
            _decode(proc.stdout),
            _decode(proc.stderr),
            elapsed_ms=_elapsed_ms(start),
        )


def _decode(data: bytes | None) -> str:
    return (data or b"").decode("utf-8", "replace")


def _elapsed_ms(start: float) -> int:
    return int((time.monotonic() - start) * 1000)
