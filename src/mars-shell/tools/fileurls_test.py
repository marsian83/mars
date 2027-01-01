import unittest

import fileurls


class FileAddresses(unittest.TestCase):
    def test_an_address_put_together_by_hand_is_found(self):
        for made in ('"file://" + path', "'file://' + path", '"file://"+path', '"file:///" + path', "`file://${path}`", '"file://"\n    + path'):
            with self.subTest(made=made):
                self.assertEqual(fileurls.lines_with_one(f"Image {{\n    source: {made}\n}}\n"), [2])

    def test_one_that_is_only_read_or_made_by_the_shell_is_not(self):
        for fine in ('Shell.fileUrl(path)', 'url.startsWith("file://")', '"file:" + picture.path === front'):
            with self.subTest(fine=fine):
                self.assertEqual(fileurls.lines_with_one(f"property var it: {fine}\n"), [])


if __name__ == "__main__":
    unittest.main()
