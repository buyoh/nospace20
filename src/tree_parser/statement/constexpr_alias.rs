//! コンパイル時に解決される名前の束縛（`constexpr:` / `alias:`）の解析

use crate::base::SourceLocation;
use crate::token_parser::Token;

use super::super::expression::{parse_expression, Expression, LocatedExpression};
use super::{AliasArg, LocatedStatement, Statement, StatementBuilder};

impl<'c, 'b: 'a, 'a> StatementBuilder<'c, 'b, 'a> {
    /// `constexpr:` キーワードを消費して定数定義をパースする。
    /// `constexpr: name(expr), name2(expr2);` のように複数定義にも対応。
    pub(super) fn parse_constexpr_declarations(
        &mut self,
        start_pos: usize,
    ) -> Vec<LocatedStatement> {
        self.cur.iter.next(); // Constexpr キーワードを消費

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
                    self.cur.skip_to_semicolon();
                    return results;
                }
            };

            // 識別子の直後のトークンで式形式かブロック形式かを決定
            match self.cur.iter.peek() {
                Some((Token::BraceL, _)) => {
                    // ブロック形式: constexpr: name { 文... };
                    let body = self.parse_to_statements_block();
                    let end_pos = self.cur.current_pos();
                    let loc = SourceLocation::new(start_pos, end_pos);
                    results.push(LocatedStatement {
                        statement: Statement::ConstexprDeclaration(
                            id.to_string(),
                            Box::new(LocatedExpression {
                                expression: Expression::Block(body),
                                location: loc.clone(),
                            }),
                        ),
                        location: loc,
                    });
                    // ブロック形式は単一定義 → ループを抜けてセミコロンを消費
                    break;
                }
                Some((Token::ParenthesisL, _)) => {
                    // 式形式: constexpr: name(expr)
                    self.cur.iter.next(); // '(' を消費

                    // 定数式をパース（')' の直前まで）
                    let expr = parse_expression(self.cur);

                    // ')' を消費
                    match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::ParenthesisR);

                    let end_pos = self.cur.current_pos();
                    let loc = SourceLocation::new(start_pos, end_pos);

                    results.push(LocatedStatement {
                        statement: Statement::ConstexprDeclaration(id.to_string(), expr),
                        location: loc,
                    });

                    // ',' または ';' を確認
                    match self.cur.iter.peek() {
                        Some((Token::Comma, _)) => {
                            self.cur.iter.next(); // ',' を消費して次の定義へ
                        }
                        _ => break, // ';' または予期しないトークン → ループを抜ける
                    }
                }
                Some((_, token_info)) => {
                    let err_idx = self.cur.add_parse_error(
                        token_info,
                        "expected '(' or '{' after constexpr identifier",
                    );
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    self.cur.skip_to_semicolon();
                    return results;
                }
                None => {
                    let err_idx = self
                        .cur
                        .add_end_error("unexpected end of input in constexpr declaration");
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    return results;
                }
            }
        }

        // ';' を消費
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);

        results
    }

    /// `alias:` キーワードを消費して識別子エイリアスまたはテンプレートインスタンス化をパースする。
    ///
    /// - `alias: name(target), name2(target2);` → 識別子エイリアス（複数定義可）
    /// - `alias: name(template, arg1, arg2, ...);` → テンプレートインスタンス化（引数 2 つ以上）
    /// - `alias: name { 文... };` → パースエラー（ブロックエイリアスは廃止）
    pub(super) fn parse_alias_declarations(&mut self, start_pos: usize) -> Vec<LocatedStatement> {
        self.cur.iter.next(); // Alias キーワードを消費

        let mut results = Vec::<LocatedStatement>::new();

        loop {
            // エイリアス名を取得
            let name = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
            {
                Ok(x) => x,
                Err(e) => {
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(e),
                        location: SourceLocation::from_single(start_pos),
                    });
                    self.cur.skip_to_semicolon();
                    return results;
                }
            };

            match self.cur.iter.peek() {
                Some((Token::BraceL, token_info)) => {
                    // 廃止したブロックエイリアス: alias: name { 文... };
                    // 廃止の理由（バグの原因）: ブロックエイリアスの巡回の検知（展開前の同一スコープの DFS）が、
                    // スコープをまたぐ巡回などを見落とし、展開が止まらずに stack overflow で abort していた。
                    // 対処（解決策）: ブロックエイリアスを構文ごと廃止し、`alias: name { ... };` をパースエラーにする。
                    let err_idx = self.cur.add_parse_error(
                        token_info,
                        "block alias is no longer supported; use func: instead",
                    );
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    // 本体は括弧の対応を取って読み捨て、後ろの文の解析を続ける
                    let _ = self.parse_to_statements_block();
                    // 廃止のエラーは報告済みなので、`;` が無くても（入力の終わり・次の文）エラーを重ねない
                    if let Some((Token::Semicolon, _)) = self.cur.iter.peek() {
                        self.cur.iter.next();
                    }
                    return results;
                }
                Some((Token::ParenthesisL, _)) => {
                    // `(` を消費
                    self.cur.iter.next();

                    // 最初の引数（識別子）を取得
                    let first_target = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
                    {
                        Ok(x) => x,
                        Err(e) => {
                            results.push(LocatedStatement {
                                statement: Statement::Invalid(e),
                                location: SourceLocation::from_single(start_pos),
                            });
                            self.cur.skip_to_semicolon();
                            return results;
                        }
                    };

                    // 次のトークンで単一引数か複数引数かを判定
                    match self.cur.iter.peek() {
                        Some((Token::Comma, _)) => {
                            // 複数引数 → テンプレートインスタンス化
                            // alias: name(template_name, arg1, arg2, ...)
                            let mut alias_args: Vec<AliasArg> = Vec::new();
                            while let Some((Token::Comma, _)) = self.cur.iter.peek() {
                                self.cur.iter.next(); // ',' を消費
                                                      // alias 引数: 識別子 または 整数
                                match self.cur.iter.next() {
                                    Some((Token::Identifier(arg_id), _)) => {
                                        alias_args.push(AliasArg::Identifier(arg_id.clone()));
                                    }
                                    Some((Token::Number(n), _)) => {
                                        alias_args.push(AliasArg::Value(*n));
                                    }
                                    Some((_, token_info)) => {
                                        let err_idx = self.cur.add_parse_error(
                                            token_info,
                                            "expected identifier or integer as alias argument",
                                        );
                                        results.push(LocatedStatement {
                                            statement: Statement::Invalid(err_idx),
                                            location: SourceLocation::from_single(start_pos),
                                        });
                                        self.cur.skip_to_semicolon();
                                        return results;
                                    }
                                    None => {
                                        let err_idx = self.cur.add_end_error(
                                            "unexpected end of input in alias instantiation",
                                        );
                                        results.push(LocatedStatement {
                                            statement: Statement::Invalid(err_idx),
                                            location: SourceLocation::from_single(start_pos),
                                        });
                                        return results;
                                    }
                                }
                            }
                            // ')' を消費
                            match_expect_token_unused!(
                                self.cur,
                                self.cur.iter.next(),
                                Token::ParenthesisR
                            );

                            let end_pos = self.cur.current_pos();
                            let loc = SourceLocation::new(start_pos, end_pos);
                            results.push(LocatedStatement {
                                statement: Statement::AliasInstantiation {
                                    name: name.to_string(),
                                    template_name: first_target.to_string(),
                                    alias_args,
                                },
                                location: loc,
                            });

                            // テンプレートインスタンス化は単一定義 → ループを抜ける
                            break;
                        }
                        Some((Token::ParenthesisR, _)) => {
                            // 単一引数 → 識別子エイリアス (既存の動作)
                            self.cur.iter.next(); // ')' を消費

                            let end_pos = self.cur.current_pos();
                            let loc = SourceLocation::new(start_pos, end_pos);

                            results.push(LocatedStatement {
                                statement: Statement::AliasIdentifier(
                                    name.to_string(),
                                    first_target.to_string(),
                                ),
                                location: loc,
                            });

                            // ',' または ';' を確認
                            match self.cur.iter.peek() {
                                Some((Token::Comma, _)) => {
                                    self.cur.iter.next(); // ',' を消費して次の定義へ
                                }
                                _ => break, // ';' または予期しないトークン → ループを抜ける
                            }
                        }
                        Some((_, token_info)) => {
                            let err_idx = self.cur.add_parse_error(
                                token_info,
                                "expected ',' or ')' after alias target",
                            );
                            results.push(LocatedStatement {
                                statement: Statement::Invalid(err_idx),
                                location: SourceLocation::from_single(start_pos),
                            });
                            self.cur.skip_to_semicolon();
                            return results;
                        }
                        None => {
                            let err_idx = self
                                .cur
                                .add_end_error("unexpected end of input in alias declaration");
                            results.push(LocatedStatement {
                                statement: Statement::Invalid(err_idx),
                                location: SourceLocation::from_single(start_pos),
                            });
                            return results;
                        }
                    }
                }
                Some((_, token_info)) => {
                    let err_idx = self
                        .cur
                        .add_parse_error(token_info, "expected '(' after alias identifier");
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    self.cur.skip_to_semicolon();
                    return results;
                }
                None => {
                    let err_idx = self
                        .cur
                        .add_end_error("unexpected end of input in alias declaration");
                    results.push(LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    });
                    return results;
                }
            }
        }

        // ';' を消費
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);

        results
    }
}
