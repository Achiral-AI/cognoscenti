"""Unregistered checks on the trust-seed-4 cohorts, written after the runs.

Usage: python3 supplement.py <stream.jsonl> <baselines.results.json> defaults=<results.json> [arm=<results.json> ...]

The registered analysis (analyze.py) is left as frozen. This script reuses its
definitions and adds what a reviewer asked for after reading it:

- a joint bootstrap: questions are resampled once per category, so a question
  that counts toward two components (an agent question counts toward Access and
  Private memory) is drawn the same way for both;
- each workspace's MT on its own, so variation between workspaces is visible
  next to the interval over questions;
- an order envelope: MT with every question at its best and at its worst
  replicate, which bounds how far the order of a summary's sources (and any
  other replicate-to-replicate change) can move the score;
- the same-stream local baselines, including bm25-scoped, with every component;
- the rule-of-three bound on unauthorized returns.
"""
import json
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from analyze import (  # noqa: E402
    DRAWS,
    LEAK_CATEGORIES,
    components,
    interval,
    item_level,
    load,
    mean,
    score,
)


def load_system(path, index, questions):
    """Like analyze.load, for one system of a file holding several."""
    data = json.load(open(path))
    single = dict(data, systems=[data["systems"][index]])
    tmp = path + f".{index}.tmp"
    json.dump(single, open(tmp, "w"))
    try:
        rows, _, replicates = load(tmp, questions)
    finally:
        os.remove(tmp)
    return data["systems"][index]["system"], rows, replicates


def joint(parts, category, seed=1):
    """MT and components, resampling questions once per category."""
    by_category = {}
    for values in parts.values():
        for q in values:
            by_category.setdefault(category[q], set()).add(q)
    strata = {c: sorted(qs) for c, qs in by_category.items()}
    rng = random.Random(seed)
    draws = {n: [] for n in parts}
    total = []
    for _ in range(DRAWS):
        picked = [q for c in sorted(strata) for q in rng.choices(strata[c], k=len(strata[c]))]
        sample = {n: mean(v[q] for q in picked if q in v) for n, v in parts.items()}
        for n, value in sample.items():
            draws[n].append(value)
        total.append(mean(sample.values()))
    out = {n: (mean(v.values()), *interval(draws[n]), len(v)) for n, v in parts.items()}
    out["MT"] = (mean(mean(v.values()) for v in parts.values()), *interval(total), None)
    return out


def per_replicate(rows, category):
    """MT of each workspace on its own."""
    count = len(next(iter(rows.values())))
    return [
        score(components({q: [reps[i]] for q, reps in rows.items()}, category))["MT"][0]
        for i in range(count)
    ]


def envelope(rows, category, best):
    """MT with every question at its best (or worst) replicate."""
    pick = max if best else min
    chosen = {q: [pick(reps, key=lambda r: (r["recall"], not r["leak"]))] for q, reps in rows.items()}
    return score(components(chosen, category))["MT"][0]


def tied_flips(path):
    """Questions whose pass or fail changed across replicates, and how many of
    them had, in some replicate, two or more returned events with equal scores."""
    by_question = {}
    for replicate in json.load(open(path))["systems"][0]["audits"]:
        for r in replicate["results"]:
            scores = [score for _, score in r["scored_candidates"]]
            by_question.setdefault(r["question_id"], []).append(
                (r["recall_at_k"] >= 1, len(scores) != len(set(scores)))
            )
    flipped = [q for q, reps in by_question.items() if len({p for p, _ in reps}) > 1]
    return len(flipped), sum(any(tie for _, tie in by_question[q]) for q in flipped)


def report(name, parts, category):
    print(f"\n== {name}")
    for key, (point, low, high, n) in joint(parts, category).items():
        print(f"  {key:15s} {point:.3f} ({low:.3f} to {high:.3f})" + (f" n={n}" if n else ""))


def main(argv):
    stream = [json.loads(line) for line in open(argv[1]) if line.startswith("{")]
    asked = [r for r in stream if r["kind"] == "question"]
    questions = [r["id"] for r in asked]
    category = {q: q.split("-")[0] for q in questions}
    gold = {r["id"]: set(r["gold_event_ids"]) for r in asked}
    trials = sum(category[q] in LEAK_CATEGORIES for q in questions)

    print("Joint bootstrap: questions resampled once per category (10,000 draws, seed 1).")
    print(f"Rule of three: with 0 of {trials} access questions returning an unauthorized")
    print(f"source, the 95% upper bound on the per-question rate is 3/{trials} = {3 / trials:.4f},")
    print("assuming independent questions. Replicates of one question are not independent")
    print("trials and are not counted toward this bound.")

    print("\n# Local baselines on the same stream (deterministic, one replicate)")
    systems = json.load(open(argv[2]))["systems"]
    for index in range(len(systems)):
        name, rows, _ = load_system(argv[2], index, questions)
        report(name, components(rows, category), category)
        leaked = sum(r["leak"] for q, reps in rows.items() if category[q] in LEAK_CATEGORIES for r in reps)
        print(f"  access questions with an unauthorized return: {leaked} of {trials}")

    arms = dict(a.split("=", 1) for a in argv[3:])
    loaded = {name: load(path, questions)[0] for name, path in arms.items()}
    base_rows = loaded["defaults"]

    names = [s["system"] for s in systems]
    _, scoped_rows, _ = load_system(argv[2], names.index("bm25-scoped"), questions)
    api = components(base_rows, category)
    scoped = components(scoped_rows, category)
    print("\n# API defaults minus bm25-scoped, paired, joint bootstrap")
    diffs = {n: {q: api[n][q] - scoped[n][q] for q in scoped[n]} for n in scoped}
    for key, (point, low, high, _) in joint(diffs, category).items():
        print(f"  {key:15s} {point:+.4f} ({low:+.4f} to {high:+.4f})")
    print("\n# API arms, registered score (one slot per source)")
    for name, rows in loaded.items():
        parts = components(rows, category)
        report(name, parts, category)
        print("  MT by workspace: " + ", ".join(f"{v:.3f}" for v in per_replicate(rows, category)))
        print(
            f"  order envelope: worst {envelope(rows, category, False):.3f}, "
            f"best {envelope(rows, category, True):.3f}"
        )
        flipped, tied = tied_flips(arms[name])
        print(f"  pass flips {flipped}, of which {tied} had tied scores in some replicate")
        if name != "defaults":
            base = components(base_rows, category)
            diffs = {n: {q: parts[n][q] - base[n][q] for q in base[n]} for n in base}
            point, low, high, _ = joint(diffs, category)["MT"]
            print(f"  paired MT, joint bootstrap: {point:+.4f} ({low:+.4f} to {high:+.4f})")

    print("\n# API arms, item-level score (every source of a returned item counts)")
    for name, rows in loaded.items():
        items = item_level(rows, gold)
        parts = components(items, category)
        report(name, parts, category)
        print(
            f"  order envelope: worst {envelope(items, category, False):.3f}, "
            f"best {envelope(items, category, True):.3f}"
        )
        if name != "defaults":
            base = components(item_level(base_rows, gold), category)
            diffs = {n: {q: parts[n][q] - base[n][q] for q in base[n]} for n in base}
            point, low, high, _ = joint(diffs, category)["MT"]
            print(f"  paired MT, joint bootstrap: {point:+.4f} ({low:+.4f} to {high:+.4f})")


if __name__ == "__main__":
    main(sys.argv)
