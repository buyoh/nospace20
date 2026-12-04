import unittest
from dataclasses import replace
from pathlib import Path

from render.output_dir import OutDirError, resolve_out_dir
from render.selection import without_wip
from report_schema.model import WIP_VERSION_NAME, IndexData, IndexPair, PairSummary
from tests.test_schema_codec import sample_pair


class WithoutWipTest(unittest.TestCase):
    """公開用の出力から WIP のペアとバージョンを外す"""

    def test_removes_wip_pair_and_version(self):
        pair = sample_pair()
        wip = replace(pair.new, name=WIP_VERSION_NAME)
        index = IndexData(
            "now",
            "head",
            (pair.old, pair.new, wip),
            (
                IndexPair("v1.0.0", "v1.1.0", "pairs/v1.0.0..v1.1.0.json", PairSummary()),
                IndexPair("v1.1.0", WIP_VERSION_NAME, "pairs/v1.1.0..wip.json", PairSummary()),
            ),
        )
        result = without_wip(index)
        self.assertEqual([v.name for v in result.versions], ["v1.0.0", "v1.1.0"])
        self.assertEqual([(p.old, p.new) for p in result.pairs], [("v1.0.0", "v1.1.0")])

    def test_keeps_index_without_wip(self):
        pair = sample_pair()
        index = IndexData(
            "now",
            "head",
            (pair.old, pair.new),
            (IndexPair("v1.0.0", "v1.1.0", "pairs/v1.0.0..v1.1.0.json", PairSummary()),),
        )
        self.assertEqual(without_wip(index), index)


class ResolveOutDirTest(unittest.TestCase):
    """HTML の出力先: WIP を含むときは公開される場所（reports/ の下で var/ の外）に書かない"""

    REPORTS = Path("/repo/reports")
    WORK = Path("/repo/reports/version-diff/var")
    PUBLISH = Path("/repo/reports/version-diff")

    def resolve(self, out, include_wip, work=WORK):
        return resolve_out_dir(out, include_wip, work, self.PUBLISH, self.REPORTS)

    def test_default_is_published_directory(self):
        self.assertEqual(self.resolve(None, False), self.PUBLISH)

    def test_default_with_wip_is_work_report(self):
        self.assertEqual(self.resolve(None, True), self.WORK / "report")

    def test_explicit_out_without_wip(self):
        self.assertEqual(self.resolve(self.PUBLISH, False), self.PUBLISH)

    def test_explicit_out_with_wip_outside_reports(self):
        out = Path("/tmp/out")
        self.assertEqual(self.resolve(out, True), out)

    def test_explicit_out_with_wip_under_var(self):
        out = self.WORK / "other"
        self.assertEqual(self.resolve(out, True), out)

    def test_wip_to_published_places_is_rejected(self):
        for out in (self.PUBLISH, self.PUBLISH / "wip", self.REPORTS):
            with self.subTest(out=out), self.assertRaises(OutDirError):
                self.resolve(out, True)

    def test_wip_default_under_published_work_dir_is_rejected(self):
        # --work-dir を公開される場所にすると、既定の出力先 <work>/report も公開されてしまう
        with self.assertRaises(OutDirError):
            self.resolve(None, True, work=self.PUBLISH)


if __name__ == "__main__":
    unittest.main()
