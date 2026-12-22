//! # constexpr ブロック評価器
//!
//! コンパイル時定数ブロック `constexpr: NAME { ... };` の評価を行うモジュール。
//!
//! `pure_eval.rs` と同様に、コンパイル時評価は semantic_analyzer・optimizer
//! いずれにも属さない汎用機能として `base/` に配置する。

use std::collections::BTreeMap;

use crate::{
    base::{pure_eval, CodeParseError},
    code_parse_error,
    tree_parser::{
        Expression, LocatedExpression, LocatedStatement, Operator1, Operator2, Statement,
    },
};

/// ブロックのローカル変数に無い名前を引くコールバック
///
/// 引数は、名前と、名前を書いた位置（文字インデックス。エラーの位置に使う）。
/// 定数ならその値、見つからなければ `Ok(None)` を返す。定数として使えない名前（実行時の変数など）や、
/// 定数の評価のエラー（巡回参照など）は `Err` で返す。
pub type OuterConstantLookup<'a> =
    dyn FnMut(&str, usize) -> Result<Option<i64>, Vec<CodeParseError>> + 'a;

/// constexpr ブロック評価用の環境
///
/// ブロック内ローカル変数と、ブロックの外の定数を引くコールバックを保持する。
/// ブロック式のネストに対応するため、環境をスタック的に管理する。
///
/// バグ: 以前は評価済みの constexpr の表（`&BTreeMap<String, i64>`）を受け取っていたため、ブロックの中から
/// 見える定数が「同じスコープの、先に評価された constexpr」だけだった（外側のスコープの constexpr や、
/// 名前の順で後に評価される constexpr を参照できなかった）。
/// 解決策: ブロックの外の名前はコールバックで引く。呼び出し側が、未評価の constexpr の評価や外側の
/// スコープの探索を行う（`base` は意味解析に依存しないので、名前の探索の規則は持たない）。
pub struct ConstexprEnv<'a> {
    /// ブロックのローカル変数に無い名前を引く
    outer_lookup: Box<OuterConstantLookup<'a>>,
    /// ローカル変数スコープのスタック
    /// 最後の要素が現在のスコープ
    scopes: Vec<BTreeMap<String, i64>>,
}

impl<'a> ConstexprEnv<'a> {
    /// 新しい環境を作成する。`outer_lookup` は `OuterConstantLookup` を参照
    pub fn new(
        outer_lookup: impl FnMut(&str, usize) -> Result<Option<i64>, Vec<CodeParseError>> + 'a,
    ) -> Self {
        Self {
            outer_lookup: Box::new(outer_lookup),
            scopes: vec![BTreeMap::new()],
        }
    }

    /// 新しいスコープを開く（ブロック式のネスト用）
    fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
    }

    /// 現在のスコープを閉じる
    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    /// ローカル変数を検索する（内側のスコープから順に探索）
    fn get_local(&self, name: &str) -> Option<i64> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
    }

    /// ブロックの外の定数を引く。`location` は名前を書いた位置
    fn lookup_outer(
        &mut self,
        name: &str,
        location: usize,
    ) -> Result<Option<i64>, Vec<CodeParseError>> {
        (self.outer_lookup)(name, location)
    }

    /// 名前の値を引く（ローカル変数 → ブロックの外の定数の順）。見つからなければ `Ok(None)`
    fn get_variable(
        &mut self,
        name: &str,
        location: usize,
    ) -> Result<Option<i64>, Vec<CodeParseError>> {
        match self.get_local(name) {
            Some(value) => Ok(Some(value)),
            None => self.lookup_outer(name, location),
        }
    }

    /// 現在のスコープに変数を宣言する
    fn declare_variable(&mut self, name: String, value: i64) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, value);
        }
    }

    /// 既存のローカル変数に代入する（最も内側のスコープで見つかったものを更新）
    ///
    /// 戻り値: 変数が見つかって代入できた場合 `true`、見つからなかった場合 `false`
    fn assign_variable(&mut self, name: &str, value: i64) -> bool {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(v) = scope.get_mut(name) {
                *v = value;
                return true;
            }
        }
        false
    }
}

