# Version

## x.x.x (WIP)

TODO: Update Cargo.toml.

MAJOR

- Language: ルートスコープに宣言された `__main` だけがエントリポイントになる。関数内・ブロック内の `__main` は使われなくなった (以前はルートに無いときにそれが選ばれた)。そのようなプログラムは `__main function not found` になる
- Language: 最後の文が宣言 (`let:`・`static:`・`func:`・`struct:`・`constexpr:` など種類を問わない) のブロックは void になった。値として使うとコンパイルエラー (`cannot use void expression as a value`) になる。以前は宣言の初期値 (`func:` などの宣言では直前の式の値) がブロックの値だった。`namespace:` で終わるブロックは、名前空間の本体の最後の文で型が決まる。if の分岐・for の条件のブロック・constexpr のブロックも同じ (`constexpr block has no value`)

MINOR

- Language: `final:` は初期値が必須になった。`final: x;` や `final: a[3];` は構文エラーになる (`final variable '...' requires an initial value`)
- Language: プログラムを直ちに終了する組み込み関数 `__exit()` を追加 (Whitespace の `end` 命令を出力する)。引数は取らず、戻り値は void
- Language: 変数の宣言の配列長に constexpr の式を書けるようになった (`constexpr: N(4); let: a[N];`、`let: b[N + 1]([1, 2]);`)。宣言したスコープの constexpr の式と同じ規則で評価する

PATCH

- Compiler: `>` と `<=` が、他の二項演算子と同様に左オペランドから評価されるようになった (以前は右オペランドが先に評価され、`__puti(1) > __puti(2)` のようにオペランドの副作用の順序が逆になっていた)。最適化 (`--opt condition-opt`) 後のコードも同様に修正した
- Compiler: 引数付きの `__main` は意味解析エラーになる (`function '__main' cannot have arguments`。以前は実行時に stack underflow になった)。エラー位置は宣言を指す。テンプレートのインスタンス (`alias: __main(...)`) で作られた `__main` も同様
- Spec: docs/spec.md を修正: `||` は左辺の値ではなく 1 を返す、配列も `final` にできる、文字列初期化子の例がコンパイルできるようにした、エスケープ表に `\"` を追加
- Spec: 二項演算子の左から右への評価順、エントリポイント `__main` の規則、`final:` に初期値が必須であることを docs/spec.md に記載
- Spec: 本リポジトリの処理系の、入力の終わりと未初期化の値の挙動を記載 (docs/spec.md の Appendix と docs/spec-whitespace.md): whitespace20 では入力の終わりで `__getc()` は 0 を返し `__geti()` は実行時エラーになる、初期値のないグローバル変数・static 変数は既定のヒープの設定で 0 として読める (`--strict-heap` / `--randomize-heap` では成り立たず、ローカル変数・ブロックの変数・`__alloc` の領域は対象外)
- Tools: セルフホスティングコンパイラのプロトタイプ nsc (tools/selfhost。nospace20 のサブセットで書いた nospace20 → Whitespace コンパイラ) と、ブートストラップ・E2E・差分ファジングのスクリプトを追加。nsc は `__exit()` と配列長の constexpr に対応し、自身でも使う

## 5.0.0

MAJOR

- Language: 関数の本体から、外側の関数やブロックの非 static 変数を参照すると、常に意味解析エラーになる (`cannot reference non-static variable '...' declared outside the function`)。以前はその変数を読み飛ばし、さらに外側にある同名の static 変数やグローバル変数に黙って解決していた (該当がなければ `undefined variable` で失敗していた)

