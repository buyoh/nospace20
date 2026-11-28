import unittest
from pathlib import Path

from collect.build_cache import BuildRecord
from collect.outcome import Normalizer
from collect.test_kinds import DEBUG_EXT, CaseInput
from collect.toolchain import (
    BuiltToolchain,
    FailedToolchain,
    PreparedInput,
    RunSettings,
    toolchain_from,
)
from tests import help_samples as h
from tests.stubs import StubRunner, ok

SETTINGS = RunSettings(10.0, Normalizer("/work"))
RECORD = BuildRecord(True, Path("/bin/nospace20"), Path("/bin/whitespace20"))
PREPARED = PreparedInput(Path("/work/inputs/p/new/a.ns"))
CASES = (CaseInput("one", "1\n", "1"), CaseInput("two", "2\n", "2"))


def never_called(command, stdin):
    raise AssertionError("no process should be started")


class ToolchainFromTest(unittest.TestCase):
    """ビルドの記録と help からの Toolchain の選択"""

    def test_build_failure(self):
        tc = toolchain_from("v1.0.0", BuildRecord(False, None, None, "boom"), "", "", StubRunner(never_called), SETTINGS)
        self.assertIsInstance(tc, FailedToolchain)
        d = tc.describe()
        self.assertEqual((d.build.status, d.build.stage, d.build.log_tail, d.cli), ("failed", "cargo", "boom", None))

    def test_cli_probe_failure(self):
        tc = toolchain_from("v1.0.0", RECORD, "", h.WHITESPACE20_V1_0_0, StubRunner(never_called), SETTINGS)
        self.assertIsInstance(tc, FailedToolchain)
        self.assertEqual(tc.describe().build.stage, "cli_probe")

    def test_built(self):
        tc = toolchain_from("v1.0.0", RECORD, h.NOSPACE20_V1_0_0, h.WHITESPACE20_V1_0_0, StubRunner(never_called), SETTINGS)
        self.assertIsInstance(tc, BuiltToolchain)
        cli = tc.describe().cli
        self.assertEqual((cli.compiler, cli.vm), ("mode-compile", "unbounded"))


class RunCasesTest(unittest.TestCase):
    """Toolchain によるケースの実行"""

    def test_failed_toolchain_returns_build_failed_per_case(self):
        outcomes = FailedToolchain("cargo", None).run_cases(PREPARED, (DEBUG_EXT,), CASES)
        self.assertEqual([o.status for o in outcomes], ["build_failed", "build_failed"])

    def test_built_toolchain_compiles_once_and_runs_each_case(self):
        def respond(command, stdin):
            if command[0].endswith("whitespace20"):
                return ok(stdin.strip(), "Total steps: 1\n")
            return ok()

        runner = StubRunner(respond)
        tc = toolchain_from("v4.2.0", RECORD, h.NOSPACE20_V4_2_0, h.WHITESPACE20_V4_2_0, runner, SETTINGS)
        outcomes = tc.run_cases(PREPARED, (DEBUG_EXT,), CASES)
        self.assertEqual([o.stdout for o in outcomes], ["1", "2"])
        commands = [c for c, _ in runner.calls]
        self.assertEqual(
            commands[0],
            ["/bin/nospace20", "--no-std-ext", "--std-ext", "debug", "/work/inputs/p/new/a.ns",
             "-o", "/work/inputs/p/new/a.v4.2.0.ws"],
        )
        self.assertEqual(len(commands), 3)
        self.assertEqual([s for _, s in runner.calls], ["", "1\n", "2\n"])
        self.assertTrue(all(env == {"RUST_BACKTRACE": "0"} for env in runner.envs))
        self.assertEqual(outcomes[0].commands[0], "/bin/nospace20 --no-std-ext --std-ext debug <work>/inputs/p/new/a.ns -o <work>/inputs/p/new/a.v4.2.0.ws")

    def test_compile_failure_does_not_run_whitespace20(self):
        runner = StubRunner(lambda command, stdin: ok("", "error: x\n", 1))
        tc = toolchain_from("v1.0.0", RECORD, h.NOSPACE20_V1_0_0, h.WHITESPACE20_V1_0_0, runner, SETTINGS)
        outcomes = tc.run_cases(PREPARED, (), CASES)
        self.assertEqual([o.status for o in outcomes], ["compile_error", "compile_error"])
        self.assertEqual(len(runner.calls), 1)
        self.assertEqual(runner.calls[0][0][1:3], ["--mode", "compile"])


if __name__ == "__main__":
    unittest.main()
