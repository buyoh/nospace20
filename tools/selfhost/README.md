# nsc — nospace20 セルフホスティングコンパイラ（プロトタイプ）

nospace20 のサブセットで書かれた、nospace20（サブセット）→ Whitespace コンパイラです。
自分自身をコンパイルでき、stage2 と stage3 の出力がバイト単位で一致します（不動点）。

```
標準入力 : nospace20 ソース
標準出力 : 成功 → Whitespace コード（Space / Tab / LF のみ。空の場合もある）
           失敗 → エラー番号（10 進数。改行なし）
```

## ファイル構成

```
tools/selfhost/
├── nsc.ns            # コンパイラ本体（約 1900 行、nospace20 サブセット）
├── bootstrap.sh      # stage1 → stage2 → stage3 のブートストラップと不動点チェック
├── e2e.py            # E2E テストランナー（resources/tests/test-manifest.yaml のテストを nsc で実行）
├── expected_errors.yaml  # resources/tests のうち、nsc のエラー番号まで照合するテストと番号
└── fuzz.py           # 差分ファジング（参照実装 nospace20 と出力を比較）
```

nsc 用に書いた競プロ風プログラム・回帰テストは、`resources/tests/passes/examples/e3-*`（success_io）に置き、
参照実装のテスト（`cargo test`）と共有しています。

nsc.ns の内部構成（上から順）:

| 区画 | 主な関数 | 役割 |
|---|---|---|
| constants | `constexpr:` 群 | トークン種別・AST ノード種別・命令コード・エラー番号・容量 |
| global state | `let:` 群 | ソース・トークン・名前表・AST・命令バッファ・シンボル表（配列長は容量の constexpr） |
| utilities | `fail`, `is_digit`, … | `fail` はエラー番号を出力して `__exit()` で終了する |
| name interning | `intern` | 識別子をハッシュ表で ID 化（キーワード・組み込み関数は固定 ID） |
| lexer | `read_src`, `lex` | 空白除去 → コメント・数値・文字/文字列・識別子・記号のトークン化 |
| parser | `parse_stmt`, `parse_expr`, … | 再帰下降で AST（`nd[]` 上の 6 ワードノード）を構築。`repeat` は `for` に、`a[i]` は `*(&a + i)` に脱糖 |
| analysis | `sr_*`, `ret_ok`, `predeclare`, `alloc_var`, `ceval` | 戻り値型推論、mixed return 検査、ホイスティング、constexpr 評価、変数の配列長（constexpr 式）とアドレスの決定 |
| codegen | `gen_*` | AST → 命令列（スタック深さを静的に追跡） |
| writer | `write_out` | 命令列 → Whitespace 文字列 |

## 使い方

```bash
cargo build --release
tools/selfhost/bootstrap.sh                # tmp/selfhost/nsc1.ws, nsc2.ws, nsc3.ws を作り不動点を確認
tools/selfhost/bootstrap.sh --strict-heap  # 追加の引数は nsc を実行する whitespace20 に渡す

# コンパイル & 実行
target/release/whitespace20 -i prog.ns tmp/selfhost/nsc2.ws > prog.ws
target/release/whitespace20 --std-ext debug prog.ws

# テスト
python3 tools/selfhost/e2e.py --compiler tmp/selfhost/nsc1.ws   # 参照実装でビルドした nsc
python3 tools/selfhost/e2e.py --compiler tmp/selfhost/nsc2.ws   # セルフコンパイルした nsc
python3 tools/selfhost/e2e.py --reference                       # ランナー自体の検証（参照実装で同じテストを実行）
python3 tools/selfhost/fuzz.py --count 500 --seed 1 [--opt]     # 差分ファジング
```

nsc は whitespace20 で実行することを前提にしています。入力の終わりを、`__getc()` が 0 を返すこと
（whitespace20 の挙動。docs/spec.md の Appendix「nospace20 処理系の入力の終わりと未初期化の値」）で判定します。
ヒープの初期値には依存しないため、`--strict-heap` / `--randomize-heap` でも動きます。

`e2e.py` は `resources/tests/test-manifest.yaml` を読み、サブセット外の機能（後述）を含むテストは SKIP にします。
`success` は `__trace` の回数（`tests/code_test/trace_assert.rs` と同じ照合規則）、`success_io` は標準出力、
`compile_error` / `syntax_error` はエラー番号が出ること、`runtime_error` は実行時に異常終了することを確認します。
`expected_errors.yaml` に挙げたテストは、出力がそのエラー番号と一致することまで確認し、種類ごとの行とは別の
「error number」の行で数えます（5（容量）・99（内部エラー）を除く各エラー番号を最低 1 件。サブセット外の機能を
含むテストも SKIP にしないので、struct のテストで 32 を確認できます）。`--filter` はテスト名か
`resources/tests` からのパス（例: `fails/syntax/`）に一致するテストを選びます。
エラー番号の照合のためのテストは `resources/tests` に置き、参照実装のエラーのテストと共有します。

## 対応している言語機能（サブセット）

