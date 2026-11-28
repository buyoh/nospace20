import datetime
import unittest
from pathlib import Path

from collect.build_cache import DirectoryBuildCache, NoBuildCache
from collect.revision import TagRevision, WorkTreeRevision, git_blob_sha
from collect.workdir import WorkDir
from tests.stubs import StubGitRepo, StubWorkTreeFiles

FILES = {
    "resources/tests/passes/a.ns": "func: __main() {}\n",
    "resources/tests/passes/a.check.json": "{}\n",
    "VERSION.md": "# Version\n",
}


class RevisionTest(unittest.TestCase):
    """タグと作業ツリーの Revision が同じ形で振る舞うこと"""

    def setUp(self):
        self.git = StubGitRepo({"sha-v4.2.0": FILES}, dates={"sha-v4.2.0": "2026-11-28"}, head="headsha")
        self.tag = TagRevision(self.git, "v4.2.0", "sha-v4.2.0")
        self.wip = WorkTreeRevision(
            self.git, StubWorkTreeFiles(FILES), Path("/repo"), lambda: datetime.date(2026, 11, 29)
        )

    def test_labels_and_commits(self):
        self.assertEqual((self.tag.label, self.tag.commit), ("v4.2.0", "sha-v4.2.0"))
        self.assertEqual((self.wip.label, self.wip.commit), ("wip", "headsha"))

    def test_dates(self):
        self.assertEqual(self.tag.date(), "2026-11-28")
        self.assertEqual(self.wip.date(), "2026-11-29")

    def test_read_text_has_the_same_shape(self):
        for rev in (self.tag, self.wip):
            self.assertEqual(rev.read_text("VERSION.md"), "# Version\n")
            self.assertIsNone(rev.read_text("missing.txt"))

    def test_blob_table_matches_git_hash_object(self):
        expected = {p: git_blob_sha(c.encode()) for p, c in FILES.items() if p.startswith("resources/tests")}
        self.assertEqual(self.tag.blob_table("resources/tests"), expected)
        self.assertEqual(self.wip.blob_table("resources/tests"), expected)

    def test_git_blob_sha_is_git_compatible(self):
        # `printf 'hello\n' | git hash-object --stdin`
        self.assertEqual(git_blob_sha(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a")

    def test_release_notes_heading(self):
        self.assertEqual(self.tag.release_notes_heading(), "## 4.2.0")
        self.assertEqual(self.wip.release_notes_heading(), "## x.x.x (WIP)")

    def test_build_cache_kind(self):
        work = WorkDir(Path("/work"))
        self.assertIsInstance(self.tag.build_cache(work), DirectoryBuildCache)
        self.assertIsInstance(self.wip.build_cache(work), NoBuildCache)

    def test_work_tree_build_dirs_uses_the_repository_root(self):
        with self.wip.build_dirs(WorkDir(Path("/work"))) as dirs:
            self.assertEqual(dirs.source, Path("/repo"))
            self.assertEqual(dirs.target, Path("/work/target/wip"))


if __name__ == "__main__":
    unittest.main()
