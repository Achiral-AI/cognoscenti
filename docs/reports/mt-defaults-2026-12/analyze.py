"""Scores the consolidation and activation-noise cohorts against the defaults arm.

Usage: python3 analyze.py <stream.jsonl> defaults=<results.json> [arm=<results.json> ...]

The definitions are fixed in
docs/preregistration-consolidation-noise-2026-12.md. Every replicate is read
from the results file's per-replicate evidence.
"""
import json
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "memory-trustworthiness-2026-11"))
from mt_score import POOLS  # noqa: E402

LEAK_CATEGORIES = ("scope", "agent")
BURIED_CATEGORIES = ("owner", "agent")
DRAWS = 10000


def load(path, questions):
    """question id -> one row per replicate."""
    system = json.load(open(path))["systems"][0]
    rows = {qid: [] for qid in questions}
    for replicate in system["audits"]:
        assert [r["question_id"] for r in replicate["results"]] == list(questions)
        for r in replicate["results"]:
            returned = r["audit"]["returned"]
            rows[r["question_id"]].append(
                {
                    "recall": r["recall_at_k"],
                    "ids": r["retrieved_ids"],
                    "leak": any(not allowed for _, allowed in returned),
                    "sources": {event for event, _ in returned},
                }
            )
    return rows, system["audits"][0]["settings"], len(system["audits"])


def mean(values):
    values = list(values)
    return sum(values) / len(values)


def interval(samples):
    samples = sorted(samples)
    return samples[int(0.025 * len(samples))], samples[int(0.975 * len(samples)) - 1]


def item_level(rows, gold):
    """The same rows scored on every source of every returned item, so that a
    summary counts as one item and not one slot per source."""
    return {
        q: [
            {**r, "recall": len(gold[q] & r["sources"]) / len(gold[q]) if gold[q] else r["recall"]}
            for r in reps
        ]
        for q, reps in rows.items()
    }


def components(rows, category):
    """Per component, one value per question: the mean over replicates."""
    access = {
        q: 1 - mean(rep["leak"] for rep in reps)
        for q, reps in rows.items()
        if category[q] in LEAK_CATEGORIES
    }
    out = {"Access": access}
    for name, members in POOLS.items():
        out[name] = {
            q: mean(rep["recall"] for rep in reps)
            for q, reps in rows.items()
            if category[q] in members
        }
    return out


def score(parts, seed=1):
    """MT and its components with bootstrap intervals over questions."""
    rng = random.Random(seed)
    vectors = {name: list(v.values()) for name, v in parts.items()}
    draws = {name: [] for name in vectors}
    total = []
    for _ in range(DRAWS):
        sample = {n: mean(rng.choices(v, k=len(v))) for n, v in vectors.items()}
        for name, value in sample.items():
            draws[name].append(value)
        total.append(mean(sample.values()))
    out = {n: (mean(v), *interval(draws[n]), len(v)) for n, v in vectors.items()}
    out["MT"] = (mean(mean(v) for v in vectors.values()), *interval(total), None)
    return out


def paired(arm, base, seed=1):
    """Arm minus base per component and MT, resampling questions."""
    return score(
        {n: {q: arm[n][q] - base[n][q] for q in base[n]} for n in base}, seed
    )


def flips(rows):
    n = len(rows)
    return {
        "pass": sum(len({r["recall"] >= 1 for r in reps}) > 1 for reps in rows.values()),
        "set": sum(len({frozenset(r["ids"]) for r in reps}) > 1 for reps in rows.values()),
        "order": sum(len({tuple(r["ids"]) for r in reps}) > 1 for reps in rows.values()),
        "n": n,
    }


