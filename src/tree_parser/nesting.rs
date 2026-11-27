//! 構文木のネスト深度の追跡

use super::MAX_NESTING_DEPTH;

/// 構文木のネスト深度の追跡
///
/// `ExpressionBuilder` / `StatementBuilder` が `ParserCursor` を通して共有する。
/// Builder は再帰のたびに作り直されるため、深さは Builder ではなくこの構造体で引き継ぐ。
/// `ParserCursor` の private フィールドとして持ち、Builder からは cursor のメソッド経由で操作する
/// （上限の確認とエラーの記録を cursor 側で一体にするため）。
#[derive(Debug, Default)]
pub(super) struct NestingTracker {
    /// 現在のネスト深度
    depth: usize,
    /// 解析中に到達したネスト深度の最大値（部分木の高さの計測に使う）
    peak: usize,
}

impl NestingTracker {
    /// 現在の深さに `extra` 段加えると上限（`MAX_NESTING_DEPTH`）を超えるか
    pub(super) fn exceeds(&self, extra: usize) -> bool {
        self.depth + extra > MAX_NESTING_DEPTH
    }

    /// ネストを `levels` 段深くする。上限の確認は呼び出し元で `exceeds` により行うこと
    pub(super) fn enter(&mut self, levels: usize) {
        self.depth += levels;
        self.peak = self.peak.max(self.depth);
    }

    /// `enter` で深くしたネストを戻す
    pub(super) fn leave(&mut self, levels: usize) {
        self.depth -= levels;
    }

    /// 現在の深さから `height` 段の部分木を作ったことを記録する
    pub(super) fn record_height(&mut self, height: usize) {
        self.peak = self.peak.max(self.depth + height);
    }

    /// 部分木の高さの計測を始める。戻り値は同じ深さで `end_measure` に渡す
    pub(super) fn begin_measure(&mut self) -> SavedPeak {
        SavedPeak(std::mem::replace(&mut self.peak, self.depth))
    }

    /// 部分木の高さの計測を終え、`begin_measure` 以降に到達した高さ（現在の深さからの段数）を返す
    pub(super) fn end_measure(&mut self, saved: SavedPeak) -> usize {
        let height = self.peak - self.depth;
        self.peak = self.peak.max(saved.0);
        height
    }
}

/// `begin_measure` が退避した計測開始前の `peak`。`end_measure` に渡して復元する
#[must_use]
pub(super) struct SavedPeak(usize);
