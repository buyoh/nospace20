//! 構文解析のカーソル（トークン位置・エラー列・ネスト深度）

use std::borrow::Cow;
use std::iter::Peekable;
use std::slice;

use crate::base::CodeParseError;
use crate::code_parse_error;
use crate::token_parser::{PrettyToken, Token, TokenInfo};

use super::nesting::NestingTracker;
use super::NESTING_TOO_DEEP_MESSAGE;

/// 構文解析中のトークン位置・エラー列・ネスト深度を保持するカーソル
///
/// `ExpressionBuilder` / `StatementBuilder` が共有し、再帰的に生成される Builder 間で
/// エラー列とネスト深度を引き継ぐ。入口（`parse_to_tree`・単体テスト用の関数）で 1 つだけ作る。
pub(super) struct ParserCursor<'b: 'a, 'a> {
    /// 解析対象のトークン列。Builder からは `cur.iter.next()` / `cur.iter.peek()` で直接操作する
    pub(super) iter: &'a mut Peekable<slice::Iter<'b, PrettyToken>>,
    /// 解析中に記録したエラー。`Expression::Invalid(usize)` / `Statement::Invalid(usize)` はこの Vec のインデックスを指す
    errors: Vec<CodeParseError>,
    /// 構文木のネスト深度
    pub(super) nesting: NestingTracker,
}

impl<'b: 'a, 'a> ParserCursor<'b, 'a> {
    pub(super) fn new(iter: &'a mut Peekable<slice::Iter<'b, PrettyToken>>) -> Self {
        Self {
            iter,
            errors: vec![],
            nesting: NestingTracker::default(),
        }
    }

    pub(super) fn into_errors(self) -> Vec<CodeParseError> {
        self.errors
    }

    /// トークン位置付きのエラーを記録し、そのインデックスを返す
    pub(super) fn add_parse_error(
        &mut self,
        token_info: &TokenInfo,
        msg: impl Into<Cow<'static, str>>,
    ) -> usize {
        let i = self.errors.len();
        self.errors
            .push(code_parse_error!(token_info.code_pointer, msg));
        i
    }

    /// 位置なし（入力末尾）のエラーを記録し、そのインデックスを返す
    pub(super) fn add_end_error(&mut self, msg: impl Into<Cow<'static, str>>) -> usize {
        let i = self.errors.len();
        self.errors.push(code_parse_error!(msg));
        i
    }

    /// 記録済みのエラー件数（引数解析の停滞判定などで使う）
    pub(super) fn error_count(&self) -> usize {
        self.errors.len()
    }

    /// 現在のピーク位置の `code_pointer` を返す。トークンがなければ `default` を返す
    pub(super) fn current_pos_or(&mut self, default: usize) -> usize {
        self.iter
            .peek()
            .map(|(_, info)| info.code_pointer)
            .unwrap_or(default)
    }

    /// 残りトークン数（peek 済みのトークンを含む）。式解析で入力が前進したかの判定に使う
    pub(super) fn remaining_tokens(&self) -> usize {
        self.iter.len()
    }

    /// セミコロンまでトークンをスキップし、セミコロン自体も消費する。
    /// エラーリカバリで多用するパターンを共通化したもの。
    pub(super) fn skip_to_semicolon(&mut self) {
        while let Some((token, _)) = self.iter.peek() {
            if matches!(token, Token::Semicolon) {
                break;
            }
            self.iter.next();
        }
        self.iter.next(); // セミコロンを消費
    }

    /// ネスト深度の上限超過エラーを現在位置に記録する
    pub(super) fn add_nesting_error(&mut self) -> usize {
        match self.iter.peek() {
            Some((_, token_info)) => self.add_parse_error(token_info, NESTING_TOO_DEEP_MESSAGE),
            None => self.add_end_error(NESTING_TOO_DEEP_MESSAGE),
        }
    }

    /// ネストを `levels` 段深くする
    ///
    /// 上限（`MAX_NESTING_DEPTH`）を超える場合は深くせず（トークンも消費せず）、
    /// エラーを記録してそのインデックスを `Err` で返す。成功時は対応する `leave_nesting` を呼ぶこと。
    pub(super) fn enter_nesting(&mut self, levels: usize) -> Result<(), usize> {
        if self.nesting.exceeds(levels) {
            return Err(self.add_nesting_error());
        }
        self.nesting.enter(levels);
        Ok(())
    }

    /// `enter_nesting` で深くしたネストを戻す
    pub(super) fn leave_nesting(&mut self, levels: usize) {
        self.nesting.leave(levels);
    }
}