- 字句: UTF-8 で読み、空白文字（Rust の `char::is_whitespace` と同じ集合。全角スペース等を含む）を完全に無視（識別子や文字列の途中も）、`# コメント #`、10 進 / 16 進数、文字リテラルとエスケープ（`\n \r \t \s \\ \' \" \xHH..`）、文字列（非 ASCII 文字は Unicode コードポイント）
- 宣言: `let:` / `static:` / `final:`（スカラー・固定長配列・配列長の constexpr 式・初期化リスト・文字列初期化・サイズ省略）、`constexpr:`（式形式）、グローバル変数
- 関数: `func:`、引数、ネストした関数（ブロック内定義を含む）、再帰、戻り値型（int / void）の推論
- 文: `return:`（式の途中も可）、`while:`、`for:`、`repeat:`（3 形式）、`break:` / `continue:`（式の途中も可）
- 式: 四則・剰余、比較、`&&` / `||`（短絡評価）、`!`、単項 `-`、`&` / `*`（参照）、添字 `a[i]`、代入・複合代入（連鎖可）、`if:` 式（`else: if:`）、ブロック式
- スコープ: ホイスティング、ブロックスコープ、シャドウイング、static 変数の初期化順（static → グローバル文 → `__main`）
- 組み込み: `__puti` `__putc` `__geti` `__getc` `__alloc` `__free` `__trace` `__assert` `__assert_not` `__clog` `__exit`
- 意味検査: 未定義・重複宣言・void の値使用・左辺値・ループ外 break・関数外 return・mixed return・引数個数・外側関数のローカル参照・final への代入 など（エラー番号表参照）

### 非対応（エラー 32 または SKIP 扱い）

- `alias:`（識別子エイリアス・テンプレート関数）、`namespace:` / `import:` / `weak:` / `export:` / `$`
- `struct:`、型注釈 `@`、フィールドアクセス `.`
- `constexpr:` のブロック形式
- 参照実装固有の上限（ネスト深度 128 の `nesting too deep`）、`--std-ext` オプション（alloc は常に有効、デバッグ組み込みは常に出力）
- alloc ランタイムの検査（解放済みアクセス・不正な free など）。`__free` は何もしない（バンプアロケータ）

## エラー番号

| 番号 | 内容 |
|---:|---|
| 1 | 不正な文字（`~`, 単独の `|` など） |
| 2 | 数値リテラルが不正（`0x` の後に桁がない・64bit を超える） |
| 3 | 文字リテラル / エスケープが不正（空の `''`、未知のエスケープ、`\x` の桁不足・64bit 超過） |
| 4 | 文字列リテラルが閉じていない |
| 5 | コンパイラ内部の容量を超えた |
| 10 | 式が必要な位置に不正なトークン |
| 11 | 期待した記号がない（`;` `)` `]` `{` `}` など） |
| 12 | 識別子が必要 |
| 13 | 配列サイズが不正（0 以下・初期化なしの省略・合計サイズのオーバーフロー） |
| 14 | `final:` に初期値がない |
| 15 | 配列の初期化子が不正（スカラー値・空リスト） |
| 16 | 余分な `}` |
| 17 | `repeat:` のカウンタ宣言が不正 |
| 21 | 未定義の識別子 |
| 22 | 同じスコープでの重複宣言 |
| 23 | void 式を値として使用 |
| 24 | 左辺値でない式への代入・`&`（constexpr を含む） |
| 25 | ループ外の `break:` / `continue:` |
| 26 | 関数外（グローバル・static 初期化式）の `return:` |
| 27 | 戻り値の不整合（mixed return、int 関数での `return:;`） |
| 28 | 関数でないものの呼び出し / 関数を値として使用 |
| 29 | 引数の個数が合わない（引数付き `__main` を含む） |
| 30 | `__main` がない |
| 31 | 外側の関数・ブロックの static でないローカル変数を参照 |
| 32 | 非対応の機能 |
| 33 | 初期化子が配列長を超える |
| 34 | `final:` 変数（`a[i]` 形式の配列要素を含む）への代入 |
| 35 | constexpr・配列サイズが定数式でない |
| 36 | constexpr の循環参照 |
| 37 | constexpr・配列サイズの 0 除算 |
| 38 | グローバルスコープ直下のループ |
| 99 | 内部エラー |

最初に見つかったエラーの番号を出力し、その場で `__exit()` で終了します。Whitespace コードはすべてのフェーズが成功した後に出力するので、
エラーのときの出力は番号だけです。配列サイズ（13・33・35〜37）は、パース時ではなく、宣言したスコープのホイスティングの時点で検査します
（初期化子のないサイズ省略 `a[]` の 13 だけはパース時）。

## 生成コードの実行モデル

