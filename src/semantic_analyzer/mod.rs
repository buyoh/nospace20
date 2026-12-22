//! # Semantic Analyzer
//!
//! 意味解析器。ASTを実行可能な構造に変換する。
//!
//! ## モジュール構成
//!
//! - `exec_context` : 実行文脈（ExecContext。ルートの初期化・関数本体・static の初期化子とループの深さ）
//! - `function_table` : 意味解析中のグローバル関数表（FunctionTable 構造体）
//! - `program`    : 意味解析の結果（Program 構造体。ルートスコープとプログラム全体の表）
//! - `expression` : 式の変換処理（ExecExpression 生成）
//! - `statement`  : 文の変換処理（ExecStatement 生成）
//! - `scope`      : スコープ・識別子解決
//! - `types`      : 中間表現の型定義
//! - `alias`      : エイリアス収集・解決
//! - `analysis_tables` : 全スコープで共有する表（関数表・グローバル領域の割り当て・static の初期化文）
//! - `constexpr`  : コンパイル時定数
//! - `entry_point` : エントリポイント（ルートの `__main`）の検索と検証
//! - `name_conflict` : 同じスコープの名前の重複の検査（constexpr・alias と他の宣言）
//! - `template`   : テンプレート展開
//! - `return_analysis` : return 文制御フロー解析
//! - `struct_resolver` : struct 定義の収集・解決

mod alias;
mod analysis_tables;
mod constexpr;
mod entry_point;
mod exec_context;
mod expression;
mod function_table;
mod name_conflict;
mod place;
mod program;
mod return_analysis;
mod scope;
mod statement;
mod struct_resolver;
mod template;
mod types;

use std::collections::{BTreeMap, BTreeSet};

use alias::collect_alias_map;
use analysis_tables::AnalysisTables;
use constexpr::{collect_constexpr_table, ArraySizeExpr, ScopeNameSource};
use return_analysis::{guarantees_return, has_return_statement};
use scope::{FunctionIndex, Identifier, ScopeBuilder, ScopeResolver, ScopeType};
use struct_resolver::collect_struct_declarations;
use template::expand_template_instantiations;

use crate::{
    base::CodeParseError,
    code_parse_error,
    tree_parser::{
        ArraySize, LocatedExpression as AstLocatedExpression, LocatedStatement, Statement, TypeSpec,
    },
};

// tests.rs が `use super::*;` でこれらの型を使用するため、テスト時のみインポートする
#[cfg(test)]
#[allow(unused_imports)]
use crate::tree_parser::{Expression, LocatedExpression, Operator1, Operator2};

pub use program::Program;
pub use scope::{Function, Scope};
pub(crate) use types::{
    Block, ConditionMode, ExecExpression, ExecStatement, InternalBuiltinFunctionKind,
    LocatedExecExpression, LocatedExecStatement, Variable,
};
pub use types::{BuiltinFunctionKind, IdentifierRef, ValueType};

/// ブロック式の解析に使用するヘルパー関数。
///
/// 式 (Expression) の中でブロックスコープが出現する場合（If/Block 等）
/// に `analyze_internal_with_parent` を呼び出すための簡易ラッパー。
///
/// 親の関数表を共有するため、ブロック内で宣言した関数も全体の関数表に登録される。
///
/// バグ: 以前は一時的な空の関数表を渡していたため、ブロック内の関数のインデックスが 0 から振られ、
/// 解析後にその表が捨てられた。呼び出しは本来の関数表の別の関数（多くは __main）を指していた。
/// 解決策: 親の関数表（`FunctionTable`）を共有し、ブロック内の関数も全体の関数表に登録する。
///
/// ブロックの値の型が決まるよう、AST の文の列から `Block::ends_with_declaration` も設定して返す。
fn analyze_block_for_expression(
    statements: &Vec<LocatedStatement>,
    parent_resolver: &ScopeResolver,
    tables: &mut AnalysisTables,
) -> Result<Block, Vec<CodeParseError>> {
    let (scope, exec_statements) = analyze_internal_with_parent(
        statements,
        ScopeType::Block,
        None,
        Some(parent_resolver),
        tables,
    )?;
    Ok(Block::from_ast(scope.build(), exec_statements, statements))
}

fn analyze_internal(
    statements: &Vec<LocatedStatement>,
    scope_type: ScopeType,
    tables: &mut AnalysisTables,
) -> Result<(ScopeBuilder, Vec<LocatedExecStatement>), Vec<CodeParseError>> {
    analyze_internal_with_parent(statements, scope_type, None, None, tables)
}

