//! スコープ管理とシンボル解決

use std::collections::BTreeMap;

use crate::{base::CodeParseError, code_parse_error};

use super::exec_context::{ExecContext, ExecUnit};
use super::types::{Block, IdentifierRef, StructDefinition, ValueType, Variable};

/// 関数の解決結果
///
/// `.0`: 関数のグローバルインデックス、`.1`: 引数の数（戻り値の型は `FunctionTable` が持つ）
#[derive(Clone)]
pub(super) struct FunctionIndex(pub usize, pub usize);

/// 変数の解決結果（`.0`: 変数のインデックス）
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub(super) struct VariableIndex(pub usize);

/// スコープに登録された識別子の種類（関数・変数）
#[derive(Clone)]
pub(super) enum Identifier {
    Function(FunctionIndex),
    #[allow(dead_code)]
    Variable(VariableIndex),
}

/// 変数以外の、値として使える名前の種類（変数名の衝突の検査に使う）
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum NonVariableBinding {
    Alias,
    Constexpr,
}

impl NonVariableBinding {
    /// エラーメッセージに出す種類の名前
    pub fn kind_name(self) -> &'static str {
        match self {
            NonVariableBinding::Alias => "alias",
            NonVariableBinding::Constexpr => "constexpr",
        }
    }
}

/// デバッグ用シンボルテーブル
///
/// インデックスから識別子名への逆引きを提供する。
/// ランタイム動作には不要だが、デバッグ出力・エラーメッセージ・
/// コンパイラのラベル生成で使用される。
pub struct SymbolTable {
    /// 関数インデックス → 関数名
    pub function_names: Vec<String>,
    /// 関数名 → 関数インデックス（逆引き）
    pub function_name_to_index: BTreeMap<String, usize>,
}

/// 関数情報
pub struct Function {
    /// 事前計算された引数のインデックス（最適化）
    /// 関数呼び出し時の引数初期化を O(args) にするため、
    /// 各引数の block.scope 内でのインデックスを保持
    pub arg_indices: Vec<usize>,
    pub block: Block,
    /// 戻り値型（内部型システム）
    /// 関数本体に return: expr; が存在する → Int
    /// return: が存在しない（暗黙の void return）→ Void
    pub return_type: ValueType,
    /// 最適化パス（dead_code）によって未使用（到達不可能）とマークされたかどうか
    /// true の場合、コード生成・実行でスキップされる
    pub is_unused: bool,
    // pub identifier: String,
}

impl Function {
    /// dead_code パスが生成するダミー関数
    ///
    /// 空のブロック・Void 戻り値型を持つ最小限の関数。
    /// コード生成時にスキップされる。
    pub fn dummy() -> Self {
        use crate::semantic_analyzer::types::Block;
        let dummy_scope = Scope {
            identifier_map: BTreeMap::new(),
            variable_indices: BTreeMap::new(),
            variable_name_to_var_index: BTreeMap::new(),
            variables: Vec::new(),
            variable_count: 0,
            struct_definitions: Vec::new(),
            struct_name_to_index: BTreeMap::new(),
        };
        Function {
            arg_indices: Vec::new(),
            block: Block {
                scope: dummy_scope,
                statements: Vec::new(),
            },
            return_type: ValueType::Void,
            is_unused: true,
        }
    }

    /// この関数が未使用（到達不可能）かどうかを返す
    pub fn is_unused(&self) -> bool {
        self.is_unused
    }
}

/// スコープ情報（ルート・関数本体・ブロックで共通）
///
/// 変数インデックス管理を含む。
/// 変数名からローカルインデックスへのマッピングを保持することで、
/// 実行時に Vec<i64> ベースの高速アクセスを可能にする。
///
/// プログラム全体で 1 つだけある表（全関数・初期化文・グローバル領域の大きさ）は `Program` が持つ。
pub struct Scope {
    pub(super) identifier_map: BTreeMap<String, Identifier>,

    /// 変数名からスロットインデックスへのマップ
    /// 識別子解決時に使用
    /// 配列の場合、配列の開始スロットインデックスを指す
    pub(crate) variable_indices: BTreeMap<String, usize>,

