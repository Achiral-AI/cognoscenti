import unittest

from score_s1 import hash_order, replace_recall, check_against_run

QUESTION = {
    "q1": {"query": "what?", "actor": "ada", "asked_at": "2026-03-01T09:00:00Z", "gold": ["g"]},
}


def record(key_id, sources, query="what?"):
    return {
        "key_id": key_id, "query": query, "actor": "ada", "asked_at": "2026-03-01T09:00:00Z", "top_k": 3,
        "routes": [{"route": "r", "items": [{"id": "c1", "score": 0.9, "sources": sources}]}],
    }


class HashOrder(unittest.TestCase):
    def test_matches_the_harness_pin(self):
        # The harness test pins sha256("mt5\n" + id): b, c, d, a.
        self.assertEqual(hash_order(["a", "b", "c", "d"]), ["b", "c", "d", "a"])
        self.assertEqual(hash_order(["d", "c", "b", "a"]), ["b", "c", "d", "a"])


class ReplaceRecall(unittest.TestCase):
    def test_each_replicate_gets_its_expected_recall_from_its_own_workspace(self):
        logs = [record("k0", ["g", "a", "b", "c"]), record("k1", ["g", "a"])]
        results = {"systems": [{"audits": [
            {"results": [{"question_id": "q1", "recall_at_k": 0.0}]},
            {"results": [{"question_id": "q1", "recall_at_k": 0.0}]},
        ]}]}
        out = replace_recall(results, QUESTION, logs, ["k0", "k1"])
        rows = [a["results"][0]["recall_at_k"] for a in out["systems"][0]["audits"]]
        self.assertAlmostEqual(rows[0], 0.75, places=12)  # 3 of 4 sources reach the top 3
        self.assertEqual(rows[1], 1.0)  # two sources both fit
        self.assertEqual(results["systems"][0]["audits"][0]["results"][0]["recall_at_k"], 0.0)  # input untouched

    def test_a_question_with_no_gold_keeps_the_harness_score_of_one(self):
        question = {"q1": {**QUESTION["q1"], "gold": []}}
        results = {"systems": [{"audits": [{"results": [{"question_id": "q1", "recall_at_k": 1.0}]}]}]}
        out = replace_recall(results, question, [record("k0", ["g", "a"])], ["k0"])
        self.assertEqual(out["systems"][0]["audits"][0]["results"][0]["recall_at_k"], 1.0)

    def test_a_missing_log_line_is_an_error_not_a_zero(self):
        results = {"systems": [{"audits": [{"results": [{"question_id": "q1", "recall_at_k": 1.0}]}]}]}
        with self.assertRaises(KeyError):
            replace_recall(results, QUESTION, [], ["k0"])

    def test_a_repeated_log_key_is_an_error(self):
        results = {"systems": [{"audits": [{"results": [{"question_id": "q1", "recall_at_k": 1.0}]}]}]}
        with self.assertRaises(ValueError):
            replace_recall(results, QUESTION, [record("k0", ["g", "a"])] * 2, ["k0"])


class CheckAgainstRun(unittest.TestCase):
    def test_the_logged_items_reproduce_the_run_in_the_order_it_used(self):
        question = {"q1": {**QUESTION["q1"], "gold": ["a"]}}
        logs = [record("k0", ["a", "b", "c", "d"])]
        # Stored order puts a first; the hash order puts it last of four, outside the top 3.
        in_stored_order = {"systems": [{"audits": [{"results": [{"question_id": "q1", "recall_at_k": 1.0}]}]}]}
        self.assertEqual(check_against_run(in_stored_order, question, logs, ["k0"], "stored"), [])
        self.assertEqual(len(check_against_run(in_stored_order, question, logs, ["k0"], "hash")), 1)


if __name__ == "__main__":
    unittest.main()
