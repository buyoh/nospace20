import unittest
from pathlib import Path

from collect.cli_adapter import (
    COMPILER_CLIS,
    VM_CLIS,
    DirectCompileCli,
    MemoryLimitedVmCli,
    ModeCompileCli,
    UnboundedVmCli,
    detect,
    parse_options,
)
from collect.test_kinds import ALLOC_EXT, DEBUG_EXT
from tests import help_samples as h


class CliAdapterTest(unittest.TestCase):
    """CLI の世代の判定とコマンドラインの組み立て"""

    def test_detect_generations_of_each_tag(self):
        cases = [
            (h.NOSPACE20_V1_0_0, h.WHITESPACE20_V1_0_0, "mode-compile", "unbounded"),
            (h.NOSPACE20_V3_2_0, h.WHITESPACE20_V3_2_0, "mode-compile", "memory-limited"),
            (h.NOSPACE20_V4_2_0, h.WHITESPACE20_V4_2_0, "direct", "memory-limited"),
        ]
        for compiler_help, vm_help, compiler, vm in cases:
            self.assertEqual(detect(compiler_help, COMPILER_CLIS).name, compiler)
            self.assertEqual(detect(vm_help, VM_CLIS).name, vm)

    def test_empty_or_unknown_help_is_not_detected(self):
        self.assertIsNone(detect("", COMPILER_CLIS))
        self.assertIsNone(detect("", VM_CLIS))
        self.assertIsNone(detect("Usage: something --verbose", COMPILER_CLIS))

    def test_similar_option_names_do_not_match(self):
        options = parse_options("  --model <M>\n  --mode-x\n  --no-std-ext\n  -o, --output <O>\n")
        self.assertNotIn("--mode", options)
        self.assertFalse(ModeCompileCli.accepts(options))
        self.assertTrue(DirectCompileCli.accepts(options))

    def test_compile_commands(self):
        src, out, binary = Path("in.ns"), Path("out.ws"), Path("/b/nospace20")
        self.assertEqual(
            ModeCompileCli().compile_command(binary, src, out, (DEBUG_EXT, ALLOC_EXT)),
            ["/b/nospace20", "--mode", "compile", "--no-std-ext", "--std-ext", "debug",
             "--std-ext", "alloc", "in.ns", "-o", "out.ws"],
        )
        self.assertEqual(
            DirectCompileCli().compile_command(binary, src, out, ()),
            ["/b/nospace20", "--no-std-ext", "in.ns", "-o", "out.ws"],
        )

    def test_run_commands(self):
        program, binary = Path("out.ws"), Path("/b/whitespace20")
        self.assertEqual(
            MemoryLimitedVmCli().run_command(binary, program, (DEBUG_EXT,)),
            ["/b/whitespace20", "--std-ext", "debug", "--debug", "--max-steps", "1000000",
             "--max-memory-cells", "16777216", "out.ws"],
        )
        # alloc は whitespace20 に引数を足さない
        self.assertEqual(
            UnboundedVmCli().run_command(binary, program, (ALLOC_EXT,)),
            ["/b/whitespace20", "--debug", "--max-steps", "1000000", "out.ws"],
        )


if __name__ == "__main__":
    unittest.main()
