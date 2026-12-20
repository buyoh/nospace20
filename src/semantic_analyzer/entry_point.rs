//! # Entry Point
//!
//! エントリポイント（`__main`）の検索と検証。
//!
//! `__main` が無いことは、ここではエラーにしない。WASM の `parse` API・単体テストなど、意味解析までで
//! 止めてコードを生成しない利用者が、`__main` の無いソースを扱うため。`__main` が無いときは、コード生成
//! （`compiler_ws::builtin::generate_footer`）が `CompileErrorKind::MainNotFound` を返す。

use crate::base::CodeParseError;
use crate::code_parse_error;
use crate::tree_parser::{LocatedStatement, Statement};

use super::scope::{FunctionIndex, Identifier, Scope};

/// エントリポイントの関数名
pub(super) const MAIN_FUNCTION_NAME: &str = "__main";

/// ルートスコープに宣言された `__main` を探し、そのグローバルな関数インデックスを返す
///
/// - ルートスコープの `__main` だけを対象にする。関数・ブロック・名前空間の中の `__main` は使わない
/// - `__main` が無ければ `Ok(None)`
/// - `__main` が引数を取るときはエラー（呼び出し側が引数を積まないため、実行時に stack underflow になる）
pub(super) fn find_entry_point(
    root_scope: &Scope,
    root: &[LocatedStatement],
) -> Result<Option<usize>, Vec<CodeParseError>> {
    // バグ: 以前は全スコープの関数から最初に見つかった `__main` をエントリポイントにしており、
    // 関数内・ブロック内の `__main` も使われていた。
    // 解決策: ルートスコープに宣言された `__main` だけを探す。引数付きは実行時に stack underflow になるためエラーにする
    let Some(Identifier::Function(FunctionIndex(index, arg_count))) =
        root_scope.identifier_map.get(MAIN_FUNCTION_NAME)
    else {
        return Ok(None);
    };
    if *arg_count != 0 {
        return Err(vec![code_parse_error!(
            main_declaration_location(root),
            format!(
                "semantic error: function '{}' cannot have arguments",
                MAIN_FUNCTION_NAME
            )
        )]);
    }
    Ok(Some(*index))
}

/// ルートの文から `__main` を宣言している文の開始位置を返す
///
/// バグ: 以前は `func:` の宣言だけを探していたため、テンプレートのインスタンス（`alias: __main(m, 7);`）で
/// 作られた `__main` では見つからず、エラー位置が黙ってソースの先頭（0）になっていた。
/// 解決策: `alias:` によるインスタンス化も探す。
/// 識別子がルートスコープにある以上どちらかの文があるはずなので、見つからないのは内部の不整合。
/// その場合もエラー自体は報告できるよう、位置は先頭にする
fn main_declaration_location(root: &[LocatedStatement]) -> usize {
    let declared_main = root.iter().find(|stat| match &stat.statement {
        Statement::FunctionDeclaration(name, ..) => name == MAIN_FUNCTION_NAME,
        Statement::AliasInstantiation { name, .. } => name == MAIN_FUNCTION_NAME,
        _ => false,
    });
    debug_assert!(
        declared_main.is_some(),
        "'{}' is in the root scope but no root statement declares it",
        MAIN_FUNCTION_NAME
    );
    declared_main.map_or(0, |stat| stat.location.start)
}
