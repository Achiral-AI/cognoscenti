"""S1, the order-averaged score of docs/DRAFT-preregistration-consolidation-order-2026-12.md.

One retrieval's expected recall@k when every consolidated summary lists its
source events in a uniformly random order. It reads the items the harness
logged before expansion, so no order is chosen for the system.
"""
import itertools
import math
import random


def interleave(routes, top_k):
    """The harness's `interleave_routes`: one event per route per rank, repeats dropped."""
    depth = max((len(route) for route in routes), default=0)
    taken = []
    for rank in range(depth):
        for route in routes:
            if len(taken) == top_k:
                return taken
            if rank < len(route) and route[rank] not in taken:
                taken.append(route[rank])
    return taken


def _summaries(routes, top_k):
    """(route, position, sources, prefix length) for each item with several sources.

    Only the first `top_k + overlap` sources of a summary can reach the top k:
    a source that another item also returns is dropped as a repeat and the next
    one moves up."""
    elsewhere = [
        [set(item["sources"]) for item in route] for route in routes
    ]
    found = []
    for r, route in enumerate(routes):
        for p, item in enumerate(route):
            sources = item["sources"]
            if len(sources) < 2:
                continue
            others = set().union(
                *(s for rr, group in enumerate(elsewhere) for pp, s in enumerate(group) if (rr, pp) != (r, p))
            )
            overlap = sum(1 for s in sources if s in others)
            found.append((r, p, sources, min(len(sources), top_k + overlap)))
    return found


def _recall(routes, chosen, gold, top_k):
    flat = []
    for r, route in enumerate(routes):
        events = []
        for p, item in enumerate(route):
            events.extend(chosen.get((r, p), item["sources"]))
        flat.append(events)
    return len(gold & set(interleave(flat, top_k))) / len(gold)


def expected_recall(routes, gold, top_k, rng=None, exact_limit=20000, draws=2000):
    """Expected recall@top_k over random source orders.

    routes: per route, the returned items in rank order, each {"sources": [event ids]}.
    Exact when the orders that can matter number at most `exact_limit`;
    otherwise the mean of `draws` seeded random orders."""
    gold = set(gold)
    if not gold:
        return 1.0  # the harness's recall_at_k convention for a question with no gold
    summaries = _summaries(routes, top_k)
    if not summaries:
        return _recall(routes, {}, gold, top_k)
    counts = [math.perm(len(s), m) for _, _, s, m in summaries]
    if math.prod(counts) <= exact_limit:
        total = 0.0
        n = 0
        for combo in itertools.product(*(itertools.permutations(s, m) for _, _, s, m in summaries)):
            chosen = {(r, p): list(c) for (r, p, _, _), c in zip(summaries, combo)}
            total += _recall(routes, chosen, gold, top_k)
            n += 1
        return total / n
    rng = rng or random.Random(1)
    total = 0.0
    for _ in range(draws):
        chosen = {}
        for r, p, sources, m in summaries:
            order = list(sources)
            rng.shuffle(order)
            chosen[(r, p)] = order
        total += _recall(routes, chosen, gold, top_k)
    return total / draws
