//! スコープ管理とシンボル解決

use std::collections::BTreeMap;

use crate::{base::CodeParseError, code_parse_error};

use super::exec_context::{ExecContext, ExecUnit};
use super::types::{
    Block, BuiltinFunctionKind, IdentifierRef, StructDefinition, ValueType, Variable,
};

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

/// 値の位置（式・代入の左辺・添字）に書いた名前の解決結果
pub(super) enum ValueBinding {
    Variable(ResolvedVariable),
    /// constexpr の値（式の中では定数に置き換える）
    Constexpr(i64),
}

/// 解決した変数
pub(super) struct ResolvedVariable {
    pub id_ref: IdentifierRef,
    pub value_type: ValueType,
    pub is_final: bool,
    /// 配列のサイズ（要素数。配列でなければ None）
    pub array_size: Option<usize>,
}

/// 呼び出しの位置（`f(...)`）に書いた名前の解決結果
pub(super) enum CallBinding {
    Builtin(BuiltinFunctionKind),
    Function {
        id_ref: IdentifierRef,
        arg_count: usize,
    },
}

/// 名前の解決のエラー
#[derive(Debug, PartialEq, Eq)]
pub(super) enum NameError {
    /// alias の定義が巡回している
    CircularAlias,
    /// 参照できない変数（関数の境界の外・static の初期化子の外の非 static 変数）を見つけた
    InaccessibleVariable {
        message: String,
        /// alias を経由して見つけたか（alias が指す実体を、名前を書いた位置から参照できない）
        via_alias: bool,
    },
    /// 値の位置の名前が関数に解決された。`alias_target` は alias を経由した場合の参照先の名前
    FunctionAsValue { alias_target: Option<String> },
    /// 呼び出しの位置の名前が変数・constexpr に解決された。`alias_target` は `FunctionAsValue` と同じ
    NotAFunction { alias_target: Option<String> },
}

impl NameError {
    /// エラーメッセージを組み立てる。`written_name` はソースに書かれた名前（alias 解決前）
    pub fn message(&self, written_name: &str) -> String {
        // alias を経由した場合は、参照先の名前も出す
        let subject = |alias_target: &Option<String>| match alias_target {
            Some(target) => format!("'{}' (alias of '{}')", written_name, target),
            None => format!("'{}'", written_name),
        };
        match self {
            NameError::CircularAlias => format!(
                "circular alias reference detected: '{}' is part of a cyclic definition",
                written_name
            ),
            NameError::InaccessibleVariable { message, via_alias } => {
                if *via_alias {
                    format!("{} (referenced through alias '{}')", message, written_name)
                } else {
                    message.clone()
                }
            }
            NameError::FunctionAsValue { alias_target } => format!(
                "semantic error: {} is a function and cannot be used as a value",
                subject(alias_target)
            ),
            NameError::NotAFunction { alias_target } => {
                format!(
                    "semantic error: {} is not a function",
                    subject(alias_target)
                )
            }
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
                ends_with_declaration: false,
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
    /// スコープを開始したときの名前空間（絶対。例: 名前空間 `N` の中の関数の本体なら `["N"]`）。
    /// alias・constexpr・変数の登録名は、ここからの相対の名前空間のプレフィックスを持つ
    pub base_namespace: Vec<String>,
}

/// 関数境界を考慮した変数探索で見つかった変数
struct FoundVariable<'a> {
    /// 現在のスコープからの段数
    depth: usize,
    /// 見つけたスコープ内のスロットインデックス
    local_index: usize,
    var: &'a Variable,
}

/// 変数探索の結果
enum VariableLookup<'a> {
    Found(FoundVariable<'a>),
    NotFound,
    /// 参照できない変数を見つけた（関数の境界の外の非 static 変数、または static 変数の初期化子から
    /// 外の非 static 変数を参照した）。値はエラーメッセージ
    Forbidden(String),
}

/// スコープの 1 段・1 つの候補名で見つかった、alias 以外の宣言
enum Declaration<'a> {
    Constexpr(i64),
    Variable(FoundVariable<'a>),
    Function(&'a FunctionIndex),
}

/// スコープの 1 段・1 つの候補名で見つかった宣言
enum ScopeHit<'a> {
    /// alias。値は参照先の名前
    Alias(&'a str),
    Declaration(Declaration<'a>),
}

/// 探索で最初に見つかった宣言と、見つけた場所
struct FoundHit<'a> {
    /// 見つけたスコープ（`scope_stack` のインデックス）
    scope_index: usize,
    /// 見つけた登録名（名前の候補のうち一致したもの）
    registered_name: String,
    hit: ScopeHit<'a>,
}

/// alias をたどり終えた名前の探索の結果
struct NameLookup<'a> {
    /// alias を解決した後の名前（alias を経由していなければ書いた名前）
    name: String,
    /// alias を経由したか
    via_alias: bool,
    /// 見つかった宣言（無ければ None）
    declaration: Option<Declaration<'a>>,
}

impl NameLookup<'_> {
    /// alias を経由した場合の参照先の名前（エラーメッセージ用）
    fn alias_target(&self) -> Option<String> {
        self.via_alias.then(|| self.name.clone())
    }
}

