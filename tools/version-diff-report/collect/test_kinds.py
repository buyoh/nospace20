"""test type ごとのディレクトリ・拡張・ケース・期待値の照合。

type ごとの違いは TestKind の実装クラスで表し、実行・照合の側では type を分岐しない。
type 名からの引き当ては manifest の読み込み（manifest.py）で 1 度だけ行う。
"""

from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from typing import TYPE_CHECKING, ClassVar

from report_schema.model import TestSpec, Verdict

if TYPE_CHECKING:
    from .outcome import RunOutcome
    from .revision import Revision

TESTS_ROOT = "resources/tests"

_STRING_FIELDS = ("stdin", "stdin_file", "stdout", "stdout_file", "name", "phase")


def is_safe_file_suffix(name: object) -> bool:
    """stdin_file などの値（<base_path>.<値> を読む）が別のディレクトリを指さないこと"""
    return isinstance(name, str) and bool(name) and "/" not in name and ".." not in name


def check_shape_error(check: dict) -> str | None:
    """check.json の値の型が想定と違えば理由を返す（照合の途中で例外にしないため）"""
    cases = check.get("cases")
    if cases is not None and not (isinstance(cases, list) and all(isinstance(c, dict) for c in cases)):
        return "invalid check.json: 'cases' must be a list of objects"
    for obj in [check, *(cases or [])]:
        for key in _STRING_FIELDS:
            if obj.get(key) is not None and not isinstance(obj[key], str):
                return f"invalid check.json: '{key}' must be a string"
    contains = check.get("contains")
    if contains is not None and not (
        isinstance(contains, list) and all(isinstance(k, str) for k in contains)
    ):
        return "invalid check.json: 'contains' must be a list of strings"
    for key in ("trace_hit_counts", "trace"):
        value = check.get(key)
        if value is not None and not (
            isinstance(value, list) and all(isinstance(n, int) for n in value)
        ):
            return f"invalid check.json: '{key}' must be a list of integers"
    return None


@dataclass(frozen=True)
class StdExt:
    """標準拡張 1 つ分の、各バイナリへの引数"""

    name: str
    compiler_args: tuple[str, ...]  # nospace20 へ
    vm_args: tuple[str, ...]  # whitespace20 へ


DEBUG_EXT = StdExt("debug", ("--std-ext", "debug"), ("--std-ext", "debug"))
ALLOC_EXT = StdExt("alloc", ("--std-ext", "alloc"), ())  # whitespace20 の --std-ext は debug だけ


@dataclass(frozen=True)
class CaseInput:
    """入力の 1 ケース（success_io 以外は 1 件だけ）"""

    name: str | None
    stdin: str  # 常にパイプで渡す。非 IO は空文字列
    expected_stdout: str | None


@dataclass(frozen=True)
class ManifestEntry:
    """manifest の 1 エントリを読んだ結果。type の引き当ては manifest.py で 1 度だけ行う"""

    spec: TestSpec  # JSON に入る形（type は文字列）
    kind: TestKind  # spec.type に対応する実装


@dataclass(frozen=True)
class TestInput:
    """実行する 1 つの入力（あるリビジョンの .ns と check.json と manifest のエントリ）"""

    __test__ = False

    rev: Revision
    entry: ManifestEntry
    source: str
    check: dict
    check_error: str | None = None  # check.json が無い・読めないときの理由（照合はすべて fail）


class TestKind(ABC):
    """test type ごとの、ディレクトリ・拡張・ケース・期待値の照合"""

    __test__ = False

    type_name: ClassVar[str]
    directory: ClassVar[str]  # resources/tests からの相対

    def std_exts(self, spec: TestSpec) -> tuple[StdExt, ...]:
        return ()

    def cases(self, test_input: TestInput) -> tuple[CaseInput, ...]:
        return (CaseInput(None, "", None),)

    @abstractmethod
    def judge(self, test_input: TestInput, case: CaseInput, outcome: RunOutcome) -> Verdict: ...

    def base_path(self, path: str) -> str:
        return f"{TESTS_ROOT}/{self.directory}/{path}"


class ManifestExtKind(TestKind):
    """manifest の std_ext / exclude_std_ext に従って拡張を付ける type（ハーネスの TargetFlags と同じ規則）"""

    def std_exts(self, spec: TestSpec) -> tuple[StdExt, ...]:
        exts = []
        if "debug" not in spec.exclude_std_ext:
            exts.append(DEBUG_EXT)
        if "alloc" in spec.std_ext:
            exts.append(ALLOC_EXT)
        return tuple(exts)


def _status_reason(outcome: RunOutcome, expected: str) -> tuple[str, ...]:
    return () if outcome.status == expected else (f"status={outcome.status}",)


def _missing_keywords(check: dict, text: str) -> tuple[str, ...]:
    return tuple(
        f"missing keyword '{kw}'" for kw in (check.get("contains") or []) if kw not in text
    )


