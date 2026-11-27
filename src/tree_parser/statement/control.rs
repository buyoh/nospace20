//! 制御構文と脱出文（`return:` / `for:` / `repeat:` / `while:` / `break:` / `continue:`）の解析

use crate::base::SourceLocation;
use crate::token_parser::{Token, TokenInfo};

use super::super::expression::{parse_expression, Expression};
use super::repeat_desugar::{desugar_repeat_form1, desugar_repeat_form2, desugar_repeat_form3};
use super::{LocatedStatement, Statement, StatementBuilder};

impl<'c, 'b: 'a, 'a> StatementBuilder<'c, 'b, 'a> {
    pub(super) fn parse_to_statements_return(&mut self, start_pos: usize) -> LocatedStatement {
        // 呼び出し元が既に Token::Keyword(Keyword::Return) を確認済み
        // Keyword トークンがコロンを内包済みのため、コロン消費は不要
        // 極源: return:; 形式のみ有効。旧来の return; 構文は廃止。
        self.cur.iter.next();
        // return:; (void return) - セミコロンが次に来たら void return
        if let Some(token) = self.cur.iter.peek() {
            if matches!(token.0, Token::Semicolon) {
                let end_pos = self.cur.current_pos();
                self.cur.iter.next(); // consume semicolon
                return LocatedStatement {
                    statement: Statement::Return(None),
                    location: SourceLocation::new(start_pos, end_pos),
                };
            }
        }
        let expr = parse_expression(self.cur);
        let end_pos = self.cur.current_pos();
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);
        LocatedStatement {
            statement: Statement::Return(Some(expr)),
            location: SourceLocation::new(start_pos, end_pos),
        }
    }

    /// `for:` キーワードを消費して for 文をパースする。
    pub(super) fn parse_to_statements_for(&mut self, start_pos: usize) -> LocatedStatement {
        self.cur.iter.next(); // 'for' キーワードを消費（コロンも内包済み）
        let init = self.parse_to_statements_block();
        let cond = self.parse_to_statements_block();
        let step = self.parse_to_statements_block();
        let body = self.parse_to_statements_block();
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);
        let end_pos = self.cur.current_pos();
        LocatedStatement {
            statement: Statement::For(init, cond, step, body),
            location: SourceLocation::new(start_pos, end_pos),
        }
    }

    /// `repeat:` キーワードを消費して repeat 文をパースし、Statement::For に脱糖する。
    /// `repeat:` 文を解析する
    ///
    /// `repeat:` は `for:` とブロック式に脱糖され、本体が構文木の 2 段下に置かれるため、
    /// 本体などの部分式をネスト 2 段深い位置として解析する。
    pub(super) fn parse_to_statements_repeat(&mut self, start_pos: usize) -> LocatedStatement {
        const REPEAT_DESUGAR_LEVELS: usize = 2;
        if let Err(e) = self.cur.enter_nesting(REPEAT_DESUGAR_LEVELS) {
            self.cur.skip_to_semicolon();
            return LocatedStatement {
                statement: Statement::Invalid(e),
                location: SourceLocation::from_single(start_pos),
            };
        }
        let stmt = self.parse_to_statements_repeat_body(start_pos);
        self.cur.leave_nesting(REPEAT_DESUGAR_LEVELS);
        stmt
    }

    fn parse_to_statements_repeat_body(&mut self, start_pos: usize) -> LocatedStatement {
        self.cur.iter.next(); // 'repeat' キーワードを消費（コロンも内包済み）

        // 最初の式をパース
        let first_expr = parse_expression(self.cur);

        // 次のトークンによって形式を判定
        // ここで peek() の型は &(Token, TokenInfo)
        let next_is_semi = matches!(self.cur.iter.peek(), Some((Token::Semicolon, _)));
        let next_is_comma = matches!(self.cur.iter.peek(), Some((Token::Comma, _)));

        if next_is_semi {
            // Form 3: repeat: body; → 無限ループ
            self.cur.iter.next(); // ';' を消費
            let end_pos = self.cur.current_pos();
            LocatedStatement {
                statement: desugar_repeat_form3(first_expr, start_pos),
                location: SourceLocation::new(start_pos, end_pos),
            }
        } else if next_is_comma {
            self.cur.iter.next(); // ',' を消費
                                  // 初期化宣言として解釈: first_expr は Expression::Function(name, [init_val]) であるべき
            match first_expr.expression {
                Expression::Function(name, mut args) if args.len() == 1 => {
                    let init_val = args.remove(0);
                    // 2番目の式をパース
                    let second_expr = parse_expression(self.cur);

                    let next2_is_semi = matches!(self.cur.iter.peek(), Some((Token::Semicolon, _)));
                    let next2_is_comma = matches!(self.cur.iter.peek(), Some((Token::Comma, _)));

                    if next2_is_semi {
                        // Form 2: repeat: i(init), body; → カウンタ付き無限ループ
                        self.cur.iter.next(); // ';' を消費
                        let end_pos = self.cur.current_pos();
                        LocatedStatement {
                            statement: desugar_repeat_form2(name, init_val, second_expr, start_pos),
                            location: SourceLocation::new(start_pos, end_pos),
                        }
                    } else if next2_is_comma {
                        // Form 1: repeat: i(init), N, body;
                        self.cur.iter.next(); // ',' を消費
                        let body_expr = parse_expression(self.cur);
                        match_expect_token_unused!(
                            self.cur,
                            self.cur.iter.next(),
                            Token::Semicolon
                        );
                        let end_pos = self.cur.current_pos();
                        LocatedStatement {
                            statement: desugar_repeat_form1(
                                name,
                                init_val,
                                second_expr,
                                body_expr,
                                start_pos,
                            ),
                            location: SourceLocation::new(start_pos, end_pos),
                        }
                    } else {
                        let err_idx = self.cur.add_end_error(
                            "expected ',' or ';' after repeat counter/limit expression",
                        );
                        self.cur.skip_to_semicolon();
                        LocatedStatement {
                            statement: Statement::Invalid(err_idx),
                            location: SourceLocation::from_single(start_pos),
                        }
                    }
                }
                _ => {
                    let err_idx = self.cur.add_parse_error(
                        &TokenInfo {
                            code_pointer: start_pos,
                        },
                        "repeat: expected counter declaration like 'i(0)' before ','",
                    );
                    self.cur.skip_to_semicolon();
                    LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    }
                }
            }
        } else {
            let err_idx = self
                .cur
                .add_end_error("expected ',' or ';' after repeat expression");
            self.cur.skip_to_semicolon();
            LocatedStatement {
                statement: Statement::Invalid(err_idx),
                location: SourceLocation::from_single(start_pos),
            }
        }
    }

    /// `while:` 文を解析する
    pub(super) fn parse_to_statements_while(&mut self, start_pos: usize) -> LocatedStatement {
        self.cur.iter.next(); // while キーワードを消費（コロンも内包済み）

        // 条件式をパース
        let cond = parse_expression(self.cur);

        // '{' を期待
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::BraceL);
        let body = self.parse_nested_statements();
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::BraceR);

        // ';' を消費
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);

        let end_pos = self.cur.current_pos();
        LocatedStatement {
            statement: Statement::While(cond, body),
            location: SourceLocation::new(start_pos, end_pos),
        }
    }

    /// `break:` 文を解析する
    pub(super) fn parse_to_statements_break(&mut self, start_pos: usize) -> LocatedStatement {
        self.cur.iter.next();
        let end_pos = self.cur.current_pos();
        let stmt = LocatedStatement {
            statement: Statement::Break,
            location: SourceLocation::new(start_pos, end_pos),
        };
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);
        stmt
    }

    /// `continue:` 文を解析する
    pub(super) fn parse_to_statements_continue(&mut self, start_pos: usize) -> LocatedStatement {
        self.cur.iter.next();
        let end_pos = self.cur.current_pos();
        let stmt = LocatedStatement {
            statement: Statement::Continue,
            location: SourceLocation::new(start_pos, end_pos),
        };
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);
        stmt
    }
}