/// 名前を書いた位置の種類
///
/// 引く表は位置によらない。見つかった宣言が位置に合うかの判定と、組み込み関数の判定に使う。
#[derive(Clone, Copy, PartialEq, Eq)]
enum NameUse {
    /// 値の位置（式・代入の左辺・添字）
    Value,
    /// 呼び出しの位置（`f(...)`）
    Call,
}

/// 名前の探索を始める位置
struct LookupOrigin {
    /// 探索を始めるスコープ（`scope_stack` のインデックス。最内は `len - 1`）
    scope_index: usize,
    /// 名前の候補を作る名前空間（絶対。例: `["A"]`）
    namespace_path: Vec<String>,
}

/// 名前空間 `namespace_path` の中に書いた名前の候補を、探す順に並べる
///
/// 現在の名前空間 → 外側の名前空間 → 名前空間の外（`["A", "B"]` の中の `x` なら `A$B$x` → `A$x` → `x`）。
/// 修飾名（`N$x`）も同じ規則で候補を作る。
pub(super) fn namespace_candidate_names(namespace_path: &[String], name: &str) -> Vec<String> {
    // プレフィックスを段階的に減らしながら候補を生成
    (0..=namespace_path.len())
        .rev()
        .map(|i| {
            if i == 0 {
                name.to_string()
            } else {
                format!("{}${}", namespace_path[..i].join("$"), name)
            }
        })
        .collect()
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

    /// 名前空間 `namespace_path` の中で import した名前の完全修飾名を返す
    fn resolve_imported_name(&self, namespace_path: &[String], name: &str) -> Option<String> {
        if name.contains('$') {
            return None;
        }
        self.import_table
            .get(namespace_path.join("$").as_str())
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
            // スコープは、積む時点のリゾルバの名前空間の中で始まる
            base_namespace: self.namespace_prefix.clone(),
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

    /// 名前空間の候補（`namespace_candidate_names` の順）と、import した完全修飾名（あれば）を、探す順に並べる
    fn candidate_names_with_import(&self, namespace_path: &[String], name: &str) -> Vec<String> {
        let mut names = namespace_candidate_names(namespace_path, name);
        if let Some(imported) = self.resolve_imported_name(namespace_path, name) {
            names.push(imported);
        }
        names
    }

    /// 名前を書いた位置（最内のスコープ・現在の名前空間）
    fn use_origin(&self) -> LookupOrigin {
        LookupOrigin {
            scope_index: self.scope_stack.len().saturating_sub(1),
            namespace_path: self.namespace_prefix.clone(),
        }
    }

    /// `scope_stack` のインデックス `scope_index` の段が、名前を書いた位置から見て関数の境界の外かどうか
    ///
    /// バグ: 関数スコープの段だけを境界とみなしていたため、関数とその外側の関数の間にあるブロックスコープの
    /// 非 static 変数を、内側の関数から参照できてしまっていた。
    /// 解決策: 最も内側の関数スコープより外側の段は、スコープ種別によらず境界の外とする。
    fn is_outside_function_boundary(&self, scope_index: usize) -> bool {
        self.scope_stack
            .iter()
            .rposition(|scope_info| scope_info.is_function_scope)
            .is_some_and(|innermost_function_index| scope_index < innermost_function_index)
    }

    /// 1 つのスコープ（`scope_stack[scope_index]`）に、名前 `name`（完全一致）の参照できる変数があるかを調べる
    fn check_variable_in_scope(&self, scope_index: usize, name: &str) -> VariableLookup<'a> {
        let scope_info = &self.scope_stack[scope_index];
        let (Some(&local_index), Some(&var_idx)) = (
            scope_info.var_indices.get(name),
            scope_info.var_name_to_var_index.get(name),
        ) else {
            return VariableLookup::NotFound;
        };
        let var = &scope_info.variables[var_idx];
        let crossed_function_boundary = self.is_outside_function_boundary(scope_index);

        // バグ: static 変数の初期化子は __main の前に実行されるのに、初期化子の外のローカル変数
        // （引数・関数やブロックの非 static 変数）を参照でき、未定義の値を読んでいた。
        // 解決策: 初期化子の外（スタック上の位置が unit_base より下）の非 static 変数を見つけたらエラーにする。
        // 同じ関数の中の同名の変数を飛ばして外側の変数へ黙って解決しないよう、探索を打ち切る。
        // 最も内側の関数の境界より外の非 static 変数は、下の関数の境界のエラーで報告する
        // （初期化子の内側の関数から外を見た場合に、関数の境界のメッセージを出すため）。
        if self.exec.unit == ExecUnit::StaticInitializer
            && scope_index < self.exec.unit_base
            && !var.is_static
            && !crossed_function_boundary
        {
            return VariableLookup::Forbidden(format!(
                "semantic error: initializer of a static variable cannot reference non-static variable '{}'",
                name
            ));
        }

        // バグ: 関数の境界の外の非 static 変数を読み飛ばして探索を続けていたため、外側の関数・ブロックの変数を
        // 意図して書いた名前が、さらに外側の同名の static 変数・グローバル変数へ黙って解決されていた
        // （`let: x(0); func: outer() { let: x(1); func: inner() { return: x; } }` の `x` が 0）。
        // 解決策: 名前の解決の「内側から探し、最初に見つかった宣言を指す」原則に揃え、static の初期化子と同じく
        // エラーで探索を打ち切る。
        // static 変数（ルートの変数・関数やブロックの static）はグローバル領域にあるので、境界の外からも参照できる
        // （以前はブロックの static の所有者を決められず、内側の関数からの参照をエラーにしていた）
        if crossed_function_boundary && !var.is_static {
            return VariableLookup::Forbidden(format!(
                "semantic error: cannot reference non-static variable '{}' declared outside the function",
                name
            ));
        }

        VariableLookup::Found(FoundVariable {
            depth: self.scope_stack.len() - 1 - scope_index,
            local_index,
            var,
        })
    }

    /// 1 つのスコープ（`scope_stack[scope_index]`）で、名前 `name`（完全一致）の宣言を種類によらず引く
    ///
    /// 同じスコープの中では、同じ登録名の alias・constexpr・変数・関数は 1 つまで（重複は宣言の時点でエラー）
    /// なので、引く種類の順序は結果に影響しない。
    fn lookup_in_scope(
        &self,
        scope_index: usize,
        name: &str,
    ) -> Result<Option<ScopeHit<'a>>, NameError> {
        let scope_info = &self.scope_stack[scope_index];
        if let Some(target) = scope_info.alias_map.get(name) {
            return Ok(Some(ScopeHit::Alias(target.as_str())));
        }
        if let Some(&value) = scope_info.constexpr_table.get(name) {
            return Ok(Some(ScopeHit::Declaration(Declaration::Constexpr(value))));
        }
        match self.check_variable_in_scope(scope_index, name) {
            VariableLookup::Found(found) => {
                return Ok(Some(ScopeHit::Declaration(Declaration::Variable(found))))
            }
            VariableLookup::Forbidden(message) => {
                return Err(NameError::InaccessibleVariable {
                    message,
                    via_alias: false,
                })
            }
            VariableLookup::NotFound => {}
        }
        if let Some(Identifier::Function(function)) = scope_info.func_map.get(name) {
            return Ok(Some(ScopeHit::Declaration(Declaration::Function(function))));
        }
        Ok(None)
    }

    /// `origin` からスコープを外側へ順に見て、最初に見つかった宣言を返す
    ///
    /// スコープを内側から順に見て、各スコープで名前の候補（現在の名前空間 → 外側の名前空間 → 名前空間の外 →
    /// import）を順に試す。
    ///
    /// バグ: 以前は名前の候補（`N$s` → `s`）ごとにスコープスタック全体を探していたため、外側のスコープにある
    /// 名前空間の識別子 `N$s` が、内側のスコープのローカルな `s` より先に見つかっていた。
    /// 解決策: スコープを内側から順に見て、各スコープの中で候補を試す（内側のスコープが常に優先される）。
    fn find_first_hit(
        &self,
        origin: &LookupOrigin,
        name: &str,
    ) -> Result<Option<FoundHit<'a>>, NameError> {
        if self.scope_stack.is_empty() {
            return Ok(None);
        }
        let candidates = self.candidate_names_with_import(&origin.namespace_path, name);
        for scope_index in (0..=origin.scope_index).rev() {
            if let Some(found) = self.find_hit_in_scope(scope_index, &candidates)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// 1 つのスコープ（`scope_stack[scope_index]`）で名前の候補を順に試し、最初に見つかった宣言を返す
    fn find_hit_in_scope(
        &self,
        scope_index: usize,
        candidates: &[String],
    ) -> Result<Option<FoundHit<'a>>, NameError> {
        for candidate in candidates {
            if let Some(hit) = self.lookup_in_scope(scope_index, candidate)? {
                return Ok(Some(FoundHit {
                    scope_index,
                    registered_name: candidate.clone(),
                    hit,
                }));
            }
        }
        Ok(None)
    }

    /// スコープ `scope_index` に登録名 `registered_name` で宣言された alias の、参照先を探し始める位置
    ///
    /// alias は、宣言したスコープの表に「このスコープ・この名前空間から見た参照先の実体」を足す機能なので、
    /// 参照先は alias を宣言したスコープ（同じスコープの宣言も参照先になれる）と名前空間から探す。
    /// 名前空間は、スコープを開始したときの名前空間に、登録名の名前空間の部分（`A$v` の `A`）を足したもの。
    fn alias_target_origin(&self, scope_index: usize, registered_name: &str) -> LookupOrigin {
        let mut namespace_path = self.scope_stack[scope_index].base_namespace.clone();
        if let Some((namespace, _)) = registered_name.rsplit_once('$') {
            namespace_path.extend(namespace.split('$').map(str::to_string));
        }
        LookupOrigin {
            scope_index,
            namespace_path,
        }
    }

    /// 名前を、種類（alias・constexpr・変数・関数）によらずスコープ優先で探し、alias をたどり終えた結果を返す
    ///
    /// バグ: 名前の解決を種類ごと（alias → constexpr → 変数）に全スコープで行っていたため、外側の constexpr・alias が
    /// 内側の変数より先に見つかっていた（`constexpr: c(5); func: f() { let: c(9); return: c; }` の `c` が 5）。
    /// 変数の宣言をエラーにして防いでいた（`variable '...' conflicts with constexpr '...'`）。
    /// また、alias のチェーンの 2 段目以降を名前空間の候補なしで引いていたため、名前空間の中の alias のチェーン
    /// （`namespace: N { let: x(3); alias: b(x); alias: a(b); }` の `a`）が `undefined variable` になり、
    /// import した名前が alias のときはスコープを探す前に名前を置き換えていたため、内側のローカル変数より
    /// import した alias が優先されていた。
    /// 解決策: スコープを内側から順に、各スコープで種類によらず探す。alias が見つかったら、参照先の名前で
    /// 同じ探索（名前空間の候補・import を含む）をやり直す。
    ///
    /// バグ: alias の参照先を、名前を書いた位置（最内のスコープ・現在の名前空間）から探していたため、書いた位置で
    /// 参照先と同名の宣言があるとそちらに解決されていた（`let: x(1); alias: y(x); func: f() { { let: x(2); y } }`
    /// の `y` が 2）。名前空間の alias は、import した側の名前空間で参照先を探していた。
    /// 解決策: alias を見つけたスコープ・名前空間を起点に参照先を探す（`alias_target_origin`）。alias が指す実体は
    /// 宣言した位置で 1 つに決まる。参照できるか（関数の境界・static の初期化子）は、名前を書いた位置から判定する
    /// （`check_variable_in_scope`）。
    ///
    /// バグ: 呼び出しの位置で、組み込み関数と同名の参照できない変数（関数の境界の外・static の初期化子の外の
    /// 非 static 変数）を見つけると、組み込み関数の判定より先にエラーにしていた
    /// （`func: outer() { let: __puti(3); func: inner() { __puti(7); } }` が `cannot reference ...`）。
    /// 同じ関数の中の同名の変数は組み込み関数を隠さないので、挙動が揃っていなかった。
    /// 解決策: 呼び出しの位置で、alias をたどり終えた名前が組み込み関数の名前なら、参照できない変数は
    /// 「見つかった変数」と同じく無視する（呼び出し側が組み込み関数に解決する）。
    fn lookup_name(
        &self,
        use_origin: LookupOrigin,
        name: &str,
        name_use: NameUse,
    ) -> Result<NameLookup<'a>, NameError> {
        use std::collections::BTreeSet;
        // たどった alias（宣言したスコープと登録名。巡回の検出用）
        let mut visited: BTreeSet<(usize, String)> = BTreeSet::new();
        let mut current = name.to_string();
        // 探索を始める位置。最初は名前を書いた位置、alias の参照先は alias を宣言した位置
        let mut origin = use_origin;
        loop {
            let found = match self.find_first_hit(&origin, &current) {
                Ok(found) => found,
                // 組み込み関数の呼び出しは、同名の変数に隠されない（参照できない変数にも隠されない）
                Err(NameError::InaccessibleVariable { .. })
                    if name_use == NameUse::Call
                        && BuiltinFunctionKind::convert_name_to_builtin(&current).is_some() =>
                {
                    None
                }
                // alias が指す実体を、名前を書いた位置から参照できない
                Err(NameError::InaccessibleVariable { message, .. }) => {
                    return Err(NameError::InaccessibleVariable {
                        message,
                        via_alias: !visited.is_empty(),
                    })
                }
                Err(other) => return Err(other),
            };
            match found {
                Some(FoundHit {
                    scope_index,
                    registered_name,
                    hit: ScopeHit::Alias(target),
                }) => {
                    origin = self.alias_target_origin(scope_index, &registered_name);
                    if !visited.insert((scope_index, registered_name)) {
                        return Err(NameError::CircularAlias);
                    }
                    current = target.to_string();
                }
                Some(FoundHit {
                    hit: ScopeHit::Declaration(declaration),
                    ..
                }) => {
                    return Ok(NameLookup {
                        name: current,
                        via_alias: !visited.is_empty(),
                        declaration: Some(declaration),
                    })
                }
                None => {
                    return Ok(NameLookup {
                        name: current,
                        via_alias: !visited.is_empty(),
                        declaration: None,
                    })
                }
            }
        }
    }

    /// 値の位置（式・代入の左辺・添字）の名前を解決する。見つからなければ `Ok(None)`
    ///
    /// 組み込み関数は値として見ない（同名の宣言が無ければ見つからない）。
    /// 巡回 alias・参照できない変数・関数（値として使えない）は `Err`。
    pub fn resolve_value(&self, name: &str) -> Result<Option<ValueBinding>, NameError> {
        self.resolve_value_from(self.use_origin(), name)
    }

    /// このリゾルバの位置の内側にある名前空間 `nested_namespace`（現在の名前空間からの相対）に書いた、
    /// 値の位置の名前を解決する。規則は `resolve_value` と同じ
    ///
    /// これから解析するスコープ（まだスコープスタックに積んでいない）の名前空間の中の名前を、外側のスコープ
    /// から引くのに使う（constexpr の評価）。
    pub fn resolve_value_in_nested_namespace(
        &self,
        nested_namespace: &[String],
        name: &str,
    ) -> Result<Option<ValueBinding>, NameError> {
        let mut origin = self.use_origin();
        origin
            .namespace_path
            .extend(nested_namespace.iter().cloned());
        self.resolve_value_from(origin, name)
    }

    fn resolve_value_from(
        &self,
        use_origin: LookupOrigin,
        name: &str,
    ) -> Result<Option<ValueBinding>, NameError> {
        let lookup = self.lookup_name(use_origin, name, NameUse::Value)?;
        match &lookup.declaration {
            None => Ok(None),
            Some(Declaration::Constexpr(value)) => Ok(Some(ValueBinding::Constexpr(*value))),
            Some(Declaration::Variable(found)) => Ok(Some(ValueBinding::Variable(
                self.make_resolved_variable(found),
            ))),
            Some(Declaration::Function(_)) => Err(NameError::FunctionAsValue {
                alias_target: lookup.alias_target(),
            }),
        }
    }

    /// 呼び出しの位置（`f(...)`）の名前を解決する。見つからなければ `Ok(None)`
    ///
    /// 組み込み関数は、alias をたどり終えた名前で判定する。同名の変数・constexpr・関数には隠されない
    /// （参照できない変数にも隠されない）。組み込み関数と同名の alias は alias が優先される。
    /// 巡回 alias・参照できない変数・変数や constexpr（呼び出せない）は `Err`。
    pub fn resolve_call(&self, name: &str) -> Result<Option<CallBinding>, NameError> {
        let lookup = self.lookup_name(self.use_origin(), name, NameUse::Call)?;
        if let Some(kind) = BuiltinFunctionKind::convert_name_to_builtin(&lookup.name) {
            return Ok(Some(CallBinding::Builtin(kind)));
        }
        match &lookup.declaration {
            None => Ok(None),
            // 全関数はルートスコープにフラット化されているため、常に is_global=true、scope_depth=0 を返す。
            // local_index はグローバル関数リストのインデックス
            Some(Declaration::Function(function)) => Ok(Some(CallBinding::Function {
                id_ref: IdentifierRef {
                    scope_depth: 0,
                    local_index: function.0,
                    is_global: true,
                },
                arg_count: function.1,
            })),
            Some(Declaration::Constexpr(_)) | Some(Declaration::Variable(_)) => {
                Err(NameError::NotAFunction {
                    alias_target: lookup.alias_target(),
                })
            }
        }
    }

    /// 現在のスコープで宣言した変数（`let: name`・関数の引数）自身を解決する。`Err` はエラーメッセージ
    ///
    /// 宣言した変数は必ず現在のスコープ（最内の段）にあるので、最内の段だけを、名前を書いたときと同じ
    /// 候補の順で引く。alias はたどらない（宣言した変数は alias の参照先ではない）。
    /// 同じスコープの同名の alias・constexpr・関数は重複の検査（`name_conflict`）が先に報告するので、
    /// 通常は宣言した変数自身が見つかる。
    ///
    /// NOTE: 関数の本体の中の名前空間では、登録名（スコープからの相対。`A$c`）と候補の名前（絶対の
    /// プレフィックスから作る）がずれるため、宣言した変数より先に別の宣言が見つかる、または宣言した変数が
    /// 見つからないことがある（`namespace: A { func: f() { namespace: A { constexpr: c(1); } let: c(2); } }` の
    /// `c` は constexpr `A$c` に当たる）。登録名が違うので重複の検査では捕まらない。変数を名前で参照できない
    /// ので、ここでエラーにする（外側のスコープの同名の変数には解決しない）。
    /// 登録名が揃えば解消する既知の問題（docs-ai の namespace-scope-relative-names）。
    pub fn resolve_declared_variable(&self, name: &str) -> Result<ResolvedVariable, String> {
        let conflict = |kind: &str| {
            format!(
                "semantic error: variable '{}' conflicts with {} '{}'",
                name, kind, name
            )
        };
        let undefined = || format!("undefined variable: {}", name);
        let Some(innermost_index) = self.scope_stack.len().checked_sub(1) else {
            return Err(undefined());
        };
        let candidates = namespace_candidate_names(&self.namespace_prefix, name);
        let found = self
            .find_hit_in_scope(innermost_index, &candidates)
            .map_err(|error| error.message(name))?;
        match found.map(|found| found.hit) {
            Some(ScopeHit::Declaration(Declaration::Variable(found))) => {
                Ok(self.make_resolved_variable(&found))
            }
            Some(ScopeHit::Alias(_)) => Err(conflict("alias")),
            Some(ScopeHit::Declaration(Declaration::Constexpr(_))) => Err(conflict("constexpr")),
            Some(ScopeHit::Declaration(Declaration::Function(_))) => Err(conflict("function")),
            None => Err(undefined()),
        }
    }

    /// 探索結果から、変数の解決結果を組み立てる
    fn make_resolved_variable(&self, found: &FoundVariable) -> ResolvedVariable {
        ResolvedVariable {
            id_ref: self.make_variable_ref(found),
            value_type: found.var.value_type.clone(),
            is_final: found.var.is_final,
            array_size: found.var.array_size,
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