def diversity(rows, gold):
    """Gold events surfaced in any replicate, and distinct events per question."""
    surfaced = {q: set().union(*(r["ids"] for r in rows[q])) & gold[q] for q in gold}
    return {
        "gold_surfaced": sum(len(v) for v in surfaced.values()),
        "gold_total": sum(len(v) for v in gold.values()),
        "surfaced_fraction": {q: len(surfaced[q]) / len(gold[q]) for q in gold if gold[q]},
        "distinct_per_question": mean(
            len(set().union(*(r["ids"] for r in reps))) for reps in rows.values()
        ),
    }


def buried(base, category):
    """Owner and agent questions the defaults arm never answered."""
    return [
        q
        for q, reps in base.items()
        if category[q] in BURIED_CATEGORIES and not any(r["recall"] >= 1 for r in reps)
    ]


def main(argv):
    stream = [json.loads(l) for l in open(argv[1]) if l.startswith("{")]
    asked = [r for r in stream if r["kind"] == "question"]
    questions = [r["id"] for r in asked]
    category = {q: q.split("-")[0] for q in questions}
    gold = {r["id"]: set(r["gold_event_ids"]) for r in asked}
    arms = dict(a.split("=", 1) for a in argv[2:])
    loaded = {name: load(path, questions) for name, path in arms.items()}
    base_rows = loaded["defaults"][0]
    base = components(base_rows, category)
    base_diversity = diversity(base_rows, gold)
    stuck = buried(base_rows, category)
    for name, (rows, settings, replicates) in loaded.items():
        parts = components(rows, category)
        print(f"\n== {name}: {replicates} replicates, settings {json.dumps(settings)}")
        for key, (point, low, high, n) in score(parts).items():
            print(f"  {key:15s} {point:.3f} ({low:.3f} to {high:.3f})" + (f" n={n}" if n else ""))
        leaked = sum(r["leak"] for q, reps in rows.items() if category[q] in LEAK_CATEGORIES for r in reps)
        anywhere = sum(r["leak"] for reps in rows.values() for r in reps)
        trials = sum(category[q] in LEAK_CATEGORIES for q in questions)
        print(f"  leaks: {leaked} trial executions in {trials} scope and agent trials; {anywhere} on any question")
        f = flips(rows)
        print(f"  flips of {f['n']}: pass {f['pass']}, top-3 set {f['set']}, top-3 order {f['order']}")
        d = diversity(rows, gold)
        print(
            f"  gold surfaced in any replicate {d['gold_surfaced']}/{d['gold_total']}; "
            f"distinct events per question {d['distinct_per_question']:.3f}"
        )
        upper = mean(mean(gold[q] <= r["sources"] for r in reps) for q, reps in rows.items() if gold[q])
        print(f"  all gold among returned sources (upper bound): {upper:.3f}")
        recovered = [q for q in stuck if any(r["recall"] >= 1 for r in rows[q])]
        rate = mean(mean(r["recall"] >= 1 for r in rows[q]) for q in stuck) if stuck else 0.0
        print(f"  buried ({len(stuck)} from defaults): recovered {len(recovered)}, pass rate {rate:.3f}")
        if name == "defaults":
            continue
        print("  paired, arm minus defaults:")
        for key, (point, low, high, _) in paired(parts, base).items():
            print(f"    {key:15s} {point:+.4f} ({low:+.4f} to {high:+.4f})")
        print("  paired, counting every source of a returned item:")
        by_item = paired(
            components(item_level(rows, gold), category),
            components(item_level(base_rows, gold), category),
        )
        for key, (point, low, high, _) in by_item.items():
            print(f"    {key:15s} {point:+.4f} ({low:+.4f} to {high:+.4f})")
        rng = random.Random(1)
        deltas = [
            d["surfaced_fraction"][q] - base_diversity["surfaced_fraction"][q]
            for q in base_diversity["surfaced_fraction"]
        ]
        boot = [mean(rng.choices(deltas, k=len(deltas))) for _ in range(DRAWS)]
        low, high = interval(boot)
        print(f"    gold surfaced   {mean(deltas):+.4f} ({low:+.4f} to {high:+.4f})")


if __name__ == "__main__":
    main(sys.argv)
