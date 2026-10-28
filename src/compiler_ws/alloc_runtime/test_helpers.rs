use super::*;

/// alloc/free 操作を表す列挙型
pub enum AllocOp {
    /// __rt_alloc(size), 結果のポインタをヒープ上の slot に保存
    Alloc { size: i64, slot: i64 },
    /// __rt_free(heap[slot])
    Free { slot: i64 },
}

/// slot をヒープアドレスに変換（負のアドレスを使用して衝突を回避）
pub fn slot_addr(slot: i64) -> i64 {
    -1000 - slot
}

/// alloc/free 操作列を受け取り、実行後の VM を返すヘルパー
///
/// 各操作は返されたポインタをヒープに保存するため、実行後のデータスタックは空でなければならない
/// （`__rt_alloc` / `__rt_free` が作業用の値をスタックに残していないことを全利用テストで検査する）。
pub fn run_alloc_free_sequence(
    runtime: &dyn AllocRuntime,
    global_heap_size: i64,
    ops: &[AllocOp],
) -> crate::whitespace::WhitespaceVM {
    use crate::compiler_ws::instruction::Instruction;
    use crate::compiler_ws::label::reserved_labels;
    use crate::compiler_ws::program::WsProgram;
    use crate::compiler_ws::types::WsNumber;
    use crate::whitespace::{StepResult, WhitespaceVM};

    let mut prog = WsProgram::new();
    prog.append(runtime.generate_memory_init(global_heap_size));

    for op in ops {
        match op {
            AllocOp::Alloc { size, slot } => {
                prog.extend([
                    Instruction::Push(WsNumber(*size)),
                    Instruction::Call(reserved_labels::RT_ALLOC),
                    // stack: [ptr]
                    Instruction::Push(WsNumber(slot_addr(*slot))),
                    Instruction::Swap,
                    Instruction::Store,
                    // heap[slot_addr] = ptr
                ]);
            }
            AllocOp::Free { slot } => {
                prog.extend([
                    Instruction::Push(WsNumber(slot_addr(*slot))),
                    Instruction::Retrieve,
                    // stack: [ptr]
                    Instruction::Call(reserved_labels::RT_FREE),
                ]);
            }
        }
    }

    prog.push(Instruction::Exit);
    prog.append(runtime.generate_subroutines());

    let mut vm = WhitespaceVM::from_instructions(prog.into_instructions()).unwrap();
    let result = vm.run(1_000_000);
    assert!(
        matches!(result, StepResult::Complete),
        "VM should exit normally, got: {:?}",
        result
    );
    assert!(
        vm.data_stack().is_empty(),
        "alloc/free should leave no values on the stack, got: {:?}",
        vm.data_stack()
    );
    vm
}

/// プロローグの直前にスタックの底へ積む番兵（プロローグが引数より下に触れないことの確認用）
pub const STACK_SENTINEL: i64 = 777;

/// `[STACK_SENTINEL, args[0], ..., args[n-1]]` を積んでプロローグだけを実行し、実行後の VM を返すヘルパー
///
/// 呼び出し側（`ExecExpression::UserFunction`）と同じく `args[0]` から順に積む。
pub fn run_prologue(
    runtime: &dyn AllocRuntime,
    local_heap_size: i64,
    args: &[i64],
    arg_offsets: &[i64],
) -> crate::whitespace::WhitespaceVM {
    use crate::compiler_ws::instruction::Instruction;
    use crate::compiler_ws::program::WsProgram;
    use crate::compiler_ws::types::WsNumber;
    use crate::whitespace::{StepResult, WhitespaceVM};

    let mut prog = WsProgram::new();
    // グローバル領域を空でなくし、新しいフレームの先頭が old_LHB（= GLOBAL_PTR）と異なるようにする
    prog.append(runtime.generate_memory_init(2));
    prog.push(Instruction::Push(WsNumber(STACK_SENTINEL)));
    for arg in args {
        prog.push(Instruction::Push(WsNumber(*arg)));
    }
    prog.append(runtime.generate_function_prologue(local_heap_size, arg_offsets));
    prog.push(Instruction::Exit);
    prog.append(runtime.generate_subroutines());

    let mut vm = WhitespaceVM::from_instructions(prog.into_instructions()).unwrap();
    let result = vm.run(10000);
    assert!(
        matches!(result, StepResult::Complete),
        "VM should exit normally, got: {:?}",
        result
    );
    vm
}

