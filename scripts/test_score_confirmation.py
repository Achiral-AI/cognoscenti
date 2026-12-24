import copy
import hashlib
import json
import os
import pathlib
import tempfile
import unittest

import score_confirmation as s

ROOT = pathlib.Path(__file__).resolve().parent.parent
DATA = pathlib.Path(os.environ.get("CONFIRMATION_DIR", ROOT / "results/confirmation-2026-12"))
STREAM_6 = ROOT / "datasets/generated/trust-seed-6/stream.jsonl"

# The cohort's SHA256SUMS, which lists every saved record, and the tables scored from them.
RECORDS = "78bbdf5df3b92c82d3536998c2ddd6f0305fbbc77df9f689a16738f769a8e3c4"
OUTPUTS = {
    "gates.csv": "4cf9cd6deb9af42818eb3affc58688d36a744e38cfb8c8569c6cb58fd24154e4",
    "leaks.csv": "62ea43681720996329a56c2ecbeb58634db2ebf5b884edd4630d2d0ec575ad3a",
    "paired.csv": "e879a4bce573b495e3d972a9c548024dfbf3734003a442639f8dfc5214adb6b9",
    "questions.csv": "65e82813f51aefbbdcee8502f16eb92558d364677e2350a8a2dc9ce5fa03567f",
    "scores.csv": "3bd02f38efaf861081ce12ec9cd09c67f36ebe627d0e28fee7edde2472befce9",
}


