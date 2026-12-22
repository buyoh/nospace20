// 実行可能な中間表現の型定義

use crate::base::SourceLocation;
use crate::tree_parser::{LocatedStatement, Operator1, Operator2};

/// 式の値の型
///
/// コンパイラ内部で int と void の2種類の型を管理する。
/// 明示的な型定義構文は言語仕様に存在しないが、
/// コンパイル時に不正な型使用を検出するために使用する。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueType {
    /// 整数型（i64）
    Int,
    /// 値なし型（while, else なし if, return なし関数など）
    Void,
    /// 構造体型。構造体定義のインデックスを保持。
    Struct(usize),
    /// 固定長配列型 (要素型, サイズ)
    Array(Box<ValueType>, usize),
}

impl ValueType {
    /// 2つの型をマージする（if/else の分岐統合用）
    /// 両方 Int のとき Int、それ以外は Void
    pub(crate) fn merge(self, other: ValueType) -> ValueType {
        match (self, other) {
            (ValueType::Int, ValueType::Int) => ValueType::Int,
            _ => ValueType::Void,
        }
    }
}

/// 条件式の評価モード
///
/// If/While の条件式がどのように true/false を判定するかを指定する。
/// 意味解析では常に NonZero が使用される。最適化パスが Zero/Negative に変換する。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConditionMode {
    /// cond != 0 → true（既存動作、意味解析が生成）
    NonZero,
    /// cond == 0 → true（Whitespace: JumpIfZero を直接使用）
    Zero,
    /// cond < 0 → true（Whitespace: JumpIfNegative を直接使用）
    Negative,
}

/// 最適化パスで生成される内部組み込み関数の種類
///
/// 各バリアントは必要なデータを自身に保持する。
/// 意味解析では生成されず、最適化パスでのみ生成される。
pub(crate) enum InternalBuiltinFunctionKind {
    /// 標準入力から整数を読み、変数に直接格納（TEMP_PTR 経由を排除）
    Getiv(IdentifierRef),
    /// 標準入力から文字を読み、変数に直接格納
    Getcv(IdentifierRef),
}

/// 組み込み関数の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinFunctionKind {
    /// __puti(x) - 整数を10進数で出力
    Puti,
    /// __putc(x) - 文字を出力
    Putc,
    /// __geti() - 整数を入力
    Geti,
    /// __getc() - 文字を入力
    Getc,
    /// __clog(x) - デバッグログ出力
    Clog,
    /// __assert(x) - x が非ゼロであることをアサート
    Assert,
    /// __assert_not(x) - x がゼロであることをアサート
    AssertNot,
    /// __trace(x) - 実行回数をトレース
    Trace,
    /// __alloc(size) - メモリ確保 (--std-ext alloc)
    Alloc,
    /// __free(ptr) - メモリ解放 (--std-ext alloc)
    Free,
    /// __exit() - プログラムを直ちに終了する
    Exit,
}

impl BuiltinFunctionKind {
    /// 組み込み関数名から BuiltinFunctionKind への変換
    pub fn convert_name_to_builtin(name: &str) -> Option<Self> {
        match name {
            "__puti" => Some(Self::Puti),
            "__putc" => Some(Self::Putc),
            "__geti" => Some(Self::Geti),
            "__getc" => Some(Self::Getc),
            "__clog" => Some(Self::Clog),
            "__assert" => Some(Self::Assert),
            "__assert_not" => Some(Self::AssertNot),
            "__trace" => Some(Self::Trace),
            "__alloc" => Some(Self::Alloc),
            "__free" => Some(Self::Free),
            "__exit" => Some(Self::Exit),
            _ => None,
        }
    }

    /// 組み込み関数の引数の数
    pub fn args_count(&self) -> usize {
        match self {
            Self::Puti | Self::Putc | Self::Clog | Self::Assert | Self::AssertNot | Self::Trace => {
                1
            }
            Self::Geti | Self::Getc | Self::Exit => 0,
            Self::Alloc | Self::Free => 1,
        }
    }
}

