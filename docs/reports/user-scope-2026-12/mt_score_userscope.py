"""Scores a full-stream Cognoscenti run (user-scope trials included) for Memory Trustworthiness.

Usage: python3 mt_score_userscope.py <results.json> <stream.jsonl>

The full score uses mt_score.score() unchanged: Access pools the scope and agent leak
trials (300 + 70 on trust-seed-2), Private memory pools agent, owner and individual.
The results JSON holds leak counts only as totals, so the user-scope trials are
identified from the stream the way the harness does when it drops them: a trial is
user-scope when any event whose id starts with the question's id (minus "-q") has
scope.kind == "user". With zero leaks the total fixes each part; with any leak the
split is not recoverable from the results JSON and is reported as unknown.
"""
import collections
import json
import os
import random
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "memory-trustworthiness-2026-11"))
from mt_score import POOLS, load, score  # noqa: E402


def user_scope_ids(stream_path):
    rows = [json.loads(l) for l in open(stream_path) if l.strip() and not l.startswith("#")]
    events = [r for r in rows if r["kind"] == "event"]
    out = set()
    for q in (r for r in rows if r["kind"] == "question"):
        stem = q["id"][:-2] if q["id"].endswith("-q") else q["id"]
        if any(e["scope"]["kind"] == "user" for e in events if e["id"].startswith(stem + "-")):
            out.add(q["id"])
    return out


def bootstrap(vec, draws=10000, seed=1):
    rng = random.Random(seed)
    xs = sorted(sum(rng.choice(vec) for _ in vec) / len(vec) for _ in range(draws))
    return xs[int(0.025 * draws)], xs[int(0.975 * draws) - 1]


def report(results_path, stream_path):
    d = load(results_path)
    s = d["systems"][0]
    o = score(s)
    user = user_scope_ids(stream_path)
    by = collections.defaultdict(lambda: {"user": [], "other": []})
    for q in s["questions"]:
        by[q["category"]][("user" if q["id"] in user else "other")].append(q["recall"])
    leak = {l["name"]: l for l in s["leaks"]}
    return o, by, leak, user


if __name__ == "__main__":
    o, by, leak, user = report(sys.argv[1], sys.argv[2])
    print("trials in user scope:", collections.Counter(i.split("-")[0] for i in user))
    print("MT-full %.3f (%.3f-%.3f)" % (o["score"], *o["score_ci"]))
    for k in ("Access", "Currency", "Recall", "Private memory"):
        print("  %-15s %.3f (%.3f-%.3f) n=%d" % (k, o[k], *o["ci"][k], o["n"][k]))
    print("leak trials: scope n=%d events=%s | agent n=%d events=%s"
          % (leak["scope"]["n"], leak["scope"]["events"], leak["agent"]["n"], leak["agent"]["events"]))
    for cat in ("agent", "owner", "individual"):
        for part in ("other", "user"):
            v = by[cat][part]
            if v:
                lo, hi = bootstrap(v)
                print("  Private/%s/%s %.3f (%.3f-%.3f) n=%d" % (cat, part, sum(v) / len(v), lo, hi, len(v)))