- Language: 名前は種類に関係なく、スコープを 1 つずつたどって解決する。内側の変数や constexpr は外側の同名の関数を隠し、内側の関数は外側の変数や constexpr を隠す。使う位置に種類が合わない名前は、読み飛ばさずに意味解析エラーにする (`'f' is a function and cannot be used as a value`、`'x' is not a function`)。入れ子のスコープで変数と関数に同じ名前を使うプログラム (例: 関数と同名の引数を持ち、その関数を再帰呼び出しするもの) はコンパイルできなくなる
- Language: 同じスコープでの constexpr の重複、および同じスコープの変数・関数・constexpr・alias と同名の constexpr や alias は、意味解析エラーになる (`the name '...' is already used`)。以前は後の constexpr が前のものを黙って置き換え、alias は constexpr より優先され、関数は constexpr や alias と名前を共有できた
- Language: alias の参照先は、alias を使う場所ではなく、alias を宣言した場所 (そのスコープと namespace) から解決する。使う場所に参照先と同名の宣言があっても alias の指すものは変わらなくなり (`let: x(1); alias: y(x); func: __main() { { let: x(2); __puti(y); }; }` は 1 を出力する。以前は 2)、namespace 内の alias は、同名の識別子を持つ namespace に import された場合も、宣言元の namespace の識別子を参照する。関数の本体から、外側の関数やブロックの非 static 変数の alias を使うとエラーになる

MINOR

- Language: 内側のスコープで宣言した変数 (関数の引数と repeat のカウンタを含む) は、外側のスコープの同名の constexpr や alias を隠す (以前はそのような変数の宣言は `variable '...' conflicts with ...` エラーだった)。その変数自身の初期化子の中や宣言より前でも隠す

PATCH

- Language: constexpr 式、constexpr ブロック、テンプレートの constexpr 引数から、外側のスコープの constexpr を alias 経由も含めて参照できる (例: `constexpr: A(1); func: f() { constexpr: B(A + 1); }`、`alias: add_k(add_n, K);`。以前は `'A' is not a compile-time constant` や `is not defined in constexpr block` になっていた)。名前は式と同じ規則で検索するため、先に変数や関数が見つかった場合 (例: 同じスコープの変数が外側の constexpr を隠している場合) は `not a compile-time constant` になる
- Language: constexpr ブロックから、名前に関係なく同じスコープのすべての constexpr を参照できる (以前は名前順で先に評価されるものだけ)。また、constexpr と同名のブロックのローカル変数に代入できる
- Language: namespace 内の constexpr 式は、namespace の外の同名の constexpr より、自身の namespace の constexpr を先に見つける (`constexpr: x(1); namespace: N { constexpr: x(2); constexpr: y(x); }` の `N$y` は 2。以前は 1)
- Language: namespace 内の関数の本体で、さらに namespace 内に宣言した変数が、外側のスコープの同名の変数を黙って初期化することがなくなった。この既知の制限の他のケースと同様に `undefined variable` になる (`let: x(7); namespace: A { func: f() { namespace: N { let: x(1); } } }`)
- Language: namespace 内の alias の連鎖 (例: `namespace: N { let: x(3); alias: b(x); alias: a(b); }`) が `undefined variable` で失敗しなくなった
- Language: 同名の import された alias より、ローカル変数を先に見つける (以前は import された alias が優先されていた)
- Language: namespace 内の alias は、参照先を namespace なしで書いた場合も、namespace の外から修飾名で使える (例: `namespace: M { let: y(4); alias: p(y); }` と `M$p`。以前は `undefined variable`)
- Tools: 隣り合うバージョン間でテスト結果がどう変わったかを報告する tools/version-diff-report を追加 (JSON データと HTML レポート)
- Tools: tools/version-diff-report とプロファイルレポートの HTML を Jinja2 テンプレートで生成する。プロファイルレポートは `tools/profile-report.py` から `tools/profile-report/run.sh` に移動 (Python 3.10 以上。初回実行時に専用の venv を作成する。引数は変更なし)
- Tools: 生成したレポートを置く `reports/` を追加。プロファイルレポートは `profile-reports/` から `reports/profile/` に移動し (HTML もコミットする)、tools/version-diff-report は HTML を `reports/version-diff/` に (作業ツリーとの組は含まない。`--include-wip` 指定時は `reports/version-diff/var/report/`)、作業ディレクトリを `reports/version-diff/var/` に (以前は `tmp/version-diff-report/`) 出力する。`render` は `--include-wip` を受け付ける
- Tools: プロファイル比較レポートで、同じラベルを持つ入力 (例: `--label` なしの `a/p.json` と `b/p.json`) を別々の列に表示する (以前は後の入力が前の入力を両方の列で上書きしていた)。また、読み込めない入力や、トップレベルがオブジェクトでない JSON は、traceback ではなくエラーとして報告する
- Semantic analyzer: for 文と namespace のスコープリゾルバをヘルパーメソッドで構築し、統合した import テーブルはコピーせずにリゾルバへムーブする (内部の整理。挙動の変更なし)
- Semantic analyzer: struct 定義の解決で出るエラー (`recursive struct definition`、`field '...' cannot be void`、`size of struct '...' is too large`、`size of a field in '...' is too large`、フィールドの `undefined struct type`) と `total size of variables in a scope is too large` に、ソース上の位置を追加
- Semantic analyzer: 再帰的な struct 定義は、循環ごとに 1 回だけ報告する (以前は同じエラーが繰り返された。例: `struct: P(a@Q); struct: Q(b@P);` で 8 回)
- Semantic analyzer: 関数やブロックの本体で宣言した struct が、外側の struct をフィールドの型に使えるようにした (以前は `missing struct definition`)
- Semantic analyzer: サイズが 0 の struct フィールドを拒否する (空の struct 型のフィールドは `field '...' in '...' has size 0`、`a@void[3]` のような void の配列は `cannot be void`)。以前は解決が黙って停止するか、エラーなしでコンパイルされていた
- Build: 保守終了した `serde_yaml` 依存を `yaml_serde` に置き換え (テスト生成と `ws_profiler` example で使用)

