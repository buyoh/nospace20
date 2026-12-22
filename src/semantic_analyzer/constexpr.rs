//! # Constexpr 評価モジュール
//!
//! コンパイル時定数 (`constexpr`) の収集と評価を担当する。
//!
//! - 式の再帰評価
//! - 名前による遅延解決（巡回検知付き）
//! - ステートメント列からの constexpr テーブル構築
//!
//! constexpr の式に書いた名前は、式の中の名前と同じ規則（スコープ優先）で引く。同じスコープの constexpr は
//! このモジュールが遅延評価し、それ以外の名前（同じスコープの alias・変数・関数、外側のスコープの宣言）は
//! `ConstexprNameSource` で引く。

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    base::{constexpr_eval, pure_eval, CodeParseError},
    code_parse_error,
    tree_parser::{
        Expression, LocatedExpression, LocatedStatement, Operator1, Operator2, Statement,
    },
};

use super::scope::{namespace_candidate_names, Identifier, NameError, ScopeResolver, ValueBinding};

/// constexpr と同じスコープの登録名を引いた結果（constexpr 以外の宣言）
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SameScopeName {
    /// alias。値は参照先の名前
    Alias(String),
    /// 値は有るがコンパイル時定数ではない（変数・関数）
    NotConstant,
    NotFound,
}

/// constexpr と同じスコープに無い名前を、外側のスコープから引いた結果
#[derive(Debug, PartialEq, Eq)]
pub(super) enum OuterName {
    /// constexpr の値
    Constant(i64),
    /// 値は有るがコンパイル時定数ではない（変数・関数）
    NotConstant,
    NotFound,
    /// 名前の解決のエラー（巡回 alias・参照できない変数）。値はエラーメッセージ
    Error(String),
}

/// constexpr の式に書いた名前のうち、同じスコープの constexpr 以外のものを引く手段
///
/// constexpr の評価器を `ScopeResolver` に直接依存させず、テストでは外側のスコープをスタブに差し替える。
pub(super) trait ConstexprNameSource {
    /// constexpr と同じスコープの登録名 `registered_name`（名前の候補の 1 つ）を引く
    fn lookup_same_scope(&self, registered_name: &str) -> SameScopeName;

    /// constexpr と同じスコープに無い名前 `name` を、外側のスコープへ順に引く
    ///
    /// `namespace` は名前を書いた名前空間（constexpr のスコープの開始時点からの相対）。
    fn lookup_outer(&self, namespace: &[String], name: &str) -> OuterName;
}

/// 解析中のスコープの表と親のリゾルバから名前を引く `ConstexprNameSource`
pub(super) struct ScopeNameSource<'s, 'a> {
    /// 同じスコープの alias（登録名 → 参照先の名前）
    alias_map: &'s BTreeMap<String, String>,
    /// 同じスコープの変数（引数を含む）・関数
    identifier_map: &'s BTreeMap<String, Identifier>,
    /// 親スコープのリゾルバ（ルートスコープでは None）
    parent_resolver: Option<&'s ScopeResolver<'a>>,
}

impl<'s, 'a> ScopeNameSource<'s, 'a> {
    pub fn new(
        alias_map: &'s BTreeMap<String, String>,
        identifier_map: &'s BTreeMap<String, Identifier>,
        parent_resolver: Option<&'s ScopeResolver<'a>>,
    ) -> Self {
        Self {
            alias_map,
            identifier_map,
            parent_resolver,
        }
    }
}

impl ConstexprNameSource for ScopeNameSource<'_, '_> {
    fn lookup_same_scope(&self, registered_name: &str) -> SameScopeName {
        if let Some(target) = self.alias_map.get(registered_name) {
            return SameScopeName::Alias(target.clone());
        }
        // 同じスコープの変数は、外側の constexpr を隠す（式の中の名前と同じ規則）。定数ではないのでエラーになる。
        // NOTE: 関数は登録名に名前空間の絶対のプレフィックスを付けるので、名前空間の中の関数の本体では
        // 関数を見逃すことがある（docs-ai の namespace-scope-relative-names で登録名が揃えば解消する）
        if self.identifier_map.contains_key(registered_name) {
            return SameScopeName::NotConstant;
        }
        SameScopeName::NotFound
    }

    fn lookup_outer(&self, namespace: &[String], name: &str) -> OuterName {
        let Some(parent) = self.parent_resolver else {
            return OuterName::NotFound;
        };
        match parent.resolve_value_in_nested_namespace(namespace, name) {
            Ok(Some(ValueBinding::Constexpr(value))) => OuterName::Constant(value),
            Ok(Some(ValueBinding::Variable(_))) => OuterName::NotConstant,
            Ok(None) => OuterName::NotFound,
            // 関数は値として使えない。constexpr の文脈なので、定数ではないことを伝える
            Err(NameError::FunctionAsValue { .. }) => OuterName::NotConstant,
            Err(error) => OuterName::Error(error.message(name)),
        }
    }
}

