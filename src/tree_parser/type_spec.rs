//! 型指定（`@` の後ろの `&&int[3]` など）の解析

use crate::token_parser::Token;

use super::cursor::ParserCursor;
use super::expression::TypeSpec;

/// 型指定 `&&int[3]` などを解析する。`@` は呼び出し元で消費済み
///
/// 失敗時は記録したエラーのインデックスを返す。
pub(super) fn parse_type_spec(cur: &mut ParserCursor) -> Result<TypeSpec, usize> {
    let mut ref_depth = 0usize;
    loop {
        match cur.iter.peek() {
            Some((Token::Ampersand, _)) => {
                cur.iter.next();
                ref_depth += 1;
            }
            Some((Token::DoubleAmpersand, _)) => {
                cur.iter.next();
                ref_depth += 2;
            }
            _ => break,
        }
    }
    // 型指定も参照・配列の段数だけ深い構文木になるため、ネスト深度の上限に含める。
    // 深い構文木を作ってから破棄すると drop の再帰でスタックを使い切るため、構築前に確認する
    if cur.nesting.exceeds(ref_depth) {
        return Err(cur.add_nesting_error());
    }
    let mut array_dims = 0usize;

    let mut base = match cur.iter.peek() {
        Some((Token::Identifier(id), _)) if id == "int" => {
            cur.iter.next();
            TypeSpec::Int
        }
        Some((Token::Identifier(id), _)) if id == "void" => {
            cur.iter.next();
            TypeSpec::Void
        }
        Some((Token::Identifier(id), token_info)) => {
            let name = id.clone();
            cur.iter.next();
            if !name
                .chars()
                .next()
                .map(|c| c.is_ascii_uppercase())
                .unwrap_or(false)
            {
                let e = cur.add_parse_error(token_info, "expected type specifier");
                return Err(e);
            }
            TypeSpec::Named(name)
        }
        Some((_, token_info)) => {
            let e = cur.add_parse_error(token_info, "expected type specifier");
            return Err(e);
        }
        None => {
            let e = cur.add_end_error("unexpected end of input");
            return Err(e);
        }
    };

    while let Some((Token::BracketL, _)) = cur.iter.peek() {
        cur.iter.next();
        let size = match cur.iter.next() {
            Some((Token::Number(n), token_info)) if *n > 0 => {
                // バグ: `*n as usize` は usize が 32bit の環境（wasm32）で上位ビットを切り捨て、
                // 宣言と異なる配列サイズになっていた。
                // 解決策: usize::try_from で変換し、収まらない場合は parse error にする。
                match usize::try_from(*n) {
                    Ok(size) => size,
                    Err(_) => {
                        let e = cur.add_parse_error(token_info, "array size too large");
                        return Err(e);
                    }
                }
            }
            Some((_, token_info)) => {
                let e = cur.add_parse_error(token_info, "expected array size");
                return Err(e);
            }
            None => {
                let e = cur.add_end_error("unexpected end of input");
                return Err(e);
            }
        };
        match_expect_token_unused!(cur, cur.iter.next(), Token::BracketR);
        array_dims += 1;
        if cur.nesting.exceeds(ref_depth + array_dims) {
            return Err(cur.add_nesting_error());
        }
        base = TypeSpec::Array(Box::new(base), size);
    }

    let mut spec = base;
    for _ in 0..ref_depth {
        spec = TypeSpec::Ref(Box::new(spec));
    }
    Ok(spec)
}

/// 型指定の構文木の高さ（参照・配列の段数）
pub(super) fn type_spec_height(spec: &TypeSpec) -> usize {
    let mut height = 0;
    let mut current = spec;
    loop {
        match current {
            TypeSpec::Ref(inner) | TypeSpec::Array(inner, _) => {
                height += 1;
                current = inner;
            }
            TypeSpec::Int | TypeSpec::Void | TypeSpec::Named(_) => return height,
        }
    }
}
