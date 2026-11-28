"""あるリビジョンのバイナリで入力を実行する手段（ビルドの成否と CLI の世代）。

- BuiltToolchain: 選んだ CLI の実装で組み立てたコマンドを実行する
- FailedToolchain: ビルド（cargo）または CLI の世代の判定（cli_probe）に失敗した。
  プロセスを起動せず build_failed を返すので、呼ぶ側で「ビルド失敗なら」を分岐しない
"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Protocol, Sequence

from report_schema.model import BuildInfo, CliInfo

from .cli_adapter import COMPILER_CLIS, VM_CLIS, CompilerCli, VmCli, detect
from .outcome import Normalizer, RunOutcome, build_failed_outcome, build_outcome, make_raw_run
from .process import ProcessRunner

if TYPE_CHECKING:
    from .build_cache import BuildRecord
    from .test_kinds import CaseInput, StdExt

LOG_TAIL_LINES = 40
RUN_ENV = {"RUST_BACKTRACE": "0"}


@dataclass(frozen=True)
class PreparedInput:
    """書き出し済みの入力の .ns と、.ws の出力先を作る材料"""

    source_path: Path  # inputs/<pair>/<input-rev>/<base_path>.ns

    def ws_path(self, binary_label: str) -> Path:
        """inputs/<pair>/<input-rev>/<base_path>.<binary-label>.ws"""
        stem = self.source_path.name.removesuffix(".ns")
        return self.source_path.with_name(f"{stem}.{binary_label}.ws")


@dataclass(frozen=True)
class ToolchainDescription:
    """JSON の versions[] の build と cli"""

    build: BuildInfo
    cli: CliInfo | None


class Toolchain(Protocol):
    """あるリビジョンのバイナリで、ケースの列を実行する手段"""

    def describe(self) -> ToolchainDescription: ...

    def run_cases(
        self, prepared: PreparedInput, exts: Sequence[StdExt], cases: Sequence[CaseInput]
    ) -> tuple[RunOutcome, ...]: ...


@dataclass(frozen=True)
class RunSettings:
    """実行の設定"""

    timeout_sec: float
    normalizer: Normalizer


class BuiltToolchain:
    """ビルドに成功し、CLI の世代を判定できたバージョン"""

    def __init__(
        self,
        label: str,
        nospace20: Path,
        whitespace20: Path,
        compiler_cli: CompilerCli,
        vm_cli: VmCli,
        runner: ProcessRunner,
        settings: RunSettings,
    ) -> None:
        self._label = label
        self._nospace20 = nospace20
        self._whitespace20 = whitespace20
        self._compiler_cli = compiler_cli
        self._vm_cli = vm_cli
        self._runner = runner
        self._settings = settings

    def describe(self) -> ToolchainDescription:
        return ToolchainDescription(
            BuildInfo("ok"), CliInfo(self._compiler_cli.name, self._vm_cli.name)
        )

    def run_cases(
        self, prepared: PreparedInput, exts: Sequence[StdExt], cases: Sequence[CaseInput]
    ) -> tuple[RunOutcome, ...]:
        ws_path = prepared.ws_path(self._label)
        compile_command = self._compiler_cli.compile_command(
            self._nospace20, prepared.source_path, ws_path, exts
        )
        compiled = self._run(compile_command, "")
        succeeded = compiled.exit_code == 0 and not compiled.timed_out
        outcomes = []
        for case in cases:
            commands: tuple[list[str], ...] = (compile_command,)
            run_result = None
            # コンパイル → 成功なら実行、は全 type で同じ（エラー系も実行して結果を記録する）
            if succeeded:
                run_command = self._vm_cli.run_command(self._whitespace20, ws_path, exts)
                run_result = self._run(run_command, case.stdin)
                commands = (compile_command, run_command)
            raw = make_raw_run(compiled, run_result, commands)
            outcomes.append(build_outcome(raw, self._settings.normalizer))
        return tuple(outcomes)

    def _run(self, command: list[str], stdin: str):
        return self._runner.run(
            command, stdin=stdin, timeout_sec=self._settings.timeout_sec, env=RUN_ENV
        )


class FailedToolchain:
    """ビルドまたは CLI の世代の判定に失敗したバージョン。プロセスを起動しない"""

    def __init__(self, stage: str, log_tail: str | None) -> None:
        self._stage = stage  # cargo | cli_probe
        self._log_tail = log_tail

    def describe(self) -> ToolchainDescription:
        return ToolchainDescription(BuildInfo("failed", self._stage, self._log_tail), None)

    def run_cases(
        self, prepared: PreparedInput, exts: Sequence[StdExt], cases: Sequence[CaseInput]
    ) -> tuple[RunOutcome, ...]:
        return tuple(build_failed_outcome() for _ in cases)


def tail(text: str, lines: int = LOG_TAIL_LINES) -> str:
    return "\n".join(text.splitlines()[-lines:])


def toolchain_from(
    label: str,
    record: BuildRecord,
    compiler_help: str,
    vm_help: str,
    runner: ProcessRunner,
    settings: RunSettings,
) -> Toolchain:
    """ビルドの記録と --help の出力から Toolchain を選ぶ（成功・失敗を分けるのはここだけ）"""
    if not record.ok or record.nospace20 is None or record.whitespace20 is None:
        return FailedToolchain("cargo", record.log_tail)
    compiler_cli = detect(compiler_help, COMPILER_CLIS)
    vm_cli = detect(vm_help, VM_CLIS)
    if compiler_cli is None or vm_cli is None:
        # --help の失敗（空）・知らない世代。既定の組み立てに黙って寄せない
        return FailedToolchain(
            "cli_probe",
            tail(f"nospace20 --help:\n{compiler_help}\nwhitespace20 --help:\n{vm_help}"),
        )
    return BuiltToolchain(
        label, record.nospace20, record.whitespace20, compiler_cli, vm_cli, runner, settings
    )
