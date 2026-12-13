"""Tests for npm.py: python -X utf8 -m unittest discover -s scripts/release -p test_npm.py"""

import io
import tarfile
import tempfile
import unittest
from pathlib import Path

from npm import executable


def pack(path, modes):
    with tarfile.open(path, "w:gz") as archive:
        for name, mode in modes.items():
            data = name.encode()
            member = tarfile.TarInfo(name)
            member.size, member.mode, member.mtime = len(data), mode, 499162500
            archive.addfile(member, io.BytesIO(data))


def members(path):
    with tarfile.open(path, "r:gz") as archive:
        return [(m.name, m.mode, archive.extractfile(m).read()) for m in archive.getmembers()]


class ExecutableTest(unittest.TestCase):
    def test_sets_mode_and_keeps_everything_else(self):
        with tempfile.TemporaryDirectory() as folder:
            tgz = Path(folder) / "p.tgz"
            pack(tgz, {"package/package.json": 0o644, "package/bin/guinea": 0o644})
            before = members(tgz)
            self.assertTrue(executable(tgz, "package/bin/guinea"))
            after = members(tgz)
            self.assertEqual([m[0] for m in after], [m[0] for m in before])
            self.assertEqual([m[2] for m in after], [m[2] for m in before])
            self.assertEqual(dict((n, mode) for n, mode, _ in after),
                             {"package/package.json": 0o644, "package/bin/guinea": 0o755})

    def test_is_deterministic_and_leaves_executables_alone(self):
        with tempfile.TemporaryDirectory() as folder:
            first, second = Path(folder) / "a.tgz", Path(folder) / "b.tgz"
            for tgz in (first, second):
                pack(tgz, {"package/bin/guinea": 0o644})
                executable(tgz, "package/bin/guinea")
            self.assertEqual(first.read_bytes(), second.read_bytes())
            data = first.read_bytes()
            self.assertFalse(executable(first, "package/bin/guinea"))
            self.assertEqual(first.read_bytes(), data)


if __name__ == "__main__":
    unittest.main()
