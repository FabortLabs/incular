"""Small native GNU/Linux fixtures; no tracker compilation or execution."""
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tarfile
import tempfile
import unittest


PACKAGE = Path(__file__).with_name("package-linux-download.sh").resolve()


@unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64"
                     and platform.libc_ver()[0] == "glibc", "requires x86-64 GNU/Linux")
class LinuxDownload(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="linux download ")
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.binary = self.folder / "issue_tracker"
        shutil.copy("/bin/true", self.binary)
        self.output = self.folder / "output"
        self.output.mkdir()

    def package(self, **env):
        return subprocess.run([PACKAGE, self.binary, self.output], capture_output=True,
                              env={**os.environ, **env}, check=False)

    def test_reproducible_executable_and_no_overwrite(self):
        result = self.package()
        self.assertEqual(result.returncode, 0, result.stderr)
        archive, = self.output.iterdir()
        with tarfile.open(archive, "r:xz") as stream:
            member, = stream.getmembers()
            self.assertEqual(member.name, "issue_tracker")
            self.assertTrue(member.isfile())
            self.assertEqual((member.mode, member.uid, member.gid, member.mtime), (0o755, 0, 0, 0))
            self.assertEqual(stream.extractfile(member).read(), self.binary.read_bytes())
        reference = archive.read_bytes()
        archive.write_bytes(b"previous")
        self.assertNotEqual(self.package().returncode, 0)
        self.assertEqual(archive.read_bytes(), b"previous")
        archive.unlink()
        archive.mkdir()
        self.assertNotEqual(self.package().returncode, 0)
        self.assertEqual(list(archive.iterdir()), [])
        archive.rmdir()
        archive.symlink_to(self.folder / "absent")
        self.assertNotEqual(self.package().returncode, 0)
        self.assertTrue(archive.is_symlink())
        self.assertFalse(archive.exists())
        archive.unlink()
        os.utime(self.binary, (123, 123))
        self.binary.chmod(0o700)
        result = self.package(TAR_OPTIONS="--version", XZ_OPT="-0", XZ_DEFAULTS="-T4")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(archive.read_bytes(), reference)

    @unittest.skipUnless(shutil.which("cc"), "requires a native C linker")
    def test_distinct_loader_requirements(self):
        for flag, suffix in (("nopack-relative-relocs", ""), ("pack-relative-relocs", "-relr")):
            build = subprocess.run(["cc", "-x", "c", "-", "-fPIE", "-pie", f"-Wl,-z,{flag}",
                                    "-o", self.binary], capture_output=True,
                                   input=b"int main(void) {return 0;}")
            if build.returncode or b"ignored" in build.stderr:
                self.skipTest("linker lacks RELR options")
            info = subprocess.check_output(
                ["readelf", "-WdV", self.binary], env={**os.environ, "LC_ALL": "C"}
            )
            if bool(suffix) != (b"(RELR)" in info) or (suffix and b"GLIBC_ABI_DT_RELR" not in info):
                self.skipTest("linker lacks versioned RELR")
            result = self.package()
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue((self.output / f"issue_tracker-linux-x86_64{suffix}.tar.xz").is_file())
        # A loader that ignores RELR must not be offered an unversioned build.
        payload = self.binary.read_bytes().replace(b"GLIBC_ABI_DT_RELR", b"GLIBC_ABI_DT_FAKE")
        self.binary.write_bytes(payload)
        (self.output / "issue_tracker-linux-x86_64-relr.tar.xz").unlink()
        result = self.package()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b"Missing GLIBC_ABI_DT_RELR", result.stderr)

    def test_non_elf_and_symlink_rejected(self):
        self.binary.write_bytes(b"not an ELF")
        self.assertNotEqual(self.package().returncode, 0)
        self.binary.unlink()
        self.binary.symlink_to("/bin/true")
        self.assertNotEqual(self.package().returncode, 0)
        self.assertEqual(list(self.output.iterdir()), [])

    def test_unverified_output_is_not_published(self):
        encoder = self.folder / "xz"
        encoder.write_text("#!/bin/sh\ncat >/dev/null; printf corrupt\n")
        encoder.chmod(0o755)
        self.assertNotEqual(self.package(PATH=f"{self.folder}:{os.environ['PATH']}").returncode, 0)
        self.assertEqual(list(self.output.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
