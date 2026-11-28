import json
import unittest

from collect.changes import RevisionSnapshot, detect_changes
from collect.manifest import parse_manifest
from collect.revision import git_blob_sha


def manifest(*entries: str) -> str:
    return "tests:\n" + "".join(entries)


def entry(name: str, path: str, type_: str = "success", extra: str = "") -> str:
    return f"  - name: {name}\n    type: {type_}\n    path: {path}\n{extra}"


def snapshot(manifest_text: str, files: dict[str, str]) -> RevisionSnapshot:
    parsed = parse_manifest(manifest_text)
    blobs = {p: git_blob_sha(c.encode()) for p, c in files.items()}
    checks = {}
    for e in parsed.entries:
        text = files.get(f"{e.spec.base_path}.check.json")
        checks[e.spec.base_path] = None if text is None else json.loads(text)
    return RevisionSnapshot(parsed, blobs, checks)


P = "resources/tests/passes/"


def files_for(path: str, source: str = "src", check: str = '{"trace_hit_counts": [1]}') -> dict[str, str]:
    return {f"{P}{path}.ns": source, f"{P}{path}.check.json": check}


class ChangesTest(unittest.TestCase):
    """2 つのリビジョンの間のテストの変更の判定"""

    def kinds(self, old, new):
        result = detect_changes(old, new)
        return [(c.base_path.removeprefix(P), c.kind, c.changed_parts) for c in result.changes], result

    def test_added_and_deleted(self):
        old = snapshot(manifest(entry("a", "a")), files_for("a"))
        new = snapshot(manifest(entry("b", "b")), files_for("b", source="other"))
        kinds, _ = self.kinds(old, new)
        self.assertEqual(kinds, [("a", "deleted", ()), ("b", "added", ())])

    def test_source_only_and_check_only_changes(self):
        old = snapshot(manifest(entry("a", "a"), entry("b", "b")), {**files_for("a"), **files_for("b")})
        new = snapshot(
            manifest(entry("a", "a"), entry("b", "b")),
            {**files_for("a", source="changed"), **files_for("b", check='{"trace_hit_counts": [2]}')},
        )
        kinds, _ = self.kinds(old, new)
        self.assertEqual(kinds, [("a", "modified", ("source",)), ("b", "modified", ("check",))])

    def test_comment_and_order_only_is_unchanged(self):
        old = snapshot(manifest(entry("a", "a"), entry("b", "b")), {**files_for("a"), **files_for("b", "x")})
        new = snapshot(
            manifest(entry("b", "b"), entry("a", "a", extra='    comment: "new"\n')),
            {**files_for("a"), **files_for("b", "x")},
        )
        kinds, _ = self.kinds(old, new)
        self.assertEqual(kinds, [])

    def test_manifest_condition_changes(self):
        old = snapshot(manifest(entry("a", "a"), entry("b", "b")), {**files_for("a"), **files_for("b", "x")})
        new = snapshot(
            manifest(entry("a", "a", extra="    std_ext: [alloc]\n"), entry("b", "b", type_="success_io")),
            {**files_for("a"), **files_for("b", "x")},
        )
        kinds, _ = self.kinds(old, new)
        self.assertEqual(kinds, [("a", "modified", ("manifest",)), ("b", "modified", ("manifest",))])

    def test_enabling_a_commented_out_test_is_added(self):
        old = snapshot(manifest(entry("a", "a")) + "  # - name: b\n", {**files_for("a"), **files_for("b", "x")})
        new = snapshot(manifest(entry("a", "a"), entry("b", "b")), {**files_for("a"), **files_for("b", "x")})
        kinds, _ = self.kinds(old, new)
        self.assertEqual(kinds, [("b", "added", ())])

    def test_stdin_file_change_is_reported_as_stdin(self):
        check = '{"type": "success_io", "stdin_file": "in", "stdout": "1"}'
        old_files = {**files_for("a", check=check), f"{P}a.in": "1\n"}
        new_files = {**files_for("a", check=check), f"{P}a.in": "2\n"}
        m = manifest(entry("a", "a", type_="success_io"))
        kinds, _ = self.kinds(snapshot(m, old_files), snapshot(m, new_files))
        self.assertEqual(kinds, [("a", "modified", ("stdin",))])

    def test_stdout_file_in_cases_is_a_related_file(self):
        check = '{"type": "success_io", "cases": [{"name": "c", "stdout_file": "out"}]}'
        m = manifest(entry("a", "a", type_="success_io"))
        old = snapshot(m, {**files_for("a", check=check), f"{P}a.out": "1"})
        new = snapshot(m, {**files_for("a", check=check), f"{P}a.out": "2"})
        kinds, _ = self.kinds(old, new)
        self.assertEqual(kinds, [("a", "modified", ("stdin",))])

    def test_identical_content_at_a_new_path_is_moved(self):
        old = snapshot(manifest(entry("a", "a")), files_for("a"))
        new = snapshot(manifest(entry("a", "dir/a")), files_for("dir/a"))
        kinds, result = self.kinds(old, new)
        self.assertEqual(kinds, [])
        self.assertEqual(
            [(m.old_base_path, m.new_base_path) for m in result.moved], [(P + "a", P + "dir/a")]
        )

    def test_one_byte_difference_is_not_moved(self):
        old = snapshot(manifest(entry("a", "a")), files_for("a"))
        new = snapshot(manifest(entry("a", "dir/a")), files_for("dir/a", source="src "))
        kinds, result = self.kinds(old, new)
        self.assertEqual(kinds, [("a", "deleted", ()), ("dir/a", "added", ())])
        self.assertEqual(result.moved, ())

    def test_unsupported_only_in_old_is_listed_as_old(self):
        old = snapshot(manifest(entry("x", "x", type_="bench")), {})
        new = snapshot(manifest(), {})
        _, result = self.kinds(old, new)
        self.assertEqual([(rev, u.name) for rev, u in result.unsupported], [("old", "x")])

    def test_change_to_an_unknown_type_is_not_deleted(self):
        old = snapshot(manifest(entry("a", "a")), files_for("a"))
        new = snapshot(manifest(entry("a", "a", type_="benchmark")), files_for("a"))
        kinds, result = self.kinds(old, new)
        self.assertEqual(kinds, [])
        self.assertEqual([(rev, u.name) for rev, u in result.unsupported], [("new", "a")])


if __name__ == "__main__":
    unittest.main()