## 4.2.0

MAJOR

- Language: ブロック alias (`alias: name { ... };`) を削除。定義すると構文エラーになる。代わりに `func:` を使うこと。識別子の alias とテンプレートのインスタンス化は変更なし

MINOR

- whitespace20: Slide 命令 (Whitespace v0.3) に対応。負の引数はスタックアンダーフローエラー (予約)
- Language: その時点で constexpr や alias に解決される名前の変数 (関数の引数と repeat のカウンタを含む) を宣言すると、意味解析エラーになる (以前はその変数を名前で参照できず、repeat のカウンタは alias の参照先の変数を黙って使っていた)
- Language: 関数の本体で、式の中 (呼び出しの引数、オペランド、添字など)、変数の初期化子、while の条件、namespace にある `return: value;` を、戻り値の型の推論で考慮する (以前は関数が void と推論され、結果を使うと `cannot use void expression as a value` で失敗していた)。そのような関数がすべての経路で値を返さない場合は、関数末尾の `if: c { return: 5; };` と同様に `mixed return types` エラーになる。末尾が namespace で、その本体が値を返す関数は int を返す
- Library: `ValidationError`、`NospaceError::Validation`、`CompileStage::Validation` を削除 (ライブラリはもう生成しない。nospace20 CLI は `--target json` を独自のエラー型で報告する)

PATCH

