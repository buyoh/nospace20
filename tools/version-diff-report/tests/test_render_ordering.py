import unittest

from render.ordering import ordered_tests
from report_schema.model import TestResult


def test_result(base_path: str, kind: str, classification: str) -> TestResult:
    return TestResult(base_path, kind, (), None, None, classification, ())


class OrderingTest(unittest.TestCase):
    """一覧の並び順"""

    def test_kind_then_classification_then_path(self):
        tests = [
            test_result("b", "added", "now_passes"),
            test_result("a", "added", "now_passes"),
            test_result("c", "added", "now_fails"),
            test_result("d", "modified", "same"),
            test_result("e", "deleted", "same"),
            test_result("f", "deleted", "now_fails"),
            test_result("g", "added", "error"),
        ]
        self.assertEqual([t.base_path for t in ordered_tests(tests)], ["f", "e", "d", "c", "a", "b", "g"])


if __name__ == "__main__":
    unittest.main()