/// 登録名（`A$B$name`）の名前空間の部分（`["A", "B"]`）を返す
fn namespace_of(registered_name: &str) -> Vec<String> {
    match registered_name.rsplit_once('$') {
        Some((namespace, _)) => namespace.split('$').map(str::to_string).collect(),
        None => Vec::new(),
    }
}

/// 1 つのスコープの constexpr を遅延評価する評価器
struct ConstexprEvaluator<'s> {
    /// 未評価の constexpr 定義（登録名 → 式）
    raw: &'s BTreeMap<String, Box<LocatedExpression>>,
    /// import の表（名前空間 → import された名前 → 完全修飾名）
    import_table: &'s BTreeMap<String, BTreeMap<String, String>>,
    /// 同じスコープの constexpr 以外の名前を引く手段
    names: &'s dyn ConstexprNameSource,
    /// 評価済みの constexpr（登録名 → 値）
    resolved: BTreeMap<String, i64>,
    /// 評価中の constexpr の登録名（巡回参照の検知用）
    evaluating: BTreeSet<String>,
}

impl ConstexprEvaluator<'_> {
    /// 名前空間 `namespace`（スコープからの相対）の中に書いた名前の候補を、探す順に並べる
    ///
    /// 名前空間の候補に、import した完全修飾名（あれば）を続ける（`ScopeResolver` と同じ順）。
    fn candidate_names(&self, namespace: &[String], name: &str) -> Vec<String> {
        let mut candidates = namespace_candidate_names(namespace, name);
        if !name.contains('$') {
            if let Some(imported) = self
                .import_table
                .get(namespace.join("$").as_str())
                .and_then(|m| m.get(name))
            {
                candidates.push(imported.clone());
            }
        }
        candidates
    }

    /// constexpr の式・ブロックに書いた名前の値を引く。見つからなければ `Ok(None)`
    ///
    /// `namespace` は名前を書いた constexpr の名前空間（スコープからの相対）、`location` は名前を書いた位置。
    ///
    /// バグ: 評価器が同じスコープの constexpr しか見ず、外側のスコープの constexpr を参照できなかった
    /// （`constexpr: A(1); func: f() { constexpr: B(A + 1); }` が `'A' is not a compile-time constant`）。
    /// テンプレートの constexpr パラメータに渡した識別子も、本体のスコープの外にあるので引けなかった。
    /// 解決策: 式の中の名前と同じ規則で引く。同じスコープで名前の候補を順に試し（constexpr は遅延評価し、
    /// alias は参照先の名前でやり直し、変数・関数は定数ではないのでエラー）、無ければ外側のスコープを
    /// `ConstexprNameSource` で引く。
    fn resolve_name(
        &mut self,
        name: &str,
        namespace: &[String],
        location: usize,
    ) -> Result<Option<i64>, Vec<CodeParseError>> {
        let not_constant = || {
            vec![code_parse_error!(
                location,
                format!("'{}' is not a compile-time constant", name)
            )]
        };
        // たどった alias の登録名（巡回の検出用）
        let mut visited_aliases: BTreeSet<String> = BTreeSet::new();
        let mut current_name = name.to_string();
        let mut current_namespace = namespace.to_vec();
        'restart: loop {
            for candidate in self.candidate_names(&current_namespace, &current_name) {
                if self.raw.contains_key(candidate.as_str()) {
                    return self.evaluate_by_name(&candidate).map(Some);
                }
                match self.names.lookup_same_scope(&candidate) {
                    SameScopeName::Alias(target) => {
                        // alias の参照先は、alias を宣言した名前空間から探す
                        current_namespace = namespace_of(&candidate);
                        if !visited_aliases.insert(candidate) {
                            return Err(vec![code_parse_error!(
                                location,
                                NameError::CircularAlias.message(name)
                            )]);
                        }
                        current_name = target;
                        continue 'restart;
                    }
                    SameScopeName::NotConstant => return Err(not_constant()),
                    SameScopeName::NotFound => {}
                }
            }
            return match self.names.lookup_outer(&current_namespace, &current_name) {
                OuterName::Constant(value) => Ok(Some(value)),
                OuterName::NotConstant => Err(not_constant()),
                OuterName::NotFound => Ok(None),
                OuterName::Error(message) => Err(vec![code_parse_error!(location, message)]),
            };
        }
    }

    /// 式形式の constexpr の式を再帰的に評価する
    ///
    /// `namespace` は式を書いた constexpr の名前空間（スコープからの相対）。
    fn evaluate_expr(
        &mut self,
        expr: &LocatedExpression,
        namespace: &[String],
    ) -> Result<i64, Vec<CodeParseError>> {
        let loc = expr.location.start;
        match &expr.expression {
            Expression::Factor(n) => Ok(*n),
            Expression::Variable(name) => {
                self.resolve_name(name, namespace, loc)?.ok_or_else(|| {
                    vec![code_parse_error!(
                        loc,
                        format!("'{}' is not a compile-time constant", name)
                    )]
                })
            }
            Expression::Operation1(op, inner) => match op {
                Operator1::Negative => Ok(self.evaluate_expr(inner, namespace)?.wrapping_neg()),
                Operator1::LogicalNot => Ok(pure_eval::bool_to_int(
                    self.evaluate_expr(inner, namespace)? == 0,
                )),
                _ => Err(vec![code_parse_error!(
                    loc,
                    "Ref/Deref is not allowed in constexpr expression"
                )]),
            },
            Expression::Operation2(op, l, r) => match op {
                Operator2::Assign
                | Operator2::PlusAssign
                | Operator2::MinusAssign
                | Operator2::MultiplyAssign
                | Operator2::DivideAssign
                | Operator2::ModuloAssign => Err(vec![code_parse_error!(
                    loc,
                    "assignment is not allowed in constexpr expression"
                )]),
                Operator2::LogicalAnd => {
                    // 短絡評価: 左辺が0なら右辺を評価しない
                    if self.evaluate_expr(l, namespace)? == 0 {
                        return Ok(0);
                    }
                    Ok(pure_eval::bool_to_int(
                        self.evaluate_expr(r, namespace)? != 0,
                    ))
                }
                Operator2::LogicalOr => {
                    // 短絡評価: 左辺が非0なら右辺を評価しない
                    if self.evaluate_expr(l, namespace)? != 0 {
                        return Ok(1);
                    }
                    Ok(pure_eval::bool_to_int(
                        self.evaluate_expr(r, namespace)? != 0,
                    ))
                }
                _ => {
                    // Plus, Minus, Multiply, Divide, Modulo, 比較演算
                    let lv = self.evaluate_expr(l, namespace)?;
                    let rv = self.evaluate_expr(r, namespace)?;
                    pure_eval::eval_binary_pure(op, lv, rv).ok_or_else(|| {
                        vec![code_parse_error!(
                            loc,
                            "division by zero in constexpr expression"
                        )]
                    })
                }
            },
            _ => Err(vec![code_parse_error!(
                loc,
                "expression is not compile-time evaluable in constexpr"
            )]),
        }
    }

    /// constexpr の定義の式（式形式・ブロック形式）を評価する
    ///
    /// constexpr の定義と、変数の宣言の配列サイズ `[式]` の両方で使う。`namespace` は式を書いた名前空間
    /// （スコープからの相対）。
    fn evaluate_definition(
        &mut self,
        expr: &LocatedExpression,
        namespace: &[String],
    ) -> Result<i64, Vec<CodeParseError>> {
        match &expr.expression {
            Expression::Block(stmts) => {
                // ブロック形式: base/constexpr_eval で評価する。ブロックのローカル変数に無い名前は、
                // 式形式と同じ探索で引く。
                // バグ: ブロック形式は評価済みの constexpr の表だけを見ていたため、名前の順で後に評価される
                // 同じスコープの constexpr（`constexpr: Z(2); constexpr: B { Z * 3; };` の `Z`）を参照できなかった。
                // 解決策: 未評価の constexpr はここで再帰的に評価する（巡回は `evaluating` で検出する）
                let mut env = constexpr_eval::ConstexprEnv::new(|name: &str, location: usize| {
                    self.resolve_name(name, namespace, location)
                });
                // 位置の無いエラー（最上位のブロックが値を持たない）には、ブロックの位置を付ける
                constexpr_eval::eval_constexpr_block(stmts, &mut env)
                    .map_err(|errors| super::with_default_location(errors, expr.location.start))
            }
            _ => self.evaluate_expr(expr, namespace),
        }
    }

    /// 同じスコープの constexpr を登録名で評価する（評価済みならその値。巡回参照検知付き）
    fn evaluate_by_name(&mut self, name: &str) -> Result<i64, Vec<CodeParseError>> {
        if let Some(&v) = self.resolved.get(name) {
            return Ok(v);
        }
        // NOTE: 呼び出し元はすべて raw にある名前で呼ぶので、undefined は防御的な検査
        let raw = self.raw;
        let Some(expr) = raw.get(name) else {
            return Err(vec![code_parse_error!(format!(
                "undefined constexpr: '{}'",
                name
            ))]);
        };
        if self.evaluating.contains(name) {
            return Err(vec![code_parse_error!(
                expr.location.start,
                format!(
                    "circular constexpr reference detected: '{}' is part of a cyclic definition",
                    name
                )
            )]);
        }
        let namespace = namespace_of(name);
        self.evaluating.insert(name.to_string());
        let result = self.evaluate_definition(expr, &namespace);
        // 評価に失敗しても「評価中」から外す（別の constexpr から参照されたときに、巡回と誤って報告しない）
        self.evaluating.remove(name);
        let value = result?;
        self.resolved.insert(name.to_string(), value);
        Ok(value)
    }
}