- Compiler: 論理 NOT 演算子をインライン化し、組み込みの比較ルーチンを出力しないようにした (命令数の削減)
- Compiler: `--opt condition-opt` は、if / while / for の条件の先頭の `!` を、0/1 を計算せずに分岐へ畳み込む (命令数の削減)
- Compiler: 値として使う代入 (例: `y = (a[i] = v)`) で、代入先の添字、参照外しするアドレス、struct のベースを 2 回評価しないようにした (副作用が 2 回実行されていた)
- Compiler: fsba アロケータと式の途中の return で、一時値の破棄に Slide 命令を使う (命令数の削減。出力の実行には Whitespace v0.3 のインタプリタが必要。fsba アロケータの Copy では以前から必要だった)
- Compiler: 関数のプロローグは、引数を Copy で複製し Slide で破棄する (呼び出しあたりの命令数の削減)
- Compiler: 関数のエピローグは、戻りフレームの値を Slide で破棄する (return あたりの命令数の削減)
- Compiler: fsba の汎用アロケータは、要求サイズをヒープの一時領域ではなくスタックに保持する (命令数の削減)
- whitespace20: 範囲外のインデックスを指定した Copy は、すべてのプラットフォームでスタックアンダーフローエラーになる (以前は小さいインデックスに切り詰められるか、WASM では trap していた)
- Language: 配列の alias への添字アクセス (例: `alias: y(arr); y[i]`) と struct へのキャストが、`undefined variable` で失敗したり、同名の外側の配列を黙って使ったりしなくなった。constexpr に解決される名前への添字アクセスはエラーになる (以前は同名の隠れた変数を黙って使っていた)
- Parser: 入力の終端で途切れた構文のソース上の位置は、最後のトークンを指す (以前は式では 0、文では文の開始位置)
- Language: 意味解析エラー `cannot use void expression as a value`、`cannot use non-int expression as a value`、`mixed return types`、`undefined struct type` (変数宣言やキャスト内)、`circular constexpr reference` が位置を報告する


## 4.1.0

Summary:

- 一部の制御構文が、意図しない場所で使えてしまう問題を修正。
- struct のフィールドへの代入と、不正な代入先への代入が黙って無視される問題を修正。
- static 変数の初期化構文が、意図しない挙動をする問題を修正。

MINOR

- Language: ブロックスコープで static 変数を宣言できる (以前は初期化子が無視され、値も保持されなかった)。すべての static 変数は __main より前にソース順で初期化し、続いてルートレベルの let 変数を初期化する (以前は関数内の static はルートの static の後に関数ごとに初期化していた)。使われない関数の static も、--opt dead-code 指定時を含め常に初期化する。static 変数がグローバル領域に収まらない場合は、`total size of global and static variables is too large` でコンパイルに失敗する
- Language: static 変数の初期化子では、初期化子の外で宣言された非 static 変数 (関数の引数、ローカル変数、ルートレベルのブロックの変数) を参照できず、return や、初期化子の外のループを対象とする break / continue も使えない (以前はコンパイルが通り、未定義の値を読むか実行時にクラッシュしていた)
- Language: 代入の左辺は、変数、配列の要素、struct のフィールド、参照外しのいずれかでなければならない。それ以外の式 (例: `x + 1 = 1`、`x = 1 = 2`)、struct の値、constexpr の名前は意味解析エラーになる (以前は右辺を含めて代入が黙って削除されるか、Whitespace のコード生成で失敗していた)
- Language: struct のフィールド (例: `&s.f`、`&s.g[i]`) と変数の alias に `&` を適用できる。`C` が constexpr の場合の `&C` は、同名のローカル変数があってもエラー (以前はローカル変数のアドレスを返していた)。`&arr[i]` の添字に void の式は指定できない
- Library: 意味解析の結果は新しい型 `Program` (ルートスコープ、全関数、初期化文、グローバル領域のサイズ)。
- Library: `CompileTarget::Json`、`CompileProperty::validate`、使われていない `ValidationError` のバリアント `UnsupportedStd` / `IncompatibleOptions` / `InvalidExtension`、`compiler_ws::memory::MemoryLayout` を削除 (`compiler_ws::memory::heap_layout` の定数を使うこと)。`CompileTarget::output_format` を追加。nospace20 `--target json` は引き続き `--target=json is not yet implemented` と報告する
- WASM `WasmWhitespaceVM`: `max_memory_cells` が 0 以上 4294967295 以下の整数でない場合 (負の数、小数、NaN、無限大、それより大きい値) は、`new`、`fromWhitespace`、`fromWhitespaceInteractive` でエラーになる (以前は u32 にラップして変換していた。例: `-1` は 4294967295 になった)

