//! # Alias 処理モジュール
//!
//! 識別子エイリアス (`alias: name(target)`) の収集を担当する。

use std::collections::BTreeMap;

use crate::{
    base::CodeParseError,
    code_parse_error,
    tree_parser::{LocatedStatement, Statement},
};

/// ステートメント列から alias（識別子エイリアス）定義を収集し、
/// エイリアステーブル `BTreeMap<String, String>` を返す。
///
/// 重複定義はエラーとして報告する。名前空間内のエイリアスはマングル名で登録される。
pub(super) fn collect_alias_map(
    statements: &[LocatedStatement],
) -> Result<BTreeMap<String, String>, Vec<CodeParseError>> {
    let mut alias_map: BTreeMap<String, String> = BTreeMap::new();
    let mut errors: Vec<CodeParseError> = Vec::new();
    collect_alias_map_recursive(statements, "", &mut alias_map, &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(alias_map)
}

/// 再帰的に alias を収集するヘルパー
fn collect_alias_map_recursive(
    statements: &[LocatedStatement],
    ns_prefix: &str,
    alias_map: &mut BTreeMap<String, String>,
    errors: &mut Vec<CodeParseError>,
) {
    for located_stat in statements {
        match &located_stat.statement {
            Statement::AliasIdentifier(name, target) => {
                let mangled = format!("{}{}", ns_prefix, name);
                if alias_map.contains_key(&mangled) {
                    errors.push(code_parse_error!(
                        located_stat.location.start,
                        format!("duplicate alias definition: '{}'", mangled)
                    ));
                } else {
                    alias_map.insert(mangled, target.clone());
                }
            }
            Statement::NamespaceDeclaration(ns_name, body) => {
                let sub_prefix = format!("{}{}$", ns_prefix, ns_name);
                collect_alias_map_recursive(body, &sub_prefix, alias_map, errors);
            }
            _ => {}
        }
    }
}
