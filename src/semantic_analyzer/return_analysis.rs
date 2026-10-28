//! # Return 解析モジュール
//!
//! 関数本体の return 文の存在チェックと、すべての制御パスでの return 保証チェックを担当する。
//!
//! これらの関数は副作用のない純粋関数であり、AST 型にのみ依存する。

use crate::tree_parser::{Expression, LocatedStatement, Statement};

/// 関数本体に return: 文が存在するか再帰的にチェックする
///
/// 文と式のすべての部分を走査するが、ネストした関数宣言・テンプレート関数の定義の本体（別の関数）と
/// static 変数の初期化子（中の return は意味解析でエラーにする）は除外する。
///
/// バグ: 以前は文の直下の if 式・ブロック式と while・for の本体しか走査せず、変数の初期化子・式の中
/// （演算・関数呼び出しの引数・添字など）・while の条件・関数の中の名前空間の `return: 値;` を見落として、
/// int を返す関数を void と推論していた。
/// 解決策: `Statement` / `Expression` のすべての腕を列挙して部分を再帰的に走査する（`_ =>` で読み飛ばさない）。
pub(super) fn has_return_statement(statements: &[LocatedStatement]) -> bool {
    statements
        .iter()
        .any(|stat| statement_contains_return(&stat.statement))
}

/// 文の中に return: 文（値あり）が含まれるかチェックする
fn statement_contains_return(statement: &Statement) -> bool {
    match statement {
        Statement::Return(Some(_)) => true,
        Statement::Return(None) => false, // void return は int 返却とみなさない
        Statement::Expression(expr) => expr_contains_return(&expr.expression),
        Statement::VariableDeclaration(_, init, is_static, _, _, _) => {
            // static 変数の初期化子は __main の前に実行される別の実行単位で、中の return はエラーにする。
            // 戻り値の型の推論で数えると、先に mixed return types などの別のエラーが出て本来のエラーが隠れる
            !*is_static && expr_contains_return(&init.expression)
        }
        Statement::While(cond, body) => {
            expr_contains_return(&cond.expression) || has_return_statement(body)
        }
        Statement::For(init, cond, step, body) => [init, cond, step, body]
            .iter()
            .any(|block| has_return_statement(block)),
        // 名前空間はスコープを作らず、本体は関数の文として実行される
        Statement::NamespaceDeclaration(_, body) => has_return_statement(body),
        // ネストした関数宣言・テンプレート関数の定義は別の関数の return なので除外
        Statement::FunctionDeclaration(_, _, _, _)
        | Statement::TemplateFunctionDefinition { .. } => false,
        // constexpr は定数式だけ（return を含むとそちらでエラーになる）
        Statement::ConstexprDeclaration(_, _)
        | Statement::AliasIdentifier(_, _)
        | Statement::AliasInstantiation { .. }
        | Statement::ImportDeclaration { .. }
        | Statement::StructDeclaration(_, _)
        | Statement::Continue
        | Statement::Break
        | Statement::Invalid(_) => false,
    }
}

/// 式の中に return: 文が含まれるかチェックする（部分式・式の中のブロックを再帰的にチェック）
fn expr_contains_return(expr: &Expression) -> bool {
    match expr {
        Expression::If(cond, then_stmts, else_stmts) => {
            expr_contains_return(&cond.expression)
                || has_return_statement(then_stmts)
                || has_return_statement(else_stmts)
        }
        Expression::Block(stmts) => has_return_statement(stmts),
        Expression::Operation1(_, x) => expr_contains_return(&x.expression),
        Expression::Operation2(_, l, r) => {
            expr_contains_return(&l.expression) || expr_contains_return(&r.expression)
        }
        Expression::Function(_, args) | Expression::ArrayInitializer(args) => {
            args.iter().any(|a| expr_contains_return(&a.expression))
        }
        Expression::StructLiteral(_, values) => {
            values.iter().any(|v| expr_contains_return(&v.expression))
        }
        Expression::TypeAnnotation(x, _) | Expression::FieldAccess(x, _) => {
            expr_contains_return(&x.expression)
        }
        Expression::FieldArrayAccess(base, _, index) => {
            expr_contains_return(&base.expression) || expr_contains_return(&index.expression)
        }
        Expression::ArrayAccess(_, index) => expr_contains_return(&index.expression),
        Expression::Factor(_) | Expression::Variable(_) | Expression::Invalid(_) => false,
    }
}

/// 関数本体がすべての制御パスで return を保証するかチェックする
///
/// 軽量な到達可能性チェック（完全な制御フロー解析ではない）:
/// - 最後の文が Return → true
/// - 最後の文が if-else（else あり）かつ両ブランチが保証 → true
/// - 最後の文が名前空間で、その本体が保証 → true
/// - 式の途中の return は経路の保証に数えない（保守的に false）
/// - それ以外 → false
pub(super) fn guarantees_return(statements: &[LocatedStatement]) -> bool {
    match statements.last() {
        None => false,
        Some(last) => match &last.statement {
            Statement::Return(Some(_)) => true,
            Statement::Return(None) => false, // void return は値の返却を保証しない
            Statement::Expression(expr) => expr_guarantees_return(&expr.expression),
            // 名前空間はスコープを作らないので、本体の最後の文が関数の最後の文になる
            Statement::NamespaceDeclaration(_, body) => guarantees_return(body),
            _ => false,
        },
    }
}

/// 式がすべての制御パスで return を保証するかチェックする
fn expr_guarantees_return(expr: &Expression) -> bool {
    match expr {
        Expression::If(_, then_stmts, else_stmts) => {
            // else なし（空の else_stmts）の if は保証しない
            if else_stmts.is_empty() {
                return false;
            }
            // 両方のブランチが保証する場合のみ保証
            guarantees_return(then_stmts) && guarantees_return(else_stmts)
        }
        Expression::Block(stmts) => guarantees_return(stmts),
        _ => false,
    }
}
