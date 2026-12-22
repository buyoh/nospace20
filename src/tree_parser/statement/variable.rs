//! 変数宣言（`let:` / `static:` / `final:`）、配列サイズ・配列の初期化子・初期化式の解析

use crate::base::SourceLocation;
use crate::token_parser::{Token, TokenInfo};

use super::super::expression::{
    parse_expression, Expression, LocatedExpression, Operator2, TypeSpec,
};
use super::super::type_spec::parse_type_spec;
use super::{ArraySize, LocatedStatement, Statement, StatementBuilder};

impl<'c, 'b: 'a, 'a> StatementBuilder<'c, 'b, 'a> {
    /// `let:` または `static:` キーワードを消費して変数宣言をパースする。
    /// 呼び出し元が `is_static` フラグを渡すことで let/static の両方を統一的に扱う。
    pub(super) fn parse_to_statements_variable(
        &mut self,
        start_pos: usize,
        is_static: bool,
    ) -> Vec<LocatedStatement> {
        // 呼び出し元が既にキーワードを確認済みなので、そのまま消費する
        self.cur.iter.next();
        self.parse_variable_declarations(start_pos, is_static, false)
    }

    /// `final:` キーワードを消費して final 変数宣言をパースする。
    /// `final: name(expr);` のように複数定義にも対応。
    pub(super) fn parse_to_statements_final_variable(
        &mut self,
        start_pos: usize,
    ) -> Vec<LocatedStatement> {
        self.cur.iter.next(); // Final キーワードを消費
        self.parse_variable_declarations(start_pos, false, true) // is_static=false, is_final=true
    }

    /// 配列サイズ `[N]`・`[式]` または `[]` をパースする。
    ///
    /// `[` の中は式として読む。整数リテラル（`Expression::Factor`）なら `ArraySize::Literal` としてここで正の値かを
    /// 検査し、それ以外の式は `ArraySize::Constexpr` として意味解析での評価に回す。
    ///
    /// 戻り値:
    /// - `Some((bracket_specified, array_size))`: 正常にパース完了
    /// - `None`: エラー発生（`results` にエラー文が追加済み、呼び出し元は `skip_to_semicolon` 後に return すること）
    fn parse_array_size(
        &mut self,
        start_pos: usize,
        results: &mut Vec<LocatedStatement>,
    ) -> Option<(bool, Option<ArraySize>)> {
        let Some((Token::BracketL, _)) = self.cur.iter.peek() else {
            return Some((false, None));
        };
        self.cur.iter.next(); // '[' を消費

        if let Some((Token::BracketR, _)) = self.cur.iter.peek() {
            // "[]" - サイズ省略（初期化から推論）
            self.cur.iter.next(); // ']' を消費
            return Some((true, None));
        }

        if self.cur.iter.peek().is_none() {
            let err_idx = self.cur.add_end_error("unexpected end of input");
            results.push(LocatedStatement {
                statement: Statement::Invalid(err_idx),
                location: SourceLocation::from_single(start_pos),
            });
            return None;
        }

        // "[N]" / "[式]"
        let size_expr = parse_expression(self.cur);
        let size = match size_expr.expression {
            Expression::Factor(n) => {
                if n <= 0 {
                    // エラー: 配列サイズは正の整数でなければならない（位置はサイズの式）
                    let err_idx = self.cur.add_parse_error(
                        &TokenInfo {
                            code_pointer: size_expr.location.start,
                        },
                        "array size must be positive",
                    );
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    return None;
                }
                ArraySize::Literal(n)
            }
            Expression::Invalid(err_idx) => {
                results.push(LocatedStatement {
                    statement: Statement::Invalid(err_idx),
                    location: SourceLocation::from_single(start_pos),
                });
                return None;
            }
            _ => ArraySize::Constexpr(size_expr),
        };

        // ']' を消費
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::BracketR);
        Some((true, Some(size)))
    }

    /// 配列の文字列初期化 `("Hello")` をパースして宣言文を `results` へ追加する。
    /// `(` は呼び出し元で消費済み、`StringLiteral` トークンがピーク位置にあること。
    ///
    /// 戻り値: `false` はエラー発生（`results` にエラー文追加済み、呼び出し元は return すること）
    fn parse_array_string_init(
        &mut self,
        id: &str,
        start_pos: usize,
        array_size: Option<ArraySize>,
        is_static: bool,
        is_final: bool,
        results: &mut Vec<LocatedStatement>,
    ) -> bool {
        let chars = match self.cur.iter.peek() {
            Some((Token::StringLiteral(chars), _)) => {
                let chars = chars.clone();
                self.cur.iter.next(); // StringLiteral を消費
                chars
            }
            _ => unreachable!("parse_array_string_init called without StringLiteral"),
        };

        // ")" を消費
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::ParenthesisR);

        // 文字列サイズ = 文字数 + 1（ヌル終端）
        let string_size = (chars.len() + 1) as i64;

        // サイズチェック or 推論
        // サイズが constexpr の式なら、値の数は意味解析で検査する（パーサではサイズが分からない）
        let actual_size = match array_size {
            Some(ArraySize::Literal(explicit_size)) => {
                if string_size > explicit_size {
                    // Quality-1: エラー位置は start_pos（宣言の先頭）のまま適切
                    let err_idx = self.cur.add_parse_error(
                        &TokenInfo {
                            code_pointer: start_pos,
                        },
                        format!(
                            "string literal too long for array of size {}: needs {}",
                            explicit_size, string_size
                        ),
                    );
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    return false;
                }
                ArraySize::Literal(explicit_size)
            }
            Some(size @ ArraySize::Constexpr(_)) => size,
            // '[]' の場合: 文字列長から推論
            None => ArraySize::Literal(string_size),
        };

        let end_pos = self.cur.current_pos();
        let loc = SourceLocation::new(start_pos, end_pos);

        // 文字コードと末尾の 0（ヌル終端）を、宣言の初期化子として渡す
        let mut values: Vec<Box<LocatedExpression>> = chars
            .into_iter()
            .map(|char_val| {
                Box::new(LocatedExpression {
                    expression: Expression::Factor(char_val),
                    location: loc.clone(),
                })
            })
            .collect();
        values.push(Box::new(LocatedExpression {
            expression: Expression::Factor(0),
            location: loc.clone(),
        }));
        results.push(array_initializer_declaration(
            id,
            values,
            is_static,
            is_final,
            actual_size,
            &loc,
        ));

        true
    }

    /// 配列のリスト初期化 `([val1, val2, ...])` をパースして宣言文を `results` へ追加する。
    /// `(` および `[` は呼び出し元で消費済みであること。
    ///
    /// 戻り値: `false` はエラー発生（`results` にエラー文追加済み、呼び出し元は return すること）
    fn parse_array_list_init(
        &mut self,
        id: &str,
        start_pos: usize,
        array_size: Option<ArraySize>,
        is_static: bool,
        is_final: bool,
        results: &mut Vec<LocatedStatement>,
    ) -> bool {
        let mut init_values = Vec::new();

        // ']' になるまで初期化値を読み取る
        loop {
            if let Some((Token::BracketR, _)) = self.cur.iter.peek() {
                break;
            }

            let expr = parse_expression(self.cur);
            init_values.push(expr);

            if let Some((Token::Comma, _)) = self.cur.iter.peek() {
                self.cur.iter.next(); // カンマを消費
            } else {
                break;
            }
        }

        // ']' を消費
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::BracketR);
        // ')' を消費
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::ParenthesisR);

        // 空の初期化リストはエラー
        if init_values.is_empty() {
            let err_idx = self.cur.add_parse_error(
                &TokenInfo {
                    code_pointer: start_pos,
                },
                "empty initializer list: array size cannot be 0",
            );
            results.push(LocatedStatement {
                statement: Statement::Invalid(err_idx),
                location: SourceLocation::from_single(start_pos),
            });
            return false;
        }

        // サイズチェック or 推論
        // サイズが constexpr の式なら、値の数は意味解析で検査する（パーサではサイズが分からない）
        let actual_size = match array_size {
            Some(ArraySize::Literal(explicit_size)) => {
                // バグ: `explicit_size as usize` は wasm32 で上位ビットが切り捨てられ、
                // 正しいプログラムが too many initializers になっていた。
                // 解決策: 要素数を i64 に変換して i64 同士で比較する（i64 に収まらない要素数は常に超過）。
                if i64::try_from(init_values.len()).map_or(true, |len| len > explicit_size) {
                    let err_idx = self.cur.add_parse_error(
                        &TokenInfo {
                            code_pointer: start_pos,
                        },
                        format!(
                            "too many initializers for array of size {}: got {}",
                            explicit_size,
                            init_values.len()
                        ),
                    );
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    return false;
                }
                ArraySize::Literal(explicit_size)
            }
            Some(size @ ArraySize::Constexpr(_)) => size,
            // '[]' の場合: リスト長から推論
            None => ArraySize::Literal(init_values.len() as i64),
        };

        let end_pos = self.cur.current_pos();
        let loc = SourceLocation::new(start_pos, end_pos);
        results.push(array_initializer_declaration(
            id,
            init_values,
            is_static,
            is_final,
            actual_size,
            &loc,
        ));

        true
    }

    /// 通常変数の初期化 `(expr)` をパースして宣言文を `results` へ追加する。
    /// `(` は呼び出し元で消費済みであること。
    fn parse_variable_init(
        &mut self,
        id: &str,
        start_pos: usize,
        is_static: bool,
        is_final: bool,
        type_annot: &Option<TypeSpec>,
        results: &mut Vec<LocatedStatement>,
    ) {
        let mut struct_name = None;
        if let Some(TypeSpec::Named(name)) = type_annot {
            struct_name = Some(name.clone());
        }

        let expr = if let Some(name) = struct_name {
            let mut values = Vec::new();
            loop {
                if let Some((Token::ParenthesisR, _)) = self.cur.iter.peek() {
                    self.cur.iter.next();
                    break;
                }
                let val = parse_expression(self.cur);
                values.push(*val);

                match self.cur.iter.peek() {
                    Some((Token::Comma, _)) => {
                        self.cur.iter.next();
                    }
                    Some((Token::ParenthesisR, _)) => {
                        self.cur.iter.next();
                        break;
                    }
                    Some((_, token_info)) => {
                        let err_idx = self.cur.add_parse_error(
                            token_info,
                            "expected ',' or ')' in struct initializer",
                        );
                        results.push(LocatedStatement {
                            statement: Statement::Invalid(err_idx),
                            location: SourceLocation::from_single(start_pos),
                        });
                        return;
                    }
                    None => {
                        let err_idx = self.cur.add_end_error("unexpected end of input");
                        results.push(LocatedStatement {
                            statement: Statement::Invalid(err_idx),
                            location: SourceLocation::from_single(start_pos),
                        });
                        return;
                    }
                }
            }

            let end_pos = self.cur.current_pos();
            let loc = SourceLocation::new(start_pos, end_pos);
            Box::new(LocatedExpression {
                expression: Expression::StructLiteral(name, values),
                location: loc,
            })
        } else {
            let expr = parse_expression(self.cur);
            match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::ParenthesisR);
            expr
        };

        let end_pos = self.cur.current_pos();
        let loc = SourceLocation::new(start_pos, end_pos);

        let expr_loc = expr.location.clone();
        let init_expr = Box::new(LocatedExpression {
            expression: Expression::Operation2(
                Operator2::Assign,
                Box::new(LocatedExpression {
                    expression: Expression::Variable(id.to_string()),
                    location: loc.clone(),
                }),
                expr,
            ),
            location: SourceLocation::new(start_pos, expr_loc.end),
        });

        results.push(LocatedStatement {
            statement: Statement::VariableDeclaration(
                id.to_string(),
                init_expr,
                is_static,
                is_final,
                None,
                type_annot.clone(),
            ),
            location: loc,
        });
    }

    fn parse_variable_declarations(
        &mut self,
        start_pos: usize,
        is_static: bool,
        is_final: bool,
    ) -> Vec<LocatedStatement> {
        // Keyword トークンがコロンを内包済みのため、ここでのコロン消費は不要

        let mut results = Vec::<LocatedStatement>::new();

        loop {
            // 識別子を取得
            let id = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
            {
                Ok(x) => x,
                Err(e) => {
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(e),
                        location: SourceLocation::from_single(start_pos),
                    });
                    // エラーが発生したら残りをスキップしてセミコロンまで進む
                    while let Some((token, _)) = self.cur.iter.peek() {
                        if matches!(token, Token::Semicolon) {
                            break;
                        }
                        self.cur.iter.next();
                    }
                    break;
                }
            };

            let mut type_annot = None;
            if let Some((Token::At, _)) = self.cur.iter.peek() {
                self.cur.iter.next();
                match parse_type_spec(self.cur) {
                    Ok(spec) => type_annot = Some(spec),
                    Err(e) => {
                        results.push(LocatedStatement {
                            statement: Statement::Invalid(e),
                            location: SourceLocation::from_single(start_pos),
                        });
                        self.cur.skip_to_semicolon();
                        return results;
                    }
                }
            }

            // 配列サイズのチェック
            let (bracket_specified, array_size) = if type_annot.is_none() {
                match self.parse_array_size(start_pos, &mut results) {
                    Some(v) => v,
                    None => {
                        self.cur.skip_to_semicolon();
                        return results;
                    }
                }
            } else {
                (false, None)
            };

            // 初期化式のチェック
            if let Some((Token::ParenthesisL, _)) = self.cur.iter.peek() {
                // "(" を消費
                self.cur.iter.next();

                if bracket_specified {
                    // 配列の初期化: ("string") または ([val1, val2, ...])

                    if let Some((Token::StringLiteral(_), _)) = self.cur.iter.peek() {
                        // 文字列初期化: ("Hello")
                        let ok = self.parse_array_string_init(
                            &id,
                            start_pos,
                            array_size,
                            is_static,
                            is_final,
                            &mut results,
                        );
                        if !ok {
                            self.cur.skip_to_semicolon();
                            return results;
                        }
                    } else if let Some((Token::BracketL, _)) = self.cur.iter.peek() {
                        // 数値リスト初期化: ([val1, val2, val3])
                        self.cur.iter.next(); // '[' を消費
                        let ok = self.parse_array_list_init(
                            &id,
                            start_pos,
                            array_size,
                            is_static,
                            is_final,
                            &mut results,
                        );
                        if !ok {
                            self.cur.skip_to_semicolon();
                            return results;
                        }
                    } else {
                        // エラー: 配列初期化には '[' か文字列リテラルが必要
                        let err_idx = self.cur.add_parse_error(
                            &TokenInfo {
                                code_pointer: start_pos,
                            },
                            "expected '[' or string literal for array initialization",
                        );
                        results.push(LocatedStatement {
                            statement: Statement::Invalid(err_idx),
                            location: SourceLocation::from_single(start_pos),
                        });
                        self.cur.skip_to_semicolon();
                        return results;
                    }
                } else {
                    // 通常変数の初期化: (expr)
                    self.parse_variable_init(
                        &id,
                        start_pos,
                        is_static,
                        is_final,
                        &type_annot,
                        &mut results,
                    );
                }
            } else {
                // 初期化式なし
                if bracket_specified && array_size.is_none() {
                    // エラー: '[]' でサイズ省略しているのに初期値なし
                    let err_idx = self.cur.add_parse_error(
                        &TokenInfo { code_pointer: start_pos },
                        "array size not specified and no initializer: use '[N]' or '[]([...])' or '[](...)'",
                    );
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    self.cur.skip_to_semicolon();
                    return results;
                }

                // バグ: 初期値なしの `final:` を受け付けていた（値が永久に不定になる）。
                // 解決策: final は宣言時の初期化を必須とし、無ければ構文エラーにする
                if is_final {
                    let err_idx = self.cur.add_parse_error(
                        &TokenInfo {
                            code_pointer: start_pos,
                        },
                        format!("final variable '{}' requires an initial value", id),
                    );
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    self.cur.skip_to_semicolon();
                    return results;
                }

                let end_pos = self.cur.current_pos();
                let loc = SourceLocation::new(start_pos, end_pos);

                results.push(LocatedStatement {
                    statement: Statement::VariableDeclaration(
                        id.clone(),
                        Box::new(LocatedExpression {
                            expression: Expression::Factor(0),
                            location: loc.clone(),
                        }),
                        is_static,
                        is_final,
                        array_size,
                        type_annot.clone(),
                    ),
                    location: loc,
                });
            }

            // 次がカンマか確認
            if let Some((Token::Comma, _)) = self.cur.iter.peek() {
                self.cur.iter.next(); // カンマを消費
                continue; // 次の変数宣言へ
            } else {
                break; // カンマがなければループ終了
            }
        }

        // セミコロンを消費
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);

        results
    }
}