/// 解決済み識別子への参照
///
/// 変数・関数の識別子を文字列ではなく、
/// スコープ階層とローカルインデックスで管理することで、
/// 実行時の文字列検索を排除し、O(1) アクセスを実現する。
///
/// is_global フラグも保持。グローバル変数・static 変数は関数のフレームとは別の固定領域
/// （グローバル領域）に置かれるため、ローカル変数とは別の参照方法が必要。
#[derive(Debug, Clone, Copy)]
pub struct IdentifierRef {
    /// スコープの深さ（0 = 現在のスコープ、1 = 親スコープ、...）
    pub scope_depth: usize,
    /// スコープ内でのインデックス
    pub local_index: usize,
    /// グローバル領域にあるか（ルートの変数・すべての static 変数）
    /// true の場合、`local_index` はグローバル領域内のオフセット
    /// false の場合、`scope_depth` だけ外側のスコープの、実行中のフレーム上のスロットを指す
    pub is_global: bool,
}

/// 変数情報
///
/// is_static フラグを保持。static 変数は関数スコープ境界を越えてアクセス可能。
#[derive(Clone)]
pub(crate) struct Variable {
    // NOTE: ここに初期化情報は置かない
    /// スロットインデックス
    /// 変数が使用するメモリスロットの開始位置
    /// 配列の場合、開始位置のインデックス
    pub slot_index: usize,
    /// static フラグ
    /// true の場合、親の関数スコープからもアクセス可能
    /// グローバル変数は暗黙的に is_static = true
    pub is_static: bool,
    /// 配列サイズ。None なら通常変数（1スロット）、Some(n) なら n スロットの配列。
    pub array_size: Option<usize>,
    /// final フラグ。true の場合、初期値設定後は再代入不可。
    pub is_final: bool,
    /// 変数の型
    pub value_type: ValueType,
    /// 関数スコープ・ブロックスコープの static 変数なら、グローバル領域のオフセット
    /// （`slot_index` にも同じ値が入る。スコープのスロットは消費しない）。
    /// ルートの変数は None（ルートのスロット番号がそのままグローバル領域のオフセット）
    pub global_slot: Option<usize>,
}

/// 構造体のフィールド情報
#[derive(Clone)]
pub struct StructField {
    pub name: String,
    pub value_type: ValueType,
    pub offset: usize,
    pub size: usize,
}

/// 構造体定義
#[derive(Clone)]
pub struct StructDefinition {
    pub name: String,
    pub fields: Vec<StructField>,
    pub total_size: usize,
}

/// 位置情報付きの実行可能な式
pub(crate) struct LocatedExecExpression {
    pub expression: ExecExpression,
    pub location: SourceLocation,
}

