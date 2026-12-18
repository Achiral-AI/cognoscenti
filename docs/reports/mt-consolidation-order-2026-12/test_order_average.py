import random
import unittest

from order_average import expected_recall, interleave

S = lambda *ids: {"sources": list(ids)}  # one returned item and the events it covers


class InterleaveMatchesTheHarness(unittest.TestCase):
    def test_takes_one_per_route_per_rank_and_drops_repeats(self):
        routes = [["a", "b", "c"], ["a", "d"]]
        self.assertEqual(interleave(routes, 3), ["a", "b", "d"])

    def test_stops_at_top_k(self):
        self.assertEqual(interleave([["a", "b", "c", "d"]], 2), ["a", "b"])


class ExpectedRecall(unittest.TestCase):
    def test_no_summary_is_just_the_ranked_recall(self):
        routes = [[S("g"), S("x"), S("y"), S("z")]]
        self.assertEqual(expected_recall(routes, {"g"}, 3), 1.0)
        self.assertEqual(expected_recall(routes, {"z"}, 3), 0.0)

    def test_one_summary_of_four_with_one_gold_fills_three_slots(self):
        routes = [[S("g", "a", "b", "c")]]
        self.assertAlmostEqual(expected_recall(routes, {"g"}, 3), 0.75, places=12)

    def test_one_summary_is_exact_not_sampled(self):
        routes = [[S("g1", "g2", "a", "b", "c")]]
        # gold fraction of 3 slots drawn from 5: each source lands in the top 3 with p = 3/5.
        self.assertAlmostEqual(expected_recall(routes, {"g1", "g2"}, 3), 0.6, places=12)

    def test_summary_after_a_fixed_item_has_fewer_slots(self):
        routes = [[S("x"), S("g", "a", "b", "c")]]
        self.assertAlmostEqual(expected_recall(routes, {"g"}, 3), 0.5, places=12)

    def test_two_routes_interleave_before_the_cut(self):
        routes = [[S("g", "a", "b")], [S("x"), S("y")]]
        # ranks: route0 summary first, route1 x second; third slot is the next of route0's expansion
        self.assertAlmostEqual(expected_recall(routes, {"g"}, 3), 2 / 3, places=12)

    def test_many_summaries_fall_back_to_a_seeded_sample_that_is_close(self):
        routes = [[S(*[f"s{i}-{j}" for j in range(8)]) for i in range(3)]]
        gold = {"s0-0"}
        a = expected_recall(routes, gold, 3, rng=random.Random(1), exact_limit=10, draws=4000)
        b = expected_recall(routes, gold, 3, rng=random.Random(1), exact_limit=10, draws=4000)
        self.assertEqual(a, b)
        self.assertAlmostEqual(a, 3 / 8, delta=0.03)

    def test_empty_gold_scores_one_as_the_harness_does(self):
        self.assertEqual(expected_recall([[S("a")]], set(), 3), 1.0)


if __name__ == "__main__":
    unittest.main()
