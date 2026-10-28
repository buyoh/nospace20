//! # 文の変換（ExecStatement 生成）
//!
//! `analyze_internal_with_parent` の Pass 2 で行われる文変換ロジック。
//! 各 `Statement` バリアントを `ExecStatement` に変換する。

use std::collections::BTreeMap;

use crate::{
    base::{CodeParseError, SourceLocation},
    code_parse_error,
    tree_parser::{LocatedExpression, LocatedStatement, Operator2, Statement},
};

use super::{
    analysis_tables::AnalysisTables,
    exec_context::ExecUnit,
    expression::convert_to_exec_expression_with_resolver,
    scope::{Identifier, ScopeBuilder, ScopeResolver, ScopeType},
    types::{
        infer_block_type, Block, ConditionMode, ExecExpression, ExecStatement, IdentifierRef,
        LocatedExecStatement, ValueType,
    },
};

/// Pass 2: 文リストを ExecStatement リストに変換する
///
/// `analyze_internal_with_parent` の Pass 2 処理をまとめた関数。
/// スコープの構築（Pass 0/1a/1b）は呼び出し元で完了している前提。
///
/// # Arguments
/// - `statements` - 変換対象の AST 文リスト
/// - `scope_type` - 現在のスコープ種別（Root / Function / Block）
/// - `scope` - 構築中のスコープ（static 初期化文付加のため）
/// - `resolver` - 識別子解決器
/// - `tables` - 全スコープで共有する表（グローバル関数表等）
pub(super) fn convert_to_exec_statements(
    statements: &Vec<LocatedStatement>,
    scope_type: ScopeType,
    scope: &mut ScopeBuilder,
    resolver: &ScopeResolver,
    tables: &mut AnalysisTables,
) -> Result<Vec<LocatedExecStatement>, Vec<CodeParseError>> {
    let mut exec_statements = Vec::<LocatedExecStatement>::new();

    for located_stat in statements {
        let stat = &located_stat.statement;
        let loc = &located_stat.location;
        match stat {
            Statement::VariableDeclaration(name, init, is_static_explicit, _, _, type_annot) => {
                // バグ: 名前の解決は alias・constexpr を変数より先に探すため、alias・constexpr と同名の変数を
                // 宣言しても名前で参照できなかった（`constexpr: C(3); { let: C(5); C }` が 3）。
                // repeat のカウンタは脱糖された `let:` で隠れた変数を宣言し、条件・`+= 1` は alias の指す先を
                // 読み書きしていた。解決策: 宣言の時点で、名前が alias・constexpr に解決されるならエラーにする
                check_variable_name_conflict(resolver, name, loc.start)?;
                let (var_ref, var_type) =
                    super::expression::resolve_variable_or_error(resolver, name, name, loc.start)?;
                // static 変数の初期化子は __main の前に実行されるので、新しい実行単位として変換する
                // （初期化子の外の非 static 変数・return・外のループへの break / continue を禁止する）。
                // 左辺（static 変数自身）は元のリゾルバで変換する
                let static_init_resolver =
                    is_static_explicit.then(|| resolver.for_static_initializer());
                let init_resolver = static_init_resolver.as_ref().unwrap_or(resolver);

                if let ValueType::Struct(struct_idx) = var_type.clone() {
                    if let crate::tree_parser::Expression::Operation2(
                        Operator2::Assign,
                        _,
                        rhs_expr,
                    ) = &init.expression
                    {
                        if let crate::tree_parser::Expression::StructLiteral(_, args) =
                            &rhs_expr.expression
                        {
                            let struct_def =
                                resolver.get_struct_definition(struct_idx).ok_or_else(|| {
                                    vec![code_parse_error!(loc.start, "unknown struct type")]
                                })?;
                            let mut init_statements = Vec::new();
                            let mut value_exprs = Vec::new();
                            let mut arg_index = 0usize;

                            for field in &struct_def.fields {
                                match &field.value_type {
                                    ValueType::Int | ValueType::Ref(_) => {
                                        let expr = args.get(arg_index).ok_or_else(|| {
                                            vec![code_parse_error!(
                                                loc.start,
                                                "struct initializer has too few values"
                                            )]
                                        })?;
                                        let exec_expr = convert_to_exec_expression_with_resolver(
                                            &Box::new(expr.clone()),
                                            init_resolver,
                                            tables,
                                        )?;
                                        super::expression::require_int_type(
                                            &exec_expr,
                                            tables.functions.return_types(),
                                        )?;
                                        // フィールドの値は、変更前と同じく配列（先頭要素）も受け付ける
                                        super::expression::check_assignable_type(
                                            &field.value_type,
                                            &exec_expr
                                                .infer_type(tables.functions.return_types())
                                                .as_value_type(),
                                            loc.start,
                                        )?;
                                        value_exprs.push(exec_expr);
                                        arg_index += 1;
                                    }
                                    ValueType::Array(_, size) => {
                                        for _ in 0..*size {
                                            let expr = args.get(arg_index).ok_or_else(|| {
                                                vec![code_parse_error!(
                                                    loc.start,
                                                    "struct initializer has too few values"
                                                )]
                                            })?;
                                            let exec_expr =
                                                convert_to_exec_expression_with_resolver(
                                                    &Box::new(expr.clone()),
                                                    init_resolver,
                                                    tables,
                                                )?;
                                            super::expression::require_int_type(
                                                &exec_expr,
                                                tables.functions.return_types(),
                                            )?;
                                            value_exprs.push(exec_expr);
                                            arg_index += 1;
                                        }
                                    }
                                    ValueType::Struct(nested_idx) => {
                                        let expr = args.get(arg_index).ok_or_else(|| {
                                            vec![code_parse_error!(
                                                loc.start,
                                                "struct initializer has too few values"
                                            )]
                                        })?;
                                        if let crate::tree_parser::Expression::StructLiteral(
                                            _,
                                            nested_args,
                                        ) = &expr.expression
                                        {
                                            let nested_def = resolver
                                                .get_struct_definition(*nested_idx)
                                                .ok_or_else(|| {
                                                    vec![code_parse_error!(
                                                        loc.start,
                                                        "unknown struct type"
                                                    )]
                                                })?;
                                            let mut nested_index = 0usize;
                                            for nested_field in &nested_def.fields {
                                                // 配列のフィールドは要素ごと（要素は int）、それ以外は 1 つの値
                                                let (count, value_type) =
                                                    match &nested_field.value_type {
                                                        ValueType::Array(_, size) => {
                                                            (*size, ValueType::Int)
                                                        }
                                                        other => (1, other.clone()),
                                                    };
                                                for _ in 0..count {
                                                    let nested_expr = nested_args
                                                        .get(nested_index)
                                                        .ok_or_else(|| {
                                                            vec![code_parse_error!(
                                                                loc.start,
                                                                "nested struct initializer has too few values"
                                                            )]
                                                        })?;
                                                    let exec_expr =
                                                        convert_to_exec_expression_with_resolver(
                                                            &Box::new(nested_expr.clone()),
                                                            init_resolver,
                                                            tables,
                                                        )?;
                                                    super::expression::require_int_type(
                                                        &exec_expr,
                                                        tables.functions.return_types(),
                                                    )?;
                                                    super::expression::check_assignable_type(
                                                        &value_type,
                                                        &exec_expr
                                                            .infer_type(
                                                                tables.functions.return_types(),
                                                            )
                                                            .as_value_type(),
                                                        loc.start,
                                                    )?;
                                                    value_exprs.push(exec_expr);
                                                    nested_index += 1;
                                                }
                                            }
                                            if nested_index != nested_args.len() {
                                                return Err(vec![code_parse_error!(
                                                    loc.start,
                                                    "nested struct initializer has too many values"
                                                )]);
                                            }
                                            arg_index += 1;
                                        } else {
                                            return Err(vec![code_parse_error!(
                                                loc.start,
                                                "struct field initializer must be struct literal"
                                            )]);
                                        }
                                    }
                                    ValueType::Void => {
                                        return Err(vec![code_parse_error!(
                                            loc.start,
                                            "struct field cannot be void"
                                        )]);
                                    }
                                }
                            }

                            if arg_index != args.len() {
                                return Err(vec![code_parse_error!(
                                    loc.start,
                                    "struct initializer has too many values"
                                )]);
                            }

                            for (i, value_expr) in value_exprs.into_iter().enumerate() {
                                let lhs = super::expression::make_located_exec(
                                    super::types::ExecExpression::ArrayAccess(
                                        var_ref,
                                        super::expression::make_located_exec(
                                            super::types::ExecExpression::Factor(i as i64),
                                            &init.location,
                                        ),
                                        struct_def.total_size,
                                    ),
                                    &init.location,
                                );
                                let assign_expr = super::expression::make_located_exec(
                                    super::types::ExecExpression::Operation2(
                                        Operator2::Assign,
                                        lhs,
                                        value_expr,
                                    ),
                                    &init.location,
                                );
                                init_statements.push(LocatedExecStatement {
                                    statement: ExecStatement::Expression(assign_expr),
                                    location: loc.clone(),
                                });
                            }

                            if *is_static_explicit {
                                tables.static_init_statements.extend(init_statements);
                            } else {
                                exec_statements.extend(init_statements);
                            }
                            continue;
                        } else {
                            return Err(vec![code_parse_error!(
                                loc.start,
                                "struct variable must be initialized with struct literal"
                            )]);
                        }
                    }
                }

                // 配列の初期化リスト・文字列初期化子: 要素ごとの代入に展開する
                if let crate::tree_parser::Expression::Operation2(Operator2::Assign, _, rhs_expr) =
                    &init.expression
                {
                    if let crate::tree_parser::Expression::ArrayInitializer(values) =
                        &rhs_expr.expression
                    {
                        let init_statements = expand_array_initializer(
                            var_ref,
                            &var_type,
                            values,
                            loc,
                            init_resolver,
                            tables,
                        )?;
                        if *is_static_explicit {
                            tables.static_init_statements.extend(init_statements);
                        } else {
                            exec_statements.extend(init_statements);
                        }
                        continue;
                    }
                }

                // 初期化式を変換（変数宣言自体はパス1で完了）
                // final 変数の初期化代入は再代入ブロックの対象外にするため、
                // init_expr のトップレベルの Assign を分解して直接構築する
                let exec_init = if let crate::tree_parser::Expression::Operation2(
                    Operator2::Assign,
                    lhs_expr,
                    rhs_expr,
                ) = &init.expression
                {
                    // 初期化代入: rhs のみ変換し、Assign を直接構築（final チェックなし）
                    let exec_rhs =
                        convert_to_exec_expression_with_resolver(rhs_expr, init_resolver, tables)?;
                    super::expression::require_int_type(
                        &exec_rhs,
                        tables.functions.return_types(),
                    )?;
                    // バグ修正: 以前は左辺（宣言した名前）を通常の式として変換していたため、外側に同名の
                    // constexpr があると左辺が Factor になって初期化が消え（WS コンパイラが黙って捨てていた）、
                    // 同名の alias があると alias の指す先を書き換えていた。
                    // 解決済みの宣言した変数そのものを左辺にする（配列の初期化リストと同じ）
                    let exec_lhs = super::expression::make_located_exec(
                        ExecExpression::Variable(var_ref, var_type.clone()),
                        &lhs_expr.location,
                    );
                    super::expression::make_located_exec(
                        super::types::ExecExpression::Operation2(
                            Operator2::Assign,
                            exec_lhs,
                            exec_rhs,
                        ),
                        &init.location,
                    )
                } else {
                    // 初期値なし（Factor(0)）の場合は通常変換
                    convert_to_exec_expression_with_resolver(init, init_resolver, tables)?
                };
                if let Some(type_spec) = type_annot {
                    let expected = super::expression::resolve_type_spec(type_spec, resolver)?;
                    let actual = exec_init.infer_type(tables.functions.return_types());
                    if matches!(var_type, ValueType::Struct(_))
                        && matches!(exec_init.expression, ExecExpression::Factor(0))
                    {
                        // struct default initialization (zeroed)
                    } else {
                        super::expression::check_assignable_type(&expected, &actual, loc.start)?;
                    }
                }

                let exec_stmt = ExecStatement::Expression(exec_init);
                let located = LocatedExecStatement {
                    statement: exec_stmt,
                    location: loc.clone(),
                };
                // static 変数の初期化式は分離する
                // - ルートスコープ: static 変数の初期化は非 static より先に実行
                // - 関数スコープ: static 変数の初期化は main 前に1回だけ実行
                if *is_static_explicit {
                    tables.static_init_statements.push(located);
                } else {
                    exec_statements.push(located);
                }
            }
            Statement::StructDeclaration(_, _) => {}
            Statement::FunctionDeclaration(name, args, block, _return_type_annot) => {
                // 名前空間プレフィックスを適用したマングル名でパス1aの登録内容を取得
                let mangled_name = format!("{}{}", resolver.current_ns_prefix(), name);
                let global_idx = if let Some(Identifier::Function(info)) =
                    scope.identifier_map.get(&mangled_name)
                {
                    info.0
                } else {
                    panic!("internal error: function '{}' should be pre-registered in pass 1a (mangled: '{}')", name, mangled_name);
                };

                // 関数本体を解析（親resolverを渡してグローバル変数を参照可能にする）
                // グローバル関数表を共有する。関数インデックスは return の型検査に使う
                let (s, es) = super::analyze_internal_with_parent(
                    block,
                    ScopeType::Function {
                        func_index: global_idx,
                    },
                    Some(super::InitialVars {
                        vars: args.clone(),
                        declaration_location: loc.start,
                    }),
                    Some(resolver),
                    &mut *tables,
                )?;
                let built_scope = s.build();

                // 引数のインデックスを事前計算（最適化）
                let arg_indices: Vec<usize> = args
                    .iter()
                    .map(|(arg_name, _)| {
                        *built_scope
                            .variable_indices
                            .get(arg_name)
                            .expect("argument must be registered as variable")
                    })
                    .collect();

                // 関数の戻り値型はパス1aで決定済み（define は戻り値型を変えない）
                tables.functions.define(
                    global_idx,
                    arg_indices,
                    Block {
                        scope: built_scope,
                        statements: es,
                    },
                );
            }
            Statement::Return(e) => {
                let func_index = return_target_function(resolver, loc.start)?;
                match e {
                    Some(expr) => {
                        let exec_e =
                            convert_to_exec_expression_with_resolver(expr, resolver, tables)?;
                        // return: の式は Int でなければならない
                        super::expression::require_int_type(
                            &exec_e,
                            tables.functions.return_types(),
                        )?;
                        exec_statements.push(LocatedExecStatement {
                            statement: ExecStatement::Return(Some(exec_e)),
                            location: loc.clone(),
                        });
                    }
                    None => {
                        // void return: 関数が int 型（return: expr; がある）場合はエラー
                        // バグ: 関数インデックスを解析コンテキスト（当時の AnalyzeContext）から取っていたため、ブロック・for-init の中では
                        // None になり、int の関数の `return:;` が検査されずに 0 を返していた。
                        // 解決策: 実行文脈（ブロックにも引き継がれる）の関数インデックスで検査する。
                        if *tables.functions.return_type(func_index) != ValueType::Void {
                            return Err(vec![code_parse_error!(
                                loc.start,
                                "semantic error: return without value in non-void function"
                            )]);
                        }
                        exec_statements.push(LocatedExecStatement {
                            statement: ExecStatement::Return(None),
                            location: loc.clone(),
                        });
                    }
                }
            }
            Statement::Expression(e) => {
                // ルートスコープでも式文を許可（グローバル変数の初期化式）
                // 式文は void 型でも OK（値は捨てられる）
                exec_statements.push(LocatedExecStatement {
                    statement: ExecStatement::Expression(convert_to_exec_expression_with_resolver(
                        e, resolver, tables,
                    )?),
                    location: loc.clone(),
                });
            }
            Statement::Continue => {
                check_loop_control(resolver, "continue", loc.start)?;
                exec_statements.push(LocatedExecStatement {
                    statement: ExecStatement::Continue,
                    location: loc.clone(),
                });
            }
            Statement::Break => {
                check_loop_control(resolver, "break", loc.start)?;
                exec_statements.push(LocatedExecStatement {
                    statement: ExecStatement::Break,
                    location: loc.clone(),
                });
            }
            Statement::While(expr, stat) => {
                if let ScopeType::Root = scope_type {
                    return Err(vec![code_parse_error!(
                        loc.start,
                        "semantic error: while statement outside of function"
                    )]);
                }
                // 条件・本体はループの内側（WS コンパイラも条件の前にループのラベルを積む）
                let loop_resolver = resolver.for_loop_body();
                let exec_cond =
                    convert_to_exec_expression_with_resolver(expr, &loop_resolver, tables)?;
                // void 型の式は条件式に使用不可
                super::expression::require_int_type(&exec_cond, tables.functions.return_types())?;
                let (s, es) = super::analyze_block_for_expression(stat, &loop_resolver, tables)?;
                exec_statements.push(LocatedExecStatement {
                    statement: ExecStatement::While(
                        ConditionMode::NonZero,
                        exec_cond,
                        Block {
                            scope: s.build(),
                            statements: es,
                        },
                    ),
                    location: loc.clone(),
                });
            }
            Statement::For(init_stmts, cond_stmts, step_stmts, body_stmts) => {
                if let ScopeType::Root = scope_type {
                    return Err(vec![code_parse_error!(
                        loc.start,
                        "semantic error: for statement outside of function"
                    )]);
                }

                // Step 1: init ブロックを解析（現在のスコープの子として）
                // init スコープには for ループ変数が含まれる。init はループの外（実行文脈はそのまま）
                // バグ: 以前は func_global_index=None を渡して for-init の中の return の型検査を飛ばしており、
                // int の関数の for-init の `return:;` が通っていた。
                // 解決策: return の型検査を実行文脈（ブロックにも引き継がれる）で行う。
                let (init_sb, init_es) = super::analyze_internal_with_parent(
                    init_stmts,
                    ScopeType::Block,
                    None,
                    Some(resolver),
                    &mut *tables,
                )?;
                let init_scope = init_sb.build();

                // Step 2: for スコープのリゾルバを構築
                // 現在のスコープに init スコープを重ねることで、
                // cond/step/body から init 変数を scope_depth=1 でアクセス可能にする
                // cond・step・body はループの内側（WS コンパイラも cond の前にループのラベルを積む）
                let mut for_resolver = super::scope::ScopeResolver {
                    scope_stack: resolver.scope_stack.clone(),
                    namespace_prefix: resolver.namespace_prefix.clone(),
                    import_table: resolver.import_table.clone(),
                    exec: resolver.exec.in_loop(),
                };
                // for-init スコープの constexpr は展開済みのため、空のテーブルを渡す
                let for_init_empty_constexpr: BTreeMap<String, i64> = BTreeMap::new();
                // for-init スコープの alias は展開済みのため、空のテーブルを渡す
                let for_init_empty_alias: BTreeMap<String, String> = BTreeMap::new();
                for_resolver.enter_scope(
                    &init_scope.variable_indices,
                    &init_scope.variable_name_to_var_index,
                    &init_scope.variables,
                    &init_scope.identifier_map,
                    &for_init_empty_constexpr,
                    &for_init_empty_alias,
                    &init_scope.struct_definitions,
                    &init_scope.struct_name_to_index,
                    false,
                );

                // Step 3: cond ブロックを解析
                let (cond_sb, cond_es) =
                    super::analyze_block_for_expression(cond_stmts, &for_resolver, tables)?;
                let cond_scope = cond_sb.build();

                // 条件ブロックの型チェック: 最後の式が int 型でなければならない
                let temp_cond_block = Block {
                    scope: cond_scope,
                    statements: cond_es,
                };
                if !infer_block_type(&temp_cond_block, tables.functions.return_types()).is_scalar()
                {
                    return Err(vec![code_parse_error!(
                        loc.start,
                        "semantic error: for condition block must end with an int-typed expression"
                    )]);
                }
                let Block {
                    scope: cond_scope,
                    statements: cond_es,
                } = temp_cond_block;

                // Step 4: step ブロックを解析
                let (step_sb, step_es) =
                    super::analyze_block_for_expression(step_stmts, &for_resolver, tables)?;

                // Step 5: body ブロックを解析
                let (body_sb, body_es) =
                    super::analyze_block_for_expression(body_stmts, &for_resolver, tables)?;

                exec_statements.push(LocatedExecStatement {
                    statement: ExecStatement::For(
                        Block {
                            scope: init_scope,
                            statements: init_es,
                        },
                        ConditionMode::NonZero,
                        Block {
                            scope: cond_scope,
                            statements: cond_es,
                        },
                        Block {
                            scope: step_sb.build(),
                            statements: step_es,
                        },
                        Block {
                            scope: body_sb.build(),
                            statements: body_es,
                        },
                    ),
                    location: loc.clone(),
                });
            }
            Statement::ConstexprDeclaration(_, _) => {
                // コンパイル時定数はパス0で処理済み。ExecStatement は生成しない
            }
            Statement::AliasIdentifier(_, _) => {
                // エイリアスはパス0で処理済み。ExecStatement は生成しない
            }
            Statement::NamespaceDeclaration(ns_name, body) => {
                // 名前空間ブロック: スコープを作成せずに本体をフラット化して処理する。
                // リゾルバに名前空間プレフィックスを追加してボディ内の識別子解決を名前空間対応にする。
                let ns_resolver = super::scope::ScopeResolver {
                    scope_stack: resolver.scope_stack.clone(),
                    namespace_prefix: {
                        let mut prefix = resolver.namespace_prefix.clone();
                        prefix.push(ns_name.clone());
                        prefix
                    },
                    import_table: resolver.import_table.clone(),
                    exec: resolver.exec,
                };
                let body_stmts =
                    convert_to_exec_statements(body, scope_type, scope, &ns_resolver, tables)?;
                // ns_resolver は再入不可のため明示的にクリーンアップは不要
                let _ = ns_resolver;
                exec_statements.extend(body_stmts);
            }
            Statement::TemplateFunctionDefinition { .. } => {
                // テンプレート定義はプレパスで処理済み（expand_template_instantiations 参照）
                // ExecStatement は生成しない
            }
            Statement::AliasInstantiation { .. } => {
                // テンプレートインスタンス化はプレパスで FunctionDeclaration に展開済み
                // ExecStatement は生成しない
            }
            Statement::ImportDeclaration { .. } => {
                // import 宣言は Pass 0 で解決済み。ExecStatement は生成しない
            }
            Statement::Invalid(_) => (),
        }
    }

    Ok(exec_statements)
}