    /// 変数名から variables ベクタのインデックスへのマップ
    /// 配列対応のため追加: 配列情報を取得する際に使用
    pub(crate) variable_name_to_var_index: BTreeMap<String, usize>,

    pub(crate) variables: Vec<Variable>,

    /// 変数のスロット総数（配列サイズを考慮）
    /// WS コンパイラがこのスコープの変数領域を確保する際に使用
    /// 関数スコープ・ブロックスコープの static 変数はグローバル領域にあるので数えない。
    /// ルートスコープではルートの変数の分だけ（グローバル領域全体の大きさは `Program::global_slot_count`）
    pub(crate) variable_count: usize,

    /// 構造体定義
    pub struct_definitions: Vec<StructDefinition>,
    /// 構造体名 → インデックス
    pub struct_name_to_index: BTreeMap<String, usize>,
}

/// スコープの種類
#[derive(Clone, Copy)]
pub(super) enum ScopeType {
    Root,
    /// 関数本体。`func_index` は関数のグローバルインデックス（`return` の型検査に使う）
    Function {
        func_index: usize,
    },
    /// ブロックスコープ（`{}`・`if` / `while` / `for` / `repeat` の本体）。
    /// 関数を宣言でき、その関数は親と共有するグローバル関数表に登録される
    /// （以前は一時的な空の関数表に登録され、呼び出しが別の関数に誤解決されていた）
    Block,
}

/// スコープ情報（ScopeResolver 用）
///
/// 関数境界チェックのため、各スコープの追加情報を保持する。
/// 関数の可視性チェックのため、関数マップも保持。
#[derive(Clone)]
pub(super) struct ScopeInfo<'a> {
    /// 変数名からスロットインデックスへのマップ
    pub var_indices: &'a BTreeMap<String, usize>,
    /// 変数名から variables ベクタのインデックスへのマップ
    pub var_name_to_var_index: &'a BTreeMap<String, usize>,
    /// 変数情報（static フラグ、配列サイズ確認用）
    pub variables: &'a Vec<Variable>,
    /// 関数名からマップへの参照（関数可視性チェック用）
    pub func_map: &'a BTreeMap<String, Identifier>,
    /// constexpr 定数テーブル（名前 → 定数値）
    pub constexpr_table: &'a BTreeMap<String, i64>,
    /// alias テーブル（名前 → ターゲット識別子名）
    pub alias_map: &'a BTreeMap<String, String>,
    /// 構造体定義リスト
    pub struct_definitions: &'a Vec<StructDefinition>,
    /// 構造体名 → インデックス
    pub struct_name_to_index: &'a BTreeMap<String, usize>,
    /// このスコープが関数スコープかどうか
    pub is_function_scope: bool,
}

/// 関数境界を考慮した変数探索で見つかった変数
struct FoundVariable<'s> {
    /// 現在のスコープからの段数
    depth: usize,
    /// 見つけたスコープ内のスロットインデックス
    local_index: usize,
    var: &'s Variable,
}

/// 変数探索の結果
enum VariableLookup<'s> {
    Found(FoundVariable<'s>),
    NotFound,
    /// 参照できない変数を見つけた（static 変数の初期化子から外の非 static 変数を参照した）。
    /// 値はエラーメッセージ
    Forbidden(String),
}

/// 名前解決と、解析位置の実行文脈
///
/// 2パス解析のパス2で使用され、
/// 変数名・関数名を IdentifierRef に解決する。
///
/// 関数境界チェックも実装。親の関数スコープの非 static 変数には
/// アクセスできないようにする。
/// `exec` は、解析位置が属する実行単位（ルートの初期化・関数本体・static の初期化子）と
/// ループの深さを表し、`return` / `break` / `continue` と初期化子の参照の検査に使う。
#[derive(Clone)]
pub(super) struct ScopeResolver<'a> {
    /// スコープスタック（末尾が現在のスコープ）
    pub scope_stack: Vec<ScopeInfo<'a>>,
    /// 現在の名前空間プレフィックススタック（例: ["A", "B"] → "A$B$"）
    /// 識別子の名前空間対応の解決に使用する
    pub namespace_prefix: Vec<String>,
    /// import 解決テーブル: current namespace (no trailing '$') -> imported name -> fully-qualified target
    pub import_table: BTreeMap<String, BTreeMap<String, String>>,
    /// 解析位置の実行文脈
    pub exec: ExecContext,
}

