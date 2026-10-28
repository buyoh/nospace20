//! ランタイムメモリアロケータのコード生成
//!
//! `AllocRuntime` trait は、Whitespace コンパイル時のメモリ管理コード生成を抽象化する。
//! 実装を差し替えることで、異なるメモリ管理方式（バンプ方式、FSBA 等）を選択可能にする。
//!
//! 全ての `AllocRuntime` 実装は `__rt_alloc(size) → ptr` / `__rt_free(ptr)` サブルーチンを
//! 提供しなければならない。スタックフレーム確保もこれらのサブルーチンを経由する。

mod bump;
mod fsba;

pub use bump::BumpAllocRuntime;
pub use fsba::FsbaFirstFitAllocRuntime;

use crate::compiler_ws::{
    instruction::Instruction, label::reserved_labels, memory::heap_layout, program::WsProgram,
    types::WsNumber,
};

/// ランタイムメモリアロケータの WS コード生成を担当する trait。
///
/// 各メソッドは Whitespace 命令列 (`WsProgram`) を返す。
/// 実装を差し替えることで、異なるメモリ管理方式を選択可能にする。
pub trait AllocRuntime {
    /// ヘッダー部分のメモリ初期化コードを生成。
    ///
    /// ヒープの予約アドレスを初期化する。
    /// `global_heap_size`: グローバル領域（グローバル変数・static 変数・初期化文が使う変数）の合計サイズ
    fn generate_memory_init(&self, global_heap_size: i64) -> WsProgram;

    /// グローバル領域の直後にアロケータが置く管理領域のスロット数。
    ///
    /// `generate_memory_init` は `GLOBAL_PTR + global_heap_size + この値` までのアドレスを計算するため、
    /// `GlobalLayout::compute` がこの値も含めて i64 に収まることを検査する。
    fn reserved_tail_slots(&self) -> i64;

    /// フッター部分のサブルーチン定義コードを生成。
    ///
    /// アロケータが使用するサブルーチン（`__rt_alloc`, `__rt_free` 等）を定義する。
    /// 全ての実装は最低限 `__rt_alloc` と `__rt_free` を定義しなければならない。
    fn generate_subroutines(&self) -> WsProgram;

    /// 関数プロローグ: 引数コピー + フレーム確保
    ///
    /// スタック入力: `[..., args[0], ..., args[n-1]]`（先頭は `args[n-1]`）
    /// スタック出力: `[..., old_context]`
    ///
    /// 呼び出し後:
    /// - `heap[LOCAL_HEAP_BEGIN]` = 新フレーム先頭アドレス
    /// - 引数は `heap[LOCAL_HEAP_BEGIN + arg_offsets[i]]` に格納済み
    /// - `old_context` はエピローグで使用するコンテキスト復元データ。関数本体の実行中ずっと
    ///   フレーム値の一番下にあり、return の時点で戻り値と d 個の中間値（d はエピローグの
    ///   `values_below_return`）の下にちょうど 1 セル置かれている
    fn generate_function_prologue(&self, local_heap_size: i64, arg_offsets: &[i64]) -> WsProgram;

    /// 関数エピローグ: フレーム解放 + コンテキスト復元
    ///
    /// スタック入力: `[..., old_context, v_1, ..., v_d, rv]`（d = `values_below_return`。式の途中の
    /// return で戻り値の下に残っている中間値の個数。通常は 0）
    /// スタック出力: `[..., rv]`
    ///
    /// `old_context` は 1 セル固定（実装は深さ d + 3 から Copy で読み、`Slide(d + 1)` で捨てる）。
    /// `__rt_free` はスタック先頭の `ptr` だけを消費し、その下の値に触れてはならない
    fn generate_function_epilogue(&self, values_below_return: usize) -> WsProgram;
}

