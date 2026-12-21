//! # Condition Optimization Pass
//!
//! `If` / `While` の条件式を解析し、`ConditionMode` を `Zero` / `Negative` に切り替えることで
//! Whitespace の `JumpIfZero` / `JumpIfNegative` を直接活用する最適化パス。
//!
//! ## 変換パターン
//!
//! | 条件式 | 変換先 |
//! |---|---|
//! | `expr == 0` | `If(Zero, expr, ...)` |
//! | `expr != 0` | `If(Zero, expr, ...)` (then/else 入れ替え) |
//! | `expr < 0` | `If(Negative, expr, ...)` |
//! | `expr >= 0` | `If(Negative, expr, ...)` (then/else 入れ替え) |
//! | `expr1 == expr2` | `If(Zero, expr1 - expr2, ...)` |
//! | `expr1 != expr2` | `If(Zero, expr1 - expr2, ...)` (then/else 入れ替え) |
//! | `expr1 < expr2` | `If(Negative, expr1 - expr2, ...)` |
//! | `expr1 >= expr2` | `If(Negative, expr1 - expr2, ...)` (then/else 入れ替え) |
//! | `expr1 > expr2` | `If(Negative, expr2 - expr1, ...)` (※) |
//! | `expr1 <= expr2` | `If(Negative, expr2 - expr1, ...)` (then/else 入れ替え) (※) |
//! | `!expr` | then/else を入れ替え、`expr` に上のパターンを適用 |
//! | `!!expr` | `expr` に上のパターンを適用 |
//!
//! `While` も同様のパターンで変換する。`While` の `!expr` は本体を入れ替えられないため
//! `ConditionMode` を反転する（`!expr` → `While(Zero, expr)`、`!(a == b)` → `While(NonZero, a - b)`、
//! `!(a != b)` → `While(Zero, a - b)`、それ以外の比較は `While(Zero, 比較式)`）。
//! `For` は条件ブロックの最後の式に `While` と同じ変換を適用する。
//!
//! (※) 観測される評価順は常に `expr1` → `expr2`。評価順を入れ替えても観測されない場合
//! （`LocatedExecExpression::can_swap_evaluation_order`）に限り `expr2 - expr1`（`expr2` から評価）とし、
//! それ以外は `0 - (expr1 - expr2)` とする。WS コンパイラは `Swap` 命令で同じことをするが、
//! `ExecExpression` には `Swap` を表す式が無いため、ここでは符号の反転で表す。
//!
//! ## 注意事項
//!
//! - `LogicalAnd` / `LogicalOr` との組み合わせは対象外
//! - 最適化なしの結果を変化させない（セマンティクス保持。副作用の順序を含む）

use crate::base::SourceLocation;
use crate::semantic_analyzer::{
    Block, ConditionMode, ExecExpression, ExecStatement, LocatedExecExpression,
    LocatedExecStatement, Program,
};
use crate::tree_parser::{Operator1, Operator2};

/// 条件式最適化パスを適用する
pub fn apply(program: &mut Program) {
    for func in &mut program.functions {
        optimize_block(&mut func.block);
    }
    for stmt in program.top_level_statements_mut() {
        optimize_statement(stmt);
    }
}

fn optimize_block(block: &mut Block) {
    for stmt in &mut block.statements {
        optimize_statement(stmt);
    }
}

