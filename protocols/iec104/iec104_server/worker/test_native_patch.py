"""Validate the public native compatibility patch and fail-closed source assertions."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest

ROLE_ROOT = Path(__file__).resolve().parents[1]
IEC104_THIRD_PARTY = ROLE_ROOT / "image/third-party/iec104"
PATCH = IEC104_THIRD_PARTY / "patches"


class NativePatchTests(unittest.TestCase):
    def test_pristine_patch_and_repeat_rejected(self):
        meta = json.loads((PATCH / "source.json").read_text())
        with tempfile.TemporaryDirectory(prefix="iec104-patch-test-") as work:
            target = Path(work) / meta["source_file"]
            target.parent.mkdir(parents=True)
            with tarfile.open(IEC104_THIRD_PARTY / "c104-2.2.1.tar.gz") as archive:
                member = archive.extractfile("c104-2.2.1/" + meta["source_file"])
                self.assertIsNotNone(member)
                target.write_bytes(member.read())
            result = subprocess.run(
                [sys.executable, str(PATCH / "apply.py"), work],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                hashlib.sha256(target.read_bytes()).hexdigest(),
                meta["patched_sha256"],
            )
            again = subprocess.run(
                [sys.executable, str(PATCH / "apply.py"), work],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(again.returncode, 0)
            self.assertIn("source hash mismatch", again.stderr)

    def test_source_drift_refuses_without_write(self):
        meta = json.loads((PATCH / "source.json").read_text())
        with tempfile.TemporaryDirectory(prefix="iec104-patch-test-") as work:
            target = Path(work) / meta["source_file"]
            target.parent.mkdir(parents=True)
            target.write_text("unexpected\n")
            result = subprocess.run(
                [sys.executable, str(PATCH / "apply.py"), work],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("source hash mismatch", result.stderr)
            self.assertEqual(target.read_text(), "unexpected\n")


if __name__ == "__main__":
    unittest.main()
