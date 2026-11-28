"""nospace20 / whitespace20 の CLI の世代ごとのコマンドラインの組み立て。

世代は --help に出るオプション名の集合から選ぶ（タグ番号の表は持たない）。
組み立ての違いは実装クラスのフック（_extra_args）だけで表し、呼ぶ側で分岐しない。
"""

from __future__ import annotations

import re
from abc import ABC, abstractmethod
from pathlib import Path
from typing import TYPE_CHECKING, ClassVar, Sequence, TypeVar

if TYPE_CHECKING:
    from .test_kinds import StdExt

MAX_STEPS = 1_000_000  # テストの WS_SELF_MAX_STEPS と同じ
MAX_MEMORY_CELLS = 16_777_216  # v4.0.0 以降の whitespace20 の既定値

_OPTION_PATTERN = re.compile(r"(?<![\w-])--[a-z][a-z0-9-]*(?![\w-])")


def parse_options(help_text: str) -> frozenset[str]:
    """--help の出力に現れるロングオプション名の集合"""
    return frozenset(_OPTION_PATTERN.findall(help_text))


class CliGeneration(ABC):
    """--help のオプション名から判定できる、ある CLI の世代"""

    name: ClassVar[str]  # JSON の cli に入れる名前

    @classmethod
    @abstractmethod
    def accepts(cls, options: frozenset[str]) -> bool: ...

    def _extra_args(self) -> tuple[str, ...]:
        """世代ごとに足す引数（Template Method のフック）"""
        return ()


class CompilerCli(CliGeneration):
    """nospace20 のコンパイルのコマンドラインの組み立て方"""

    def compile_command(
        self, binary: Path, source: Path, output: Path, exts: Sequence[StdExt]
    ) -> list[str]:
        ext_args = [a for e in exts for a in e.compiler_args]
        return [
            str(binary),
            *self._extra_args(),
            "--no-std-ext",
            *ext_args,
            str(source),
            "-o",
            str(output),
        ]


class ModeCompileCli(CompilerCli):
    """既定が --mode run の世代（v1.0.0〜v3.2.0）。--mode compile を付ける"""

    name = "mode-compile"

    @classmethod
    def accepts(cls, options: frozenset[str]) -> bool:
        return {"--mode", "--no-std-ext", "--output"} <= options

    def _extra_args(self) -> tuple[str, ...]:
        return ("--mode", "compile")


class DirectCompileCli(CompilerCli):
    """--mode が無く、コンパイルだけを行う世代（v4.0.0〜）"""

    name = "direct"

    @classmethod
    def accepts(cls, options: frozenset[str]) -> bool:
        return {"--no-std-ext", "--output"} <= options


class VmCli(CliGeneration):
    """whitespace20 の実行のコマンドラインの組み立て方"""

    def run_command(self, binary: Path, program: Path, exts: Sequence[StdExt]) -> list[str]:
        ext_args = [a for e in exts for a in e.vm_args]
        return [
            str(binary),
            *ext_args,
            "--debug",
            "--max-steps",
            str(MAX_STEPS),
            *self._extra_args(),
            str(program),
        ]


class MemoryLimitedVmCli(VmCli):
    """--max-memory-cells がある世代（v3.2.0〜）。v4.0.0 以降の既定値を明示して揃える"""

    name = "memory-limited"

    @classmethod
    def accepts(cls, options: frozenset[str]) -> bool:
        return {"--debug", "--max-steps", "--std-ext", "--max-memory-cells"} <= options

    def _extra_args(self) -> tuple[str, ...]:
        return ("--max-memory-cells", str(MAX_MEMORY_CELLS))


class UnboundedVmCli(VmCli):
    """--max-memory-cells が無い世代（v1.0.0〜v3.1.0。メモリは --max-steps で有界）"""

    name = "unbounded"

    @classmethod
    def accepts(cls, options: frozenset[str]) -> bool:
        return {"--debug", "--max-steps", "--std-ext"} <= options


C = TypeVar("C", bound=CliGeneration)

# 条件の厳しい順に並べる（前の候補の条件は後の候補の条件を含む）
COMPILER_CLIS: tuple[type[CompilerCli], ...] = (ModeCompileCli, DirectCompileCli)
VM_CLIS: tuple[type[VmCli], ...] = (MemoryLimitedVmCli, UnboundedVmCli)


def detect(help_text: str, candidates: Sequence[type[C]]) -> C | None:
    """help の出力に当てはまる最初の世代。どれにも当たらなければ None"""
    options = parse_options(help_text)
    return next((c() for c in candidates if c.accepts(options)), None)
