"""バージョン間テスト差分レポート。

隣接するリリースタグの間で resources/tests に追加・変更・削除されたテストを
両バージョンの nospace20 / whitespace20 で実行し、結果の変化を JSON（collect）と
HTML（render）にまとめる。
"""

from __future__ import annotations

import sys

if sys.version_info < (3, 10):
    sys.exit("error: Python 3.10 or later is required")

import argparse  # noqa: E402
from pathlib import Path  # noqa: E402

DEFAULT_WORK_DIR = Path("reports/version-diff/var")
# 公開用（コミットしてデプロイでコピーする）HTML の出力先。WIP のペアは含めない
DEFAULT_PUBLISH_DIR = Path("reports/version-diff")
# deploy-webstatic-to-git.sh が web にコピーするディレクトリ（var/ の下を除く）
REPORTS_ROOT = Path("reports")
DESCRIPTION = """\
Report how the results of resources/tests change between adjacent release tags.

For each adjacent pair of tags (vX.Y.Z), the tests added, modified or deleted in
resources/tests are run with the nospace20 / whitespace20 of both versions.
'collect' writes the results as JSON, 'render' generates HTML from the JSON.

The HTML goes to reports/version-diff (committed and published) without the
working tree pair. With --include-wip (render, all) it goes to <work-dir>/report
instead, and an output directory that is published (under reports/, outside var/)
is rejected.
"""


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="tools/version-diff-report/run.sh",
        description=DESCRIPTION,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    sub = parser.add_subparsers(dest="command", required=True)

    def collect_options(p: argparse.ArgumentParser) -> None:
        p.add_argument(
            "--pair",
            action="append",
            default=[],
            metavar="A..B",
            help="collect only this adjacent pair (repeatable, e.g. v4.1.0..v4.2.0). default: all",
        )
        p.add_argument(
            "--include-wip",
            action="store_true",
            help="add the pair <latest tag>..wip (working tree)",
        )
        p.add_argument(
            "--work-dir",
            type=Path,
            help=f"sources, builds and inputs (default: {DEFAULT_WORK_DIR} under the repository root)",
        )
        p.add_argument("--timeout-sec", type=float, default=10.0, help="timeout per process (default: 10)")
        p.add_argument(
            "--rebuild",
            action="store_true",
            help="build without reading the build cache, and update the cache with the result",
        )
        p.add_argument(
            "--keep-build-dirs",
            action="store_true",
            help="keep the extracted sources and target directories after building",
        )

    def data_option(p: argparse.ArgumentParser, help_text: str) -> None:
        p.add_argument("--data-dir", type=Path, help=help_text)

    def render_options(p: argparse.ArgumentParser) -> None:
        p.add_argument(
            "--out",
            type=Path,
            help=f"HTML output directory (default: {DEFAULT_PUBLISH_DIR}; "
            "with --include-wip: <work-dir>/report)",
        )

    p_collect = sub.add_parser("collect", help="build, run and write the JSON data")
    collect_options(p_collect)
    data_option(p_collect, "JSON output directory (default: <work-dir>/data)")

    p_render = sub.add_parser("render", help="generate the HTML report from the JSON data")
    p_render.add_argument("--work-dir", type=Path, help=f"(default: {DEFAULT_WORK_DIR})")
    data_option(p_render, "JSON input directory (default: <work-dir>/data)")
    p_render.add_argument(
        "--include-wip",
        action="store_true",
        help="include the <latest tag>..wip pair of the data; the HTML goes to <work-dir>/report",
    )
    render_options(p_render)

    p_all = sub.add_parser("all", help="collect, then render")
    collect_options(p_all)
    data_option(p_all, "JSON directory (default: <work-dir>/data)")
    render_options(p_all)
    return parser


def _repo_root() -> Path:
    # render だけのときも git を使うので、collect に依存しない形で求める
    import subprocess

    proc = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True)
    if proc.returncode != 0:
        sys.exit("error: not inside a git repository")
    return Path(proc.stdout.strip())


def run_collect(args: argparse.Namespace, root: Path, work_dir: Path, data_dir: Path) -> None:
    # collect は PyYAML を import するので、選ばれたときだけ import する
    from collect.git_repo import GitError, SubprocessGitRepo
    from collect.manifest import ManifestError
    from collect.pipeline import CollectOptions, collect
    from collect.process import SubprocessRunner
    from collect.versions import PairSelectionError
    from report_schema.codec import SchemaDecodeError, SchemaVersionError

    options = CollectOptions(
        repo_root=root,
        work_dir=work_dir,
        data_dir=data_dir,
        pairs=tuple(args.pair),
        include_wip=args.include_wip,
        timeout_sec=args.timeout_sec,
        rebuild=args.rebuild,
        keep_build_dirs=args.keep_build_dirs,
    )
    try:
        collect(options, SubprocessGitRepo(root), SubprocessRunner())
    except (GitError, ManifestError, PairSelectionError, SchemaVersionError, SchemaDecodeError) as e:
        sys.exit(f"error: {e}")


def run_render(data_dir: Path, out_dir: Path, include_wip: bool) -> None:
    try:
        from render.html_index import render_index
        from render.html_pair import render_pair
    except ModuleNotFoundError as e:
        # render は Jinja2 を使う。venv の外の python3 で実行したときに案内する
        if e.name not in ("jinja2", "markupsafe"):
            raise
        sys.exit("error: Jinja2 is not installed; run tools/version-diff-report/run.sh render")
    from render.display import pair_html_name
    from render.loader import load_index, load_pair
    from render.selection import without_wip
    from report_schema.codec import SchemaDecodeError, SchemaVersionError

    try:
        index = load_index(data_dir)
        if not include_wip:
            index = without_wip(index)
        pairs = [load_pair(data_dir, p.file) for p in index.pairs]
    except (OSError, ValueError, SchemaVersionError, SchemaDecodeError) as e:
        sys.exit(f"error: cannot read {data_dir}: {e}")
    names = [pair_html_name(p.old.name, p.new.name) for p in pairs]
    invalid = [n for n in names if "/" in n or "\\" in n]
    if invalid:
        # 何も書き出す前に検査する
        sys.exit(f"error: invalid version names in {data_dir}: {', '.join(invalid)}")
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "index.html").write_text(render_index(index), encoding="utf-8")
    for pair, name in zip(pairs, names):
        (out_dir / name).write_text(render_pair(pair), encoding="utf-8")
    print(f"wrote {out_dir / 'index.html'} and {len(pairs)} pair pages", file=sys.stderr)


def main(argv: list[str] | None = None) -> None:
    args = _build_parser().parse_args(argv)
    root = _repo_root()
    # 作業ディレクトリのパスは <work> に置き換えて表示するので、絶対パスにしておく
    work_dir = (args.work_dir or root / DEFAULT_WORK_DIR).resolve()
    data_dir = (args.data_dir or work_dir / "data").resolve()
    out_dir = None
    if args.command in ("render", "all"):
        # 出力先の誤りで長い収集を無駄にしないよう、collect の前に検査する
        from render.output_dir import OutDirError, resolve_out_dir

        out = args.out.resolve() if args.out else None
        try:
            out_dir = resolve_out_dir(
                out,
                args.include_wip,
                work_dir,
                (root / DEFAULT_PUBLISH_DIR).resolve(),
                (root / REPORTS_ROOT).resolve(),
            )
        except OutDirError as e:
            sys.exit(f"error: {e}")
    if args.command in ("collect", "all"):
        run_collect(args, root, work_dir, data_dir)
    if args.command in ("render", "all"):
        run_render(data_dir, out_dir, args.include_wip)


if __name__ == "__main__":
    main()
