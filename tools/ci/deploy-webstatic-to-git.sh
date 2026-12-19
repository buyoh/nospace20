#!/bin/bash

set -eu

# Usage: deploy-webstatic-to-git.sh [--workflow | --testing <dir>]
#   webui を clone してビルドし、dist を deploy ブランチへ commit して push する。
#   リポジトリの reports/ にある作成済みのレポート (*.html, *.md) を dist/reports/ に同じ相対パスで含める。
#   レポートはここでは生成しない。作業ツリーにあるものをコピーし (CI ではコミット済みのもの)、無いものはコピーしない。
#   各レポートの var/ (作業用) は含めない。
#   reports/index.md は GitHub Pages (deploy-webui ブランチからの配信、Jekyll) で HTML に変換される前提。
#   dist に .nojekyll が入ったり、配信方式を Actions に変えたりすると変換されない。
#   --workflow: CI 用。commit までで push しない（push は workflow 側の ad-m/github-push-action が行う）。
#               ローカル手動実行では指定しない。
#   --testing <dir>: 動作確認用。git の初期化・ブランチ変更・commit・push を一切行わず、
#                    ビルド生成物 (dist の中身) を <dir> に配置するだけ。<dir> が無ければ作成する。
#                    <dir> 内の既存ファイルは削除しない（上書きのみ）。必要なら事前に空にすること。
#                    --workflow と同時に指定できない。
# このスクリプトは認証情報を扱わない（外部コードを実行するため、トークンを環境に渡してはならない）。
# GIT_REPO_WEBUI_REF: webui の clone 対象（ブランチ/タグ）。再現性のためタグの指定を推奨。

# -------------------------------------
# Constants

GIT_REPO_WEBUI_URL="https://github.com/buyoh/nospace20-webui.git"
GIT_REPO_WEBUI_BRANCH="${GIT_REPO_WEBUI_REF:-main}"

GIT_REPO_NOSPACE20_DEPLOY_BRANCH="deploy-webui"

usage() {
  echo "Usage: $0 [--workflow | --testing <dir>]" >&2
  exit 1
}

SKIP_PUSH=0
# --testing の出力先ディレクトリ。空なら通常のデプロイ (commit/push) を行う
TESTING_OUTPUT_DIR=""
while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) SKIP_PUSH=1 ;;
    --testing)
      if [ $# -lt 2 ] || [ -z "$2" ]; then
        echo "Error: --testing requires a directory argument" >&2
        usage
      fi
      case "$2" in
        -*) echo "Error: --testing requires a directory argument, got option: $2" >&2; usage ;;
      esac
      # 後続処理で cd するため、呼び出し元のカレントディレクトリ基準で絶対パス化しておく
      TESTING_OUTPUT_DIR="$(realpath -m "$2")"
      shift
      ;;
    *) usage ;;
  esac
  shift
done

if [ "$SKIP_PUSH" -eq 1 ] && [ -n "$TESTING_OUTPUT_DIR" ]; then
  echo "Error: --workflow and --testing cannot be specified together" >&2
  usage
fi

# ビルドは時間がかかるため、出力先の不備はビルド前に検出する
if [ -n "$TESTING_OUTPUT_DIR" ] && [ -e "$TESTING_OUTPUT_DIR" ] && [ ! -d "$TESTING_OUTPUT_DIR" ]; then
  echo "Error: --testing target exists and is not a directory: $TESTING_OUTPUT_DIR" >&2
  exit 1
fi

SCRIPT_DIR="$(realpath "$(dirname "$0")")"
REPO_ROOT_DIR="$(realpath "$SCRIPT_DIR/../..")"

TMP_DIR="$REPO_ROOT_DIR/target/tmp_webui_deploy"

REPORTS_DIR="$REPO_ROOT_DIR/reports"

# -------------------------------------

do_build() {
  rm -rf "$TMP_DIR"
  mkdir -p "$TMP_DIR"

  cd "$REPO_ROOT_DIR"
  local nospace_version
  nospace_version=$(cargo pkgid | cut -d# -f2)

  cd "$TMP_DIR"
  git clone --depth 1 --branch "$GIT_REPO_WEBUI_BRANCH" "$GIT_REPO_WEBUI_URL" webui
  cd webui
  npm ci --ignore-scripts

  local webui_version
  webui_version=$(git log -1 --format="%cd" --date=format:"%Y.%m.%d")

  bash tools/update-nospace20.sh "$REPO_ROOT_DIR"

  cat > env.local.js <<EOL
module.exports = {
  NODE_ENV: 'production',
  VITE_APPLICATION_FLAVOR: 'wasm',
  VITE_BASE_PATH: '/nospace20/',
  VITE_NOSPACE_VERSION: '$nospace_version',
  VITE_WEBUI_VERSION: '$webui_version'
};
EOL

  bash tools/build-webui.sh

  if [ ! -d "dist" ]; then
    echo "Error: Vite build failed, dist/ directory not found"
    exit 1
  fi
}

# 作成済みのレポートを dist/reports/ にコピーする。
# レポートの HTML は外部ファイル (css/js など) を参照しない前提で、*.html と *.md だけをコピーする。
# レポートが外部ファイルを参照するようになったら、コピーする拡張子を追加すること。
do_copy_reports() {
  if [ ! -d "$REPORTS_DIR" ]; then
    echo "reports: $REPORTS_DIR not found, skip"
    return 0
  fi

  local dest_dir="$TMP_DIR/webui/dist/reports"
  if [ -e "$dest_dir" ]; then
    echo "Error: webui dist already contains reports/: $dest_dir" >&2
    exit 1
  fi

  # find の失敗を set -e で検出するため、プロセス置換ではなく一度ファイルに書き出す
  local list_file="$TMP_DIR/reports-files.list"
  (cd "$REPORTS_DIR" && find . -type d -name var -prune -o -type f \( -name '*.html' -o -name '*.md' \) -print0) \
    > "$list_file"

  local count=0
  local rel
  while IFS= read -r -d '' rel; do
    mkdir -p "$dest_dir/$(dirname "$rel")"
    cp -- "$REPORTS_DIR/$rel" "$dest_dir/$rel"
    count=$((count + 1))
  done < "$list_file"
  echo "reports: copied $count files"
}

do_commit_and_push() {
  cd "$TMP_DIR"
  rm -rf deploy
  mkdir deploy
  cd deploy
  git init
  if [ "$SKIP_PUSH" -eq 0 ]; then
    git remote add origin "$(git -C "$REPO_ROOT_DIR" config --get remote.origin.url)"
  fi
  git branch -m "$GIT_REPO_NOSPACE20_DEPLOY_BRANCH"

  cp -r "$TMP_DIR/webui/dist/"* .

  git add .
  git commit -m "Deploy webui with updated wasm"

  if [ "$SKIP_PUSH" -eq 1 ]; then
    echo "--workflow: skip push (pushed by the CI action)"
    return 0
  fi

  # Force push to deploy branch (overwrite history)
  git push -f origin "$GIT_REPO_NOSPACE20_DEPLOY_BRANCH"
}

# ビルド生成物を指定ディレクトリに配置するだけ (git 操作は行わない)
do_place_for_testing() {
  mkdir -p "$TESTING_OUTPUT_DIR"
  cp -r "$TMP_DIR/webui/dist/." "$TESTING_OUTPUT_DIR/"
  echo "--testing: placed build artifacts in $TESTING_OUTPUT_DIR"
}

do_build
do_copy_reports
if [ -n "$TESTING_OUTPUT_DIR" ]; then
  do_place_for_testing
else
  do_commit_and_push
fi