/// 関数プロローグの共通実装（BumpAllocRuntime / FsbaFirstFitAllocRuntime で共有）。
///
/// 両アロケータで `__rt_alloc` / `__rt_free` サブルーチン経由のフレーム管理フローは同一であるため、
/// ここで共通化する。
///
/// スタック入力: `[..., args[0], ..., args[n-1]]`（呼び出し側が `args[0]` から積むため、先頭は `args[n-1]`）
/// スタック出力: `[..., old_LHB]`
pub(super) fn generate_common_prologue(local_heap_size: i64, arg_offsets: &[i64]) -> WsProgram {
    let mut prog = WsProgram::new();
    let arg_count = arg_offsets.len();

    // 1. 現在の LOCAL_HEAP_BEGIN をスタックに退避（old_context）
    //    スタック: [args[0], ..., args[n-1]] → [args[0], ..., args[n-1], old_LHB]
    prog.extend([
        Instruction::Push(WsNumber(heap_layout::LOCAL_HEAP_BEGIN)),
        Instruction::Retrieve,
    ]);

    // 2. __rt_alloc(local_heap_size) を呼び出し: ptr を取得
    //    スタック: [..., old_LHB] → [..., old_LHB, ptr]
    prog.extend([
        Instruction::Push(WsNumber(local_heap_size)),
        Instruction::Call(reserved_labels::RT_ALLOC),
    ]);

    // 3. 引数を heap[ptr + offset] にコピー
    //    ptr をスタックに残したまま、引数をスタックから Copy で読む。引数はコピー中に
    //    スタックから消えないため、args[i] の深さはループ中で変わらない。
    //    スタック: [args[0], ..., args[n-1], old_LHB, ptr, addr] で
    //    addr = 0, ptr = 1, old_LHB = 2, args[n-1] = 3, args[i] = n + 2 - i
    for (i, offset) in arg_offsets.iter().enumerate() {
        // 引数の個数は意味解析を通ったソースの引数リストの長さで、i64 に収まる
        let depth = i64::try_from(arg_count + 2 - i).expect("argument count fits in i64");
        prog.extend([
            Instruction::Duplicate,
            Instruction::Push(WsNumber(*offset)),
            Instruction::Add,
            // スタック: [..., old_LHB, ptr, ptr+offset]
            Instruction::Copy(WsNumber(depth)),
            // スタック: [..., old_LHB, ptr, ptr+offset, args[i]]
            Instruction::Store,
            // heap[ptr+offset] = args[i]
            // スタック: [..., old_LHB, ptr]
        ]);
    }

    // 4. LOCAL_HEAP_BEGIN = ptr
    //    スタック: [..., old_LHB, ptr] → [..., old_LHB]
    prog.extend([
        Instruction::Push(WsNumber(heap_layout::LOCAL_HEAP_BEGIN)),
        Instruction::Swap,
        // スタック: [..., old_LHB, &LHB, ptr]
        Instruction::Store,
        // heap[LHB] = ptr
    ]);

    // 5. 引数を捨てる
    //    スタック: [..., args[0], ..., args[n-1], old_LHB] → [..., old_LHB]
    if arg_count > 0 {
        let count = i64::try_from(arg_count).expect("argument count fits in i64");
        prog.push(Instruction::Slide(WsNumber(count)));
    }

    // スタック出力: [..., old_LHB]
    prog
}

/// 関数エピローグの共通実装（BumpAllocRuntime / FsbaFirstFitAllocRuntime で共有）。
///
/// プロローグが残した `old_LHB` は、戻り値と d 個の中間値（d = `values_below_return`）の下に
/// ちょうど 1 セル置かれている前提で、Copy で読む。
///
/// スタック入力: `[..., old_LHB, v_1, ..., v_d, rv]`
/// スタック出力: `[..., rv]`
pub(super) fn generate_common_epilogue(values_below_return: usize) -> WsProgram {
    let mut prog = WsProgram::new();
    // d は式の入れ子の深さで、i64 に収まる
    let old_lhb_depth = values_below_return
        .checked_add(3)
        .and_then(|n| i64::try_from(n).ok())
        .expect("values below return value fit in i64");
    let frame_value_count = values_below_return
        .checked_add(1)
        .and_then(|n| i64::try_from(n).ok())
        .expect("values below return value fit in i64");

    // スタック入力: [old_LHB, v_1..v_d, rv]

    // 1. ptr = LOCAL_HEAP_BEGIN
    prog.extend([
        Instruction::Push(WsNumber(heap_layout::LOCAL_HEAP_BEGIN)),
        Instruction::Retrieve,
        // スタック: [old_LHB, v_1..v_d, rv, ptr]
    ]);

    // 2. LOCAL_HEAP_BEGIN = old_LHB
    //    (copy depth: 0=&LHB, 1=ptr, 2=rv, 3=v_d, ..., d+2=v_1, d+3=old_LHB。d = 0 では 3=old_LHB)
    prog.extend([
        Instruction::Push(WsNumber(heap_layout::LOCAL_HEAP_BEGIN)),
        Instruction::Copy(WsNumber(old_lhb_depth)),
        // スタック: [old_LHB, v_1..v_d, rv, ptr, &LHB, old_LHB]
        Instruction::Store,
        // heap[LHB] = old_LHB
        // スタック: [old_LHB, v_1..v_d, rv, ptr]
    ]);

    // 3. __rt_free(ptr)
    //    __rt_free は ptr だけを消費し、その下（old_LHB・中間値・戻り値）に触れない
    prog.extend([
        Instruction::Call(reserved_labels::RT_FREE),
        // スタック: [old_LHB, v_1..v_d, rv]
    ]);

    // 4. 戻り値だけを残す
    prog.extend([
        Instruction::Slide(WsNumber(frame_value_count)),
        // スタック: [rv]
    ]);

    prog
}

#[cfg(test)]
pub(super) mod test_helpers;