impl<'a> ScopeResolver<'a> {
    pub fn new() -> Self {
        Self {
            scope_stack: Vec::new(),
            namespace_prefix: Vec::new(),
            import_table: BTreeMap::new(),
            exec: ExecContext::root(),
        }
    }

    /// 実行文脈だけを差し替えた複製を返す
    ///
    /// 派生リゾルバ（with_exec・for_static_initializer・for_loop_body・for_namespace）は複製で作る。
    /// 元のリゾルバは後続の文の変換で使い続け、scope_stack はライフタイムの都合で &mut で借りて積めないため。
    /// 複製するのはスコープスタック（参照の Vec）・名前空間プレフィックス・import_table（import 宣言の数だけの
    /// エントリ）で、ブロックの解析ごとに行う複製（analyze_internal_with_parent）より小さい。
    /// import_table を Rc で共有しても減るのはこの小さな表の複製だけで、実行文脈を引数で渡す方式は引数が
    /// すべての変換関数に増えるので、どちらも採らない
    pub fn with_exec(&self, exec: ExecContext) -> ScopeResolver<'a> {
        ScopeResolver {
            exec,
            ..self.clone()
        }
    }

    /// static 変数の初期化子を変換するための複製を返す（現在のスコープまでが初期化子の外になる）
    pub fn for_static_initializer(&self) -> ScopeResolver<'a> {
        self.with_exec(ExecContext::static_initializer(self.scope_stack.len()))
    }

    /// ループの条件・本体（for 文では cond・step・body）を変換するための複製を返す
    pub fn for_loop_body(&self) -> ScopeResolver<'a> {
        self.with_exec(self.exec.in_loop())
    }

    /// 名前空間の本体を変換するための複製を返す（名前空間はスコープを作らないので、プレフィックスだけを積む）
    ///
    /// 複製で作る理由は with_exec を参照
    pub fn for_namespace(&self, ns_name: &str) -> ScopeResolver<'a> {
        let mut resolver = self.clone();
        resolver.namespace_prefix.push(ns_name.to_string());
        resolver
    }

    fn current_ns_key(&self) -> String {
        if self.namespace_prefix.is_empty() {
            String::new()
        } else {
            self.namespace_prefix.join("$")
        }
    }

    fn resolve_imported_name(&self, name: &str) -> Option<String> {
        if name.contains('$') {
            return None;
        }
        self.import_table
            .get(self.current_ns_key().as_str())
            .and_then(|m| m.get(name))
            .cloned()
    }

    pub fn enter_scope(
        &mut self,
        var_indices: &'a BTreeMap<String, usize>,
        var_name_to_var_index: &'a BTreeMap<String, usize>,
        variables: &'a Vec<Variable>,
        func_map: &'a BTreeMap<String, Identifier>,
        constexpr_table: &'a BTreeMap<String, i64>,
        alias_map: &'a BTreeMap<String, String>,
        struct_definitions: &'a Vec<StructDefinition>,
        struct_name_to_index: &'a BTreeMap<String, usize>,
        is_function_scope: bool,
    ) {
        self.scope_stack.push(ScopeInfo {
            var_indices,
            var_name_to_var_index,
            variables,
            func_map,
            constexpr_table,
            alias_map,
            struct_definitions,
            struct_name_to_index,
            is_function_scope,
        });
    }

    pub fn leave_scope(&mut self) {
        self.scope_stack.pop();
    }

    /// 現在の名前空間プレフィックス文字列を返す（例: ["A","B"] → "A$B$"）
    pub fn current_ns_prefix(&self) -> String {
        if self.namespace_prefix.is_empty() {
            String::new()
        } else {
            self.namespace_prefix.join("$") + "$"
        }
    }

    /// 名前空間対応の候補名リストを生成する
    ///
    /// 非修飾名（`$` なし）の場合: ["{prefix}name", "name"]
    /// 修飾名（`$` あり）の場合: ["{prefix}name", "{parent_prefix}name", ..., "name"]
    fn ns_candidate_names(&self, name: &str) -> Vec<String> {
        if self.namespace_prefix.is_empty() {
            return vec![name.to_string()];
        }
        let mut candidates = Vec::new();
        // プレフィックスを段階的に減らしながら候補を生成
        for i in (0..=self.namespace_prefix.len()).rev() {
            if i == 0 {
                candidates.push(name.to_string());
            } else {
                let prefix = self.namespace_prefix[..i].join("$") + "$";
                candidates.push(format!("{}{}", prefix, name));
            }
        }
        candidates
    }

    /// 変数名を解決し、IdentifierRef と変数の型を返す
    ///
    /// スコープスタックを逆順に探索し、最も近いスコープの変数を見つける。
    /// 関数スコープ境界を越えた場合、static 変数のみアクセス可能。
    /// 名前空間プレフィックスが設定されている場合、プレフィックス付きの名前を優先して探索する。
    /// 見つからない場合は `Ok(None)`、参照できない変数を見つけた場合はエラーメッセージを返す。
    pub fn resolve_variable_with_type(
        &self,
        name: &str,
    ) -> Result<Option<(IdentifierRef, ValueType)>, String> {
        match self.lookup_variable(name) {
            VariableLookup::Found(found) => Ok(Some((
                self.make_variable_ref(&found),
                found.var.value_type.clone(),
            ))),
            VariableLookup::NotFound => Ok(None),
            VariableLookup::Forbidden(message) => Err(message),
        }
    }

    /// 探索結果から IdentifierRef を組み立てる
    fn make_variable_ref(&self, found: &FoundVariable) -> IdentifierRef {
        // 関数スコープ・ブロックスコープの static 変数はグローバル領域にある
        if let Some(slot) = found.var.global_slot {
            return IdentifierRef {
                scope_depth: found.depth,
                local_index: slot,
                is_global: true,
            };
        }

        // グローバル変数かどうかを判定
        // スタックの最下層（depth == scope_stack.len() - 1）がルートスコープ
        let is_global = found.depth == self.scope_stack.len() - 1
            && self
                .scope_stack
                .first()
                .map(|s| s.is_function_scope)
                .unwrap_or(false);

        IdentifierRef {
            scope_depth: found.depth,
            local_index: found.local_index,
            is_global,
        }
    }

    /// 名前空間の候補（`ns_candidate_names` の順）と、import した完全修飾名（あれば）を、探す順に並べる
    fn candidate_names_with_import(&self, name: &str) -> Vec<String> {
        let mut names = self.ns_candidate_names(name);
        if let Some(imported) = self.resolve_imported_name(name) {
            names.push(imported);
        }
        names
    }

    /// スコープを内側から順に見て、各スコープで `names` を順に試し、最初に見つかった結果を返す
    ///
    /// バグ: 以前は名前の候補（`N$s` → `s`）ごとにスコープスタック全体を探していたため、外側のスコープにある
    /// 名前空間の識別子 `N$s` が、内側のスコープのローカルな `s` より先に見つかっていた。
    /// 解決策: スコープを内側から順に見て、各スコープの中で候補を試す（内側のスコープが常に優先される。
    /// 同じスコープの中の候補の優先順位は今までと同じ）。
    fn find_in_scopes<T>(
        &self,
        names: &[String],
        mut lookup: impl FnMut(&ScopeInfo<'a>, &str) -> Option<T>,
    ) -> Option<T> {
        self.scope_stack.iter().rev().find_map(|scope_info| {
            names
                .iter()
                .find_map(|candidate| lookup(scope_info, candidate.as_str()))
        })
    }

    /// 名前空間の候補と import を含めて、関数境界を考慮して変数を探す
    ///
    /// スコープを内側から順に見て、各スコープで候補 → import の順に試す（`find_in_scopes` と同じ順）。
    /// 最も内側の関数スコープより外側にある非 static 変数は読み飛ばす。
    /// 最初に見つかった（または参照できないと判明した）結果を返す。
    fn lookup_variable(&self, name: &str) -> VariableLookup<'_> {
        let names = self.candidate_names_with_import(name);
        // 最初に見つけた関数スコープ（自分の関数）の段数
        let mut first_function_scope_depth: Option<usize> = None;

        for (depth, scope_info) in self.scope_stack.iter().rev().enumerate() {
            // 最初の関数スコープを記録
            if scope_info.is_function_scope && first_function_scope_depth.is_none() {
                first_function_scope_depth = Some(depth);
            }
            // バグ: 関数スコープの段だけを境界とみなしていたため、関数とその外側の関数の間にあるブロックスコープの
            // 非 static 変数を、内側の関数から参照できてしまっていた。
            // 解決策: 最も内側の関数スコープより外側の段は、スコープ種別によらず境界の外とする。
            let crossed_function_boundary =
                first_function_scope_depth.is_some_and(|first_func_depth| depth > first_func_depth);

            for candidate in &names {
                match self.check_variable_in_scope(
                    depth,
                    scope_info,
                    candidate,
                    crossed_function_boundary,
                ) {
                    VariableLookup::NotFound => {}
                    result => return result,
                }
            }
        }
        VariableLookup::NotFound
    }

    /// 1 つのスコープに、名前 `name`（完全一致）の参照できる変数があるかを調べる
    fn check_variable_in_scope<'s>(
        &self,
        depth: usize,
        scope_info: &'s ScopeInfo<'a>,
        name: &str,
        crossed_function_boundary: bool,
    ) -> VariableLookup<'s> {
        let (Some(&local_index), Some(&var_idx)) = (
            scope_info.var_indices.get(name),
            scope_info.var_name_to_var_index.get(name),
        ) else {
            return VariableLookup::NotFound;
        };
        let var = &scope_info.variables[var_idx];

        // バグ: static 変数の初期化子は __main の前に実行されるのに、初期化子の外のローカル変数
        // （引数・関数やブロックの非 static 変数）を参照でき、未定義の値を読んでいた。
        // 解決策: 初期化子の外（スタック上の位置が unit_base より下）の非 static 変数を見つけたらエラーにする。
        // 同じ関数の中の同名の変数を飛ばして外側の変数へ黙って解決しないよう、探索を打ち切る。
        // ただし最も内側の関数の境界より外の非 static 変数は、`let:` の初期化と同じく元々見えない
        // （下の読み飛ばしで外側を探す）ので、エラーにしない。
        let position = self.scope_stack.len() - 1 - depth;
        if self.exec.unit == ExecUnit::StaticInitializer
            && position < self.exec.unit_base
            && !var.is_static
            && !crossed_function_boundary
        {
            return VariableLookup::Forbidden(format!(
                "semantic error: initializer of a static variable cannot reference non-static variable '{}'",
                name
            ));
        }

        // 関数境界の外の非 static 変数は読み飛ばして探索を続ける。
        // static 変数（ルートの変数・関数やブロックの static）はグローバル領域にあるので、境界の外からも参照できる
        // （以前はブロックの static の所有者を決められず、内側の関数からの参照をエラーにしていた）
        if crossed_function_boundary && !var.is_static {
            return VariableLookup::NotFound;
        }

        VariableLookup::Found(FoundVariable {
            depth,
            local_index,
            var,
        })
    }

    /// 変数が final かどうかを返す
    ///
    /// `resolve_variable_with_type` と同じ規則で変数を探し、その is_final フラグを返す。
    /// 変数が見つからない（参照できない）場合は false を返す。
    pub fn is_final_variable(&self, name: &str) -> bool {
        match self.lookup_variable(name) {
            VariableLookup::Found(found) => found.var.is_final,
            VariableLookup::NotFound | VariableLookup::Forbidden(_) => false,
        }
    }

    /// 変数の配列サイズを取得
    ///
    /// `resolve_variable_with_type` と同じ規則で変数を探す。
    /// None の場合、変数が見つからない（参照できない）
    /// Some(None) の場合、通常変数（配列ではない）
    /// Some(Some(n)) の場合、サイズ n の配列
    pub fn get_array_size(&self, name: &str) -> Option<Option<usize>> {
        match self.lookup_variable(name) {
            VariableLookup::Found(found) => Some(found.var.array_size),
            VariableLookup::NotFound | VariableLookup::Forbidden(_) => None,
        }
    }

    pub fn resolve_struct_index(&self, name: &str) -> Option<usize> {
        for scope_info in self.scope_stack.iter().rev() {
            if let Some(idx) = scope_info.struct_name_to_index.get(name) {
                return Some(*idx);
            }
        }
        None
    }

    pub fn get_struct_definition(&self, index: usize) -> Option<&StructDefinition> {
        self.scope_stack
            .iter()
            .rev()
            .find_map(|scope_info| scope_info.struct_definitions.get(index))
    }

    /// 関数名を解決し、IdentifierRef を返す
    ///
    /// ネスト関数の可視性チェック
    /// 全関数はグローバルに格納されるため、常に is_global=true を返す
    ///
    /// 名前空間プレフィックスを考慮した名前でも探索する。
    /// スコープスタックを逆順に探索し、最も近いスコープの関数を見つける。
    /// 見つからない場合は None を返す。
    ///
    /// local_index はグローバル関数リストのインデックスを指す。
    pub fn resolve_function(&self, name: &str) -> Option<IdentifierRef> {
        let names = self.candidate_names_with_import(name);
        self.find_in_scopes(&names, |scope_info, candidate| {
            match scope_info.func_map.get(candidate) {
                // 全関数はルートスコープにフラット化されているため、
                // 常に is_global=true、scope_depth=0 を返す
                // local_index はグローバルインデックス
                Some(Identifier::Function(info)) => Some(IdentifierRef {
                    scope_depth: 0,
                    local_index: info.0,
                    is_global: true,
                }),
                _ => None,
            }
        })
    }

    /// 関数の期待される引数数を取得する（名前空間対応。探索順は `resolve_function` と同じ）
    pub fn get_function_arg_count(&self, name: &str) -> Option<usize> {
        let names = self.candidate_names_with_import(name);
        self.find_in_scopes(&names, |scope_info, candidate| {
            match scope_info.func_map.get(candidate) {
                Some(Identifier::Function(info)) => Some(info.1),
                _ => None,
            }
        })
    }

    /// constexpr 定数名を解決し、定数値を返す
    ///
    /// 名前空間プレフィックスを考慮した名前でも探索する。
    /// スコープスタックを内側から外側へ探索し、最も近いスコープの constexpr 値を返す。
    /// 見つからない場合は None を返す。
    pub fn resolve_constexpr(&self, name: &str) -> Option<i64> {
        let names = self.candidate_names_with_import(name);
        self.find_in_scopes(&names, |scope_info, candidate| {
            scope_info.constexpr_table.get(candidate).copied()
        })
    }

    /// 名前を式に書いたとき、変数より先に alias・constexpr に解決されるならその種類を返す
    ///
    /// 探索の順は `Expression::Variable` の変換（alias → constexpr）と同じ。変数名の衝突の検査に使う。
    /// 巡回 alias はエラーを返す。
    pub fn find_non_variable_binding(
        &self,
        name: &str,
    ) -> Result<Option<NonVariableBinding>, String> {
        if self.resolve_alias_chain(name)? != name {
            return Ok(Some(NonVariableBinding::Alias));
        }
        if self.resolve_constexpr(name).is_some() {
            return Ok(Some(NonVariableBinding::Constexpr));
        }
        Ok(None)
    }

    /// エイリアス名をチェーン解決して最終的な識別子名を返す
    ///
    /// 名前空間プレフィックスを考慮した名前でも探索する。
    /// スコープスタックを内側から外側へ探索し、エイリアスチェーンを解決する。
    /// 巡回参照が検出された場合はエラーを返す。
    /// エイリアスが定義されていない場合は、元の名前をそのまま返す。
    pub fn resolve_alias_chain(&self, name: &str) -> Result<String, String> {
        use std::collections::BTreeSet;
        let mut visited: BTreeSet<String> = BTreeSet::new();
        // 最初の解決候補を名前空間対応で取得
        let candidates = self.ns_candidate_names(name);
        let mut current = self
            .find_in_scopes(&candidates, |scope_info, candidate| {
                scope_info
                    .alias_map
                    .contains_key(candidate)
                    .then(|| candidate.to_string())
            })
            .unwrap_or_else(|| name.to_string());
        // バグ: エイリアスが無いときに、名前を import した完全修飾名に置き換えて返していたため、
        // 呼び出し元の探索で同名のローカル変数が見つからず、import した変数に解決されていた。
        // 解決策: import した名前がエイリアスのときだけ置き換えて、そのチェーンをたどる。それ以外は元の名前を返し、
        // import は呼び出し元の探索（スコープごとに候補 → import の順）に任せる。
        if current == name {
            if let Some(imported) = self.resolve_imported_name(name) {
                let imported_is_alias = self
                    .scope_stack
                    .iter()
                    .any(|scope_info| scope_info.alias_map.contains_key(&imported));
                if imported_is_alias {
                    current = imported;
                }
            }
        }
        loop {
            if visited.contains(&current) {
                return Err(format!(
                    "circular alias reference detected: '{}' is part of a cyclic definition",
                    name
                ));
            }
            visited.insert(current.clone());
            // スコープスタックを内側から探索
            let mut found = None;
            for scope_info in self.scope_stack.iter().rev() {
                if let Some(target) = scope_info.alias_map.get(&current) {
                    found = Some(target.clone());
                    break;
                }
            }
            match found {
                Some(next) => current = next,
                None => return Ok(current),
            }
        }
    }
}

