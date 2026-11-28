import unittest
from pathlib import Path

from collect.build_cache import BuildRecord, NoBuildCache, RefreshingBuildCache


class RecordingCache:
    """store を記録するスタブの BuildCache"""

    def __init__(self, loaded: BuildRecord | None) -> None:
        self.loaded = loaded
        self.stored: list[BuildRecord] = []

    def load(self) -> BuildRecord | None:
        return self.loaded

    def store(self, record: BuildRecord) -> BuildRecord:
        self.stored.append(record)
        return BuildRecord(record.ok, Path("/bin/nospace20"), Path("/bin/whitespace20"))


RECORD = BuildRecord(True, Path("/target/debug/nospace20"), Path("/target/debug/whitespace20"))


class BuildCacheTest(unittest.TestCase):
    """純粋な BuildCache の実装"""

    def test_no_build_cache(self):
        cache = NoBuildCache()
        self.assertIsNone(cache.load())
        self.assertEqual(cache.store(RECORD), RECORD)

    def test_refreshing_cache_skips_load_and_delegates_store(self):
        inner = RecordingCache(loaded=RECORD)
        cache = RefreshingBuildCache(inner)
        self.assertIsNone(cache.load())
        stored = cache.store(RECORD)
        self.assertEqual(inner.stored, [RECORD])
        self.assertEqual(stored.nospace20, Path("/bin/nospace20"))


if __name__ == "__main__":
    unittest.main()