/// 関数本体のスコープに事前登録する変数（関数の引数）
struct InitialVars {
    /// 変数名と型注釈（宣言順）
    vars: Vec<(String, Option<TypeSpec>)>,
    /// 引数を宣言した関数宣言の文の開始位置（引数ごとの位置は AST に無いので、エラー位置に使う）
    declaration_location: usize,
}

/// 初期変数と親のリゾルバを指定して解析する
///
/// - `statements`      : 解析対象の文リスト
/// - `scope_type`      : スコープ種別（Root / Function / Block）
/// - `initial_vars`    : 事前登録する変数（関数の引数。関数本体以外は None）
/// - `parent_resolver` : 親スコープのリゾルバ（None = ルートスコープ）
/// - `tables`          : 全スコープで共有する表
fn analyze_internal_with_parent(
    statements: &Vec<LocatedStatement>,
    scope_type: ScopeType,
    initial_vars: Option<InitialVars>,
    parent_resolver: Option<&ScopeResolver>,
    tables: &mut AnalysisTables,
) -> Result<(ScopeBuilder, Vec<LocatedExecStatement>), Vec<CodeParseError>> {
    // テンプレート関数のインスタンス化を展開するプレパス
    // TemplateFunctionDefinition と AliasInstantiation を FunctionDeclaration に変換する
    let expanded_statements = expand_template_instantiations(statements)?;
    let statements: &Vec<LocatedStatement> = &expanded_statements;

    let mut scope = ScopeBuilder::new();

    if let Some(parent) = parent_resolver {
        if let Some(parent_scope) = parent.scope_stack.last() {
            scope.struct_definitions = parent_scope.struct_definitions.clone();
            scope.struct_name_to_index = parent_scope.struct_name_to_index.clone();
        }
    }

    // グローバル変数は暗黙的に static
    let is_static = matches!(scope_type, ScopeType::Root);
    let is_function_scope = matches!(scope_type, ScopeType::Root | ScopeType::Function { .. });

    // 初期変数を登録（関数の引数）
    let mut initial_arg_names: Vec<String> = Vec::new();
    let mut initial_arg_location = 0usize;
    if let Some(InitialVars {
        vars,
        declaration_location,
    }) = initial_vars
    {
        initial_arg_location = declaration_location;
        for (var_name, type_annot) in vars {
            initial_arg_names.push(var_name.clone());
            let value_type = match type_annot {
                None => ValueType::Int,
                Some(spec) => match spec {
                    TypeSpec::Int => ValueType::Int,
                    _ => {
                        return Err(vec![code_parse_error!(
                            declaration_location,
                            format!("semantic error: argument '{}' must be int type", var_name)
                        )]);
                    }
                },
            };
            scope.add_variable(
                &var_name,
                Variable {
                    slot_index: 0,
                    is_static: false,
                    array_size: None,
                    is_final: false,
                    value_type,
                    global_slot: None,
                },
                declaration_location,
            )?;
        }
    }

    // パス0: import の解決
    let mut import_bundle = collect_import_bundle(statements)?;
    if let Some(parent) = parent_resolver {
        for (ns, member_map) in &parent.import_table {
            let entry = import_bundle.import_table.entry(ns.clone()).or_default();
            for (member, target) in member_map {
                entry
                    .entry(member.clone())
                    .or_insert_with(|| target.clone());
            }
        }
    }

    // パス0: alias（識別子エイリアス）定義の収集
    let mut alias_map_temp = collect_alias_map(statements)?;
    // NOTE: 防御的な検査。collect_import_bundle が同じ名前空間の直接のメンバー（alias を含む）との
    // 衝突を「conflicts with existing declaration」として先に報告するため、ここには到達しない
    for (k, export) in import_bundle.export_aliases {
        if alias_map_temp.contains_key(&k) {
            return Err(vec![code_parse_error!(
                export.location,
                format!("semantic error: duplicate alias definition '{}'", k)
            )]);
        }
        alias_map_temp.insert(k, export.target);
    }

    // パス1a: 構造体定義を収集
    collect_struct_declarations(statements, "", &mut scope)?;

    // パス1b: 関数宣言を先にスキャンして登録（ホイスティング対応）
    // 名前空間内の関数もマングル名で登録する
    // バグ: 関数宣言のスキャンは "" から、パス 2 の参照は親から継承したプレフィックスから名前を作っていたため、
    // 名前空間内の関数の本体（とその中のブロック）で宣言した関数が見つからず panic していた。
    // 解決策: スキャンも親の名前空間プレフィックスから始め、パス 2 と同じ名前で登録する。
    let ns_prefix = parent_resolver
        .map(|p| p.current_ns_prefix())
        .unwrap_or_default();
    scan_function_declarations(statements, &ns_prefix, &mut scope, tables)?;

    // パス1c: 変数宣言収集（ホイスティング対応）
    // 名前空間内の変数もマングル名で登録する
    // 配列サイズが constexpr の式の変数と、グローバル領域に置く static 変数は、constexpr の評価の後に
    // `resolve_variable_sizes` でサイズ・スロットを決める
    let mut deferred_variables: Vec<DeferredVariable> = Vec::new();
    scan_variable_declarations(
        statements,
        "",
        is_static,
        &mut scope,
        &mut deferred_variables,
    )?;

    // 同じスコープの constexpr・alias と、変数（引数を含む）・関数・他の constexpr・alias の重複を検査する
    // （関数の本体の constexpr・alias にはテンプレートの alias パラメータ・自己再帰用に挿入されたものを含む）
    name_conflict::check_same_scope_name_conflicts(statements, &scope.identifier_map)?;

    // constexpr 定義の収集・評価
    // constexpr の式に書いた名前は、式の中の名前と同じ規則（スコープ優先）で引く。同じスコープの変数・関数が
    // 外側の constexpr を隠すことを判定するため、変数・関数の登録（パス 1b・1c）の後に評価する
    // （以前はパス 0 で、同じスコープの constexpr だけを見て評価していた）
    // 変数の宣言の配列サイズ `[式]` も、同じ評価器で（同じスコープの constexpr と同じ規則で）評価する
    let array_size_exprs: Vec<ArraySizeExpr> = deferred_variables
        .iter()
        .filter_map(|deferred| {
            deferred.size_expr.map(|expr| ArraySizeExpr {
                registered_name: &deferred.registered_name,
                expr,
            })
        })
        .collect();
    let constexpr_results = collect_constexpr_table(
        statements,
        &import_bundle.import_table,
        &ScopeNameSource::new(&alias_map_temp, &scope.identifier_map, parent_resolver),
        &array_size_exprs,
    )?;
    let constexpr_table_temp = constexpr_results.constants;
    // 評価結果は array_size_exprs と同じ順。変数（ScopeBuilder::variables の添字）で引けるようにする
    let size_values: BTreeMap<usize, i64> = deferred_variables
        .iter()
        .filter(|deferred| deferred.size_expr.is_some())
        .map(|deferred| deferred.var_index)
        .zip(constexpr_results.array_sizes)
        .collect();
    resolve_variable_sizes(
        &deferred_variables,
        &size_values,
        &mut scope,
        &mut tables.global_slots,
    )?;

    // 変数名からインデックスへのマッピングを先に構築（resolver で使用）
    // 配列サイズを考慮したスロットインデックスを使用
    // ここで合計が usize に収まることを検査する（ScopeBuilder::build() は同じ計算を検査済みとして扱う）
    let slot_layout = scope.compute_slot_layout().map_err(|overflow| {
        vec![code_parse_error!(
            overflow.location,
            format!(
                "semantic error: total size of variables in a scope is too large (at '{}')",
                overflow.var_name
            )
        )]
    })?;
    // ルートの変数の直後から、関数スコープ・ブロックスコープの static 変数を割り当てる
    // （関数・ブロックはルートのパス 2 で解析されるので、必ずこの後に割り当てられる）
    if matches!(scope_type, ScopeType::Root) {
        tables.global_slots.start(slot_layout.variable_count);
    }

    // Variable を Clone するための一時保存（resolver が参照するため）
    // scope.variables をそのまま使用するのではなく、Scope にまとめて後で参照
    // 一旦 temporary_scope を作って参照を保持
    // identifier_map も保持して関数解決に使用
    let temporary_scope = Scope {
        identifier_map: scope.identifier_map.clone(), // 関数解決に必要
        variable_indices: slot_layout.variable_indices,
        variable_name_to_var_index: slot_layout.variable_name_to_var_index,
        variables: scope.variables.clone(), // Clone が必要
        variable_count: slot_layout.variable_count,
        struct_definitions: scope.struct_definitions.clone(),
        struct_name_to_index: scope.struct_name_to_index.clone(),
    };

    // 親のリゾルバを継承して新しいリゾルバを作成
    let mut resolver = if let Some(parent) = parent_resolver {
        // 関数本体は新しい実行単位。ブロックは親の実行文脈を引き継ぐ
        let exec = match scope_type {
            ScopeType::Function { func_index } => {
                exec_context::ExecContext::function_body(func_index, parent.scope_stack.len())
            }
            ScopeType::Root | ScopeType::Block => parent.exec,
        };
        let mut new_resolver = ScopeResolver {
            scope_stack: parent.scope_stack.clone(),
            namespace_prefix: parent.namespace_prefix.clone(),
            import_table: import_bundle.import_table,
            exec,
        };
        new_resolver.enter_scope(
            &temporary_scope.variable_indices,
            &temporary_scope.variable_name_to_var_index,
            &temporary_scope.variables,
            &temporary_scope.identifier_map,
            &constexpr_table_temp,
            &alias_map_temp,
            &temporary_scope.struct_definitions,
            &temporary_scope.struct_name_to_index,
            is_function_scope,
        );
        new_resolver
    } else {
        let mut new_resolver = ScopeResolver::new();
        new_resolver.import_table = import_bundle.import_table;
        new_resolver.enter_scope(
            &temporary_scope.variable_indices,
            &temporary_scope.variable_name_to_var_index,
            &temporary_scope.variables,
            &temporary_scope.identifier_map,
            &constexpr_table_temp,
            &alias_map_temp,
            &temporary_scope.struct_definitions,
            &temporary_scope.struct_name_to_index,
            is_function_scope,
        );
        new_resolver
    };

    // 関数の引数が、名前で引いたときに引数自身に解決されることを確かめる（`let:` の宣言と同じ検査）。
    // バグ: 外側の alias・constexpr と同名の変数の宣言を許したときに引数の検査を削除したため、関数の本体の
    // 中の名前空間の constexpr・alias（登録名が候補とずれ、重複の検査では捕まらない）に引数の名前が黙って
    // 解決されていた（`namespace: A { func: f(c) { namespace: A { constexpr: c(1); } return: c; } }` が 1）。
    // 解決策: 引数も宣言した変数として引き、別の宣言に当たればエラーにする
    for arg_name in &initial_arg_names {
        resolver
            .resolve_declared_variable(arg_name)
            .map_err(|message| vec![code_parse_error!(initial_arg_location, message)])?;
    }

    // パス2: 文の変換（statement モジュールに委譲）
    let exec_statements = statement::convert_to_exec_statements(
        statements, scope_type, &mut scope, &resolver, tables,
    )?;

    resolver.leave_scope();
    Ok((scope, exec_statements))
}