/// スコープ内の変数のスロット配置
pub(super) struct SlotLayout {
    /// 変数名 → 先頭スロットインデックス
    pub variable_indices: BTreeMap<String, usize>,
    /// 変数名 → `variables` のインデックス
    pub variable_name_to_var_index: BTreeMap<String, usize>,
    /// スコープ全体のスロット数
    pub variable_count: usize,
}

/// スロット配置の計算で、スロット数の合計が usize に収まらなかった変数
#[derive(Debug)]
pub(super) struct SlotOverflow {
    pub var_name: String,
    /// 溢れた変数の宣言位置（文字インデックス）
    pub location: usize,
}

/// スコープビルダー
///
/// スコープ構築時に使用する内部構造
/// functions と function_names は引数で渡す（グローバル管理）
pub(super) struct ScopeBuilder {
    pub identifier_map: BTreeMap<String, Identifier>,
    /// 変数のリスト（宣言順）
    ///
    /// `variables`・`variable_names`・`variable_locations` は同じ順序で並ぶ。並びを保つため、`add_variable` 以外から push しない
    pub variables: Vec<Variable>,
    /// 変数名のリスト（variables と同じ順序）
    pub variable_names: Vec<String>,
    /// 変数の宣言位置（文字インデックス。variables と同じ順序）。スロット数の超過のエラー位置に使う
    variable_locations: Vec<usize>,
    /// 構造体定義
    pub struct_definitions: Vec<StructDefinition>,
    /// 構造体名 → インデックス
    pub struct_name_to_index: BTreeMap<String, usize>,
}