/// 変数（関数の引数を含む）の名前が、宣言する位置で alias・constexpr に解決されないか検査する
///
/// 解決される場合、その変数は名前で参照できないのでエラーにする。
pub(super) fn check_variable_name_conflict(
    resolver: &ScopeResolver,
    name: &str,
    location_start: usize,
) -> Result<(), Vec<CodeParseError>> {
    let binding = resolver
        .find_non_variable_binding(name)
        .map_err(|e| vec![code_parse_error!(location_start, e)])?;
    match binding {
        None => Ok(()),
        Some(kind) => Err(vec![code_parse_error!(
            location_start,
            format!(
                "semantic error: variable '{}' conflicts with {} '{}'",
                name,
                kind.kind_name(),
                name
            )
        )]),
    }
}

/// `return` を書ける位置かを確かめ、戻り先の関数のグローバルインデックスを返す
///
/// バグ: スコープの種類（ScopeType::Root）でしか検査しておらず、ルートのブロックや static 変数の初期化子の
/// 中の return が通り、実行時にスタックを壊していた。
/// 解決策: 実行文脈で検査し、関数本体の中だけで許可する。
fn return_target_function(
    resolver: &ScopeResolver,
    location_start: usize,
) -> Result<usize, Vec<CodeParseError>> {
    match resolver.exec.unit {
        ExecUnit::FunctionBody { func_index } => Ok(func_index),
        ExecUnit::RootInit => Err(vec![code_parse_error!(
            location_start,
            "semantic error: return statement outside of function"
        )]),
        ExecUnit::StaticInitializer => Err(vec![code_parse_error!(
            location_start,
            "semantic error: return statement in a static initializer"
        )]),
    }
}

