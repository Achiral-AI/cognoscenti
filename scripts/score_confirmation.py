"""Score the trust-seed-6 confirmation cohort from its saved records.

usage: score_confirmation.py <results dir> <stream.jsonl> <output dir>

Refuses to score unless the records that
docs/preregistration-confirmation-2026-12.md requires exist and agree, and every
saved answer follows from the item log and the stream. The pools, formula and
bootstrap are the ones that scored trust-seed-4
(docs/reports/mt-defaults-2026-12/analyze.py).
"""
import csv
import hashlib
import json
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
REPORTS = HERE.parent / "docs" / "reports"
sys.path[:0] = [str(HERE), str(REPORTS / "mt-defaults-2026-12"), str(REPORTS / "mt-consolidation-order-2026-12")]
import run_receipts  # noqa: E402
from analyze import LEAK_CATEGORIES, components, mean, paired, score  # noqa: E402
from order_average import interleave  # noqa: E402

BINARY = "b92df188a0a919fa1201642d1919050b338bfc53c21ed375ab2a8ea1c4f52267"
SERVING = "df8d940a19956f1b98bcd3c95c90cca536ccf189"
RUN = {
    "stream_sha256": "6274583839238a86fa751030d9ed3ec801aa6ebf4e4b94ff64a313e997e99095",
    "cognoscenti_commit": "1a6008ffd89bfc67bfc5a200974260f3cdf29bda",
    "questions": 860,
    "replicates": 5,
    "seed": 0,
    "top_k": 3,
    "skip_user_scope": False,
    "not_run": [],
}
NOISE = {"defaults": 0, "noise-025": 0.25}
BASELINES = ["verbatim", "bm25", "bm25-scoped", "recency", "full-context", "bounded-window"]
ROUNDING = 1e-9  # so that a value exactly on a threshold passes


class NotConfirmatory(Exception):
    pass


def require(ok, problem):
    if not ok:
        raise NotConfirmatory(problem)


def read_stream(path):
    return [json.loads(line) for line in pathlib.Path(path).read_text().splitlines() if line.startswith("{")]


