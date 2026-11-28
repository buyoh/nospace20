import datetime
import unittest
from pathlib import Path

from collect.revision import TagRevision, WorkTreeRevision
from collect.versions import (
    PairSelectionError,
    adjacent_pairs,
    make_revisions,
    release_tags,
    select_pairs,
    version_sort_key,
)
from tests.stubs import StubGitRepo, StubRevision, StubWorkTreeFiles


class VersionsTest(unittest.TestCase):
    """タグの列挙とペアの選択"""

    def test_release_tags_excludes_non_semver_and_sorts_numerically(self):
        tags = ["v2.0.0", "old_2021-09-22", "v10.0.0", "remove", "v1.1.1", "v1.10.0", "v1.2.0", "v3.0.0-rc"]
        self.assertEqual(release_tags(tags), ["v1.1.1", "v1.2.0", "v1.10.0", "v2.0.0", "v10.0.0"])

    def test_adjacent_pairs(self):
        self.assertEqual(adjacent_pairs([1, 2, 3]), [(1, 2), (2, 3)])
        self.assertEqual(adjacent_pairs([1]), [])

    def test_version_sort_key_puts_wip_last(self):
        self.assertEqual(sorted(["wip", "v2.0.0", "v1.0.0"], key=version_sort_key), ["v1.0.0", "v2.0.0", "wip"])

    def test_select_pairs(self):
        revs = [StubRevision("v1.0.0"), StubRevision("v1.1.0"), StubRevision("v2.0.0")]
        pairs = adjacent_pairs(revs)
        self.assertEqual(select_pairs(pairs, []), pairs)
        selected = select_pairs(pairs, ["v1.1.0..v2.0.0"])
        self.assertEqual([(a.label, b.label) for a, b in selected], [("v1.1.0", "v2.0.0")])

    def test_select_pairs_rejects_non_adjacent(self):
        revs = [StubRevision("v1.0.0"), StubRevision("v1.1.0"), StubRevision("v2.0.0")]
        with self.assertRaises(PairSelectionError):
            select_pairs(adjacent_pairs(revs), ["v1.0.0..v2.0.0"])

    def test_make_revisions_adds_work_tree_only_with_include_wip(self):
        git = StubGitRepo(tags=["v1.1.0", "v1.0.0", "junk"])
        files = StubWorkTreeFiles({})
        clock = lambda: datetime.date(2026, 11, 29)  # noqa: E731
        without = make_revisions(git, files, Path("/repo"), clock, False, False)
        self.assertEqual([r.label for r in without], ["v1.0.0", "v1.1.0"])
        self.assertTrue(all(isinstance(r, TagRevision) for r in without))
        with_wip = make_revisions(git, files, Path("/repo"), clock, True, False)
        self.assertEqual([r.label for r in with_wip], ["v1.0.0", "v1.1.0", "wip"])
        self.assertIsInstance(with_wip[-1], WorkTreeRevision)


if __name__ == "__main__":
    unittest.main()