PATCH

- Language: static 配列の初期化子リストと文字列初期化子は、__main の前に 1 回だけ実行する (以前は宣言が実行されるたびに要素を再代入し、ルートの static 配列は他の static より後に埋めていた)。final 配列を初期化子リストで初期化できる
- Language: namespace 内では、ローカル変数が外側の namespace や import した namespace の同名の変数を隠し、ローカルの constexpr が同名の constexpr を隠す (以前は namespace や import した識別子が先に見つかっていた)
- Compiler: ルートレベルのブロック内の return、int 関数のブロックや for の初期化部にある値なしの return、関数内のループ外の break / continue は、意味解析エラーになる (以前はコンパイルが通るか、Whitespace のコード生成で失敗していた)
- Semantic analyzer: `the name '...' is already used` エラーは、重複した宣言の行と列を表示する (関数の引数の重複は、関数宣言の位置)
- WASM `WasmWhitespaceVM.fromWhitespace` / `fromWhitespaceInteractive`: Whitespace のパースエラーは表示用のメッセージを使う (例: Debug 形式の `InvalidCommand { ... }` ではなく `Whitespace parse error: invalid command for IMP 'IO' at position 2`)
- Compiler: struct のフィールドへの代入 (`s.f = v`、`s.g[i] = v`) が黙って削除されていた
- Language: 外側の constexpr や alias と同名の変数を初期化すると、宣言した変数を初期化する (以前は constexpr の場合は初期化が黙って削除され、alias の場合は alias の参照先の変数に書き込まれていた)。注意: 外側の alias と同名の repeat カウンタは新しい変数として初期化されるが、条件と増分は引き続き alias の参照先の変数を参照する
- Parser: 入力の終端で途切れた式の終了位置が、開始位置より前にならないようにした (内部の位置情報のみ。エラー出力は変更なし)

## 4.0.0

Summary:

- nospace20 から直接実行するインタプリタを削除。nospace を直接実行するには `tools/nsrun.sh` を使う (Unix 系システムのみ)。
- whitespace20 の入力処理を wsc 互換にした。

MAJOR

- CLI: nospace20 から直接実行するインタプリタと `--mode` / `--ignore-debug` を削除。nospace20 はコンパイラ専用になり、`nospace20 x.ns` は Whitespace を stdout に出力する (以前はプログラムを実行していた)。出力は whitespace20 で実行し、両方に同じ `--std-ext` を渡すこと (例: `nospace20 --std-ext debug x.ns -o x.ws && whitespace20 --std-ext debug x.ws`)。`tools/nsrun.sh x.ns` を使えば、コンパイルと実行を一度に行える (`--ignore-debug` を指定しなければデバッグ拡張は有効)。以前の run モードとの違い: 実行時エラーのメッセージは Whitespace VM のものになる。`main returns: N` / `main exited` の行は出力しない。`__alloc` / `__free` の誤用 (解放済みや範囲外へのアクセス、不正な free、不正なサイズ) は検出しない。`--no-std-ext` で `__alloc` / `__free` を使うとコンパイルエラーになる。`--debug` のトレース結果は `whitespace20 --debug` が stderr に出力する
- CLI: nospace20 `--debug` は出力ファイル名を表示するだけになった。`__main` がない場合は `__main function not found` と報告する
- whitespace20: メモリ上限はデフォルトで 16,777,216 セル (以前は無制限。無制限にするには `--max-memory-cells 0`)
- Whitespace VM / whitespace20 / WASM: `__geti` (InputNumber) は 1 行を読み、wsc と同じように解析する。前後の Unicode 空白を除去し、省略可能な `+` / `-` の符号、10 進数字、最初の数字より後の区切り `_` (`1_000`) を受け付ける。空行、1 行に複数の数値、i64 の範囲外の値は、新しい実行時エラー `invalid number input: "<line>"` で停止する。入力の終端では `I/O error: unexpected end of input` で停止する。対話的な stdin (WASM) は、行を Latin-1 ではなく UTF-8 としてデコードする
- WASM `WasmWhitespaceVM.fromWhitespace` / `fromWhitespaceInteractive`: `new` と同様に、4,194,304 セルのメモリ上限をデフォルトで適用する (以前は無制限。無制限にするには `max_memory_cells: 0` を渡す)
- Library: `WsRuntimeError::InvalidNumberInput` を追加。`ExecutionMode`、`CompileProperty::mode`、`CompileProperty::ignore_debug`、`ValidationError::CompileOnlyOption` を削除
- WASM: `WasmNospaceVM` を削除。代わりに `WasmWhitespaceVM` (nospace のソースから構築) を使うこと。以前のデフォルトと同じにするには `std_extensions` に `["debug", "alloc"]` を渡す (以前の `ignore_debug` 相当は `["alloc"]`)。`getReturnValue()` / `isFailed()` に代わるものはない。`flushStdout()` / `getTraced()` は `flush_stdout()` / `get_traced()` で、`total_steps()` は Whitespace の命令数を数える
- Library: 直接実行するインタプリタの API (`interpret`、`interpret_with_env`、`interpret_func`、`interpret_func_with_env`、`interpret_func_testing`、`interpret_func_testing_randomize`、`interpret_func_with_io`、`Environment`、`EnvironmentConfig`、`InterpretError`、`NospaceVM`、`StepResult`、`NospaceError::Interpret`、`CompileStage::NospaceExecution`) と `algorithm::hash::lcg_hash_with_offset` を削除

