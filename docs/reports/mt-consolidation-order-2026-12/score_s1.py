"""Turns a run's results file into its order-averaged (S1) scores.

Usage: python3 score_s1.py <stream.jsonl> <results.json> <item-log.jsonl> <replicate-log> <out.json> [--check stored|hash]

Each replicate's `recall_at_k` is replaced by the expected recall over random
source orders, computed from the items the harness logged before expansion.
`analyze.py` then scores the output unchanged. `--check` first confirms that
the logged items reproduce the run's own `recall_at_k` in the order it used.
"""
import copy
import hashlib
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from order_average import expected_recall, interleave


def hash_order(sources):
    return sorted(sources, key=lambda e: hashlib.sha256(f"mt5\n{e}".encode()).digest())


def _index(logs):
    index = {}
    for rec in logs:
        key = (rec["key_id"], rec["query"], rec["actor"], rec["asked_at"])
        if key in index:
            raise ValueError(f"two log lines for {key}")
        index[key] = rec
    return index


def _routes(rec):
    return [[{"sources": item["sources"]} for item in route["items"]] for route in rec["routes"]]


def _lookup(index, key_id, question):
    return index[(key_id, question["query"], question["actor"], question["asked_at"])]


def replace_recall(results, questions, logs, key_ids):
    out = copy.deepcopy(results)
    index = _index(logs)
    for replicate, audit in enumerate(out["systems"][0]["audits"]):
        for row in audit["results"]:
            q = questions[row["question_id"]]
            rec = _lookup(index, key_ids[replicate], q)
            row["recall_at_k"] = expected_recall(_routes(rec), q["gold"], rec["top_k"])
    return out


def _recall_in_order(rec, gold, order):
    flat = []
    for route in rec["routes"]:
        events = []
        for item in route["items"]:
            sources = item["sources"]
            events.extend(hash_order(sources) if order == "hash" and len(sources) > 1 else sources)
        flat.append(events)
    taken = set(interleave(flat, rec["top_k"]))
    return len(set(gold) & taken) / len(gold) if gold else 1.0


def check_against_run(results, questions, logs, key_ids, order):
    """(replicate, question, run's recall, logged recall) wherever they differ."""
    index = _index(logs)
    wrong = []
    for replicate, audit in enumerate(results["systems"][0]["audits"]):
        for row in audit["results"]:
            q = questions[row["question_id"]]
            rec = _lookup(index, key_ids[replicate], q)
            logged = _recall_in_order(rec, q["gold"], order)
            if abs(logged - row["recall_at_k"]) > 1e-9:
                wrong.append((replicate, row["question_id"], row["recall_at_k"], logged))
    return wrong


def _questions(path):
    out = {}
    for line in open(path):
        if line.startswith("{"):
            x = json.loads(line)
            if x.get("kind") == "question":
                out[x["id"]] = {
                    "query": x["query"],
                    "actor": x["asked_by"]["id"],
                    "asked_at": x["asked_at"],
                    "gold": x["gold_event_ids"],
                }
    return out


def _key_ids(path):
    ids = {}
    for line in open(path):
        rec = json.loads(line)
        if rec["event"] == "finished":
            ids[rec["replicate"]] = rec["key_id"]
    return [ids[i] for i in sorted(ids)]


if __name__ == "__main__":
    args = sys.argv[1:]
    check = args[args.index("--check") + 1] if "--check" in args else None
    stream, results_path, log_path, replicate_log, out_path = args[:5]
    results = json.load(open(results_path))
    questions = _questions(stream)
    logs = [json.loads(line) for line in open(log_path)]
    key_ids = _key_ids(replicate_log)
    if check:
        wrong = check_against_run(results, questions, logs, key_ids, check)
        print(f"check ({check} order): {len(wrong)} of the run's rows differ from the logged items")
        if wrong:
            print(wrong[:5])
            sys.exit(1)
    json.dump(replace_recall(results, questions, logs, key_ids), open(out_path, "w"))
    print("wrote", out_path)