impl ScopeBuilder {
    pub fn new() -> Self {
        Self {
            identifier_map: BTreeMap::new(),
            variables: vec![],
            variable_names: vec![],
            variable_locations: vec![],
            struct_definitions: Vec::new(),
            struct_name_to_index: BTreeMap::new(),
        }
    }

    /// 変数を宣言順に並べたスロット配置を計算する（配列は要素数分のスロットを使う）
    ///
    /// バグ: スロット番号の累積が未チェックの `+=` で、巨大な配列が並ぶと debug では panic、
    /// release では wrap して誤ったスロット配置のコードを出力していた。
    /// 解決策: checked_add で累積し、usize に収まらない場合は溢れた変数の名前を Err で返す。
    ///
    /// バグ: Err が変数名だけで、エラー（`total size of variables in a scope is too large`）に位置が付かなかった。
    /// 解決策: add_variable で宣言位置を保存し、溢れた変数の名前と位置を Err で返す。
    ///
    /// グローバル領域に置く static 変数（`global_slot` が Some）はスコープのスロットを消費せず、
    /// `variable_indices` にはグローバル領域のオフセットを入れる。
    pub fn compute_slot_layout(&self) -> Result<SlotLayout, SlotOverflow> {
        let mut variable_indices = BTreeMap::new();
        let mut variable_name_to_var_index = BTreeMap::new();
        let mut slot_index: usize = 0;
        for (var_idx, var) in self.variables.iter().enumerate() {
            let var_name = &self.variable_names[var_idx];
            variable_name_to_var_index.insert(var_name.clone(), var_idx);
            if let Some(global_slot) = var.global_slot {
                variable_indices.insert(var_name.clone(), global_slot);
                continue;
            }
            variable_indices.insert(var_name.clone(), slot_index);
            slot_index = slot_index
                .checked_add(var.array_size.unwrap_or(1))
                .ok_or_else(|| SlotOverflow {
                    var_name: var_name.clone(),
                    location: *self.variable_locations.get(var_idx).expect(
                        "variable_locations is pushed together with variables in add_variable",
                    ),
                })?;
        }
        Ok(SlotLayout {
            variable_indices,
            variable_name_to_var_index,
            variable_count: slot_index,
        })
    }