MINOR

- WASM `WasmWhitespaceVM`: `new`、`fromWhitespace`、`fromWhitespaceInteractive` に省略可能な引数 `strict_heap` / `randomize_heap` を追加 (whitespace20 の `--strict-heap` / `--randomize-heap` と同じ)。`fromWhitespace` / `fromWhitespaceInteractive` は `std_extensions` (`"debug"` は VM のデバッグ拡張を有効にする。`"alloc"` は受け付けるが効果はない) と `max_memory_cells` も、`new` の末尾と同じ順序で受け付ける
- whitespace20: ソースファイルとして `-` を受け付ける (Whitespace のソースを stdin から読む。プログラムの入力は `--input` で渡す)
- Library: `analyze_source` / `compile_source` (nospace のソースから `Scope` / Whitespace へ。CLI、WASM、テストで共有)、`runner` モジュール (`build_vm`、`run_vm_to_end`、`run_ws_to_end`、`WsRunOptions`、`RunIo`、`WsRunOutcome`、`WsRunError`)、`WhitespaceVM::try_flush`、`SharedWriter` の再エクスポートを追加
- Tools: `tools/nsrun.sh` を追加。nospace のプログラムをコンパイルし、一時ファイルなしで whitespace20 上で実行する

PATCH

- whitespace20: 終了時の stdout のフラッシュ失敗 (例: `> /dev/full`) は、終了コード 1 で報告する (以前は終了コード 0)
- WASM `compile` / `WasmWhitespaceVM::new`: 不正な最適化パス名は、ソースの構文エラーより先に報告する
- nospace20: stdout への出力の書き込み失敗 (例: `> /dev/full`、閉じたパイプ) は、終了コード 1 で報告する (以前は panic か終了コード 0)

## 3.2.0

MINOR

