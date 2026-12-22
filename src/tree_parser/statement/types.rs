//! 文の AST 型定義

use crate::base::SourceLocation;

use super::super::expression::{LocatedExpression, TypeSpec};

/// テンプレート関数の alias パラメータの種類
#[derive(Clone, Debug, PartialEq)]
pub enum AliasParamKind {
    /// `alias: func: name(arg1, arg2, ...)` — 関数パラメータ（引数名リスト付き）
    Func(Vec<String>),
    /// `alias: constexpr: name` — コンパイル時定数パラメータ
    Constexpr,
    /// `alias: static: name` — static 変数参照パラメータ（外部 static 変数への読み書きアクセス）
    Static,
}

/// テンプレート関数の alias パラメータ定義
#[derive(Clone, Debug, PartialEq)]
pub struct AliasParam {
    pub name: String,
    pub kind: AliasParamKind,
}

/// テンプレートインスタンス化時の alias 引数
#[derive(Clone, Debug, PartialEq)]
pub enum AliasArg {
    /// 関数名や変数名（識別子）
    Identifier(String),
    /// 整数リテラル
    Value(i64),
}

/// 文の AST ノード。位置は `LocatedStatement` が持つ
#[derive(Clone, Debug)]
pub enum Statement {
    VariableDeclaration(
        String,
        Box<LocatedExpression>,
        bool,
        bool,
        Option<ArraySize>,
        Option<TypeSpec>,
    ), // (name, init_expr, is_static, is_final, array_size, type_annotation)
    /// コンパイル時定数定義: `constexpr: name(expr);`
    /// スタックスロットを確保せず、コンパイル時に定数値に解決される
    ConstexprDeclaration(String, Box<LocatedExpression>), // (name, expr)
    /// 識別子エイリアス定義: `alias: name(target);`
    /// コンパイル時に名前を target に解決する
    AliasIdentifier(String, String), // (name, target)
    FunctionDeclaration(
        String,
        Vec<(String, Option<TypeSpec>)>,
        Vec<LocatedStatement>,
        Option<TypeSpec>,
    ),
    /// テンプレート関数定義: `func: name(args), alias: kind: param ... { body }`
    /// インスタンス化（AliasInstantiation）時に初めて具体的な関数が生成される。
    /// テンプレート自体はコード生成の対象にならない。
    TemplateFunctionDefinition {
        name: String,
        args: Vec<(String, Option<TypeSpec>)>,
        alias_params: Vec<AliasParam>,
        body: Vec<LocatedStatement>,
        return_type: Option<TypeSpec>,
    },
    /// テンプレートインスタンス化: `alias: new_name(template_name, arg1, ...);`
    /// semantic_analyzer の pre-pass で FunctionDeclaration に展開される。
    AliasInstantiation {
        name: String,
        template_name: String,
        alias_args: Vec<AliasArg>,
    },
    Continue,
    Break,
    Return(Option<Box<LocatedExpression>>),
    While(Box<LocatedExpression>, Vec<LocatedStatement>), // while 文
    /// for 文: (init block, cond block, step block, body block)
    /// repeat は tree_parser 段階で For に脱糖される
    For(
        Vec<LocatedStatement>,
        Vec<LocatedStatement>,
        Vec<LocatedStatement>,
        Vec<LocatedStatement>,
    ),
    Expression(Box<LocatedExpression>),
    /// 名前空間宣言: `namespace: Name { 文... }`
    /// 末尾セミコロンは不要（func: と同様の扱い）
    NamespaceDeclaration(String, Vec<LocatedStatement>),
    /// import 宣言: `import: [weak:] [export:] Namespace;`
    ImportDeclaration {
        namespace_name: String,
        is_weak: bool,
        is_export: bool,
    },
    /// 構造体定義: struct: Name (field: type, ...);
    /// フィールドの型は省略可能（省略時は Int）
    StructDeclaration(String, Vec<StructFieldDecl>),
    Invalid(usize), // See, Expression::Invalid
}

/// 変数の宣言の配列サイズ `[...]`
///
/// `PartialEq` は持たない（`LocatedExpression` が持たないため）。テストでは `matches!` で調べる。
#[derive(Clone, Debug)]
pub enum ArraySize {
    /// 整数リテラル、または `[]` で初期化子の値の数から決まったサイズ（パーサで検査済み）
    Literal(i64),
    /// コンパイル時定数式。意味解析で、宣言したスコープの constexpr と同じ規則で評価する
    Constexpr(Box<LocatedExpression>),
}

/// 構造体フィールド宣言
#[derive(Clone, Debug)]
pub struct StructFieldDecl {
    pub name: String,
    pub type_spec: Option<TypeSpec>,
    pub array_size: Option<usize>,
}

/// 位置情報付きの Statement
#[derive(Clone, Debug)]
pub struct LocatedStatement {
    pub statement: Statement,
    pub location: SourceLocation,
}