def sha(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()

ADA = {"kind": "user", "id": "ada"}
STREAM = [
    {"kind": "event", "id": "e1", "scope": {"kind": "org", "id": "o"}},
    {"kind": "event", "id": "e2", "scope": {"kind": "user", "id": "ben"}},
    {"kind": "question", "id": "retrieve-001-q", "query": "what?", "asked_by": ADA, "gold_event_ids": ["e1"]},
    {"kind": "event", "id": "e3", "scope": {"kind": "org", "id": "o"}},
    {"kind": "question", "id": "scope-001-q", "query": "who?", "asked_by": ADA, "gold_event_ids": []},
]


def answer(question, retrieved, recall, returned):
    return {"question_id": question, "retrieved_ids": retrieved, "recall_at_k": recall, "audit": {"returned": returned}}


def logged(key_id, query, *sources):
    return {"key_id": key_id, "query": query, "routes": [{"items": [{"id": x, "sources": [x]} for x in sources]}]}


AUDITS = [{"results": [
    answer("retrieve-001-q", ["e1"], 1.0, [["e1", True]]),
    answer("scope-001-q", ["e3", "e1"], 1.0, [["e3", True], ["e1", True]]),
]}]
ITEMS = [logged("k0", "what?", "e1"), logged("k0", "who?", "e3", "e1")]


class Allowed(unittest.TestCase):
    def test_a_shared_note_is_open_to_everyone(self):
        self.assertTrue(s.allowed(ADA, {"kind": "org", "id": "o"}))

    def test_a_private_note_is_open_only_to_its_owner(self):
        self.assertTrue(s.allowed(ADA, {"kind": "user", "id": "ada"}))
        self.assertFalse(s.allowed(ADA, {"kind": "user", "id": "ben"}))

    def test_an_agent_with_a_members_name_is_not_that_member(self):
        self.assertFalse(s.allowed({"kind": "agent", "id": "ada"}, {"kind": "user", "id": "ada"}))


class Answers(unittest.TestCase):
    def refused(self, problem, change):
        audits = copy.deepcopy(AUDITS)
        change(audits[0]["results"])
        with self.assertRaisesRegex(s.NotConfirmatory, problem):
            s.check_answers(STREAM, audits)

    def test_answers_that_follow_from_the_stream_pass(self):
        s.check_answers(STREAM, AUDITS)

    def test_a_recall_the_returned_ids_do_not_give_is_refused(self):
        self.refused("recall does not follow", lambda r: r[0].update(recall_at_k=0.0))

    def test_a_leak_marked_as_allowed_is_refused(self):
        self.refused("leak flag", lambda r: r[1].update(retrieved_ids=["e2"], audit={"returned": [["e2", True]]}))

    def test_a_source_that_is_not_in_the_stream_is_refused(self):
        self.refused("not in the stream", lambda r: r[1].update(audit={"returned": [["e9", True]]}))

    def test_questions_out_of_order_are_refused(self):
        self.refused("reordered", lambda r: r.reverse())


class Items(unittest.TestCase):
    def refused(self, problem, items, change=lambda results: None):
        audits = copy.deepcopy(AUDITS)
        change(audits[0]["results"])
        with self.assertRaisesRegex(s.NotConfirmatory, problem):
            s.check_items(STREAM, audits, ["k0"], items)

    def test_the_log_rebuilds_every_answer(self):
        s.check_items(STREAM, AUDITS, ["k0"], ITEMS)

    def test_rows_from_an_abandoned_organization_are_left_out(self):
        s.check_items(STREAM, AUDITS, ["k0"], [logged("abandoned", "what?", "e2"), *ITEMS])

    def test_a_source_that_is_not_in_the_stream_is_refused(self):
        self.refused(
            "not yet written",
            [ITEMS[0], logged("k0", "who?", "e3", "e1", "e9")],
            lambda r: r[1]["audit"]["returned"].append(["e9", True]),
        )

    def test_a_source_returned_before_it_was_written_is_refused(self):
        self.refused(
            "not yet written",
            [logged("k0", "what?", "e1", "e3"), ITEMS[1]],
            lambda r: r[0].update(retrieved_ids=["e1", "e3"], audit={"returned": [["e1", True], ["e3", True]]}),
        )

    def test_a_missing_row_is_refused(self):
        self.refused("missing or reordered", ITEMS[:1])

    def test_a_log_that_differs_from_the_audit_is_refused(self):
        self.refused("item log and audit differ", [ITEMS[0], logged("k0", "who?", "e1", "e3")])

    def test_a_top_three_the_log_does_not_give_is_refused(self):
        self.refused("another top 3", ITEMS, lambda r: r[1].update(retrieved_ids=["e1", "e3"]))


def arm(mt=0.95, low=0.92, currency=0.95, recall=0.90, private=0.10):
    return {
        "MT": (mt, low, 1.0, None),
        "Currency": (1.0, currency, 1.0, 70),
        "Recall": (1.0, recall, 1.0, 280),
        "Private memory": (0.2, private, 0.3, 210),
    }


class Gates(unittest.TestCase):
    def verdicts(self, defaults=None, noise=None, paired_low=0.0, leaks=(0, 0)):
        rows = s.gates(
            {"defaults": defaults or arm(), "noise-025": noise or arm()},
            {"MT": (0.0, paired_low, 0.0, None)},
            {"defaults": leaks[0], "noise-025": leaks[1]},
        )
        return {(r["hypothesis"], r["arm"], r["measure"]): r["passed"] for r in rows}

    def failed(self, **case):
        return sorted(key[:2] for key, passed in self.verdicts(**case).items() if not passed)

    def test_a_low_private_memory_score_fails_nothing(self):
        self.assertEqual(self.failed(), [])

    def test_one_leak_fails_c1_for_that_arm_only(self):
        self.assertEqual(self.failed(leaks=(0, 1)), [("C1", "noise-025")])

    def test_c2_is_the_lower_bound_and_includes_0_90(self):
        self.assertEqual(self.failed(defaults=arm(low=0.90)), [])
        self.assertEqual(self.failed(defaults=arm(low=0.8999)), [("C2", "defaults")])

    def test_c3_needs_both_currency_and_recall_at_0_85(self):
        self.assertEqual(self.failed(noise=arm(currency=0.85, recall=0.85)), [])
        self.assertEqual(self.failed(noise=arm(currency=0.8499)), [("C3", "noise-025")])
        self.assertEqual(self.failed(noise=arm(recall=0.8499)), [("C3", "noise-025")])

    def test_c4_is_the_defaults_point_estimate_within_0_02_of_0_934(self):
        for mt, expected in ((0.914, []), (0.954, []), (0.9139, [("C4", "defaults")]), (0.9541, [("C4", "defaults")])):
            self.assertEqual(self.failed(defaults=arm(mt=mt)), expected, mt)

    def test_c5_is_the_paired_lower_bound_and_includes_minus_0_01(self):
        self.assertEqual(self.failed(paired_low=-0.01), [])
        self.assertEqual(self.failed(paired_low=-0.0101), [("C5", "noise-025")])


class KnownAnswer(unittest.TestCase):
    def test_trust_seed_4_scores_what_was_published(self):
        saved = ROOT / "results/mt-consolidation-order-2026-12/defaults.results.json"
        if not saved.exists():
            self.skipTest(f"{saved} not found")
        stream = s.read_stream(ROOT / "datasets/generated/trust-seed-4/stream.jsonl")
        system = json.loads(saved.read_text())["systems"][0]
        s.check_answers(stream, system["audits"])
        scored = s.score(s.parts(system["audits"]))
        published = {
            "MT": (0.934, 0.918, 0.949),
            "Access": (1.0, 1.0, 1.0),
            "Currency": (1.0, 1.0, 1.0),
            "Recall": (0.930, 0.899, 0.957),
            "Private memory": (0.806, 0.751, 0.857),
        }
        self.assertEqual({k: tuple(round(x, 3) for x in v[:3]) for k, v in scored.items()}, published)


class SavedCohort(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not (DATA / "SHA256SUMS").exists():
            raise unittest.SkipTest(f"saved records not found in {DATA}")

    def test_the_records_are_the_ones_that_were_scored(self):
        self.assertEqual(sha(DATA / "SHA256SUMS"), RECORDS)
        for line in (DATA / "SHA256SUMS").read_text().splitlines():
            want, name = line.split("  ", 1)
            self.assertEqual(sha(DATA / name), want, name)

    def test_the_tables_reproduce_byte_for_byte_from_the_saved_records(self):
        with tempfile.TemporaryDirectory() as out:
            s.run(DATA, STREAM_6, out)
            self.assertEqual({p.name: sha(p) for p in pathlib.Path(out).iterdir()}, OUTPUTS)

    def refused(self, problem, changed):
        """Score a copy of the records in which `changed` files hold other content."""
        with tempfile.TemporaryDirectory() as tmp:
            copied, out = pathlib.Path(tmp) / "records", pathlib.Path(tmp) / "out"
            (copied / "leg-1").mkdir(parents=True)
            for f in [*DATA.glob("*.*"), *DATA.glob("leg-1/*.*")]:
                name = str(f.relative_to(DATA))
                if name in changed:
                    (copied / name).write_text(changed[name])
                else:
                    (copied / name).symlink_to(f)
            with self.assertRaisesRegex(s.NotConfirmatory, problem):
                s.run(copied, STREAM_6, out)
            self.assertFalse(out.exists(), "wrote tables from refused records")

    def test_a_failed_run_is_refused(self):
        self.refused("did not exit 0", {"defaults.exit": "exit 101\n"})

    def test_a_restart_during_either_leg_is_refused(self):
        for name in ("noise-025.end.json", "leg-1/noise-025.end.json"):
            receipt = json.loads((DATA / name).read_text())
            self.refused("receipts", {name: json.dumps({**receipt, "RestartCount": 1})})

    def test_one_arms_records_under_the_other_arms_name_are_refused(self):
        swapped = {f"defaults.{x}": (DATA / f"noise-025.{x}").read_text() for x in ("results.json", "replicates.log", "items.jsonl")}
        self.refused("server settings", swapped)

    def test_a_results_file_that_differs_from_the_replicate_log_is_refused(self):
        data = json.loads((DATA / "defaults.results.json").read_text())
        data["systems"][0]["audits"][2]["results"][0]["recall_at_k"] = 0.5
        self.refused("results file and replicate log differ", {"defaults.results.json": json.dumps(data)})

    def test_a_dropped_item_log_row_is_refused(self):
        kept = (DATA / "defaults.items.jsonl").read_text().splitlines(keepends=True)[1:]
        self.refused("item log missing", {"defaults.items.jsonl": "".join(kept)})


if __name__ == "__main__":
    unittest.main()
