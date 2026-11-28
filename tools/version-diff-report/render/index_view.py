"""IndexData → 目次のページのビューモデル（純粋）。"""

from __future__ import annotations

from dataclasses import dataclass

from report_schema.model import IndexData, IndexPair, VersionInfo

from .display import build_label, pair_html_name, pair_title, short_commit

INDEX_TITLE = "nospace20 test behavior across versions"


@dataclass(frozen=True)
class CountCell:
    """件数のセル（0 は薄く表示する）"""

    text: str  # "+3" / "0"
    muted: bool


@dataclass(frozen=True)
class BuildFailure:
    """ビルドに失敗した側"""

    version: str
    label: str  # "failed (cargo)"


@dataclass(frozen=True)
class IndexRow:
    """目次の 1 行（ペア）"""

    label: str  # "v4.1.0 → v4.2.0"
    href: str
    date: str  # 新しい側のコミット日（版の情報が無ければ ""）
    test_counts: tuple[CountCell, ...] | None  # add / mod / del / moved。None は「(no test changes)」
    behavior_counts: tuple[int, ...]  # now_passes / now_fails / changed / same / error
    build_failures: tuple[BuildFailure, ...]  # 空なら "ok"


@dataclass(frozen=True)
class IndexView:
    """index.html の内容"""

    title: str
    generated_at: str
    head_commit: str
    rows: tuple[IndexRow, ...]  # 新しいペアが上


def _count(sign: str, count: int) -> CountCell:
    return CountCell(f"{sign}{count}", False) if count else CountCell("0", True)


def _row(pair: IndexPair, versions: dict[str, VersionInfo]) -> IndexRow:
    old, new = versions.get(pair.old), versions.get(pair.new)
    t = pair.summary.tests
    b = pair.summary.behavior
    has_changes = t.added + t.modified + t.deleted + t.moved > 0
    counts = (
        tuple(_count(s, n) for s, n in (("+", t.added), ("~", t.modified), ("-", t.deleted), ("→", t.moved)))
        if has_changes
        else None
    )
    failures = tuple(
        BuildFailure(v.name, build_label(v)) for v in (old, new) if v is not None and v.build.status != "ok"
    )
    return IndexRow(
        label=pair_title(pair.old, pair.new),
        href=pair_html_name(pair.old, pair.new),
        date=new.date if new else "",
        test_counts=counts,
        behavior_counts=(b.now_passes, b.now_fails, b.changed, b.same, b.error),
        build_failures=failures,
    )


def index_view(index: IndexData) -> IndexView:
    versions = {v.name: v for v in index.versions}
    return IndexView(
        title=INDEX_TITLE,
        generated_at=index.generated_at,
        head_commit=short_commit(index.repo_head),
        rows=tuple(_row(p, versions) for p in reversed(index.pairs)),
    )