pub fn analyze(root: &Vec<LocatedStatement>) -> Result<Program, Vec<CodeParseError>> {
    let mut tables = AnalysisTables::new();
    let (scope, root_stmts) = analyze_internal(root, ScopeType::Root, &mut tables)?;
    let AnalysisTables {
        functions,
        global_slots,
        static_init_statements,
    } = tables;
    let (global_functions, global_function_names) = functions.into_parts();
    let root_scope = scope.build();
    // グローバル領域 = ルートの変数 + 関数スコープ・ブロックスコープのすべての static 変数
    debug_assert!(global_slots.total() >= root_scope.variable_count);
    let main_function_index = entry_point::find_entry_point(&root_scope, root)?;
    Ok(Program::new(
        root_scope,
        main_function_index,
        global_functions,
        global_function_names,
        static_init_statements,
        root_stmts,
        global_slots.total(),
    ))
}

/// 名前空間の解析中に集めた `import` 宣言 1 件
#[derive(Clone)]
struct ImportDecl {
    /// 宣言がある名前空間（区切りは `$`、ルートは空文字列）
    current_ns: String,
    /// 宣言に書かれた名前空間名（未解決）
    target_ns_name: String,
    is_weak: bool,
    is_export: bool,
    /// `import` 文の開始文字インデックス（エラー位置に使う）
    location: usize,
}

