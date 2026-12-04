"""収集（collect）と表示（render）の契約となる JSON の形。

docs-ai/task/version-test-diff-report/03-json-data.md のスキーマを dataclass で表す。
標準ライブラリだけを使う。
"""

from __future__ import annotations

from dataclasses import dataclass, field

SCHEMA_VERSION = 1

# テキストのフィールド 1 つあたりの上限（UTF-8 のバイト数）
TEXT_LIMIT_BYTES = 64 * 1024

# 作業ツリー（--include-wip）の側のバージョン名
WIP_VERSION_NAME = "wip"


@dataclass(frozen=True)
class Verdict:
    """期待値との照合結果"""

    result: str  # pass | fail | n/a
    reasons: tuple[str, ...] = ()
    unverified: tuple[str, ...] = ()  # CLI からは確かめられなかった項目


@dataclass(frozen=True)
class CheckSummary:
    """自己照合の結果（result と理由）"""

    result: str  # pass | fail | n/a
    reasons: tuple[str, ...] = ()


@dataclass(frozen=True)
class RunResult:
    """1 ケースを 1 バイナリで実行した結果と照合結果（02 の RunOutcome + Verdict）"""

    status: str
    compile_exit_code: int | None
    run_exit_code: int | None
    compile_diagnostics: str
    stdout: str
    run_error: str
    run_log: str
    traced: dict[int, int] | None
    total_steps: int | None
    commands: tuple[str, ...]
    elapsed_ms: int
    verdict: Verdict
    truncated: tuple[str, ...] = ()  # 上限で切り詰めたフィールド名


@dataclass(frozen=True)
class RunPair:
    """旧・新のバイナリでの実行結果の組"""

    old: RunResult
    new: RunResult


@dataclass(frozen=True)
class CaseResult:
    """入力の 1 ケースを旧・新で実行した結果"""

    name: str | None  # success_io のケース名（それ以外は None）
    stdin: str
    expected_stdout: str | None
    self_check: CheckSummary
    classification: str
    differing_fields: tuple[str, ...]
    runs: RunPair


@dataclass(frozen=True)
class SummaryRun:
    """一覧の 1 セル分（ケースを集約した照合結果と status）"""

    result: str
    status: str
    first_reason: str | None


@dataclass(frozen=True)
class SummaryRunPair:
    """旧・新のセルの組"""

    old: SummaryRun
    new: SummaryRun


@dataclass(frozen=True)
class InputResult:
    """1 つの入力（あるリビジョンの .ns と check.json）を旧・新で実行した結果"""

    rev: str  # 入力のリビジョン: old | new
    role: str  # primary | secondary
    source: str
    check: dict | None  # check.json をそのまま
    self_check: CheckSummary
    classification: str
    summary_runs: SummaryRunPair
    cases: tuple[CaseResult, ...]
    truncated: tuple[str, ...] = ()  # 上限で切り詰めたフィールド名（source）


@dataclass(frozen=True)
class TestSpec:
    """manifest の 1 エントリ（type は文字列のまま）"""

    __test__ = False  # unittest / pytest にテストクラスとして扱わせない

    name: str
    type: str
    base_path: str  # 拡張子なしのリポジトリ相対パス
    exclude_targets: tuple[str, ...] = ()
    std_ext: tuple[str, ...] = ()
    exclude_std_ext: tuple[str, ...] = ()
    comment: str | None = None


@dataclass(frozen=True)
class TestResult:
    """1 テストの変更と、その入力の実行結果"""

    __test__ = False

    base_path: str
    kind: str  # added | deleted | modified
    changed_parts: tuple[str, ...]
    old_spec: TestSpec | None
    new_spec: TestSpec | None
    classification: str  # 主表示の入力の分類
    inputs: tuple[InputResult, ...]  # 主表示が先頭


@dataclass(frozen=True)
class MovedTest:
    """内容を変えずにパスだけが変わったテスト（実行しない）"""

    name: str
    old_base_path: str
    new_base_path: str


@dataclass(frozen=True)
class UnsupportedEntry:
    """実行しない manifest のエントリ（未知の type、不正なパス・エントリ）"""

    rev: str  # old | new
    name: str
    type: str
    reason: str = "unknown type"  # unknown type | unsafe path | invalid entry


@dataclass(frozen=True)
class BuildInfo:
    """あるバージョンのビルドの結果"""

    status: str  # ok | failed
    stage: str | None = None  # failed のとき cargo | cli_probe
    log_tail: str | None = None


@dataclass(frozen=True)
class CliInfo:
    """選んだ CLI の世代の実装の名前"""

    compiler: str  # mode-compile | direct
    vm: str  # memory-limited | unbounded


@dataclass(frozen=True)
class VersionInfo:
    """比較の一方のバージョン"""

    name: str  # タグ名。WIP は WIP_VERSION_NAME
    commit: str
    date: str
    build: BuildInfo
    cli: CliInfo | None


@dataclass(frozen=True)
class TestsSummary:
    """テストの変更の件数"""

    __test__ = False

    added: int = 0
    modified: int = 0
    deleted: int = 0
    moved: int = 0


@dataclass(frozen=True)
class BehaviorSummary:
    """主表示の分類の件数"""

    now_passes: int = 0
    now_fails: int = 0
    changed: int = 0
    same: int = 0
    error: int = 0


@dataclass(frozen=True)
class PairSummary:
    """ペアの件数の要約"""

    tests: TestsSummary = field(default_factory=TestsSummary)
    behavior: BehaviorSummary = field(default_factory=BehaviorSummary)


@dataclass(frozen=True)
class ReleaseNotes:
    """新しい側の VERSION.md の該当セクション"""

    heading: str
    body: str


@dataclass(frozen=True)
class PairData:
    """pairs/<A>..<B>.json の内容。それだけで表示できる"""

    generated_at: str
    old: VersionInfo
    new: VersionInfo
    release_notes: ReleaseNotes | None
    summary: PairSummary
    tests: tuple[TestResult, ...]
    moved: tuple[MovedTest, ...]
    unsupported: tuple[UnsupportedEntry, ...]
    schema_version: int = SCHEMA_VERSION


@dataclass(frozen=True)
class IndexPair:
    """目次の 1 ペア"""

    old: str
    new: str
    file: str  # data ディレクトリからの相対パス
    summary: PairSummary


@dataclass(frozen=True)
class IndexData:
    """index.json の内容"""

    generated_at: str
    repo_head: str
    versions: tuple[VersionInfo, ...]  # 古い順
    pairs: tuple[IndexPair, ...]  # 古い順
    schema_version: int = SCHEMA_VERSION


def pair_file_name(old: str, new: str) -> str:
    """ペアのファイル名の共通部分（拡張子なし）"""
    return f"{old}..{new}"
