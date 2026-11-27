//! 構文解析のカーソル（トークン位置・エラー列・ネスト深度）

use std::borrow::Cow;
use std::iter::Peekable;
use std::slice;

use crate::base::CodeParseError;
use crate::code_parse_error;
use crate::token_parser::{PrettyToken, Token, TokenInfo};

use super::nesting::{NestingTracker, SavedPeak};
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
    nesting: NestingTracker,
    /// 入力の最後のトークンの `code_pointer`（トークンがなければ 0）。EOF 時の位置として使う
    eof_pos: usize,
}

impl<'b: 'a, 'a> ParserCursor<'b, 'a> {
    pub(super) fn new(iter: &'a mut Peekable<slice::Iter<'b, PrettyToken>>) -> Self {
        // Peekable<slice::Iter> の clone().last() は slice::Iter::last() に委譲されるので O(1)
        let eof_pos = iter
            .clone()
            .last()
            .map(|(_, info)| info.code_pointer)
            .unwrap_or(0);
        Self {
            iter,
            errors: vec![],
            nesting: NestingTracker::default(),
            eof_pos,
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

    /// 現在のピーク位置の `code_pointer` を返す。トークンがなければ（EOF）最後のトークンの位置を返す
    ///
    /// 構文要素を読み終えた時点で呼ぶと、その要素の `end`（直後のトークンの開始位置）になる。
    /// EOF の場合は最後のトークンの開始位置なので、そのトークン自体は範囲に含まない。
    ///
    /// バグ修正: 従来は式パーサでは EOF で 0 を返し（`end < start` の不正な範囲や `start = 0` の位置になっていた）、
    /// 文パーサでは呼び出し元が渡す既定値（文の開始位置）を返していて、EOF 時の位置が Builder ごとに異なっていた。
    /// 解決策: EOF 時は最後のトークンの位置を返すよう統一した。解析中に得たどの位置以上になるので `start <= end` が保たれる。
    pub(super) fn current_pos(&mut self) -> usize {
        self.iter
            .peek()
            .map(|(_, info)| info.code_pointer)
            .unwrap_or(self.eof_pos)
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

    /// 現在の深さに `extra` 段加えると上限（`MAX_NESTING_DEPTH`）を超える場合、エラーを記録して
    /// そのインデックスを `Err` で返す（深さは変えない）
    pub(super) fn check_nesting(&mut self, extra: usize) -> Result<(), usize> {
        if self.nesting.exceeds(extra) {
            return Err(self.add_nesting_error());
        }
        Ok(())
    }

    /// ネストを `levels` 段深くする
    ///
    /// 上限（`MAX_NESTING_DEPTH`）を超える場合は深くせず（トークンも消費せず）、
    /// エラーを記録してそのインデックスを `Err` で返す。成功時は対応する `leave_nesting` を呼ぶこと。
    pub(super) fn enter_nesting(&mut self, levels: usize) -> Result<(), usize> {
        self.check_nesting(levels)?;
        self.nesting.enter(levels);
        Ok(())
    }

    /// `enter_nesting` で深くしたネストを戻す
    pub(super) fn leave_nesting(&mut self, levels: usize) {
        self.nesting.leave(levels);
    }

    /// 現在の深さから `height` 段の部分木を作ったことを記録する（`NestingTracker::record_height`）
    pub(super) fn record_height(&mut self, height: usize) {
        self.nesting.record_height(height);
    }

    /// 部分木の高さの計測を始める（`NestingTracker::begin_measure`）
    pub(super) fn begin_measure(&mut self) -> SavedPeak {
        self.nesting.begin_measure()
    }

    /// 部分木の高さの計測を終え、到達した高さを返す（`NestingTracker::end_measure`）
    pub(super) fn end_measure(&mut self, saved: SavedPeak) -> usize {
        self.nesting.end_measure(saved)
    }
}
