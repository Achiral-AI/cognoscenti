import json
import pathlib
import subprocess
import tempfile
import unittest

import run_receipts as r


def git(d, *a):
    return subprocess.run(["git", "-C", str(d), *a], check=True, capture_output=True, text=True).stdout.strip()


def inspect(started="2026-12-19T10:00:00Z", restarts=0):
    return lambda container: {"StartedAt": started, "RestartCount": restarts}


class Receipts(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        self.tree = self.dir / "serve"
        self.tree.mkdir()
        git(self.tree, "init", "-q")
        git(self.tree, "config", "user.email", "t@example.com")
        git(self.tree, "config", "user.name", "t")
        (self.tree / "a.txt").write_text("one")
        git(self.tree, "add", "a.txt")
        git(self.tree, "commit", "-q", "-m", "one")
        self.binary = self.dir / "bin"
        self.binary.write_bytes(b"binary")

    def tearDown(self):
        self.tmp.cleanup()

    def receipt(self, **kw):
        return r.take(self.tree, "bench-api-x", self.binary, inspect=kw.get("inspect", inspect()))

    def test_clean_unmoved_run_verifies(self):
        start = self.receipt()
        self.assertEqual(start["serving_commit"], git(self.tree, "rev-parse", "HEAD"))
        self.assertEqual(r.verify(start, self.receipt()), [])

    def test_dirty_serving_tree_fails_the_start_receipt(self):
        (self.tree / "a.txt").write_text("edited")
        with self.assertRaises(r.NotFrozen):
            self.receipt()

    def test_untracked_file_in_serving_tree_counts_as_dirty(self):
        (self.tree / "new.txt").write_text("x")
        with self.assertRaises(r.NotFrozen):
            self.receipt()

    def test_edit_during_the_run_is_caught_by_the_end_receipt(self):
        start = self.receipt()
        (self.tree / "a.txt").write_text("edited mid-run")
        with self.assertRaises(r.NotFrozen):
            self.receipt()
        self.assertTrue(start)

    def test_moved_commit_fails_verification(self):
        start = self.receipt()
        (self.tree / "a.txt").write_text("two")
        git(self.tree, "commit", "-q", "-am", "two")
        self.assertIn("serving_commit changed", "; ".join(r.verify(start, self.receipt())))

    def test_container_restart_fails_verification(self):
        start = self.receipt()
        problems = r.verify(start, self.receipt(inspect=inspect(restarts=1)))
        self.assertIn("RestartCount changed", "; ".join(problems))
        problems = r.verify(start, self.receipt(inspect=inspect(started="2026-12-19T11:00:00Z")))
        self.assertIn("StartedAt changed", "; ".join(problems))

    def test_swapped_binary_fails_verification(self):
        start = self.receipt()
        self.binary.write_bytes(b"other")
        self.assertIn("executable_sha256 changed", "; ".join(r.verify(start, self.receipt())))

    def test_missing_end_receipt_fails(self):
        start = self.receipt()
        self.assertIn("end receipt missing", "; ".join(r.verify(start, None)))

    def test_cli_exit_code_follows_verification(self):
        s, e = self.dir / "start.json", self.dir / "end.json"
        s.write_text(json.dumps(self.receipt()))
        self.assertNotEqual(r.main(["verify", str(s), str(e)]), 0)
        e.write_text(json.dumps(self.receipt()))
        self.assertEqual(r.main(["verify", str(s), str(e)]), 0)


if __name__ == "__main__":
    unittest.main()
