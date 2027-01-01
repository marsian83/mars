import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import nocomments


class RustComments(unittest.TestCase):
    def assert_comments(self, text, lines):
        with self.subTest(text=text):
            scanned = nocomments.blank_rust_literals(text).splitlines()
            self.assertEqual(list(nocomments.slash_comments(scanned)), lines)

    def test_a_quote_in_a_char_literal_hides_no_comment(self):
        for quote in ("'\"'", "b'\"'", "'\\''", "'\\\"'"):
            self.assert_comments(f"let quote = {quote}; // a comment\nlet next = 1;\n", [1])

    def test_slashes_in_a_string_over_several_lines_are_no_comment(self):
        self.assert_comments('let text = "first \\\n    https://example.org \\"//\\" /* last";\n', [])

    def test_slashes_in_a_raw_string_are_no_comment(self):
        self.assert_comments('let text = r#"a "//" b\n// c"#;\nlet bytes = br"\\"; // a comment\n', [3])

    def test_lifetimes_open_no_literal(self):
        self.assert_comments("fn first<'a>(text: &'a str) -> &'a str { // a comment\n", [1])

    def test_quotes_in_a_comment_open_no_string(self):
        self.assert_comments('// it\'s "one\nlet two = "//";\n', [1])


class Folders(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory(prefix="mars-nocomments-")
        self.addCleanup(made.cleanup)
        self.root = Path(made.name)
        for folder in ("src/build", "other"):
            (self.root / folder).mkdir(parents=True)
            (self.root / folder / "main.rs").write_text("fn main() {}\n// a comment\n")

    def scanned(self, *folders):
        command = [sys.executable, "-I", nocomments.__file__, *folders]
        return subprocess.run(command, cwd=self.root, capture_output=True, text=True)

    def test_only_the_folders_named_are_read_and_no_build_output(self):
        self.assertEqual(self.scanned("src").returncode, 0)
        found = self.scanned("src", "other")
        self.assertEqual(found.returncode, 1)
        self.assertEqual(found.stdout.splitlines()[0], "other/main.rs:2: // a comment")

    def test_a_folder_that_moved_fails(self):
        self.assertIn("gone: no such folder", self.scanned("gone").stderr)


if __name__ == "__main__":
    unittest.main()