```
heap[1] = FP（フレームポインタ）   heap[2] = SP（フレームスタック先頭）
heap[3] = __alloc のバンプポインタ   heap[4] = __geti/__getc の一時領域
heap[16 ..]        グローバル変数・static 変数（専用の領域。初期値がなければ whitespace20 の既定では 0 として読める）
heap[16+G ..]      フレームスタック（上方向に伸びる）
heap[2^32 ..]      __alloc 領域
負のアドレス       whitespace20 のデバッグ拡張（-10 __trace, -11 __assert, -12 __assert_not, -13 __clog）
```

- フレーム: `FP+0` = 呼び出し元の FP、`FP+1..` = 引数、その後にローカル変数（ネストしたブロックの変数も関数フレームにまとめて確保）。ルートのブロック（`{ let: x; }`）の変数もフレームスタックに置き、static の初期化サブルーチンが先に同じ領域を使うので、0 とは限らない
- 呼び出し: 引数をデータスタックに積んで `call`。プロローグがフレームを確保して引数をフレームへ移す。戻り値はデータスタックに 1 つ
- 式の一時値はデータスタック。コンパイラが関数内のスタック深さを静的に追跡し、式の途中の `return:` / `break:` / `continue:` で余分な一時値を `slide` / `pop` で捨てる
- 起動時: `jmp start` → `start:` で FP / SP / ヒープポインタを初期化 → static 初期化サブルーチンを順に `call` → グローバル文（ルート関数）→ `__main`

## テスト結果（2026-12-23 時点）

| スイート | nsc1（参照実装でビルド） | nsc2（セルフコンパイル） |
|---|---|---|
| success（trace） | 107 pass / 0 fail / 25 skip | 同左 |
| success_io | 175 / 0 / 74 | 同左 |
| compile_error | 97 / 0 / 61 | 同左 |
| syntax_error | 22 / 0 / 12 | 同左 |
| runtime_error | 5 / 0 / 5 | 同左 |
| error number（expected_errors.yaml。上の行とは別に数える） | 43 / 0 | 同左 |
| 差分ファジング | 2,000 本（`--opt` あり・なし各 1,000 本）で、64bit 境界付近の比較の既知の制限による 1 本を除き不一致 0 | — |

ブートストラップ: nsc1.ws 168 KB（参照実装 `--opt all`）、nsc2.ws = nsc3.ws 143 KB。
nsc2 による自己コンパイルは約 5,250 万ステップ（whitespace20 で約 0.5 秒）。
`--strict-heap` / `--randomize-heap` でも自己コンパイル結果は同一です。

`__exit()` と配列長の constexpr を使う書き換え（nsc.ns 2029 行 → 1867 行）の前後で、
`resources/tests` と当時の `tools/selfhost/tests`（現在の `resources/tests/passes/examples/e3-*` と
`expected_errors.yaml` の元になったテスト）のすべての `.ns` について nsc の出力（生成コード・エラー番号）が、
新しい機能を使うプログラムを除いて同一であることを確認しています。

生成コードの実行ステップ数（whitespace20、`resources/tests/passes/examples/e3-*` の入力。
`cargo test` の上限 100 万ステップに収まる大きさ）:

| プログラム | 参照実装 `--opt all` | nsc |
|---|---:|---:|
| sieve（N=4000） | 707,754 | 560,008 |
| mergesort（N=300） | 661,502 | 545,772 |
| lis（N=1000） | 593,252 | 503,568 |
| deep_recursion（深さ 5000） | 580,796 | 283,043 |
| fenwick（N=200） | 523,415 | 359,648 |
| knapsack（N=20, W=150） | 399,198 | 251,280 |

## 既知の制限

- `__free` はメモリを再利用しない
- 生成コードの最適化は、定数式の畳み込みと条件式の比較を直接分岐にする程度
- 実行時の 64bit 境界付近の比較は `a - b` の符号で判定するため誤る場合がある（参照実装と同じ制限）。定数式はコンパイル時に正しく畳み込む
- 文字列・`__putc` の出力はコードポイント単位。`__getc` の入力はバイト単位（whitespace20 の仕様どおり）

## レビューで見つかり修正した点

サブエージェントによる独立レビューで次の不具合が見つかり、修正・回帰テストを追加済みです。

| 内容 | 回帰テスト |
|---|---|
| 値が INT_MIN の定数を push すると 0 になっていた（符号反転のオーバーフロー） | resources/tests/passes/examples/e3-05-int-min-const |
| `for:` の step ブロック内の static が body 内の static より後に初期化されていた（ソース順に整列するよう修正） | resources/tests/passes/examples/e3-11-static-order |
| 非 ASCII の文字・文字列リテラルを UTF-8 バイトとして扱っていた／全角スペース等を空白扱いしていなかった | resources/tests/passes/examples/e3-13-unicode |
| constexpr の `&&` / `||` が短絡評価でなかった | — |
| `*(&x + 0) = v`（final 変数への参照経由の書き込み）を誤ってエラーにしていた | — |
| `\x` エスケープの 64bit 超過を検出していなかった | resources/tests/fails/syntax/char_hex_escape_overflow_001（expected_errors.yaml） |
| e2e.py でコンパイラのクラッシュを compile_error の成功と数えていた | — |