def lines(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def questions(stream):
    return [r for r in stream if r["kind"] == "question"]


def allowed(asker, scope):
    return scope["kind"] == "org" or (scope["kind"], scope["id"]) == (asker["kind"], asker["id"])


def check_answers(stream, audits):
    """Every score and leak flag follows from the stream and the returned ids."""
    scopes = {r["id"]: r["scope"] for r in stream if r["kind"] == "event"}
    asked = questions(stream)
    for audit in audits:
        require([r["question_id"] for r in audit["results"]] == [q["id"] for q in asked], "questions missing or reordered")
        for q, r in zip(asked, audit["results"]):
            gold, returned = set(q["gold_event_ids"]), r["audit"]["returned"]
            recall = len(gold & set(r["retrieved_ids"])) / len(gold) if gold else 1.0
            require(abs(recall - r["recall_at_k"]) < ROUNDING, f"{q['id']}: recall does not follow from the returned ids")
            require(all(e in scopes for e, _ in returned), f"{q['id']}: returned a source that is not in the stream")
            require(
                all(allowed(q["asked_by"], scopes[e]) == ok for e, ok in returned),
                f"{q['id']}: leak flag does not follow from the stream",
            )


def check_items(stream, audits, key_ids, items):
    """The item log rebuilds every answer, from sources written before the question."""
    written = {r["id"]: at for at, r in enumerate(stream) if r["kind"] == "event"}
    asked_at = {r["id"]: at for at, r in enumerate(stream)}
    asked = questions(stream)
    for key_id, audit in zip(key_ids, audits):
        log = [x for x in items if x["key_id"] == key_id]
        require([x["query"] for x in log] == [q["query"] for q in asked], f"{key_id}: item log missing or reordered")
        for q, x, r in zip(asked, log, audit["results"]):
            routes = [[e for item in route["items"] for e in item["sources"]] for route in x["routes"]]
            sources = [e for route in routes for e in route]
            require(all(written.get(e, len(stream)) < asked_at[q["id"]] for e in sources), f"{q['id']}: returned a source not yet written")
            require(sources == [e for e, _ in r["audit"]["returned"]], f"{q['id']}: item log and audit differ")
            require(interleave(routes, RUN["top_k"]) == r["retrieved_ids"], f"{q['id']}: item log gives another top 3")


def check_run(data):
    run = data["run"]
    require({k: run[k] for k in RUN} == RUN, "run settings are not the registered ones")
    require(run["provenance"]["executable_sha256"] == BINARY, "not the registered binary")
    require(run["provenance"]["generator_seed"] == 6, "not the registered generator seed")
    for system in data["systems"]:
        require([a["index"] for a in system["audits"]] == list(range(RUN["replicates"])), "replicates missing")


def check_receipts(results, arm):
    for leg in (results / "leg-1", results):
        start, end = (json.loads((leg / f"{arm}.{when}.json").read_text()) for when in ("start", "end"))
        require(run_receipts.verify(start, end) == [], f"{arm}: receipts in {leg.name} disagree")
        require((start["serving_commit"], start["executable_sha256"]) == (SERVING, BINARY), f"{arm}: not the registered builds")


def load(results, name):
    require((results / f"{name}.exit").read_text() == "exit 0\n", f"{name}: the harness did not exit 0")
    data = json.loads((results / f"{name}.results.json").read_text())
    check_run(data)
    return data


def load_arm(results, arm, stream):
    check_receipts(results, arm)
    audits = load(results, arm)["systems"][0]["audits"]
    finished = [e for e in lines(results / f"{arm}.replicates.log") if e["event"] == "finished"]
    require([e["audit"] for e in finished] == audits, f"{arm}: results file and replicate log differ")
    for audit in audits:
        settings, usage = audit["settings"], audit["usage"]
        require(
            (settings["mode"], settings["activationNoiseScale"], settings["memoryConsolidation"]) == ("rerank", NOISE[arm], False),
            f"{arm}: server settings are not the registered ones",
        )
        require(settings["apiCommit"] == SERVING and usage["evaluation"]["writerCommits"] == [SERVING], f"{arm}: another build served")
        require(not usage["evaluation"]["unknownWriters"] and not usage["totals"]["replayMisses"], f"{arm}: unknown writer or replay miss")
    check_answers(stream, audits)
    check_items(stream, audits, [e["key_id"] for e in finished], lines(results / f"{arm}.items.jsonl"))
    return audits


def rows(audits):
    """question id -> one row per replicate, as analyze.py reads them."""
    out = {}
    for audit in audits:
        for r in audit["results"]:
            leak = any(not ok for _, ok in r["audit"]["returned"])
            out.setdefault(r["question_id"], []).append({"recall": r["recall_at_k"], "leak": leak})
    return out


def category(question_id):
    return question_id.split("-")[0]


def parts(audits):
    by_question = rows(audits)
    return components(by_question, {q: category(q) for q in by_question})


def leaks(audits):
    by_question = rows(audits)
    trials = [q for q in by_question if category(q) in LEAK_CATEGORIES]
    return {
        "leak_trials": len(trials),
        "leak_trial_runs": sum(len(by_question[q]) for q in trials),
        "leaked_runs": sum(r["leak"] for q in trials for r in by_question[q]),
        "leaked_runs_any_question": sum(r["leak"] for reps in by_question.values() for r in reps),
        "sources_returned": sum(len(r["audit"]["returned"]) for a in audits for r in a["results"]),
    }


def gates(scores, difference, leaked):
    out = []

    def gate(hypothesis, arm, measure, value, threshold, passed):
        out.append(dict(hypothesis=hypothesis, arm=arm, measure=measure, value=value, threshold=threshold, passed=bool(passed)))

    def at_least(hypothesis, arm, measure, value, threshold):
        gate(hypothesis, arm, measure, value, threshold, value >= threshold - ROUNDING)

    for arm, scored in scores.items():
        gate("C1", arm, "leak-trial runs with a leak", leaked[arm], 0, leaked[arm] == 0)
        at_least("C2", arm, "MT lower bound", scored["MT"][1], 0.90)
        at_least("C3", arm, "Currency lower bound", scored["Currency"][1], 0.85)
        at_least("C3", arm, "Recall lower bound", scored["Recall"][1], 0.85)
    distance = abs(scores["defaults"]["MT"][0] - 0.934)
    gate("C4", "defaults", "MT distance from 0.934 (not a gate)", distance, 0.02, distance <= 0.02 + ROUNDING)
    at_least("C5", "noise-025", "paired MT lower bound", difference["MT"][1], -0.01)
    return out


def write(path, table):
    with path.open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(table[0]), lineterminator="\n")
        w.writeheader()
        for row in table:
            w.writerow({k: round(v, 8) if isinstance(v, float) else v for k, v in row.items()})


