import os
import pathlib
import subprocess
import tempfile
import unittest

LAUNCHER = pathlib.Path(__file__).resolve().parent / "run-confirmation.sh"


class ExitStatus(unittest.TestCase):
    def launch(self, harness_status):
        """The launcher's exit status when the harness exits with `harness_status`."""
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            serving, tools = tmp / "serving", tmp / "tools"
            serving.mkdir()
            tools.mkdir()
            git = ["git", "-C", str(serving), "-c", "user.name=t", "-c", "user.email=t@example.com"]
            subprocess.run([*git, "init", "-q"], check=True)
            subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "served"], check=True)
            for name, body in (("docker", "echo 2026-12-21T00:00:00Z 0"), ("harness", f"exit {harness_status}")):
                (tools / name).write_text(f"#!/bin/sh\n{body}\n")
                (tools / name).chmod(0o755)
            (tmp / "keys-arm").write_text("k\n")
            (tmp / "stream.jsonl").write_text("{}\n")
            env = {**os.environ, "PATH": f"{tools}:{os.environ['PATH']}", "SERVING_DIR": str(serving), "BIN": str(tools / "harness"), "SECRETS": str(tmp)}
            args = ["arm", "1", str(tmp / "stream.jsonl"), "1", str(tmp / "out"), "false"]
            done = subprocess.run(["bash", str(LAUNCHER), *args], env=env, capture_output=True, text=True)
            self.assertEqual((tmp / "out.exit").read_text(), f"exit {harness_status}\n")
            self.assertTrue((tmp / "out.end.json").exists(), done.stderr)
            return done.returncode

    def test_a_finished_run_returns_0(self):
        self.assertEqual(self.launch(0), 0)

    def test_a_crashed_harness_is_not_reported_as_success(self):
        self.assertEqual(self.launch(101), 101)


if __name__ == "__main__":
    unittest.main()
