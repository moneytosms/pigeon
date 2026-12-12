"""Small packaging invariants. These do not substitute for built-app smoke."""

import plistlib
from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import preview_install as installer  # noqa: E402


class Packaging(unittest.TestCase):
    def test_mac_metadata_and_icon(self):
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            binary = base / "built"
            binary.write_bytes(b"fixture")
            app = base / "Pigeon Preview.app"
            installer.apple_payload(app, binary)
            info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
            self.assertEqual(info["CFBundleIdentifier"], installer.CONFIG["identifier"])
            self.assertEqual(installer.sha(app / "Contents/MacOS" / info["CFBundleExecutable"]),
                             installer.sha(binary))
            icon = app / "Contents/Resources" / info["CFBundleIconFile"]
            self.assertEqual(icon.read_bytes()[:4], b"icns")
            self.assertEqual(icon.read_bytes()[16:], installer.ICON.read_bytes())

    def test_symlink_and_collision_refused(self):
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            binary = base / "built"
            binary.write_bytes(b"fixture")
            dest = base / "installed"
            installer.copy(binary, dest)
            with self.assertRaises(FileExistsError):
                installer.copy(binary, dest)
            if sys.platform != "win32":
                link = base / "link"
                link.symlink_to(binary)
                with self.assertRaises(RuntimeError):
                    installer.sha(link)

    @unittest.skipUnless(sys.platform == "linux" and shutil.which("dpkg-deb"), "Debian only")
    def test_debian_private_install_and_cleanup(self):
        with TemporaryDirectory() as tmp:
            with installer.debian(Path(tmp), Path("/usr/bin/true")) as installed:
                self.assertTrue(installed.is_relative_to(tmp))
                self.assertEqual(installer.sha(installed), installer.sha(Path("/usr/bin/true")))
                installer.run(installed)
            self.assertFalse(installed.exists())


if __name__ == "__main__":
    unittest.main()
