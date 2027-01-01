import shutil
import subprocess
import tempfile
import tomllib
import unittest

import support

CURATED = support.REPO / "mars/.local/share/mars/store/curated"


class Gone(unittest.TestCase):
    def test_nothing_setup_removes_is_an_app_the_store_offers(self):
        with tempfile.TemporaryDirectory() as no_chips:
            listed = subprocess.run([shutil.which("bash"), str(support.REPO / "root/packages"), "gone"], check=True,
                                    capture_output=True, text=True, timeout=20,
                                    env={"PATH": "/usr/bin", "MARS_SYSROOT": no_chips}).stdout
        gone = {name.removesuffix("?") for name in listed.split()}
        offered = {app.get("package") for file in CURATED.glob("*.toml")
                   for app in tomllib.loads(file.read_text()).get("app", [])}
        self.assertIn("kitty", gone)
        self.assertIn("mangohud", offered)
        self.assertEqual(gone & offered, set())


if __name__ == "__main__":
    unittest.main()