fn optimize_statement(stmt: &mut LocatedExecStatement) {
    match &mut stmt.statement {
        ExecStatement::Expression(expr) => optimize_located_expr(expr),
        ExecStatement::Return(Some(expr)) => optimize_located_expr(expr),
        ExecStatement::While(ref mut mode, ref mut cond, ref mut body) => {
            // 子ノードを先に再帰最適化
            optimize_located_expr(cond);
            optimize_block(body);

            // NonZero の場合のみパターン変換を試みる
            if *mode == ConditionMode::NonZero {
                let cond_loc = cond.location.clone();
                let cond_expr = std::mem::replace(&mut cond.expression, ExecExpression::Factor(0));
                let (new_mode, new_cond_expr) = optimize_while_nonzero(cond_expr, cond_loc);
                *mode = new_mode;
                cond.expression = new_cond_expr;
            }
        }
        ExecStatement::For(
            ref mut init,
            ref mut mode,
            ref mut cond,
            ref mut step,
            ref mut body,
        ) => {
            // 全ブロックを再帰最適化
            optimize_block(init);
            optimize_block(cond);
            optimize_block(step);
            optimize_block(body);

            // NonZero の場合のみ: cond ブロックの最後の式に対して ConditionMode 最適化を適用
            if *mode == ConditionMode::NonZero {
                if let Some(last_stmt) = cond.statements.last_mut() {
                    if let ExecStatement::Expression(ref mut located_expr) = last_stmt.statement {
                        let cond_loc = located_expr.location.clone();
                        let cond_expr = std::mem::replace(
                            &mut located_expr.expression,
                            ExecExpression::Factor(0),
                        );
                        let (new_mode, new_cond_expr) = optimize_while_nonzero(cond_expr, cond_loc);
                        *mode = new_mode;
                        located_expr.expression = new_cond_expr;
                    }
                }
            }
        }
        _ => {}
    }
}

/// `Box<LocatedExecExpression>` に対して最適化を適用する
///
/// std::mem::replace を使用して所有権を移動し、最適化後の値を戻す。
fn optimize_located_expr(located: &mut Box<LocatedExecExpression>) {
    let loc = located.location.clone();
    // 一時的に Factor(0) で置き換えて所有権を取り出す
    let expr = std::mem::replace(&mut located.expression, ExecExpression::Factor(0));
    located.expression = optimize_expression(expr, loc);
}

/// 式を最適化する（所有権を消費して変換後の式を返す）
fn optimize_expression(expr: ExecExpression, loc: SourceLocation) -> ExecExpression {
    match expr {
        // If(NonZero, ...) のみパターン変換を試みる
        ExecExpression::If(ConditionMode::NonZero, mut cond, mut then_block, mut else_block) => {
            // 子ノードを先に再帰最適化
            optimize_located_expr(&mut cond);
            optimize_block(&mut then_block);
            optimize_block(&mut else_block);

            // 条件式を分解してパターンマッチ
            let LocatedExecExpression {
                expression: cond_expr,
                location: cond_loc,
            } = *cond;
            optimize_if_nonzero(cond_expr, cond_loc, then_block, else_block, loc)
        }

        // 既に NonZero 以外の ConditionMode は子ノードのみ再帰最適化
        ExecExpression::If(mode, mut cond, mut then_block, mut else_block) => {
            optimize_located_expr(&mut cond);
            optimize_block(&mut then_block);
            optimize_block(&mut else_block);
            ExecExpression::If(mode, cond, then_block, else_block)
        }

        // While(NonZero, ...) は文レベルで処理されるため、式レベルでは処理不要
        // ブロック式
        ExecExpression::Block(mut block) => {
            optimize_block(&mut block);
            ExecExpression::Block(block)
        }

        // 単項演算
        ExecExpression::Operation1(op, mut inner) => {
            optimize_located_expr(&mut inner);
            ExecExpression::Operation1(op, inner)
        }

        // 二項演算
        ExecExpression::Operation2(op, mut left, mut right) => {
            optimize_located_expr(&mut left);
            optimize_located_expr(&mut right);
            ExecExpression::Operation2(op, left, right)
        }

        // 組み込み関数呼び出し
        ExecExpression::BuiltinFunction(kind, mut args) => {
            for arg in &mut args {
                optimize_located_expr(arg);
            }
            ExecExpression::BuiltinFunction(kind, args)
        }

        // ユーザー定義関数呼び出し
        ExecExpression::UserFunction(func_ref, mut args) => {
            for arg in &mut args {
                optimize_located_expr(arg);
            }
            ExecExpression::UserFunction(func_ref, args)
        }

        ExecExpression::ArrayAccess(id_ref, mut index_expr, size) => {
            optimize_located_expr(&mut index_expr);
            ExecExpression::ArrayAccess(id_ref, index_expr, size)
        }
        ExecExpression::TypeAssertion(mut inner, value_type) => {
            optimize_located_expr(&mut inner);
            ExecExpression::TypeAssertion(inner, value_type)
        }
        ExecExpression::VoidCast(mut inner) => {
            optimize_located_expr(&mut inner);
            ExecExpression::VoidCast(inner)
        }
        ExecExpression::StructFieldAccess(mut base, offset, array_size, field_type) => {
            optimize_located_expr(&mut base);
            ExecExpression::StructFieldAccess(base, offset, array_size, field_type)
        }
        ExecExpression::StructFieldArrayAccess(mut base, offset, mut index_expr, size) => {
            optimize_located_expr(&mut base);
            optimize_located_expr(&mut index_expr);
            ExecExpression::StructFieldArrayAccess(base, offset, index_expr, size)
        }
        // リーフノード（Factor, Variable, InternalBuiltinFunction）
        other => other,
    }
}

