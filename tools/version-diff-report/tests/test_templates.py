import re
import unittest
from pathlib import Path

from render.templating import TEMPLATES_DIR, environment

RENDER_DIR = Path(__file__).resolve().parent.parent / "render"


class TemplateRulesTest(unittest.TestCase):
    """テンプレートの規約（01-common-policy.md）: エスケープを外す手段を使わない、全てコンパイルできる"""

    def templates(self) -> list[str]:
        return environment().list_templates(extensions=["j2"])

    def test_templates_compile(self):
        names = self.templates()
        self.assertIn("pair.html.j2", names)
        for name in names:
            environment().get_template(name)

    def test_no_safe_filter_or_autoescape_block(self):
        for name in self.templates():
            source = (TEMPLATES_DIR / name).read_text(encoding="utf-8")
            self.assertIsNone(re.search(r"\|\s*safe\b", source), name)
            self.assertIsNone(re.search(r"\{%-?\s*autoescape", source), name)

    def test_views_do_not_make_markup(self):
        for path in RENDER_DIR.glob("*_view.py"):
            source = path.read_text(encoding="utf-8")
            self.assertNotIn("markupsafe", source, path.name)
            self.assertNotIn("jinja2", source, path.name)


if __name__ == "__main__":
    unittest.main()