/// import 解決の結果
struct ImportBundle {
    /// 名前空間 → import された名前 → 完全修飾名（`ScopeResolver.import_table` と同じ形）
    import_table: BTreeMap<String, BTreeMap<String, String>>,
    /// export された完全修飾名 → import 元
    export_aliases: BTreeMap<String, ExportAlias>,
}

/// `export import` で export された名前の import 元
struct ExportAlias {
    /// import 元の完全修飾名
    target: String,
    /// export した `import` 文の開始文字インデックス（エラー位置に使う）
    location: usize,
}

/// 位置の無いエラーに `location`（文字インデックス）を付ける。位置のあるエラーはそのまま
fn with_default_location(errors: Vec<CodeParseError>, location: usize) -> Vec<CodeParseError> {
    errors
        .into_iter()
        .map(|mut e| {
            e.code_pointer.get_or_insert(location);
            e
        })
        .collect()
}

fn ns_prefix(ns: &str) -> String {
    if ns.is_empty() {
        String::new()
    } else {
        format!("{}$", ns)
    }
}

fn add_direct_member(members: &mut BTreeMap<String, BTreeSet<String>>, ns: &str, name: &str) {
    members
        .entry(ns.to_string())
        .or_default()
        .insert(name.to_string());
}

fn collect_namespace_info_recursive(
    statements: &[LocatedStatement],
    current_ns: &str,
    known_namespaces: &mut BTreeSet<String>,
    direct_members: &mut BTreeMap<String, BTreeSet<String>>,
    imports: &mut Vec<ImportDecl>,
) {
    for located in statements {
        match &located.statement {
            Statement::VariableDeclaration(name, _, _, _, _, _) => {
                add_direct_member(direct_members, current_ns, name);
            }
            Statement::FunctionDeclaration(name, _, _, _) => {
                add_direct_member(direct_members, current_ns, name);
            }
            Statement::ConstexprDeclaration(name, _) => {
                add_direct_member(direct_members, current_ns, name);
            }
            Statement::AliasIdentifier(name, _) => {
                add_direct_member(direct_members, current_ns, name);
            }
            Statement::ImportDeclaration {
                namespace_name,
                is_weak,
                is_export,
            } => {
                imports.push(ImportDecl {
                    current_ns: current_ns.to_string(),
                    target_ns_name: namespace_name.clone(),
                    is_weak: *is_weak,
                    is_export: *is_export,
                    location: located.location.start,
                });
            }
            Statement::NamespaceDeclaration(ns_name, body) => {
                let sub_ns = if current_ns.is_empty() {
                    ns_name.clone()
                } else {
                    format!("{}${}", current_ns, ns_name)
                };
                known_namespaces.insert(sub_ns.clone());
                collect_namespace_info_recursive(
                    body,
                    &sub_ns,
                    known_namespaces,
                    direct_members,
                    imports,
                );
            }
            _ => {}
        }
    }
}