/// `If(NonZero, cond_expr, then_block, else_block)` のパターンマッチによる最適化
fn optimize_if_nonzero(
    cond_expr: ExecExpression,
    cond_loc: SourceLocation,
    then_block: Block,
    else_block: Block,
    loc: SourceLocation,
) -> ExecExpression {
    // 先頭の `!` を剥がし、反転なら then/else を入れ替える（`!x` は x が 0 のとき真）。
    // `If(Zero, x, then, else)` より `If(NonZero, x, else, then)` の方が WS で 2 命令少ない
    let (cond_expr, cond_loc, negated) = strip_logical_not(cond_expr, cond_loc);
    let (then_block, else_block) = if negated {
        (else_block, then_block)
    } else {
        (then_block, else_block)
    };
    match cond_expr {
        // expr == 0 → If(Zero, expr, then, else)
        // expr1 == expr2 → If(Zero, expr1 - expr2, then, else)
        ExecExpression::Operation2(Operator2::Equal, lhs, rhs) => {
            if is_zero_factor(&rhs) {
                ExecExpression::If(ConditionMode::Zero, lhs, then_block, else_block)
            } else if is_zero_factor(&lhs) {
                ExecExpression::If(ConditionMode::Zero, rhs, then_block, else_block)
            } else {
                let sub = wrap_expr(make_sub(lhs, rhs), loc);
                ExecExpression::If(ConditionMode::Zero, sub, then_block, else_block)
            }
        }

        // expr != 0 → If(Zero, expr, else, then)  ← then/else を入れ替え
        // expr1 != expr2 → If(Zero, expr1 - expr2, else, then)
        ExecExpression::Operation2(Operator2::NotEqual, lhs, rhs) => {
            if is_zero_factor(&rhs) {
                ExecExpression::If(ConditionMode::Zero, lhs, else_block, then_block)
            } else if is_zero_factor(&lhs) {
                ExecExpression::If(ConditionMode::Zero, rhs, else_block, then_block)
            } else {
                let sub = wrap_expr(make_sub(lhs, rhs), loc);
                ExecExpression::If(ConditionMode::Zero, sub, else_block, then_block)
            }
        }

        // expr < 0 → If(Negative, expr, then, else)
        // expr1 < expr2 → If(Negative, expr1 - expr2, then, else)
        ExecExpression::Operation2(Operator2::Less, lhs, rhs) => {
            if is_zero_factor(&rhs) {
                ExecExpression::If(ConditionMode::Negative, lhs, then_block, else_block)
            } else {
                let sub = wrap_expr(make_sub(lhs, rhs), loc);
                ExecExpression::If(ConditionMode::Negative, sub, then_block, else_block)
            }
        }

        // expr >= 0 → If(Negative, expr, else, then)  ← then/else を入れ替え
        // expr1 >= expr2 → If(Negative, expr1 - expr2, else, then)
        ExecExpression::Operation2(Operator2::GreaterEqual, lhs, rhs) => {
            if is_zero_factor(&rhs) {
                ExecExpression::If(ConditionMode::Negative, lhs, else_block, then_block)
            } else {
                let sub = wrap_expr(make_sub(lhs, rhs), loc);
                ExecExpression::If(ConditionMode::Negative, sub, else_block, then_block)
            }
        }

        // expr1 > expr2 → expr2 - expr1 < 0 → If(Negative, expr2 - expr1, then, else)
        // （評価順を保つため、必要なら expr2 - expr1 を 0 - (expr1 - expr2) で作る）
        ExecExpression::Operation2(Operator2::Greater, lhs, rhs) => {
            let sub = wrap_expr(make_reverse_sub(lhs, rhs, loc), loc);
            ExecExpression::If(ConditionMode::Negative, sub, then_block, else_block)
        }

        // expr1 <= expr2 → expr2 - expr1 >= 0 → If(Negative, expr2 - expr1, else, then)
        // （評価順を保つため、必要なら expr2 - expr1 を 0 - (expr1 - expr2) で作る）
        ExecExpression::Operation2(Operator2::LessEqual, lhs, rhs) => {
            let sub = wrap_expr(make_reverse_sub(lhs, rhs, loc), loc);
            ExecExpression::If(ConditionMode::Negative, sub, else_block, then_block)
        }

        // パターンに一致しない場合はそのまま返す
        other => {
            let cond = wrap_expr(other, cond_loc);
            ExecExpression::If(ConditionMode::NonZero, cond, then_block, else_block)
        }
    }
}

