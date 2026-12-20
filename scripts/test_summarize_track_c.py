import contextlib
import hashlib
import io
import os
import pathlib
import shutil
import tempfile
import unittest

import summarize_track_c as s

ROOT = pathlib.Path(__file__).resolve().parent.parent
DATA = pathlib.Path(os.environ.get("TRACK_C_DIAGNOSTIC_DIR", ROOT / "results/track-c-2026-12/diagnostic-1214"))

# Hashes from the diagnostic's own SHA256SUMS, recorded when the scores were first produced.
INPUTS = {
    "aggr.results.json": "006c47b4e5987c6f89dd65c460c06d26759f02db5ee5c4b640b65879e0d40962",
    "rerank.results.json": "f5b753ec9f59da615da3f2c5c320f122b4e2e4e1d21ad05b5ed4629748ada63e",
    "aggr.start.json": "df8cda2fa16712e46f56038523b7e88b6621c7c39c60829f2a893a7279ac8d8a",
    "rerank.start.json": "99498eca171bec8f719ed3f4e2f1747d96e4235852ba94c44d9e20e144fae102",
    "comparison.json": "4b477cb2b3804450c958807a07004f0a44c84d6e90336f4051774b6918a01274",
    "aggr.replicates.log": "a9a91f0f993b71eb3c5bd055f82439c8a67b56b4ad518a43602d37c9da2156fa",
    "rerank.replicates.log": "97e6fe5b9df7cd82c2250fb2b5c2399e1d4eca088e0a52397e9b886f529fc4b9",
}
OUTPUTS = {
    "lineage.csv": "55fa7dce7aa0e97389c4bc1d6c946f7a2285e09af0f4408a239e1f8f401ed46b",
    "pairs.csv": "82f2539b5bddf660b96a960e58a6a592f44eb0ef54b531825a0e515701c6b6ec",
    "question-pairs.csv": "185cbc39f4034f0250622dee184d155e0ec46132344c662c7df152170dfce13b",
    "replicates.csv": "17d45c81bce8a30faf5d398860e0cb8a2a34cd8c1e020cfcbdfd218284f91309",
}


def sha(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


class Percentile(unittest.TestCase):
    def test_nearest_rank(self):
        self.assertEqual(s.percentile([5, 1, 3, 2, 4], 0.5), 3)
        self.assertEqual(s.percentile([5, 1, 3, 2, 4], 0.95), 5)


class SavedDiagnostic(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        missing = [n for n in INPUTS if not (DATA / n).exists()]
        if missing:
            raise unittest.SkipTest(f"saved inputs not found in {DATA}: {missing}")

    def test_inputs_are_the_ones_that_produced_the_scores(self):
        for name, want in INPUTS.items():
            self.assertEqual(sha(DATA / name), want, name)

    def test_tables_reproduce_byte_for_byte_from_the_saved_records(self):
        with tempfile.TemporaryDirectory() as out:
            with contextlib.redirect_stdout(io.StringIO()):
                s.run(DATA, pathlib.Path(out))
            for name, want in OUTPUTS.items():
                self.assertEqual(sha(pathlib.Path(out) / name), want, name)
            self.assertEqual(sorted(p.name for p in pathlib.Path(out).iterdir()), sorted(OUTPUTS))

    def test_a_changed_input_is_rejected_not_rescored(self):
        with tempfile.TemporaryDirectory() as tmp:
            for name in INPUTS:
                shutil.copy(DATA / name, tmp)
            start = pathlib.Path(tmp) / "aggr.start.json"
            start.write_text(start.read_text().replace('"stream_sha256": "', '"stream_sha256": "0'))
            with self.assertRaises(AssertionError), contextlib.redirect_stdout(io.StringIO()):
                s.run(pathlib.Path(tmp), pathlib.Path(tmp))


if __name__ == "__main__":
    unittest.main()