fn resolve_namespace_name(
    current_ns: &str,
    target: &str,
    known_namespaces: &BTreeSet<String>,
) -> Option<String> {
    if target.contains('$') {
        return known_namespaces
            .contains(target)
            .then(|| target.to_string());
    }

    if current_ns.is_empty() {
        return known_namespaces
            .contains(target)
            .then(|| target.to_string());
    }

    let parts: Vec<&str> = current_ns.split('$').collect();
    for i in (0..=parts.len()).rev() {
        let candidate = if i == 0 {
            target.to_string()
        } else {
            format!("{}${}", parts[..i].join("$"), target)
        };
        if known_namespaces.contains(candidate.as_str()) {
            return Some(candidate);
        }
    }
    None
}

fn collect_import_bundle(
    statements: &[LocatedStatement],
) -> Result<ImportBundle, Vec<CodeParseError>> {
    let mut known_namespaces: BTreeSet<String> = BTreeSet::new();
    let mut direct_members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut imports: Vec<ImportDecl> = Vec::new();

    collect_namespace_info_recursive(
        statements,
        "",
        &mut known_namespaces,
        &mut direct_members,
        &mut imports,
    );

    let mut import_table: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut export_aliases: BTreeMap<String, ExportAlias> = BTreeMap::new();
    let mut seen_imports: BTreeSet<(String, String)> = BTreeSet::new();
    let mut errors: Vec<CodeParseError> = Vec::new();

    for imp in imports {
        let Some(resolved_target_ns) = resolve_namespace_name(
            imp.current_ns.as_str(),
            imp.target_ns_name.as_str(),
            &known_namespaces,
        ) else {
            errors.push(code_parse_error!(
                imp.location,
                format!(
                    "semantic error: undefined namespace '{}'",
                    imp.target_ns_name
                )
            ));
            continue;
        };

        if imp.current_ns == resolved_target_ns {
            errors.push(code_parse_error!(
                imp.location,
                format!(
                    "semantic error: cannot import current namespace '{}'",
                    imp.target_ns_name
                )
            ));
            continue;
        }

        let import_key = (imp.current_ns.clone(), resolved_target_ns.clone());
        if seen_imports.contains(&import_key) {
            errors.push(code_parse_error!(
                imp.location,
                format!(
                    "semantic error: duplicate import of namespace '{}'",
                    imp.target_ns_name
                )
            ));
            continue;
        }
        seen_imports.insert(import_key);

        let source_members = direct_members
            .get(resolved_target_ns.as_str())
            .cloned()
            .unwrap_or_default();
        let local_members = direct_members
            .get(imp.current_ns.as_str())
            .cloned()
            .unwrap_or_default();

        for member in source_members {
            let imported_full = format!("{}{}", ns_prefix(&resolved_target_ns), member);

            if local_members.contains(member.as_str()) {
                if imp.is_weak {
                    continue;
                }
                errors.push(code_parse_error!(
                    imp.location,
                    format!(
                        "semantic error: imported identifier '{}' conflicts with existing declaration",
                        member
                    )
                ));
                continue;
            }

            let local_table = import_table.entry(imp.current_ns.clone()).or_default();
            if let Some(existing) = local_table.get(member.as_str()) {
                if existing != &imported_full {
                    if imp.is_weak {
                        continue;
                    }
                    errors.push(code_parse_error!(
                        imp.location,
                        format!(
                            "semantic error: imported identifier '{}' conflicts with another import",
                            member
                        )
                    ));
                }
                continue;
            }
            local_table.insert(member.clone(), imported_full.clone());

            if imp.is_export {
                let exported_key = format!("{}{}", ns_prefix(&imp.current_ns), member);
                if let Some(existing) = export_aliases.get(exported_key.as_str()) {
                    if existing.target != imported_full {
                        errors.push(code_parse_error!(
                            imp.location,
                            format!(
                                "semantic error: exported import '{}' conflicts with another export",
                                exported_key
                            )
                        ));
                    }
                    continue;
                }
                export_aliases.insert(
                    exported_key,
                    ExportAlias {
                        target: imported_full,
                        location: imp.location,
                    },
                );
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(ImportBundle {
        import_table,
        export_aliases,
    })
}

/// パス1a: 関数宣言を再帰的にスキャンしてスコープビルダーに登録する（名前空間対応）
///
/// 名前空間内の関数は `{ns_prefix}{name}` でマングルされて登録される。
fn scan_function_declarations(
    statements: &[LocatedStatement],
    ns_prefix: &str,
    scope: &mut ScopeBuilder,
    tables: &mut AnalysisTables,
) -> Result<(), Vec<CodeParseError>> {
    for located_stat in statements {
        match &located_stat.statement {
            Statement::FunctionDeclaration(name, args, body, return_type_annot) => {
                let mangled_name = format!("{}{}", ns_prefix, name);

                for (arg_name, type_annot) in args {
                    if let Some(spec) = type_annot {
                        if !matches!(spec, TypeSpec::Int) {
                            return Err(vec![code_parse_error!(
                                located_stat.location.start,
                                format!("semantic error: argument '{}' must be int type", arg_name)
                            )]);
                        }
                    }
                }

                let has_ret = has_return_statement(body);
                let return_type = if let Some(spec) = return_type_annot {
                    match spec {
                        TypeSpec::Int => {
                            if has_ret && !guarantees_return(body) {
                                return Err(vec![code_parse_error!(
                                    located_stat.location.start,
                                    format!(
                                        "semantic error: function '{}' has mixed return types (return in some paths but not all)",
                                        mangled_name
                                    )
                                )]);
                            }
                            if !has_ret {
                                return Err(vec![code_parse_error!(
                                    located_stat.location.start,
                                    format!(
                                        "semantic error: function '{}' has @int but no return value",
                                        mangled_name
                                    )
                                )]);
                            }
                            ValueType::Int
                        }
                        TypeSpec::Void => {
                            if has_ret {
                                return Err(vec![code_parse_error!(
                                    located_stat.location.start,
                                    format!(
                                        "semantic error: function '{}' has @void but returns a value",
                                        mangled_name
                                    )
                                )]);
                            }
                            ValueType::Void
                        }
                        _ => {
                            return Err(vec![code_parse_error!(
                                located_stat.location.start,
                                format!(
                                    "semantic error: function '{}' has unsupported return type",
                                    mangled_name
                                )
                            )]);
                        }
                    }
                } else {
                    if has_ret && !guarantees_return(body) {
                        return Err(vec![code_parse_error!(
                            located_stat.location.start,
                            format!(
                                "semantic error: function '{}' has mixed return types (return in some paths but not all)",
                                mangled_name
                            )
                        )]);
                    }
                    if has_ret {
                        ValueType::Int
                    } else {
                        ValueType::Void
                    }
                };

                let global_idx = tables.functions.declare(mangled_name.clone(), return_type);
                // identifier_map にはグローバルインデックスと引数数を登録
                scope.add_identifier(
                    &mangled_name,
                    Identifier::Function(FunctionIndex(global_idx, args.len())),
                    located_stat.location.start,
                )?;
            }
            Statement::NamespaceDeclaration(ns_name, body) => {
                let sub_prefix = format!("{}{}$", ns_prefix, ns_name);
                scan_function_declarations(body, &sub_prefix, scope, tables)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// パス1c で登録し、サイズ・グローバル領域のスロットの決定を constexpr の評価の後に回す変数
///
/// constexpr の評価は同じスコープの変数の名前（「定数ではない」の判定）を使うので、変数の登録はその前に要る。
/// 一方、配列サイズに constexpr の式を書けるので、サイズと、サイズで決まるグローバル領域のスロットは評価の後に決める。
struct DeferredVariable<'s> {
    /// `ScopeBuilder::variables` の添字
    var_index: usize,
    /// 登録名（名前空間内ならマングル名）
    registered_name: String,
    /// 宣言の位置（エラー位置）
    location: usize,
    /// 配列サイズの式（`ArraySize::Constexpr`）。None ならサイズは登録時に決定済み
    size_expr: Option<&'s AstLocatedExpression>,
    /// 関数スコープ・ブロックスコープの static 変数（グローバル領域にスロットを割り当てる）
    needs_global_slot: bool,
}

/// パス1c: 変数宣言を再帰的にスキャンしてスコープビルダーに登録する（名前空間対応）
///
/// 名前空間内の変数は `{ns_prefix}{name}` でマングルされて登録される。
/// 配列サイズが constexpr の式の変数と、グローバル領域に置く static 変数は `deferred` に記録し、
/// サイズ・スロットは `resolve_variable_sizes` で決める。
fn scan_variable_declarations<'s>(
    statements: &'s [LocatedStatement],
    ns_prefix: &str,
    is_static: bool,
    scope: &mut ScopeBuilder,
    deferred: &mut Vec<DeferredVariable<'s>>,
) -> Result<(), Vec<CodeParseError>> {
    for located_stat in statements {
        match &located_stat.statement {
            Statement::VariableDeclaration(
                name,
                _,
                is_static_explicit,
                is_final,
                array_size,
                type_annot,
            ) => {
                let mangled_name = format!("{}{}", ns_prefix, name);
                // グローバル変数は暗黙的に static、明示的 static も考慮
                let final_is_static = *is_static_explicit || is_static;
                // サイズが constexpr の式なら、ここでは仮に「配列でない int」として登録する。
                // 仮の値は resolve_variable_sizes で上書きされるまで読まれない（constexpr の評価が使うのは
                // identifier_map の名前だけ）
                let size_expr = match array_size {
                    Some(ArraySize::Constexpr(expr)) => Some(&**expr),
                    _ => None,
                };
                // バグ: `n as usize` は usize が 32bit の環境（wasm32）で上位ビットを切り捨てていた。
                // 解決策: usize::try_from で変換し、収まらない場合は意味解析エラーにする。
                let mut effective_array_size = match array_size {
                    Some(ArraySize::Literal(n)) => Some(array_size_to_usize(
                        *n,
                        &mangled_name,
                        located_stat.location.start,
                    )?),
                    Some(ArraySize::Constexpr(_)) | None => None,
                };
                let value_type = if let Some(spec) = type_annot {
                    resolve_value_type(spec, scope).map_err(|errors| {
                        with_default_location(errors, located_stat.location.start)
                    })?
                } else if let Some(size) = effective_array_size {
                    ValueType::Array(Box::new(ValueType::Int), size)
                } else {
                    ValueType::Int
                };

                if matches!(value_type, ValueType::Void) {
                    return Err(vec![code_parse_error!(
                        located_stat.location.start,
                        format!(
                            "semantic error: variable '{}' cannot have void type",
                            mangled_name
                        )
                    )]);
                }

                if let ValueType::Struct(idx) = value_type {
                    let def = scope.struct_definitions.get(idx).ok_or_else(|| {
                        vec![code_parse_error!(
                            located_stat.location.start,
                            format!("semantic error: unknown struct type for '{}'", mangled_name)
                        )]
                    })?;
                    effective_array_size = Some(def.total_size);
                } else if let ValueType::Array(_, size) = &value_type {
                    effective_array_size = Some(*size);
                }

                let var_index = scope.variables.len();
                scope.add_variable(
                    &mangled_name,
                    Variable {
                        slot_index: 0, // build() で正しい値に設定される
                        is_static: final_is_static,
                        array_size: effective_array_size,
                        is_final: *is_final,
                        value_type,
                        global_slot: None,
                    },
                    located_stat.location.start,
                )?;

                // 関数スコープ・ブロックスコープの static 変数は、グローバル領域に置く
                // バグ: ブロックの static はブロックのフレームのスロットに置かれ、呼び出しをまたいで値が残らず、
                // 初期化文も実行されなかった。関数の static も関数ごとの領域を各バックエンドが推測して引いていた。
                // 解決策: ルートの変数の後ろのグローバル領域にスロットを割り当て、is_global の参照で引く
                // （割り当ては、サイズが決まった後に resolve_variable_sizes で宣言順に行う）
                let needs_global_slot = !is_static && *is_static_explicit;
                if size_expr.is_some() || needs_global_slot {
                    deferred.push(DeferredVariable {
                        var_index,
                        registered_name: mangled_name,
                        location: located_stat.location.start,
                        size_expr,
                        needs_global_slot,
                    });
                }
            }
            Statement::NamespaceDeclaration(ns_name, body) => {
                let sub_prefix = format!("{}{}$", ns_prefix, ns_name);
                scan_variable_declarations(body, &sub_prefix, is_static, scope, deferred)?;
            }
            // 以下はパス0で処理済み
            Statement::FunctionDeclaration(_, _, _, _)
            | Statement::StructDeclaration(_, _)
            | Statement::ConstexprDeclaration(_, _)
            | Statement::AliasIdentifier(_, _) => {}
            _ => {}
        }
    }
    Ok(())
}

/// 配列サイズの値を usize に変換する。収まらなければ意味解析エラー
fn array_size_to_usize(
    size: i64,
    registered_name: &str,
    location: usize,
) -> Result<usize, Vec<CodeParseError>> {
    usize::try_from(size).map_err(|_| {
        vec![code_parse_error!(
            location,
            format!(
                "semantic error: array size of '{}' is too large",
                registered_name
            )
        )]
    })
}

/// パス1c で後回しにした変数の、配列サイズとグローバル領域のスロットを決める
///
/// `size_values` は、`deferred` のうち `size_expr` を持つものの式の値（`var_index` → 値）。
/// グローバル領域のスロットは、static 変数の宣言順に割り当てる。
fn resolve_variable_sizes(
    deferred: &[DeferredVariable],
    size_values: &BTreeMap<usize, i64>,
    scope: &mut ScopeBuilder,
    global_slots: &mut analysis_tables::GlobalSlotAllocator,
) -> Result<(), Vec<CodeParseError>> {
    for deferred_var in deferred {
        if let Some(size_expr) = deferred_var.size_expr {
            let size = *size_values
                .get(&deferred_var.var_index)
                .expect("a size value is evaluated for each size expression");
            if size <= 0 {
                return Err(vec![code_parse_error!(
                    size_expr.location.start,
                    "semantic error: array size must be positive"
                )]);
            }
            let size =
                array_size_to_usize(size, &deferred_var.registered_name, deferred_var.location)?;
            let var = &mut scope.variables[deferred_var.var_index];
            var.array_size = Some(size);
            var.value_type = ValueType::Array(Box::new(ValueType::Int), size);
        }
        if deferred_var.needs_global_slot {
            let var = &mut scope.variables[deferred_var.var_index];
            let slot = global_slots
                .allocate(var.array_size.unwrap_or(1))
                .ok_or_else(|| {
                    vec![code_parse_error!(
                        deferred_var.location,
                        format!(
                            "semantic error: total size of global and static variables is too large (at '{}')",
                            deferred_var.registered_name
                        )
                    )]
                })?;
            var.global_slot = Some(slot);
        }
    }
    Ok(())
}

fn resolve_value_type(
    type_spec: &TypeSpec,
    scope: &ScopeBuilder,
) -> Result<ValueType, Vec<CodeParseError>> {
    match type_spec {
        TypeSpec::Int => Ok(ValueType::Int),
        TypeSpec::Void => Ok(ValueType::Void),
        TypeSpec::Named(name) => scope
            .struct_name_to_index
            .get(name)
            .map(|idx| ValueType::Struct(*idx))
            .ok_or_else(|| {
                vec![code_parse_error!(format!(
                    "semantic error: undefined struct type '{}'",
                    name
                ))]
            }),
        TypeSpec::Array(inner, size) => {
            let inner_value = resolve_value_type(inner, scope)?;
            Ok(ValueType::Array(Box::new(inner_value), *size))
        }
        TypeSpec::Ref(_) => Ok(ValueType::Int),
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