    /// スコープをビルドする
    ///
    /// ルートでしか値を持たない表（全関数・初期化文など）は `Program` が持つ（`analyze` が組み立てる）
    pub fn build(mut self) -> Scope {
        // 変数名からスロットインデックスへのマッピングを構築し、各 Variable に slot_index を設定
        // スロット数の合計は analyze_internal_with_parent で compute_slot_layout により検査済み
        // （ScopeBuilder は analyze_internal_with_parent でのみ作られ、その後に変数は追加されない）
        let SlotLayout {
            variable_indices,
            variable_name_to_var_index,
            variable_count,
        } = self
            .compute_slot_layout()
            .expect("slot count was checked in analyze_internal_with_parent");
        for (var_idx, var) in self.variables.iter_mut().enumerate() {
            var.slot_index = variable_indices[&self.variable_names[var_idx]];
        }

        Scope {
            identifier_map: self.identifier_map,
            variable_indices,
            variable_name_to_var_index,
            variables: self.variables,
            variable_count,
            struct_definitions: self.struct_definitions,
            struct_name_to_index: self.struct_name_to_index,
        }
    }

    /// 識別子を登録する。同じ名前が登録済みならエラー
    ///
    /// `location` は登録しようとした宣言の位置（文字インデックス）。重複エラーの位置に使う。
    ///
    /// バグ: 位置を受け取らず、重複エラー（`the name '...' is already used`）に行・列が付かなかった。
    /// 解決策: 呼び出し元から宣言の位置を受け取り、エラーに付ける。
    pub fn add_identifier(
        &mut self,
        name: &str,
        identifier: Identifier,
        location: usize,
    ) -> Result<(), Vec<CodeParseError>> {
        if self.identifier_map.contains_key(name) {
            return Err(vec![code_parse_error!(
                location,
                format!("semantic error: the name '{}' is already used", name)
            )]);
        }
        self.identifier_map.insert(name.to_string(), identifier);
        Ok(())
    }

    /// 変数を登録する。`location` は `add_identifier` と同じ
    pub fn add_variable(
        &mut self,
        name: &str,
        var: Variable,
        location: usize,
    ) -> Result<(), Vec<CodeParseError>> {
        let vi = self.variables.len();
        self.variables.push(var);
        self.variable_names.push(name.to_string());
        self.variable_locations.push(location);
        self.add_identifier(name, Identifier::Variable(VariableIndex(vi)), location)
    }
}