- Whitespace VM / whitespace20: セル数 (ヒープのアドレス + データスタック + 戻りアドレス) で数える、省略可能なメモリ上限を追加。whitespace20 の `--max-memory-cells` (デフォルトは無制限)。超えると `memory limit exceeded: N cells` で停止する
- Whitespace VM / compiler: `__clog` 用のデバッグ拡張 API `-13` を追加。`--std-ext debug` を指定すると、`__clog(x)` は whitespace20 で `__clog: x` を stderr に出力する (プログラムの stdout とは別。WASM では破棄する)。デバッグ拡張がない場合、Whitespace では `__clog` は引き続き何もしない
- WASM `WasmWhitespaceVM::new`: `opt_passes` と `max_memory_cells` を受け付ける
- WASM `WasmWhitespaceVM`: `step()` の実行時エラーは表示用のメッセージを使う (例: `DivisionByZero` ではなく `division by zero`)
- WASM `WasmWhitespaceVM::new`: 4,194,304 セルのメモリ上限をデフォルトで適用する (無制限にするには `max_memory_cells: 0` を渡す)。`fromWhitespace` / `fromWhitespaceInteractive` は無制限のまま

PATCH

- WASM `WasmWhitespaceVM::new`: `std_extensions` で渡したデバッグ拡張が VM に適用されるようになった (以前は `__trace` が記録されず、`__assert` が失敗しなかった)。`["debug"]` を渡すプログラムは、アサーションエラーで停止するようになる可能性がある
- whitespace20 / Whitespace VM: InputChar / InputNumber は、Store と同じ経路でヒープに書き込む (デバッグ拡張 API のアドレスが入力にも適用され、プロファイラのヒープ統計 `heap_store_*` に入力の書き込みが含まれる)

## 3.1.0

MINOR

- Language: ブロックスコープ (`{}`、`if` / `while` / `for` / `repeat` の本体、ブロック alias) で関数を宣言できる。関数はそのブロック内でのみ参照でき、外側のブロックの非 static 変数は読めない (ブロックの `static` 変数にはまだアクセスできない)

PATCH

- Semantic analyzer: namespace 内の関数の中で関数を宣言すると内部 panic が起きる問題を修正
- Semantic analyzer: ネストした関数が、外側の関数の同名の非 static 変数から final フラグを引き継がないようにした
- Semantic analyzer / compiler: 配列、struct、変数のサイズがオーバーフローする場合、panic や黙ってのラップではなくエラーを報告する
- Compiler: 式 (ブロック式など) の中の return / break / continue が、中間値をスタックに残す問題を修正

## 3.0.0

さまざまなバグ修正と改善

MAJOR

- Interpreter: NospaceVM は実行時エラーの後、停止したままになり (以降の `step()` 呼び出しは同じエラーを返す)、`max_expression_count` に従う。WASM の `WasmNospaceVM.isFailed()` を追加
- WASM: `compile()` は `["all"]` / `["peephole"]` で peephole 最適化を適用する (CLI と同じ出力)。`getOptions().optPasses` に `peephole` が含まれる
- Optimizer: パス名は 1 か所で定義し (`optimizer::PASS_NAMES` / `OptimizationOptions::from_pass_names`)、CLI と WASM で共有する

MINOR

- CLI: コンパイルエラーは stderr に出力する (以前は stdout)
- CLI: stdin が読めない場合 (不正な UTF-8 など) は、空のソースとして扱わずに失敗する
- CLI: `--version` はパッケージのバージョンを表示する (以前は 0.1.0 固定)
- CLI: `--mode run` で `--target` / `--output` を指定するとエラー (以前は黙って無視していた)。`CompileProperty.target` は `Option<CompileTarget>` になった
- whitespace20: パースエラーと実行時エラーを、読みやすいメッセージで表示する
- CLI: `--mode run` は NospaceVM (明示的なスタックマシン) で実行する。深い再帰でスタックオーバーフローにより異常終了しなくなった。実行時エラーは panic ではなく、`error: ...` と終了コード 1 で報告する
- `__putc` / OutputChar: 0-255 は生のバイトとして出力し (以前は UTF-8 エンコードした Latin-1)、256 以上は UTF-8 のコードポイントとして出力する。不正な値は実行時エラー

PATCH

