import unittest

from collect.outcome import (
    STATUS_RULES,
    Normalizer,
    RawRun,
    build_outcome,
    make_raw_run,
    split_vm_stderr,
)
from collect.process import ProcessResult
from tests.stubs import ok

NORMALIZER = Normalizer("/abs/work")
DEBUG_BLOCK = "Total steps: 58\nFinal stack size: 1\nHeap size: 2\nTraced values: {0: 1, 2: 3}\n"


def outcome(compile_result: ProcessResult, run_result: ProcessResult | None = None):
    return build_outcome(make_raw_run(compile_result, run_result, (["nospace20", "/abs/work/a.ns"],)), NORMALIZER)


class OutcomeTest(unittest.TestCase):
    """正規化と status の決定"""

    def test_split_vm_stderr_by_position(self):
        vm = split_vm_stderr("__clog: 5\n" + DEBUG_BLOCK + "Runtime error: assertion failed: 0\n")
        self.assertEqual(vm.run_log, "__clog: 5\n")
        self.assertEqual(vm.run_error, "Runtime error: assertion failed: 0\n")
        self.assertEqual(vm.traced, {0: 1, 2: 3})
        self.assertEqual(vm.total_steps, 58)

    def test_split_vm_stderr_without_debug_block(self):
        vm = split_vm_stderr("Parse error: bad\n")
        self.assertEqual((vm.run_log, vm.run_error, vm.traced), ("", "Parse error: bad\n", None))

    def test_v1_unprefixed_error_goes_to_run_error(self):
        vm = split_vm_stderr("Total steps: 34\nFinal stack size: 2\nHeap size: 2\nAssertion failed with value: 0\n")
        self.assertEqual(vm.run_error, "Assertion failed with value: 0\n")

    def test_diagnostics_on_stdout_and_stderr_are_the_same(self):
        message = "error: unexpected token\n  (internal: src/tree_parser/cursor.rs:57)\nline:1 column:25\n"
        v1 = outcome(ProcessResult(1, message, ""))
        v4 = outcome(ProcessResult(1, "", message.replace("cursor.rs:57", "statement/mod.rs:118")))
        self.assertEqual(v1.compile_diagnostics, "error: unexpected token\nline:1 column:25\n")
        self.assertEqual(v1.compile_diagnostics, v4.compile_diagnostics)
        self.assertEqual(v1.status, "compile_error")

    def test_status_ok_and_runtime_error_and_step_limit(self):
        self.assertEqual(outcome(ok(), ok("3", DEBUG_BLOCK)).status, "ok")
        self.assertEqual(outcome(ok(), ok("", DEBUG_BLOCK + "Runtime error: x\n", 1)).status, "runtime_error")
        limited = ok("", "Total steps: 1000000\nExecution limit exceeded\n", 1)
        self.assertEqual(outcome(ok(), limited).status, "step_limit")

    def test_panic_is_crash_even_for_compile_failure(self):
        result = outcome(ProcessResult(101, "", "thread 'main' panicked at src/x.rs:1:2:\nboom\n"))
        self.assertEqual(result.status, "crash")
        self.assertIn("panicked at <location>", result.compile_diagnostics)

    def test_thread_id_is_removed(self):
        result = outcome(ProcessResult(101, "", "thread 'main' (252312) panicked at src/x.rs:1:2:\n"))
        self.assertEqual(result.compile_diagnostics, "thread 'main' panicked at <location>:\n")

    def test_stack_overflow_abort_is_crash(self):
        stderr = "\nthread 'main' (254272) has overflowed its stack\nfatal runtime error: stack overflow, aborting\n"
        self.assertEqual(outcome(ProcessResult(-6, "", stderr)).status, "crash")
        # シグナルでの終了は文言が無くても crash
        self.assertEqual(outcome(ok(), ProcessResult(-11, "", "")).status, "crash")

    def test_panic_text_in_a_diagnostic_source_line_is_not_a_crash(self):
        stderr = "error: undefined\nline:1 column:1\nthread 'main' panicked at x\n  __clog(\"has overflowed its stack\");\n"
        # 診断に表示されるソースの行・__clog の出力の途中の文字列は panic とみなさない（行頭の "thread '...'" だけ）
        self.assertEqual(outcome(ProcessResult(1, "", stderr.replace("thread", "  thread"))).status, "compile_error")

    def test_clap_usage_error_is_arg_error(self):
        stderr = "error: invalid value 'foo' for '--std-ext <STD_EXT>'\n\nFor more information, try '--help'.\n"
        self.assertEqual(outcome(ProcessResult(2, "", stderr)).status, "arg_error")
        # exit 2 でも clap の書式でなければ compile_error
        self.assertEqual(outcome(ProcessResult(2, "", "error: something\n")).status, "compile_error")

    def test_timeout_has_priority(self):
        timed_out = ProcessResult(None, "", "", timed_out=True)
        self.assertEqual(outcome(ok(), timed_out).status, "timeout")

    def test_work_dir_is_replaced(self):
        result = outcome(ProcessResult(1, "", "error: in /abs/work/a.ns\n"))
        self.assertEqual(result.compile_diagnostics, "error: in <work>/a.ns\n")
        self.assertEqual(result.commands, ("nospace20 <work>/a.ns",))

    def test_last_status_rule_always_matches(self):
        raw = RawRun(ok(), None)
        self.assertTrue(STATUS_RULES[-1].matches(raw))


if __name__ == "__main__":
    unittest.main()
