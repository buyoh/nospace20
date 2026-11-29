//! # 同じスコープの名前の重複の検査
//!
//! 名前は種類（変数・関数・constexpr・alias）によらずスコープごとに 1 つの表として引くので、
//! 同じスコープに同じ登録名の宣言を 2 つ置けない。
//! 変数・関数どうしの重複は `ScopeBuilder::add_identifier`、alias どうしの重複は `collect_alias_map` が報告する。
//! ここでは constexpr・alias が関わる残りの組み合わせを検査する。

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    base::CodeParseError,
    code_parse_error,
    tree_parser::{LocatedStatement, Statement},
};

use super::scope::Identifier;

/// スコープの文の列に書かれた constexpr・alias の宣言 1 件
struct NameDeclaration {
    /// 登録名（名前空間の中の宣言は `N$name`。スコープの開始時点からの相対）
    registered_name: String,
    is_alias: bool,
    /// 宣言の文の開始位置（文字インデックス）
    location: usize,
}

/// スコープの文の列から constexpr・alias の宣言を、書かれた順に集める
///
/// 登録名の付け方は `collect_constexpr_raw`・`collect_alias_map` と同じ（名前空間は再帰的にたどり、
/// 関数の本体・ブロックの中は別のスコープなのでたどらない）。
fn collect_name_declarations(
    statements: &[LocatedStatement],
    ns_prefix: &str,
    declarations: &mut Vec<NameDeclaration>,
) {
    for located_stat in statements {
        match &located_stat.statement {
            Statement::ConstexprDeclaration(name, _) => declarations.push(NameDeclaration {
                registered_name: format!("{}{}", ns_prefix, name),
                is_alias: false,
                location: located_stat.location.start,
            }),
            Statement::AliasIdentifier(name, _) => declarations.push(NameDeclaration {
                registered_name: format!("{}{}", ns_prefix, name),
                is_alias: true,
                location: located_stat.location.start,
            }),
            Statement::NamespaceDeclaration(ns_name, body) => {
                let sub_prefix = format!("{}{}$", ns_prefix, ns_name);
                collect_name_declarations(body, &sub_prefix, declarations);
            }
            _ => {}
        }
    }
}

/// 同じスコープの constexpr・alias が、変数・関数・他の constexpr・alias と同じ登録名でないか検査する
///
/// `identifier_map` は、そのスコープに登録済みの変数（関数の引数を含む）・関数。
/// エラーは `add_identifier` と同じ文言で、constexpr・alias の宣言の位置（constexpr・alias どうしなら後に
/// 書かれたほう）に報告する。変数・constexpr・alias はホイスティングされるので、書く順によらず重複になる。
///
/// バグ: constexpr どうしの重複（`constexpr: c(1), c(2);`）は後の定義で黙って上書きされ、同じスコープの
/// constexpr と alias は alias が勝ち、constexpr・alias と関数の同名は検査されていなかった。
/// 変数との同名だけを、変数の宣言の側（`variable '...' conflicts with ...`）で検査していた。
/// 解決策: スコープの constexpr・alias の登録名を集め、種類をまたいで重複を検査する。
///
/// NOTE: 関数は登録名に名前空間の絶対のプレフィックスを付け、constexpr・alias は相対で付ける。このため、
/// 名前空間の中の関数の本体では、関数と constexpr・alias の重複を見逃す（または別の宣言を重複とみなす）
/// ことがある。登録名が揃えば解消する既知の問題（docs-ai の namespace-scope-relative-names）。
/// import の export で追加される alias の衝突は `collect_import_bundle` が検査する。
pub(super) fn check_same_scope_name_conflicts(
    statements: &[LocatedStatement],
    identifier_map: &BTreeMap<String, Identifier>,
) -> Result<(), Vec<CodeParseError>> {
    let mut declarations = Vec::new();
    collect_name_declarations(statements, "", &mut declarations);

    let mut errors = Vec::new();
    let mut seen_constexprs: BTreeSet<&str> = BTreeSet::new();
    let mut seen_aliases: BTreeSet<&str> = BTreeSet::new();
    for declaration in &declarations {
        let name = declaration.registered_name.as_str();
        // alias どうしの重複は collect_alias_map が先に報告するので、ここでは数えない
        let duplicated = identifier_map.contains_key(name)
            || seen_constexprs.contains(name)
            || (!declaration.is_alias && seen_aliases.contains(name));
        if duplicated {
            errors.push(code_parse_error!(
                declaration.location,
                format!("semantic error: the name '{}' is already used", name)
            ));
        }
        if declaration.is_alias {
            seen_aliases.insert(name);
        } else {
            seen_constexprs.insert(name);
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