/// constexpr 環境内で式を評価する
///
/// 式形式の constexpr の評価（semantic_analyzer の `ConstexprEvaluator`）と異なり、ローカル変数を含む環境上で
/// 動作する。ローカル変数に無い名前は、環境のコールバックで引く。
pub fn eval_constexpr_expr(
    expr: &LocatedExpression,
    env: &mut ConstexprEnv,
) -> Result<i64, Vec<CodeParseError>> {
    let loc = expr.location.start;
    match &expr.expression {
        Expression::Factor(n) => Ok(*n),

        Expression::Variable(name) => env.get_variable(name, loc)?.ok_or_else(|| {
            vec![code_parse_error!(
                loc,
                format!("'{}' is not defined in constexpr block", name)
            )]
        }),

        Expression::Operation1(op, inner) => {
            let v = eval_constexpr_expr(inner, env)?;
            match op {
                Operator1::Negative => Ok(v.wrapping_neg()),
                Operator1::LogicalNot => Ok(pure_eval::bool_to_int(v == 0)),
                _ => Err(vec![code_parse_error!(
                    loc,
                    "Ref/Deref is not allowed in constexpr block"
                )]),
            }
        }

        Expression::Operation2(op, l, r) => match op {
            // 代入演算は式としてではなく Statement 経由で処理する
            Operator2::Assign
            | Operator2::PlusAssign
            | Operator2::MinusAssign
            | Operator2::MultiplyAssign
            | Operator2::DivideAssign
            | Operator2::ModuloAssign => Err(vec![code_parse_error!(
                loc,
                "assignment expression is not supported in constexpr block"
            )]),
            // 短絡評価
            Operator2::LogicalAnd => {
                let lv = eval_constexpr_expr(l, env)?;
                if lv == 0 {
                    return Ok(0);
                }
                let rv = eval_constexpr_expr(r, env)?;
                Ok(pure_eval::bool_to_int(rv != 0))
            }
            Operator2::LogicalOr => {
                let lv = eval_constexpr_expr(l, env)?;
                if lv != 0 {
                    return Ok(1);
                }
                let rv = eval_constexpr_expr(r, env)?;
                Ok(pure_eval::bool_to_int(rv != 0))
            }
            // その他の純粋演算
            _ => {
                let lv = eval_constexpr_expr(l, env)?;
                let rv = eval_constexpr_expr(r, env)?;
                pure_eval::eval_binary_pure(op, lv, rv).ok_or_else(|| {
                    vec![code_parse_error!(
                        loc,
                        "division by zero in constexpr block"
                    )]
                })
            }
        },

        // 値が要る位置のブロック・if は、値が無い（宣言で終わる）とエラー
        Expression::If(..) | Expression::Block(_) => eval_constexpr_expr_optional(expr, env)?
            .ok_or_else(|| vec![code_parse_error!(loc, NO_VALUE_MESSAGE)]),

        _ => Err(vec![code_parse_error!(
            loc,
            "expression is not compile-time evaluable in constexpr block"
        )]),
    }
}

/// ブロックの値が要る位置で、ブロックが値を持たない（空・宣言で終わる）ときのエラーメッセージ
const NO_VALUE_MESSAGE: &str = "constexpr block has no value";

/// 値が無くてもよい位置（文の位置）の式を評価する。ブロック・if が値を持たなければ `Ok(None)`
///
/// バグ防止: 宣言で終わるブロックは値を持たない（void）。文の位置に書いたブロック・if まで値を要求すると、
/// 実行時の式（文の位置の void のブロックは問題ない）より厳しくなる。値を要求するのは値が要る位置だけにする。
fn eval_constexpr_expr_optional(
    expr: &LocatedExpression,
    env: &mut ConstexprEnv,
) -> Result<Option<i64>, Vec<CodeParseError>> {
    match &expr.expression {
        Expression::If(cond, then_body, else_body) => {
            eval_constexpr_if(cond, then_body, else_body, env)
        }
        Expression::Block(stmts) => eval_constexpr_block_optional(stmts, env),
        _ => eval_constexpr_expr(expr, env).map(Some),
    }
}

/// constexpr ブロックを評価する
///
/// ブロック内の文を順に実行し、最後の式の値を返す。最後の文が宣言のブロック・空のブロックは値を持たず、
/// `constexpr block has no value` になる。
/// 新しいスコープを開き、ブロック終了時に閉じる。
pub fn eval_constexpr_block(
    statements: &[LocatedStatement],
    env: &mut ConstexprEnv,
) -> Result<i64, Vec<CodeParseError>> {
    // 最上位のブロックの位置は文の列からは分からないので、位置は呼び出し側が付ける
    eval_constexpr_block_optional(statements, env)?
        .ok_or_else(|| vec![code_parse_error!(NO_VALUE_MESSAGE)])
}

/// constexpr ブロックを評価する。値を持たなければ `Ok(None)`
fn eval_constexpr_block_optional(
    statements: &[LocatedStatement],
    env: &mut ConstexprEnv,
) -> Result<Option<i64>, Vec<CodeParseError>> {
    env.push_scope();
    let result = eval_constexpr_block_inner(statements, env);
    env.pop_scope();
    result
}