/// 初期化リスト・文字列初期化子つきの配列宣言を作る
///
/// 初期化は `Assign(Variable(id), ArrayInitializer(values))` とし、通常の変数の初期化と同じ形で
/// 宣言の初期化子として意味解析に渡す。
///
/// バグ: 以前は「宣言（初期化は 0）+ 要素ごとの代入文」に分解していたため、要素の代入が宣言から切り離され、
/// static の配列でも宣言の位置を通るたびに実行され（static の初期化として扱われない）、final の配列では
/// 再代入として検査されてエラーになっていた。
/// 解決策: 要素の値の列を宣言の初期化子に入れ、意味解析で要素の代入に展開する。
fn array_initializer_declaration(
    id: &str,
    values: Vec<Box<LocatedExpression>>,
    is_static: bool,
    is_final: bool,
    array_size: ArraySize,
    loc: &SourceLocation,
) -> LocatedStatement {
    let init = LocatedExpression {
        expression: Expression::Operation2(
            Operator2::Assign,
            Box::new(LocatedExpression {
                expression: Expression::Variable(id.to_string()),
                location: loc.clone(),
            }),
            Box::new(LocatedExpression {
                expression: Expression::ArrayInitializer(values),
                location: loc.clone(),
            }),
        ),
        location: loc.clone(),
    };
    LocatedStatement {
        statement: Statement::VariableDeclaration(
            id.to_string(),
            Box::new(init),
            is_static,
            is_final,
            Some(array_size),
            None,
        ),
        location: loc.clone(),
    }
}