/// `run_prologue` の実行後の状態を検証する（`run_prologue` のメモリ初期化を前提に、`old_LHB` = GLOBAL_PTR とする）
///
/// - スタックが `[STACK_SENTINEL, old_LHB]` だけになっていること（引数が残っていない）
/// - `heap[LHB]` が新しいフレームの先頭で、`old_LHB` と異なること
/// - `heap[LHB + arg_offsets[i]] = args[i]`
pub fn assert_prologue_state(
    vm: &crate::whitespace::WhitespaceVM,
    args: &[i64],
    arg_offsets: &[i64],
) {
    use crate::compiler_ws::memory::heap_layout;

    // memory_init 直後の LOCAL_HEAP_BEGIN は GLOBAL_PTR（グローバル領域の先頭）
    let old_lhb = heap_layout::GLOBAL_PTR;
    assert_eq!(vm.data_stack(), &[STACK_SENTINEL, old_lhb]);
    let heap = vm.heap();
    let ptr = heap
        .get(&heap_layout::LOCAL_HEAP_BEGIN)
        .copied()
        .expect("LOCAL_HEAP_BEGIN should be set");
    assert_ne!(
        ptr, old_lhb,
        "LOCAL_HEAP_BEGIN should point to the new frame"
    );
    for (arg, offset) in args.iter().zip(arg_offsets) {
        assert_eq!(
            heap.get(&(ptr + offset)).copied(),
            Some(*arg),
            "heap[ptr + {}] should hold the argument",
            offset
        );
    }
}

/// 式の途中の return を模して、プロローグ → 中間値と戻り値を積む → エピローグ → 同じサイズの再確保を実行するヘルパー
///
/// スタックは `[STACK_SENTINEL, old_LHB, v_1, ..., v_d, rv]` の状態で
/// `generate_function_epilogue(d)` を実行する（`v_i` = `i`、d = `values_below_return`）。
/// 確保したフレームの先頭を `heap[slot_addr(0)]`、エピローグ後に同じサイズで再確保した
/// ポインタを `heap[slot_addr(1)]` に保存する。
pub fn run_prologue_epilogue(
    runtime: &dyn AllocRuntime,
    local_heap_size: i64,
    values_below_return: usize,
    return_value: i64,
) -> crate::whitespace::WhitespaceVM {
    use crate::compiler_ws::instruction::Instruction;
    use crate::compiler_ws::label::reserved_labels;
    use crate::compiler_ws::memory::heap_layout;
    use crate::compiler_ws::program::WsProgram;
    use crate::compiler_ws::types::WsNumber;
    use crate::whitespace::{StepResult, WhitespaceVM};

    let mut prog = WsProgram::new();
    prog.append(runtime.generate_memory_init(2));
    prog.push(Instruction::Push(WsNumber(STACK_SENTINEL)));
    prog.append(runtime.generate_function_prologue(local_heap_size, &[]));
    // heap[slot_addr(0)] = フレームの先頭
    prog.extend([
        Instruction::Push(WsNumber(slot_addr(0))),
        Instruction::Push(WsNumber(heap_layout::LOCAL_HEAP_BEGIN)),
        Instruction::Retrieve,
        Instruction::Store,
    ]);
    for i in 1..=values_below_return {
        let v = i64::try_from(i).unwrap();
        prog.push(Instruction::Push(WsNumber(v)));
    }
    prog.push(Instruction::Push(WsNumber(return_value)));
    prog.append(runtime.generate_function_epilogue(values_below_return));
    // heap[slot_addr(1)] = 同じサイズで再確保したポインタ
    prog.extend([
        Instruction::Push(WsNumber(local_heap_size)),
        Instruction::Call(reserved_labels::RT_ALLOC),
        Instruction::Push(WsNumber(slot_addr(1))),
        Instruction::Swap,
        Instruction::Store,
    ]);
    prog.push(Instruction::Exit);
    prog.append(runtime.generate_subroutines());

    let mut vm = WhitespaceVM::from_instructions(prog.into_instructions()).unwrap();
    let result = vm.run(10000);
    assert!(
        matches!(result, StepResult::Complete),
        "VM should exit normally, got: {:?}",
        result
    );
    vm
}

/// `run_prologue_epilogue` の実行後の状態を検証する
///
/// - スタックが `[STACK_SENTINEL, rv]` だけになっていること（old_LHB・中間値が残っていない）
/// - `heap[LHB]` が `old_LHB`（= GLOBAL_PTR）に戻っていること
/// - フレームが解放され、同じサイズの再確保で同じアドレスが返ること
pub fn assert_epilogue_state(vm: &crate::whitespace::WhitespaceVM, return_value: i64) {
    use crate::compiler_ws::memory::heap_layout;

    assert_eq!(vm.data_stack(), &[STACK_SENTINEL, return_value]);
    let heap = vm.heap();
    assert_eq!(
        heap.get(&heap_layout::LOCAL_HEAP_BEGIN).copied(),
        Some(heap_layout::GLOBAL_PTR),
        "LOCAL_HEAP_BEGIN should be restored to old_LHB"
    );
    let frame = heap.get(&slot_addr(0)).copied();
    assert!(frame.is_some());
    assert_eq!(
        heap.get(&slot_addr(1)).copied(),
        frame,
        "the freed frame should be reused by the next allocation of the same size"
    );
}