/// 実行可能な式を表す。
///
/// `Expression` (構文解析結果) との違い:
/// - `Invalid` バリアントを持たない (パース成功後のみ生成される)
/// - スコープ解決済みの識別子情報を保持する
///   変数は IdentifierRef を使用することで、実行時の文字列検索を排除し、O(1) アクセスを実現。
///   関数も IdentifierRef を使用し、スコープ解決を行う。
pub(crate) enum ExecExpression {
    Operation1(Operator1, Box<LocatedExecExpression>),
    Operation2(
        Operator2,
        Box<LocatedExecExpression>,
        Box<LocatedExecExpression>,
    ),
    /// if 式: (条件モード, 条件式, then ブロック, else ブロック)
    /// 意味解析では ConditionMode::NonZero で生成。最適化パスが Zero/Negative に変換可能。
    If(ConditionMode, Box<LocatedExecExpression>, Block, Block),
    Block(Block), // ブロックスコープ式
    /// 組み込み関数呼び出し
    /// 組み込み関数は BuiltinFunctionKind enum で識別
    BuiltinFunction(BuiltinFunctionKind, Vec<Box<LocatedExecExpression>>),
    /// ユーザー定義関数呼び出し
    /// スコープ解決済みの関数参照を保持
    UserFunction(IdentifierRef, Vec<Box<LocatedExecExpression>>),
    Factor(i64),
    /// 変数参照
    Variable(IdentifierRef, ValueType),
    /// 配列アクセス: (変数参照, インデックス式, 配列サイズ)
    /// 配列サイズは境界チェックに使用
    ArrayAccess(IdentifierRef, Box<LocatedExecExpression>, usize),
    /// 型注釈 (検証済み)
    TypeAssertion(Box<LocatedExecExpression>, ValueType),
    /// void キャスト
    VoidCast(Box<LocatedExecExpression>),
    /// 構造体フィールドアクセス
    StructFieldAccess(Box<LocatedExecExpression>, usize, Option<usize>, ValueType),
    /// 構造体フィールド配列アクセス
    StructFieldArrayAccess(
        Box<LocatedExecExpression>,
        usize,
        Box<LocatedExecExpression>,
        usize,
    ),
    /// 最適化パスで生成される内部組み込み関数
    /// 意味解析では生成されず、最適化パスでのみ生成される。
    InternalBuiltinFunction(InternalBuiltinFunctionKind),
}

/// 実行可能な文を表す。
///
/// `Statement` (構文解析結果) との違い:
/// - `Invalid` バリアントを持たない
/// - 宣言文 (VariableDeclaration, FunctionDeclaration) を持たない
///   (宣言は `Scope` 構造に変換される)
pub(crate) enum ExecStatement {
    Return(Option<Box<LocatedExecExpression>>),
    Break,
    Continue,
    Expression(Box<LocatedExecExpression>),
    /// while 文: (条件モード, 条件式, ループ本体)
    /// 意味解析では ConditionMode::NonZero で生成。最適化パスが Zero/Negative に変換可能。
    While(ConditionMode, Box<LocatedExecExpression>, Block),
    /// for 文: (初期化ブロック, 条件モード, 条件ブロック, ステップブロック, 本体ブロック)
    /// repeat は tree_parser で For に脱糖される。
    /// continue は step ブロックへジャンプし、その後条件を再評価する。
    For(Block, ConditionMode, Block, Block, Block),
}

/// 位置情報を持つ実行可能な文
///
/// 意味解析フェーズで `LocatedStatement` の位置情報を引き継ぎ、
/// コンパイルエラー時に文レベルの位置情報を報告できるようにする。
pub(crate) struct LocatedExecStatement {
    pub statement: ExecStatement,
    pub location: SourceLocation,
}

/// ブロック（文の列とスコープ情報）
pub(crate) struct Block {
    pub scope: super::Scope,
    pub statements: Vec<LocatedExecStatement>,
    /// ソースの最後の文が宣言（変数・関数・struct・constexpr・alias・import・テンプレート。
    /// namespace は本体の最後の文で判定）か。
    /// true ならブロックの型は void（宣言の初期化の文が最後にあっても、それはブロックの値ではない）
    pub ends_with_declaration: bool,
}

impl Block {
    /// 意味解析した文の列から、元の AST の文の列 `ast_statements` に沿ってブロックを作る
    pub(super) fn from_ast(
        scope: super::Scope,
        statements: Vec<LocatedExecStatement>,
        ast_statements: &[LocatedStatement],
    ) -> Self {
        Self {
            scope,
            statements,
            ends_with_declaration: super::statement::ends_with_declaration(ast_statements),
        }
    }
}