def _verdict(reasons: tuple[str, ...], unverified: tuple[str, ...] = ()) -> Verdict:
    return Verdict("fail" if reasons else "pass", reasons, unverified)


class SuccessKind(ManifestExtKind):
    """success: 正常終了と trace のヒット回数（debug 拡張が有効なときだけ）"""

    type_name = "success"
    directory = "passes"

    def judge(self, test_input: TestInput, case: CaseInput, outcome: RunOutcome) -> Verdict:
        reasons = _status_reason(outcome, "ok")
        if DEBUG_EXT not in self.std_exts(test_input.entry.spec):
            return _verdict(reasons, ("trace",))
        if reasons:
            return _verdict(reasons)
        # 旧形式の "trace" も読む（ファイルごとの書式の差で、バージョンでは選ばない）
        expected = test_input.check.get("trace_hit_counts", test_input.check.get("trace")) or []
        traced = outcome.traced or {}
        mismatches = tuple(
            f"trace({i}) expected {n} but got {traced.get(i, 'none')}"
            for i, n in enumerate(expected)
            if traced.get(i) != n
        )
        return _verdict(mismatches)


class SuccessIoKind(ManifestExtKind):
    """success_io: 正常終了と stdout の一致（ケースごと）"""

    type_name = "success_io"
    directory = "passes"

    def cases(self, test_input: TestInput) -> tuple[CaseInput, ...]:
        check = test_input.check
        raw_cases = check.get("cases")
        if not isinstance(raw_cases, list):
            raw_cases = [{key: check.get(key) for key in ("stdin", "stdin_file", "stdout", "stdout_file")}]
        base = test_input.entry.spec.base_path
        cases = tuple(self._case(test_input, base, c) for c in raw_cases if isinstance(c, dict))
        # ケースが 0 件（"cases": [] や不正な要素だけ）でも 1 ケースとして実行する（照合は fail になる）
        return cases or super().cases(test_input)

    @staticmethod
    def _case(test_input: TestInput, base: str, raw: dict) -> CaseInput:
        def resolve(inline_key: str, file_key: str) -> str | None:
            if raw.get(inline_key) is not None:
                return raw[inline_key]
            if is_safe_file_suffix(raw.get(file_key)):
                # <base_path>.<file>。無ければ None
                return test_input.rev.read_text(f"{base}.{raw[file_key]}")
            return None

        return CaseInput(
            raw.get("name"),
            resolve("stdin", "stdin_file") or "",
            resolve("stdout", "stdout_file"),
        )

    def judge(self, test_input: TestInput, case: CaseInput, outcome: RunOutcome) -> Verdict:
        reasons = _status_reason(outcome, "ok")
        if reasons:
            return _verdict(reasons)
        if case.expected_stdout is None:
            return _verdict(("no expected stdout",))
        return _verdict(() if outcome.stdout == case.expected_stdout else ("stdout differs",))


class RuntimeErrorKind(ManifestExtKind):
    """runtime_error: 実行時エラーと、contains の語が run_error に含まれること"""

    type_name = "runtime_error"
    directory = "fails/runtime"

    def judge(self, test_input: TestInput, case: CaseInput, outcome: RunOutcome) -> Verdict:
        reasons = _status_reason(outcome, "runtime_error")
        if reasons:
            return _verdict(reasons)
        return _verdict(_missing_keywords(test_input.check, outcome.run_error))


class CompileErrorKind(TestKind):
    """compile_error: コンパイルエラーと、contains の語が診断に含まれること（拡張なし）"""

    type_name = "compile_error"
    directory = "fails/compile"

    def judge(self, test_input: TestInput, case: CaseInput, outcome: RunOutcome) -> Verdict:
        unverified = tuple(k for k in ("error_count",) if k in test_input.check)
        reasons = _status_reason(outcome, "compile_error")
        if reasons:
            return _verdict(reasons, unverified)
        missing = _missing_keywords(test_input.check, outcome.compile_diagnostics)
        if missing:
            # CLI はエラーを先頭 3 件しか表示しない
            missing += ("(the CLI shows only the first 3 errors)",)
        return _verdict(missing, unverified)


class SyntaxErrorKind(TestKind):
    """syntax_error: コンパイルエラーになること（phase・error_count は CLI から確かめられない）"""

    type_name = "syntax_error"
    directory = "fails/syntax"

    def judge(self, test_input: TestInput, case: CaseInput, outcome: RunOutcome) -> Verdict:
        unverified = tuple(k for k in ("phase", "error_count") if k in test_input.check)
        return _verdict(_status_reason(outcome, "compile_error"), unverified)


TEST_KINDS: dict[str, TestKind] = {
    kind.type_name: kind
    for kind in (SuccessKind(), SuccessIoKind(), RuntimeErrorKind(), CompileErrorKind(), SyntaxErrorKind())
}
