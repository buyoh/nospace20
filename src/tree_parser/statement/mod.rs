//! 文の構文解析
//!
//! `StatementBuilder` 本体と文の振り分け、入口関数。各文の解析は子モジュールに分けている
//! （宣言系: variable / constexpr_alias、定義系: definition、制御構文: control）。

use std::iter;

use crate::{
    base::{CodeParseError, SourceLocation},
    token_parser::{Keyword, PrettyToken, Token},
};

use super::cursor::ParserCursor;
use super::expression::parse_expression;

mod constexpr_alias;
mod control;
mod definition;
mod repeat_desugar;
mod types;
mod variable;

pub use types::*;

/// 文の構文解析器
///
/// トークン位置・エラー列・ネスト深度は `ParserCursor` に置き、式パーサと共有する。
struct StatementBuilder<'c, 'b: 'a, 'a> {
    cur: &'c mut ParserCursor<'b, 'a>,
}

impl<'c, 'b: 'a, 'a> StatementBuilder<'c, 'b, 'a> {
    /// ブロック本体（`{` `}` の内側）の文の列を解析する（ネスト 1 段）
    ///
    /// 上限超過時はエラーを記録して中身を解析しない（トークンは消費しない）。
    // バグ修正: 従来はネスト深度に上限がなく、深いブロックのネストで再帰が Rust のスタックを
    // 使い切って abort していた。解決策: ネスト深度を数え、上限を超える入力はパースエラーにする。
    fn parse_nested_statements(&mut self) -> Vec<LocatedStatement> {
        if self.cur.enter_nesting(1).is_err() {
            return vec![];
        }
        let ss = self.parse_to_statements();
        self.cur.leave_nesting(1);
        ss
    }

    fn parse_to_statements_block(&mut self) -> Vec<LocatedStatement> {
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::BraceL);
        let ss = self.parse_nested_statements();
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::BraceR);
        ss
    }

    fn parse_to_statements(&mut self) -> Vec<LocatedStatement> {
        let mut statements = Vec::<LocatedStatement>::new();
        while let Some(token) = self.cur.iter.peek() {
            let start_pos = token.1.code_pointer;
            match &token.0 {
                Token::Keyword(Keyword::Let) => {
                    statements.extend(self.parse_to_statements_variable(start_pos, false));
                    continue;
                }
                Token::Keyword(Keyword::Static) => {
                    statements.extend(self.parse_to_statements_variable(start_pos, true));
                    continue;
                }
                Token::Keyword(Keyword::Constexpr) => {
                    statements.extend(self.parse_constexpr_declarations(start_pos));
                    continue;
                }
                Token::Keyword(Keyword::Alias) => {
                    statements.extend(self.parse_alias_declarations(start_pos));
                    continue;
                }
                Token::Keyword(Keyword::Final) => {
                    statements.extend(self.parse_to_statements_final_variable(start_pos));
                    continue;
                }
                Token::Keyword(Keyword::Func) => {
                    statements.push(self.parse_to_statements_func(start_pos));
                    continue;
                }
                Token::Keyword(Keyword::Return) => {
                    statements.push(self.parse_to_statements_return(start_pos));
                    continue;
                }
                Token::Keyword(Keyword::Break) => {
                    statements.push(self.parse_to_statements_break(start_pos));
                    continue;
                }
                Token::Keyword(Keyword::Continue) => {
                    statements.push(self.parse_to_statements_continue(start_pos));
                    continue;
                }
                Token::Keyword(Keyword::While) => {
                    statements.push(self.parse_to_statements_while(start_pos));
                    continue;
                }
                Token::Keyword(Keyword::For) => {
                    let stmt = self.parse_to_statements_for(start_pos);
                    statements.push(stmt);
                    continue;
                }
                Token::Keyword(Keyword::Repeat) => {
                    let stmt = self.parse_to_statements_repeat(start_pos);
                    statements.push(stmt);
                    continue;
                }
                Token::Keyword(Keyword::Namespace) => {
                    let stmt = self.parse_to_statements_namespace(start_pos);
                    statements.push(stmt);
                    continue;
                }
                Token::Keyword(Keyword::Import) => {
                    let stmt = self.parse_to_statements_import(start_pos);
                    statements.push(stmt);
                    continue;
                }
                Token::Keyword(Keyword::Struct) => {
                    let stmt = self.parse_to_statements_struct(start_pos);
                    statements.push(stmt);
                    continue;
                }
                Token::BraceR => {
                    break;
                }
                _ => {}
            }
            let expr = parse_expression(self.cur);
            let end_pos = self.cur.current_pos();
            statements.push(LocatedStatement {
                statement: Statement::Expression(expr),
                location: SourceLocation::new(start_pos, end_pos),
            });
            match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);
        }
        statements
    }
}

/// 共有 cursor 上で文の列を解析する（式パーサのブロック・if 本体から呼ぶ）
pub(super) fn parse_statements(cur: &mut ParserCursor) -> Vec<LocatedStatement> {
    StatementBuilder { cur }.parse_to_statements()
}

/// 文の列を解析する入口（`parse_to_tree`・単体テスト用）
pub(super) fn parse_to_statements(
    iter: &mut iter::Peekable<std::slice::Iter<PrettyToken>>,
) -> (Vec<LocatedStatement>, Vec<CodeParseError>) {
    let mut cur = ParserCursor::new(iter);
    let stats = parse_statements(&mut cur);
    (stats, cur.into_errors())
}

#[cfg(test)]
mod test;