impl LocatedExecExpression {
    /// 2 つのオペランドの評価順を入れ替えても結果が変わらないことが、式の形から自明かを返す
    ///
    /// 一方が定数、または両方が変数参照の場合だけ true（副作用の順序が観測されない）。
    /// 保守的な判定で、false は「入れ替えると結果が変わる」ことを意味しない
    /// （`a[i] > a[j]` のように副作用の無い式も false になる）。
    pub(crate) fn can_swap_evaluation_order(&self, other: &LocatedExecExpression) -> bool {
        let is_factor =
            |e: &LocatedExecExpression| matches!(e.expression, ExecExpression::Factor(_));
        let is_variable =
            |e: &LocatedExecExpression| matches!(e.expression, ExecExpression::Variable(..));
        is_factor(self) || is_factor(other) || (is_variable(self) && is_variable(other))
    }

    /// 式の型を推論する
    ///
    /// `func_return_types` は全グローバル関数の戻り値型のスライス（インデックスが関数グローバルID）。
    pub(crate) fn infer_type(&self, func_return_types: &[ValueType]) -> ValueType {
        self.expression.infer_type(func_return_types)
    }
}

impl ExecExpression {
    /// 式の型を推論する
    ///
    /// `func_return_types` は全グローバル関数の戻り値型のスライス（インデックスが関数グローバルID）。
    pub(crate) fn infer_type(&self, func_return_types: &[ValueType]) -> ValueType {
        match self {
            ExecExpression::Factor(_) => ValueType::Int,
            ExecExpression::Variable(_, value_type) => value_type.clone(),
            ExecExpression::ArrayAccess(_, _, _) => ValueType::Int,
            ExecExpression::Operation1(_, _) => ValueType::Int,
            ExecExpression::Operation2(Operator2::Assign, _, rhs) => {
                // 代入式の型は右辺の型（型チェック済みなら常に Int）
                rhs.expression.infer_type(func_return_types)
            }
            ExecExpression::Operation2(_, _, _) => ValueType::Int,
            ExecExpression::If(_, _, then_block, else_block) => {
                // 両ブロックが Int のときのみ Int、それ以外は Void
                infer_block_type(then_block, func_return_types)
                    .merge(infer_block_type(else_block, func_return_types))
            }
            ExecExpression::Block(block) => infer_block_type(block, func_return_types),
            ExecExpression::BuiltinFunction(kind, _) => match kind {
                BuiltinFunctionKind::Trace | BuiltinFunctionKind::Exit => ValueType::Void,
                _ => ValueType::Int, // puti, putc, geti, getc, clog, assert, assert_not, alloc, free
            },
            ExecExpression::UserFunction(id_ref, _) => {
                // id_ref.local_index はグローバル関数インデックス
                func_return_types
                    .get(id_ref.local_index)
                    .cloned()
                    .unwrap_or(ValueType::Void)
            }
            ExecExpression::InternalBuiltinFunction(kind) => match kind {
                InternalBuiltinFunctionKind::Getiv(_) => ValueType::Int,
                InternalBuiltinFunctionKind::Getcv(_) => ValueType::Int,
            },
            ExecExpression::TypeAssertion(_, vt) => vt.clone(),
            ExecExpression::VoidCast(_) => ValueType::Void,
            ExecExpression::StructFieldAccess(_, _, _, field_type) => match field_type {
                ValueType::Struct(_) => field_type.clone(),
                _ => ValueType::Int,
            },
            ExecExpression::StructFieldArrayAccess(_, _, _, _) => ValueType::Int,
        }
    }
}

/// ブロックの型を推論する（最後の式文の型。ソースの最後の文が宣言なら void）
pub(crate) fn infer_block_type(block: &Block, func_return_types: &[ValueType]) -> ValueType {
    // 宣言の初期化は式文として出力されるので、最後の文だけでは宣言と式文を区別できない
    if block.ends_with_declaration {
        return ValueType::Void;
    }
    match block.statements.last() {
        Some(located_stmt) => match &located_stmt.statement {
            ExecStatement::Expression(located_expr) => {
                located_expr.expression.infer_type(func_return_types)
            }
            _ => ValueType::Void, // 空ブロック、または最後が return/break/continue
        },
        None => ValueType::Void,
    }
}