/// `While(NonZero, cond_expr, body)` のパターンマッチによる最適化
///
/// 戻り値: (最適化された ConditionMode, 最適化された条件式)
fn optimize_while_nonzero(
    cond_expr: ExecExpression,
    cond_loc: SourceLocation,
) -> (ConditionMode, ExecExpression) {
    // 先頭の `!` を剥がし、反転なら「0 のとき継続」として変換する。
    // 呼び出し側は条件式の位置（外側の `!` の位置）をそのまま使う。if と違い、戻り値に位置を含まないため
    let (cond_expr, cond_loc, negated) = strip_logical_not(cond_expr, cond_loc);
    if negated {
        return optimize_while_negated(cond_expr);
    }
    match cond_expr {
        // expr != 0 → While(NonZero, expr, body)  ← 条件式を単純化（COMPARATOR 不要）
        // expr1 != expr2 → While(NonZero, expr1 - expr2, body)
        ExecExpression::Operation2(Operator2::NotEqual, lhs, rhs) => {
            if is_zero_factor(&rhs) {
                (ConditionMode::NonZero, lhs.expression)
            } else if is_zero_factor(&lhs) {
                (ConditionMode::NonZero, rhs.expression)
            } else {
                let sub = make_sub(lhs, rhs);
                (ConditionMode::NonZero, wrap_expr(sub, cond_loc).expression)
            }
        }

        // expr == 0 → While(Zero, expr, body)
        // expr1 == expr2 → While(Zero, expr1 - expr2, body)
        ExecExpression::Operation2(Operator2::Equal, lhs, rhs) => {
            if is_zero_factor(&rhs) {
                (ConditionMode::Zero, lhs.expression)
            } else if is_zero_factor(&lhs) {
                (ConditionMode::Zero, rhs.expression)
            } else {
                let sub = make_sub(lhs, rhs);
                (ConditionMode::Zero, wrap_expr(sub, cond_loc).expression)
            }
        }

        // expr < 0 → While(Negative, expr, body)
        // expr1 < expr2 → While(Negative, expr1 - expr2, body)
        ExecExpression::Operation2(Operator2::Less, lhs, rhs) => {
            if is_zero_factor(&rhs) {
                (ConditionMode::Negative, lhs.expression)
            } else {
                let sub = make_sub(lhs, rhs);
                (ConditionMode::Negative, wrap_expr(sub, cond_loc).expression)
            }
        }

        // パターンに一致しない場合はそのまま返す
        other => (
            ConditionMode::NonZero,
            wrap_expr(other, cond_loc).expression,
        ),
    }
}

