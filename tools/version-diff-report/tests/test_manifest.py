import unittest

from collect.manifest import ManifestError, parse_manifest
from collect.test_kinds import CompileErrorKind, SuccessIoKind

MANIFEST = """
tests:
  - name: test_io
    type: success_io
    path: io/puti_001
    std_ext: [alloc]
    comment: "io test"
  - name: test_compile
    type: compile_error
    path: x/err_001
    exclude_targets: [whitespace-self]
  # - name: disabled
  #   type: success
  #   path: d
  - name: test_bench
    type: benchmark
    path: b/bench
"""


class ManifestTest(unittest.TestCase):
    """manifest の読み込み"""

    def test_entries_have_kind_and_base_path(self):
        parsed = parse_manifest(MANIFEST)
        io, compile_ = parsed.entries
        self.assertIsInstance(io.kind, SuccessIoKind)
        self.assertEqual(io.spec.base_path, "resources/tests/passes/io/puti_001")
        self.assertEqual(io.spec.std_ext, ("alloc",))
        self.assertEqual(io.spec.comment, "io test")
        self.assertIsInstance(compile_.kind, CompileErrorKind)
        self.assertEqual(compile_.spec.base_path, "resources/tests/fails/compile/x/err_001")
        self.assertEqual(compile_.spec.exclude_targets, ("whitespace-self",))

    def test_unknown_type_is_separated(self):
        parsed = parse_manifest(MANIFEST)
        self.assertEqual(
            [(u.name, u.type, u.reason) for u in parsed.unsupported],
            [("test_bench", "benchmark", "unknown type")],
        )

    def test_invalid_entries_and_unsafe_paths_are_unsupported(self):
        text = "tests:\n  - just a string\n  - {name: up, type: success, path: ../../etc/x}\n  - {name: abs, type: success, path: /x}\n  - {name: ok, type: success, path: a, std_ext: alloc}\n"
        parsed = parse_manifest(text)
        self.assertEqual([e.spec.name for e in parsed.entries], ["ok"])
        self.assertEqual(parsed.entries[0].spec.std_ext, ("alloc",))
        self.assertEqual(
            [(u.name, u.reason) for u in parsed.unsupported],
            [("just a string", "invalid entry"), ("up", "unsafe path"), ("abs", "unsafe path")],
        )

    def test_invalid_top_level_is_an_error(self):
        with self.assertRaises(ManifestError):
            parse_manifest("- a\n- b\n")

    def test_missing_manifest(self):
        parsed = parse_manifest(None)
        self.assertEqual((parsed.entries, parsed.unsupported), ((), ()))


if __name__ == "__main__":
    unittest.main()
