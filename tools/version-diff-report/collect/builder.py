"""バージョンごとのビルドの流れ（外部とのやりとり。依存は引数で受け取る）。"""

from __future__ import annotations

from pathlib import Path
from typing import Protocol

from .build_cache import BINARY_NAMES, BuildCache, BuildRecord
from .process import ProcessRunner
from .revision import Revision
from .toolchain import RunSettings, Toolchain, tail, toolchain_from
from .workdir import WorkDir

BUILD_TIMEOUT_SEC = 3600.0
HELP_TIMEOUT_SEC = 10.0


class CargoRunner(Protocol):
    """cargo build を行う手段"""

    def build(self, source: Path, target: Path) -> BuildRecord: ...


class HelpProbe(Protocol):
    """<binary> --help の出力を得る手段"""

    def help(self, binary: Path | None) -> str: ...  # 失敗・バイナリ無しは空文字列


class SubprocessCargo:
    """cargo build --bin nospace20 --bin whitespace20（debug プロファイル）"""

    def __init__(self, runner: ProcessRunner) -> None:
        self._runner = runner

    def build(self, source: Path, target: Path) -> BuildRecord:
        result = self._runner.run(
            ["cargo", "build", "--bin", "nospace20", "--bin", "whitespace20"],
            timeout_sec=BUILD_TIMEOUT_SEC,
            cwd=source,
            env={"CARGO_TARGET_DIR": str(target)},
        )
        if result.exit_code != 0:
            return BuildRecord(False, None, None, tail(result.stdout + result.stderr))
        binaries = [target / "debug" / name for name in BINARY_NAMES]
        missing = [str(b) for b in binaries if not b.is_file()]
        if missing:
            return BuildRecord(False, None, None, f"binary not found: {', '.join(missing)}")
        return BuildRecord(True, binaries[0], binaries[1])


class SubprocessHelpProbe:
    """--help を実行する HelpProbe の本物の実装"""

    def __init__(self, runner: ProcessRunner) -> None:
        self._runner = runner

    def help(self, binary: Path | None) -> str:
        if binary is None:
            return ""
        result = self._runner.run([str(binary), "--help"], timeout_sec=HELP_TIMEOUT_SEC)
        if result.exit_code != 0:
            return ""
        return result.stdout + result.stderr


def build(
    rev: Revision,
    work: WorkDir,
    cache: BuildCache,
    cargo: CargoRunner,
    help_probe: HelpProbe,
    runner: ProcessRunner,
    settings: RunSettings,
) -> Toolchain:
    record = cache.load()
    if record is None:  # キャッシュの有無はビルドそのものの分岐で、バージョンの差ではない
        with rev.build_dirs(work) as dirs:
            # build_dirs を抜けると target が消えるので、その前にキャッシュへコピーする
            record = cache.store(cargo.build(dirs.source, dirs.target))
    return toolchain_from(
        rev.label,
        record,
        help_probe.help(record.nospace20),
        help_probe.help(record.whitespace20),
        runner,
        settings,
    )
