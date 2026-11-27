//! `repeat:` の `for:` への脱糖
//!
//! `StatementBuilder` に依存しない、AST を組み立てる純粋関数

use crate::base::SourceLocation;

use super::super::expression::{Expression, LocatedExpression, Operator2};
use super::{LocatedStatement, Statement};

/// 指定した位置の LocatedExpression を構築するヘルパー
pub(super) fn make_located_expr_at(expr: Expression, pos: usize) -> Box<LocatedExpression> {
    Box::new(LocatedExpression {
        expression: expr,
        location: SourceLocation::from_single(pos),
    })
}

/// repeat Form 3 の脱糖: `repeat: body;`
/// → `for: {} { 1; } {} { body; };`
pub(super) fn desugar_repeat_form3(body_expr: Box<LocatedExpression>, pos: usize) -> Statement {
    let loc = SourceLocation::from_single(pos);
    let cond = vec![LocatedStatement {
        statement: Statement::Expression(make_located_expr_at(Expression::Factor(1), pos)),
        location: loc.clone(),
    }];
    let body = vec![LocatedStatement {
        statement: Statement::Expression(body_expr),
        location: loc,
    }];
    Statement::For(vec![], cond, vec![], body)
}

/// repeat Form 2 の脱糖: `repeat: i(init), body;`
/// → `for: { let: i(init); } { 1; } { i += 1; } { body; };`
pub(super) fn desugar_repeat_form2(
    counter_name: String,
    init_val: Box<LocatedExpression>,
    body_expr: Box<LocatedExpression>,
    pos: usize,
) -> Statement {
    let loc = SourceLocation::from_single(pos);
    // 初期化式は代入式 `counter_name = init_val` として構築（パーサと同様）
    let init_assign = make_located_expr_at(
        Expression::Operation2(
            Operator2::Assign,
            make_located_expr_at(Expression::Variable(counter_name.clone()), pos),
            init_val,
        ),
        pos,
    );
    let init = vec![LocatedStatement {
        statement: Statement::VariableDeclaration(
            counter_name.clone(),
            init_assign,
            false,
            false,
            None,
            None,
        ),
        location: loc.clone(),
    }];
    let cond = vec![LocatedStatement {
        statement: Statement::Expression(make_located_expr_at(Expression::Factor(1), pos)),
        location: loc.clone(),
    }];
    let step_plus = make_located_expr_at(
        Expression::Operation2(
            Operator2::PlusAssign,
            make_located_expr_at(Expression::Variable(counter_name.clone()), pos),
            make_located_expr_at(Expression::Factor(1), pos),
        ),
        pos,
    );
    let step = vec![LocatedStatement {
        statement: Statement::Expression(step_plus),
        location: loc.clone(),
    }];
    let body = vec![LocatedStatement {
        statement: Statement::Expression(body_expr),
        location: loc,
    }];
    Statement::For(init, cond, step, body)
}

/// repeat Form 1 の脱糖: `repeat: i(init), N, body;`
/// → `for: { let: i(init); } { i < N; } { i += 1; } { body; };`
/// i の初期値から N 未満の間ループする（C言語の for(i=init; i<N; i++) と同等）
pub(super) fn desugar_repeat_form1(
    counter_name: String,
    init_val: Box<LocatedExpression>,
    n_expr: Box<LocatedExpression>,
    body_expr: Box<LocatedExpression>,
    pos: usize,
) -> Statement {
    let loc = SourceLocation::from_single(pos);
    // 初期化式は代入式として構築（パーサと同様）
    let counter_assign = make_located_expr_at(
        Expression::Operation2(
            Operator2::Assign,
            make_located_expr_at(Expression::Variable(counter_name.clone()), pos),
            init_val,
        ),
        pos,
    );
    let init = vec![LocatedStatement {
        statement: Statement::VariableDeclaration(
            counter_name.clone(),
            counter_assign,
            false,
            false,
            None,
            None,
        ),
        location: loc.clone(),
    }];
    // 条件: i < N（n_expr は毎回評価される）
    let cond = vec![LocatedStatement {
        statement: Statement::Expression(make_located_expr_at(
            Expression::Operation2(
                Operator2::Less,
                make_located_expr_at(Expression::Variable(counter_name.clone()), pos),
                n_expr,
            ),
            pos,
        )),
        location: loc.clone(),
    }];
    // ステップ: i += 1
    let step_i_plus = make_located_expr_at(
        Expression::Operation2(
            Operator2::PlusAssign,
            make_located_expr_at(Expression::Variable(counter_name.clone()), pos),
            make_located_expr_at(Expression::Factor(1), pos),
        ),
        pos,
    );
    let step = vec![LocatedStatement {
        statement: Statement::Expression(step_i_plus),
        location: loc.clone(),
    }];
    let body = vec![LocatedStatement {
        statement: Statement::Expression(body_expr),
        location: loc,
    }];
    Statement::For(init, cond, step, body)
}