fn eval_constexpr_block_inner(
    statements: &[LocatedStatement],
    env: &mut ConstexprEnv,
) -> Result<Option<i64>, Vec<CodeParseError>> {
    let mut last_value: Option<i64> = None;

    for stmt in statements {
        match &stmt.statement {
            Statement::VariableDeclaration(
                name,
                init,
                is_static,
                is_final,
                array_size,
                _type_annot,
            ) => {
                // static, final, array はコンパイル時ブロック内では禁止
                if *is_static {
                    return Err(vec![code_parse_error!(
                        stmt.location.start,
                        "static variables are not allowed in constexpr block"
                    )]);
                }
                if *is_final {
                    return Err(vec![code_parse_error!(
                        stmt.location.start,
                        "final variables are not allowed in constexpr block"
                    )]);
                }
                if array_size.is_some() {
                    return Err(vec![code_parse_error!(
                        stmt.location.start,
                        "arrays are not allowed in constexpr block"
                    )]);
                }
                // parse_variable_init では init_expr を `name = rhs` の形式で生成するため、
                // Assign 式の RHS を取り出して評価する
                let rhs = match &init.expression {
                    Expression::Operation2(Operator2::Assign, _lhs, rhs) => rhs.as_ref(),
                    _ => init.as_ref(),
                };
                let value = eval_constexpr_expr(rhs, env)?;
                env.declare_variable(name.clone(), value);
                // 宣言で終わるブロックは値を持たない（実行時のブロック式と同じく void）。
                // 以前は宣言の初期値をブロックの値にしていた
                last_value = None;
            }

            Statement::Expression(expr) => {
                // 代入文（式文として現れる `a = b;` の形）を先にチェック
                if let Expression::Operation2(op, lhs, rhs) = &expr.expression {
                    if matches!(
                        op,
                        Operator2::Assign
                            | Operator2::PlusAssign
                            | Operator2::MinusAssign
                            | Operator2::MultiplyAssign
                            | Operator2::DivideAssign
                            | Operator2::ModuloAssign
                    ) {
                        let rhs_value = eval_constexpr_expr(rhs, env)?;
                        let new_value =
                            eval_constexpr_assign(op, lhs, rhs_value, env, stmt.location.start)?;
                        last_value = Some(new_value);
                        continue;
                    }
                }
                // 文の位置の式は値が無くてもよい（最後の文なら、ブロックの値が無くなる）
                last_value = eval_constexpr_expr_optional(expr, env)?;
            }

            _ => {
                return Err(vec![code_parse_error!(
                    stmt.location.start,
                    "unsupported statement in constexpr block"
                )]);
            }
        }
    }

    Ok(last_value)
}

/// constexpr ブロック内での代入を処理する
///
/// NOTE: 代入式は tree_parser では `Expression::Operation2(Assign, lhs, rhs)` として解析される。
/// `eval_constexpr_expr` では代入を拒否するが、`Statement::Expression` として現れた場合には
/// この関数で処理する。
///
/// 戻り値: 代入後の変数の値
fn eval_constexpr_assign(
    op: &Operator2,
    target: &LocatedExpression,
    rhs_value: i64,
    env: &mut ConstexprEnv,
    loc: usize,
) -> Result<i64, Vec<CodeParseError>> {
    let name = match &target.expression {
        Expression::Variable(name) => name,
        _ => {
            return Err(vec![code_parse_error!(
                loc,
                "invalid assignment target in constexpr block"
            )])
        }
    };

    // 代入できるのはブロックのローカル変数だけ。
    // バグ: 以前はローカル変数より先に constexpr の表を見ていたため、constexpr と同名のローカル変数
    // （読み出しではローカル変数が優先される）に代入できなかった。
    // 解決策: ローカル変数を先に探し、無い場合にだけ、ブロックの外の定数かどうかでエラーを分ける
    let Some(old) = env.get_local(name) else {
        return Err(match env.lookup_outer(name, loc)? {
            Some(_) => vec![code_parse_error!(
                loc,
                format!("cannot assign to constexpr constant '{}'", name)
            )],
            None => vec![code_parse_error!(
                loc,
                format!("'{}' is not defined in constexpr block", name)
            )],
        });
    };

    let new_value = match op {
        Operator2::Assign => rhs_value,
        Operator2::PlusAssign
        | Operator2::MinusAssign
        | Operator2::MultiplyAssign
        | Operator2::DivideAssign
        | Operator2::ModuloAssign => {
            let base_op = match op {
                Operator2::PlusAssign => Operator2::Plus,
                Operator2::MinusAssign => Operator2::Minus,
                Operator2::MultiplyAssign => Operator2::Multiply,
                Operator2::DivideAssign => Operator2::Divide,
                Operator2::ModuloAssign => Operator2::Modulo,
                _ => unreachable!(),
            };
            pure_eval::eval_binary_pure(&base_op, old, rhs_value).ok_or_else(|| {
                vec![code_parse_error!(
                    loc,
                    "division by zero in constexpr block"
                )]
            })?
        }
        _ => unreachable!(),
    };

    let assigned = env.assign_variable(name, new_value);
    debug_assert!(assigned, "the local variable was found by get_local");
    Ok(new_value)
}

/// constexpr ブロック内の if 式を評価する。選んだ分岐が値を持たなければ `Ok(None)`
///
/// 評価するのは選んだ分岐だけなので、選ばなかった分岐が宣言で終わっていても検査しない。
fn eval_constexpr_if(
    cond: &LocatedExpression,
    then_body: &[LocatedStatement],
    else_body: &[LocatedStatement],
    env: &mut ConstexprEnv,
) -> Result<Option<i64>, Vec<CodeParseError>> {
    let cond_value = eval_constexpr_expr(cond, env)?;
    if cond_value != 0 {
        eval_constexpr_block_optional(then_body, env)
    } else if !else_body.is_empty() {
        eval_constexpr_block_optional(else_body, env)
    } else {
        Ok(Some(0)) // else なしの if: 偽のとき 0
    }
}

#[cfg(test)]
#[path = "constexpr_eval_tests.rs"]
mod tests;