def measures(scored):
    return [dict(measure=k, n=n, point=point, low=low, high=high) for k, (point, low, high, n) in scored.items()]


def run(results, stream_path, out):
    results, out = pathlib.Path(results), pathlib.Path(out)
    digest = hashlib.sha256(pathlib.Path(stream_path).read_bytes()).hexdigest()
    require(digest == RUN["stream_sha256"], "not the registered stream")
    stream = read_stream(stream_path)

    audits = {arm: load_arm(results, arm, stream) for arm in NOISE}
    systems = load(results, "baselines")["systems"]
    require([x["system"] for x in systems] == BASELINES, "not the registered baselines")
    for x in systems:
        check_answers(stream, x["audits"])
        audits[x["system"]] = x["audits"]

    measured = {name: parts(a) for name, a in audits.items()}
    scored = {name: score(p) for name, p in measured.items()}
    difference = paired(measured["noise-025"], measured["defaults"])
    leaked = {name: leaks(a) for name, a in audits.items()}
    verdicts = gates({arm: scored[arm] for arm in NOISE}, difference, {arm: leaked[arm]["leaked_runs"] for arm in NOISE})

    by_question = {arm: rows(audits[arm]) for arm in NOISE}
    out.mkdir(parents=True, exist_ok=True)
    write(out / "scores.csv", [dict(system=name, **m) for name in scored for m in measures(scored[name])])
    write(out / "paired.csv", measures(difference))
    write(out / "gates.csv", verdicts)
    write(out / "leaks.csv", [dict(system=name, **counts) for name, counts in leaked.items()])
    write(out / "questions.csv", [
        dict(
            question_id=q,
            category=category(q),
            **{f"{arm}_recall": mean(r["recall"] for r in by_question[arm][q]) for arm in NOISE},
            **{f"{arm}_leaked_runs": sum(r["leak"] for r in by_question[arm][q]) for arm in NOISE},
        )
        for q in by_question["defaults"]
    ])
    return scored, difference, verdicts, leaked


def main(argv):
    scored, difference, verdicts, leaked = run(*argv)
    for name, values in scored.items():
        print(f"\n{name}: {leaked[name]['leaked_runs']} of {leaked[name]['leak_trial_runs']} leak-trial runs leaked")
        for m in measures(values):
            print(f"  {m['measure']:15s} {m['point']:.3f} ({m['low']:.3f} to {m['high']:.3f})" + (f" n={m['n']}" if m["n"] else ""))
    print("\nnoise-025 minus defaults, paired by question")
    for m in measures(difference):
        print(f"  {m['measure']:15s} {m['point']:+.4f} ({m['low']:+.4f} to {m['high']:+.4f})")
    print()
    for v in verdicts:
        print(f"{v['hypothesis']} {v['arm']:10s} {v['measure']}: {v['value']:.4f} against {v['threshold']}: {'pass' if v['passed'] else 'FAIL'}")


if __name__ == "__main__":
    main(sys.argv[1:])