/// `break` / `continue`（`keyword`）を書ける位置か（実行単位の中のループの内側か）を確かめる
///
/// バグ: ルートの直下でしか検査しておらず、関数の中のループの外は WS コンパイラのエラーになり、
/// static 変数の初期化子の中から外のループを指すものは誤ったコードになっていた。
/// 解決策: 実行文脈のループの深さ（実行単位に入ると 0 に戻る）で検査する。
fn check_loop_control(
    resolver: &ScopeResolver,
    keyword: &str,
    location_start: usize,
) -> Result<(), Vec<CodeParseError>> {
    if resolver.exec.loop_depth > 0 {
        return Ok(());
    }
    let message = match resolver.exec.unit {
        ExecUnit::RootInit => format!("semantic error: {} statement outside of function", keyword),
        ExecUnit::FunctionBody { .. } => {
            format!("semantic error: {} statement outside of a loop", keyword)
        }
        // 外側にループがあっても、static の初期化子は __main の前に実行されるので、そのループは指せない
        ExecUnit::StaticInitializer => format!(
            "semantic error: {} statement outside of a loop (a static initializer cannot target a loop outside it)",
            keyword
        ),
    };
    Err(vec![code_parse_error!(location_start, message)])
}

/// 配列の初期化子（初期化リスト・文字列初期化子）を、要素ごとの代入文 `var[i] = value` に展開する
///
/// 左辺は `convert_to_exec_expression_with_resolver` を通さずに組み立てるので、final の再代入の検査を受けない
/// （宣言の初期化なので、final の配列にも使える）。値は `resolver`（static なら初期化子の文脈）で変換する。
fn expand_array_initializer(
    var_ref: IdentifierRef,
    var_type: &ValueType,
    values: &[Box<LocatedExpression>],
    statement_location: &SourceLocation,
    resolver: &ScopeResolver,
    tables: &mut AnalysisTables,
) -> Result<Vec<LocatedExecStatement>, Vec<CodeParseError>> {
    // パーサは配列の宣言（型は Array）にだけ配列の初期化子を作る
    let ValueType::Array(_, array_size) = var_type else {
        panic!("internal error: array initializer for a non-array variable");
    };
    let mut init_statements = Vec::with_capacity(values.len());
    for (i, value) in values.iter().enumerate() {
        let exec_value = convert_to_exec_expression_with_resolver(value, resolver, tables)?;
        super::expression::require_int_type(&exec_value, tables.functions.return_types())?;
        let lhs = super::expression::make_located_exec(
            ExecExpression::ArrayAccess(
                var_ref,
                super::expression::make_located_exec(
                    ExecExpression::Factor(i as i64),
                    &value.location,
                ),
                *array_size,
            ),
            &value.location,
        );
        init_statements.push(LocatedExecStatement {
            statement: ExecStatement::Expression(super::expression::make_located_exec(
                ExecExpression::Operation2(Operator2::Assign, lhs, exec_value),
                &value.location,
            )),
            location: statement_location.clone(),
        });
    }
    Ok(init_statements)
}