/// 変数の宣言の配列サイズの式 `[式]`。宣言したスコープの constexpr と同じ規則で評価する
pub(super) struct ArraySizeExpr<'e> {
    /// 変数の登録名（名前空間内ならマングル名）。式の名前を探す名前空間を求めるのに使う
    pub registered_name: &'e str,
    pub expr: &'e LocatedExpression,
}

/// 1 つのスコープのコンパイル時定数の評価結果
pub(super) struct ConstexprResults {
    /// constexpr の表（登録名 → 値）
    pub constants: BTreeMap<String, i64>,
    /// 配列サイズの式の値（`collect_constexpr_table` に渡した `array_sizes` と同じ順）
    pub array_sizes: Vec<i64>,
}

/// ステートメント列から constexpr 定義を収集して評価し、定数テーブルを返す。
/// 同じ評価器で、変数の宣言の配列サイズの式 `array_sizes` も評価して返す。
///
/// `names` は、同じスコープの constexpr 以外の名前（同じスコープの alias・変数・関数、外側のスコープの宣言）を
/// 引く手段。同じスコープの変数・関数の登録が済んでから呼ぶ。
/// 同じスコープの constexpr の重複・他の宣言との同名は `name_conflict` が検査する。
pub(super) fn collect_constexpr_table(
    statements: &[LocatedStatement],
    import_table: &BTreeMap<String, BTreeMap<String, String>>,
    names: &dyn ConstexprNameSource,
    array_sizes: &[ArraySizeExpr],
) -> Result<ConstexprResults, Vec<CodeParseError>> {
    // 全ての constexpr を収集（名前空間内のものをマングル名で含む）
    let mut raw: BTreeMap<String, Box<LocatedExpression>> = BTreeMap::new();
    collect_constexpr_raw(statements, "", &mut raw);

    // NOTE: constexpr が無くても、配列サイズの式（外側のスコープの constexpr を使うもの）は評価する
    if raw.is_empty() && array_sizes.is_empty() {
        return Ok(ConstexprResults {
            constants: BTreeMap::new(),
            array_sizes: Vec::new(),
        });
    }

    // 各 constexpr を遅延評価
    let mut evaluator = ConstexprEvaluator {
        raw: &raw,
        import_table,
        names,
        resolved: BTreeMap::new(),
        evaluating: BTreeSet::new(),
    };
    let mut errors: Vec<CodeParseError> = Vec::new();
    for name in raw.keys() {
        if let Err(mut errs) = evaluator.evaluate_by_name(name) {
            errors.append(&mut errs);
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    // 配列サイズの式は名前を持たないので、巡回の検知（`evaluating`）には入れない。
    // 式から参照した constexpr の巡回は、上の評価で検知済み
    let mut size_values = Vec::with_capacity(array_sizes.len());
    for size in array_sizes {
        match evaluator.evaluate_definition(size.expr, &namespace_of(size.registered_name)) {
            Ok(value) => size_values.push(value),
            Err(mut errs) => errors.append(&mut errs),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(ConstexprResults {
        constants: evaluator.resolved,
        array_sizes: size_values,
    })
}

/// 名前空間を再帰的に探索し、constexpr の生式マップに収集する
///
/// `ns_prefix` が空の場合は名前をそのまま、非空の場合は `{ns_prefix}{name}` でマングル
fn collect_constexpr_raw(
    statements: &[LocatedStatement],
    ns_prefix: &str,
    raw: &mut BTreeMap<String, Box<LocatedExpression>>,
) {
    for located_stat in statements {
        match &located_stat.statement {
            Statement::ConstexprDeclaration(name, expr) => {
                let mangled = format!("{}{}", ns_prefix, name);
                raw.insert(mangled, expr.clone());
            }
            Statement::NamespaceDeclaration(ns_name, body) => {
                let sub_prefix = format!("{}{}$", ns_prefix, ns_name);
                collect_constexpr_raw(body, &sub_prefix, raw);
            }
            _ => {}
        }
    }
}
