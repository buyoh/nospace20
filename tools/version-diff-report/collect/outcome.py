"""生の実行結果 → RunOutcome（正規化と status の決定）。

バージョンによる出力の差（エラーの出力先、実行時エラーの接頭辞、__clog の出力先）は、
分岐せずに全バージョン共通の処理で吸収する（07「共通の処理にする差」）。
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import Callable

from .process import ProcessResult

DEBUG_BLOCK_PREFIXES = ("Total steps:", "Final stack size:", "Heap size:", "Traced values:")

_INTERNAL_LINE = re.compile(r"^\s*\(internal: [^)]*\)\s*$")
_PANIC_LOCATION = re.compile(r"panicked at [^\s:]+:\d+:\d+")
# バグ: 新しい Rust は panic・stack overflow の行にスレッド ID（`thread 'main' (252312)`）を出し、
# 実行ごとに JSON の内容が変わっていた。正規化で ID を除く
_THREAD_ID = re.compile(r"(thread '[^']*') \(\d+\)")
# Rust の panic・stack overflow の行（診断に表示されるソースの行や __clog の出力に一致しないよう行頭で見る）
_RUST_CRASH_LINE = re.compile(
    r"^thread '[^']*'(?: \(\d+\))? (?:panicked at|has overflowed its stack)", re.MULTILINE
)
_TRACED_ENTRY = re.compile(r"(-?\d+)\s*:\s*(-?\d+)")


@dataclass(frozen=True)
class RunOutcome:
    """1 ケースを 1 バイナリで実行した結果（正規化後）"""

    status: str  # ok | compile_error | runtime_error | step_limit | crash | timeout | arg_error | build_failed
    compile_exit_code: int | None = None
    run_exit_code: int | None = None
    compile_diagnostics: str = ""  # nospace20 の stdout + stderr
    stdout: str = ""  # whitespace20 の stdout（プログラムの出力）
    run_error: str = ""  # whitespace20 の stderr のうち --debug のブロックより後
    run_log: str = ""  # whitespace20 の stderr のうち --debug のブロックより前（__clog など）
    traced: dict[int, int] | None = None
    total_steps: int | None = None
    commands: tuple[str, ...] = ()
    elapsed_ms: int = 0

    # 旧新の比較に使うフィールド（Total steps などは使わない）
    COMPARED_FIELDS = (
        "status",
        "compile_diagnostics",
        "stdout",
        "run_error",
        "run_log",
        "traced",
    )


def build_failed_outcome() -> RunOutcome:
    """ビルドに失敗したバージョンの結果"""
    return RunOutcome(status="build_failed")


@dataclass(frozen=True)
class VmStderr:
    """whitespace20 の stderr を --debug のブロックの位置で分けたもの"""

    run_log: str
    run_error: str
    traced: dict[int, int] | None
    total_steps: int | None


def split_vm_stderr(stderr: str) -> VmStderr:
    """ブロックより前 → run_log、後 → run_error。ブロックが無ければ全体を run_error"""
    lines = stderr.splitlines()
    block = [i for i, line in enumerate(lines) if line.startswith(DEBUG_BLOCK_PREFIXES)]
    if not block:
        return VmStderr("", _join(lines), None, None)
    first, last = block[0], block[-1]
    traced = None
    total_steps = None
    for line in lines[first : last + 1]:
        if line.startswith("Traced values:"):
            traced = {int(k): int(v) for k, v in _TRACED_ENTRY.findall(line)}
        elif line.startswith("Total steps:"):
            total_steps = _parse_int(line.split(":", 1)[1])
    return VmStderr(_join(lines[:first]), _join(lines[last + 1 :]), traced, total_steps)


def _join(lines: list[str]) -> str:
    return "\n".join(lines) + ("\n" if lines else "")


def _parse_int(text: str) -> int | None:
    try:
        return int(text.strip())
    except ValueError:
        return None


@dataclass(frozen=True)
class Normalizer:
    """意味のない差（内部位置の行、panic の位置、作業ディレクトリの絶対パス）を消す"""

    work_root: str

    def text(self, text: str) -> str:
        lines = [line for line in text.splitlines(keepends=True) if not _INTERNAL_LINE.match(line)]
        result = "".join(lines)
        result = _PANIC_LOCATION.sub("panicked at <location>", result)
        result = _THREAD_ID.sub(r"\1", result)
        return result.replace(self.work_root, "<work>")

    def command(self, command: list[str]) -> str:
        return " ".join(command).replace(self.work_root, "<work>")


@dataclass(frozen=True)
class RawRun:
    """1 ケースの生の実行結果（コンパイルと、成功したときの実行）"""

    compile: ProcessResult
    run: ProcessResult | None
    commands: tuple[list[str], ...] = ()
    vm_stderr: VmStderr = field(default_factory=lambda: VmStderr("", "", None, None))

    def processes(self) -> tuple[ProcessResult, ...]:
        return (self.compile,) if self.run is None else (self.compile, self.run)

    @property
    def any_timed_out(self) -> bool:
        return any(p.timed_out for p in self.processes())

    @property
    def any_crashed(self) -> bool:
        return any(_is_crash(p) for p in self.processes())

    @property
    def any_clap_usage_error(self) -> bool:
        return any(_is_clap_usage_error(p) for p in self.processes())

    @property
    def compile_exit_code(self) -> int | None:
        return self.compile.exit_code

    @property
    def run_exit_code(self) -> int | None:
        return None if self.run is None else self.run.exit_code

    @property
    def run_error(self) -> str:
        return self.vm_stderr.run_error


def _is_crash(p: ProcessResult) -> bool:
    """Rust の panic（exit 101・"thread ... panicked at" の行）と、シグナルによる終了（stack overflow の abort など）"""
    # バグ: 旧版のパーサの stack overflow は SIGABRT（exit_code < 0）で終わり、
    # exit ≠ 0 として compile_error に数えられていた。シグナルでの終了も処理系の不具合として crash にする
    return (
        p.exit_code == 101
        or (p.exit_code is not None and p.exit_code < 0)
        or _RUST_CRASH_LINE.search(p.stderr) is not None
    )


def _is_clap_usage_error(p: ProcessResult) -> bool:
    text = p.stderr.lstrip()
    return (
        p.exit_code == 2
        and text.startswith("error:")
        and ("Usage:" in text or "For more information, try '--help'" in text)
    )


@dataclass(frozen=True)
class StatusRule:
    """status の決定の規則 1 行"""

    status: str
    matches: Callable[[RawRun], bool]


# 02 の status の表と同じ順（build_failed は FailedToolchain が直接作るので無い）
STATUS_RULES: tuple[StatusRule, ...] = (
    StatusRule("timeout", lambda r: r.any_timed_out),
    StatusRule("crash", lambda r: r.any_crashed),
    StatusRule("arg_error", lambda r: r.any_clap_usage_error),
    StatusRule("compile_error", lambda r: r.compile_exit_code != 0),
    StatusRule("step_limit", lambda r: "Execution limit exceeded" in r.run_error),
    StatusRule("runtime_error", lambda r: (r.run_exit_code or 0) != 0),
    StatusRule("ok", lambda r: True),  # 最後は常に真
)


def decide_status(raw: RawRun) -> str:
    return next(rule.status for rule in STATUS_RULES if rule.matches(raw))


def build_outcome(raw: RawRun, normalizer: Normalizer) -> RunOutcome:
    """RawRun → RunOutcome"""
    compile_text = raw.compile.stdout
    if compile_text and not compile_text.endswith("\n") and raw.compile.stderr:
        compile_text += "\n"
    compile_text += raw.compile.stderr
    vm = raw.vm_stderr
    return RunOutcome(
        status=decide_status(raw),
        compile_exit_code=raw.compile_exit_code,
        run_exit_code=raw.run_exit_code,
        compile_diagnostics=normalizer.text(compile_text),
        stdout="" if raw.run is None else raw.run.stdout,
        run_error=normalizer.text(vm.run_error),
        run_log=normalizer.text(vm.run_log),
        traced=vm.traced,
        total_steps=vm.total_steps,
        commands=tuple(normalizer.command(c) for c in raw.commands),
        elapsed_ms=sum(p.elapsed_ms for p in raw.processes()),
    )


def make_raw_run(
    compile_result: ProcessResult,
    run_result: ProcessResult | None,
    commands: tuple[list[str], ...],
) -> RawRun:
    vm = split_vm_stderr(run_result.stderr) if run_result is not None else VmStderr("", "", None, None)
    return RawRun(compile_result, run_result, commands, vm)