- Parser: 関数呼び出しや struct リテラルの引数リストに不正なトークンがある場合 (例: `f(;`) の、無限ループと際限のないメモリ使用を修正
- Interpreter: static 変数は、各呼び出しフレームにコピーせず、static 領域に直接アクセスする。再帰中の更新が失われなくなり、static 変数へのポインタは呼び出しをまたいで有効になり、再帰するネスト関数は親の static を正しく更新し、`__main` の static は初期化子の値を保持する (ツリーウォーキングインタプリタ)
- Interpreter: `for` ループ内から `return` した後、NospaceVM の変数解決が壊れないようにした
- whitespace20: ラベルは Space / Tab の並びそのもので区別する (`ST` と `TT` のようなラベルが衝突しなくなった)
- whitespace20: 符号付き 64 ビットの範囲外の数値は、panic ではなくパースエラーとして拒否し、`i64::MIN` を正しくパースする
- whitespace20: 算術オーバーフローは、panic やビルドプロファイル依存ではなく、ラップする (64 ビットの 2 の補数)
- Interpreter: 関数やブロックを抜けるときにスコープのメモリを解放し、長いループでメモリが際限なく増えないようにした
- Spec: 整数の範囲とオーバーフローの挙動は実装依存であることを明記し、この実装の挙動を新しい Appendix に記載
- Interpreter: NospaceVM は実行時エラー (ゼロ除算、アサーション失敗、不正なメモリアクセス、不正な free、broken pipe などの出力エラー) を、panic ではなく `StepResult::Error` として報告する。WASM はこれらで trap しなくなった
- Interpreter: `__alloc` は負のサイズと 16777216 ワードを超えるサイズを、panic や割り当て失敗による異常終了ではなく、実行時エラーとして拒否する
- Interpreter: NospaceVM はフレーム数を制限し (デフォルト 1,000,000)、暴走した再帰には `stack overflow` を報告する
- Interpreter: NospaceVM は代入できない左辺値への代入を、panic ではなく実行時エラーとして報告する
- Interpreter: `__main` が `return` なしで終了した場合、NospaceVM は値を返さない (`main exited`)。ツリーウォーキングインタプリタと同じ挙動
- Parser: 構文の入れ子の深さを 128 に制限し (括弧、単項・二項・後置演算子の連鎖、型指定、ブロック、`else: if:` の連鎖、`repeat:` など)、スタックオーバーフローではなく `nesting too deep` を報告する
- WS compiler: ルートレベルのブロックと関数の static 初期化子にある変数が、グローバル・static 変数やアロケータ領域と同じアドレスに配置される問題を修正。関数内のネストしたブロックからアクセスする static 変数が、誤ったアドレスに解決される問題を修正
- Semantic analyzer: ブロックスコープ (`{}`、`if` / `while` / `for` / `repeat` の本体、ブロック alias) での関数宣言は、コンパイルエラーとして拒否する。以前は受け付けられ、呼び出しは無関係な関数に解決されていた (namespace 内の関数の中では内部 panic が起きていた)

## 2.0.0

NOTE: Do not translate to Japanese.

tag: v2.0.0

- Lang: Fix array postfix-subscript desugaring rule to `*(&expr + i)`
  - Previous version desugared `expr[i]` to `*(expr + i)`, which assumed `expr` was a pointer. The new rule `*(&expr + i)` correctly handles both array names and pointer expressions.

## 1.2.0

tag: v1.2.0

- Add `import:` feature that is similar to `using namespace` in C++ and `include` in Ruby.

## 1.1.1

tag: "N/A"

- Lang: Fix array type acceptance in semantic analysis
  - An array element was not able to be used in value context.

## 1.1.0

tag: v1.1.0

- Lang: Add `namespace` feature
- Lang: Add explicit type system
- Lang: Add `struct` feature
- Other: Add examples
  - `e2-00-shortest-path`
  - `e1-02-union-find`

## 1.0.0

tag: v1.0.0

## Semver

- MAJOR version is incremented when there are incompatible API changes.
- MINOR version is incremented when functionality is added in a backwards-compatible manner.
- PATCH version is incremented when backwards-compatible bug fixes are made.