/// `While(NonZero, !cond_expr, body)` の最適化（`cond_expr` が 0 のときループを続ける）
///
/// 戻り値: (最適化された ConditionMode, 最適化された条件式)
fn optimize_while_negated(cond_expr: ExecExpression) -> (ConditionMode, ExecExpression) {
    match cond_expr {
        // !(expr != 0) → While(Zero, expr, body)
        // !(expr1 != expr2) → While(Zero, expr1 - expr2, body)
        ExecExpression::Operation2(Operator2::NotEqual, lhs, rhs) => {
            if is_zero_factor(&rhs) {
                (ConditionMode::Zero, lhs.expression)
            } else if is_zero_factor(&lhs) {
                (ConditionMode::Zero, rhs.expression)
            } else {
                (ConditionMode::Zero, make_sub(lhs, rhs))
            }
        }

        // !(expr == 0) → While(NonZero, expr, body)
        // !(expr1 == expr2) → While(NonZero, expr1 - expr2, body)
        ExecExpression::Operation2(Operator2::Equal, lhs, rhs) => {
            if is_zero_factor(&rhs) {
                (ConditionMode::NonZero, lhs.expression)
            } else if is_zero_factor(&lhs) {
                (ConditionMode::NonZero, rhs.expression)
            } else {
                (ConditionMode::NonZero, make_sub(lhs, rhs))
            }
        }

        // それ以外（順序比較を含む）は値のまま 0 判定する。
        // 順序比較の反転（`!(a < b)` は `a >= b`）を表す ConditionMode はない
        other => (ConditionMode::Zero, other),
    }
}

/// 条件式の先頭に続く `!` を剥がす
///
/// 戻り値: (剥がした後の式, その位置, 剥がした回数が奇数か)
fn strip_logical_not(
    expr: ExecExpression,
    loc: SourceLocation,
) -> (ExecExpression, SourceLocation, bool) {
    let mut expr = expr;
    let mut loc = loc;
    let mut negated = false;
    loop {
        match expr {
            ExecExpression::Operation1(Operator1::LogicalNot, inner) => {
                let LocatedExecExpression {
                    expression,
                    location,
                } = *inner;
                expr = expression;
                loc = location;
                negated = !negated;
            }
            other => return (other, loc, negated),
        }
    }
}

/// 式が `Factor(0)` かどうかを判定する
fn is_zero_factor(expr: &Box<LocatedExecExpression>) -> bool {
    matches!(expr.expression, ExecExpression::Factor(0))
}

/// `lhs - rhs` の Operation2(Minus, ...) を生成する
fn make_sub(lhs: Box<LocatedExecExpression>, rhs: Box<LocatedExecExpression>) -> ExecExpression {
    ExecExpression::Operation2(Operator2::Minus, lhs, rhs)
}

/// `rhs - lhs` を、評価順（lhs → rhs）を保って生成する
///
/// バグ: 以前は `rhs - lhs` をそのまま作っていたため右辺が先に評価され、`>` と `<=` だけ
/// オペランドの副作用が逆順に起きていた。
/// 解決策: 評価順を入れ替えても観測されない場合だけ `rhs - lhs` とし、それ以外は `0 - (lhs - rhs)` とする
/// （i64 の wrapping 演算でも `rhs - lhs` とビット単位で一致する）。
fn make_reverse_sub(
    lhs: Box<LocatedExecExpression>,
    rhs: Box<LocatedExecExpression>,
    loc: SourceLocation,
) -> ExecExpression {
    if lhs.can_swap_evaluation_order(&rhs) {
        return make_sub(rhs, lhs);
    }
    let inner = wrap_expr(make_sub(lhs, rhs), loc);
    make_sub(wrap_expr(ExecExpression::Factor(0), loc), inner)
}

/// ExecExpression を LocatedExecExpression の Box で包む（位置情報はオプティマイザ生成）
fn wrap_expr(expr: ExecExpression, loc: SourceLocation) -> Box<LocatedExecExpression> {
    Box::new(LocatedExecExpression {
        expression: expr,
        location: loc,
    })
}
