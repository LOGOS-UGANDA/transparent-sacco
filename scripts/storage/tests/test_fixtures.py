import hashlib
import tempfile
import unittest
from pathlib import Path

from scripts.storage.fixtures import make_fixture


class FixtureTests(unittest.TestCase):
    def test_fixed_payload_and_expected_length(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fixture = make_fixture(root, 'example', 6)
            self.assertEqual(fixture.path.read_bytes(), b'Fictio')
            self.assertEqual(fixture.length, 6)
            self.assertEqual(fixture.sha256, hashlib.sha256(b'Fictio').hexdigest())

    def test_larger_fixture_is_stable_and_bounded(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            a = make_fixture(root, 'example', 131073)
            with tempfile.TemporaryDirectory() as other:
                b = make_fixture(Path(other), 'example', 131073)
                self.assertEqual(a.path.read_bytes(), b.path.read_bytes())
            self.assertNotEqual(a.sha256, make_fixture(root, 'different', 131073).sha256)
            self.assertEqual(a.path.stat().st_size, 131073)
            with self.assertRaises(ValueError):
                make_fixture(root, 'oversized', 32 * 1024 * 1024 + 1)

    def test_four_mib_content_digest_and_blocks_are_reproducible(self):
        with tempfile.TemporaryDirectory() as first, tempfile.TemporaryDirectory() as second:
            a = make_fixture(Path(first), 'scanned-example', 4194304)
            b = make_fixture(Path(second), 'scanned-example', 4194304)
            content = a.path.read_bytes()
            self.assertEqual(len(content), 4194304)
            self.assertEqual(a.length, 4194304)
            self.assertEqual(content, b.path.read_bytes())
            self.assertEqual(a.sha256, hashlib.sha256(content).hexdigest())
            self.assertEqual(a.sha256, b.sha256)
            self.assertEqual(len({content[n:n+65536] for n in range(0, len(content), 65536)}), 64)

    def test_refuses_overwrite_and_path_escape(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fixture = make_fixture(root, 'example', 32)
            before = fixture.path.read_bytes()
            with self.assertRaises(FileExistsError):
                make_fixture(root, 'example', 48)
            self.assertEqual(fixture.path.read_bytes(), before)
            with self.assertRaises(ValueError):
                make_fixture(root, '../escape', 10)
