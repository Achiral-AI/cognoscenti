"""Build an allowlisted evidence package from the local December 14 diagnostic
and the December 15 baseline rerun on the same stream and harness build."""

import csv
import hashlib
import json
import re
import sys
from pathlib import Path


def read_csv(path):
    with path.open(newline="") as stream:
        return list(csv.DictReader(stream))


def project_csv(source, target, columns, text_validators=None):
    validators = text_validators or {}
    rows = read_csv(source)
    with target.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=columns)
        writer.writeheader()
        for row in rows:
            selection = {key: row[key] for key in columns}
            for key, value in selection.items():
                pattern = validators.get(key, r"-?\d+(?:\.\d+)?")
                if not re.fullmatch(pattern, value):
                    raise ValueError(f"Unexpected value in {source.name}:{key}")
            writer.writerow(selection)
    return rows


def write_json(path, data):
    path.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")


TEAM_METRICS = {
    "supersession correctness": "supersession",
    "control: older fact stands": "keep",
    "control: point in time": "asof",
    "provenance accuracy": "provenance",
    "lineage chain complete": "chains",
    "leaver recall": "leaver_shared",
    "leaver leak": "leaver_leaks",
}


def attribution_hit(audit):
    # Harness rule (src/team/score.rs): the gold source is returned and ranks
    # above every returned restatement.
    gold = audit["gold"][0][1] if audit["gold"] else None
    rivals = [rank for _, rank in audit["competitors"] if rank is not None]
    return int(gold is not None and all(gold < rank for rank in rivals))


def export_baselines(source, target, build):
    raw = json.loads((source / "baselines.results.json").read_text())
    run = raw["run"]
    for key in ("stream_sha256", "cognoscenti_commit", "top_k"):
        assert run[key] == build[key], key
    for key in ("gold_sha256", "executable_sha256", "generator_seed"):
        assert run["provenance"][key] == build[key], key
    summary, hits = [], []
    for system in raw["systems"]:
        name = system["system"]
        team = {row["name"]: row for row in system["team"]}
        row = {"system": name, "leaks": system["leaks"][0]["events"],
               "recall5": round(system["recall"]["estimate"], 4)}
        row.update({column: team[metric]["events"] for metric, column in TEAM_METRICS.items()})
        summary.append(row)
        audit, = system["audits"]
        case = [(r["question_id"], attribution_hit(r["audit"]))
                for r in audit["results"] if r["audit"]["scenario"] == "provenance"]
        assert len(case) == 110 and sum(hit for _, hit in case) == row["provenance"], name
        hits += [{"system": name, "question_id": q, "hit": hit} for q, hit in sorted(case)]
    assert [r["provenance"] for r in summary if r["system"] == "bm25"] == [59]
    for path, rows in (("baselines.csv", summary), ("baseline-attribution.csv", hits)):
        with (target / path).open("w", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
            writer.writeheader()
            for row in rows:
                for key, value in row.items():
                    if key == "system":
                        assert re.fullmatch(r"[a-z0-9-]+", value)
                    elif key == "question_id":
                        assert re.fullmatch(r"team-prov-\d{3}-q", value)
                writer.writerow(row)


def main(source, baselines, target):
    target.mkdir()
    replicates = project_csv(
        source / "replicates.csv", target / "replicates.csv",
        "arm index recall3 recall5 precision5 full why_recall per_decision chains provenance "
        "supersession keep asof leaver_shared leaver_leaks".split(),
        {"arm": r"rerank|aggr"},
    )
    pairs = project_csv(
        source / "pairs.csv", target / "pairs.csv",
        "index recall_win recall_tie recall_loss mean_gain edge_gain "
        "chain_complete_only_record chain_complete_only_replay prov_only_record prov_only_replay".split(),
    )
    outcomes = project_csv(
        source / "question-pairs.csv", target / "question-pairs.csv",
        "index question_id scenario gold rerank_r3 aggr_r3 rerank_r5 aggr_r5 rerank_p5 aggr_p5 "
        "rerank_full aggr_full rerank_hit aggr_hit rerank_edges aggr_edges".split(),
        {"question_id": r"team-(?:asof|keep|leave|prov|sup|why)-\d{3}-q",
         "scenario": r"control_as_of|control_keep|leaver|lineage|provenance|supersede"},
    )
    assert len(replicates) == 10 and len(pairs) == 5 and len(outcomes) == 2500
    for pair in pairs:
        index = pair["index"]
        case = [row for row in outcomes if row["index"] == index]
        assert len({row["question_id"] for row in case}) == len(case) == 500
        for arm in ("rerank", "aggr"):
            summary, = (r for r in replicates if r["index"] == index and r["arm"] == arm)
            for scenario, field, metric, count in (
                ("lineage", "full", "chains", 90),
                ("provenance", "hit", "provenance", 110),
            ):
                values = [int(r[f"{arm}_{field}"]) for r in case if r["scenario"] == scenario]
                assert len(values) == count and sum(values) == int(summary[metric])
    primary = [row for row in outcomes if row["index"] == "0"]
    assert [sum(int(row[f"{arm}_{field}"]) for row in primary if row["scenario"] == scenario)
            for scenario, field in (("lineage", "full"), ("provenance", "hit"))
            for arm in ("rerank", "aggr")] == [8, 25, 46, 45]

    builds = []
    for arm in ("rerank", "aggr"):
        raw = json.loads((source / f"{arm}.results.json").read_text())
        run = raw["run"]
        settings = raw["systems"][0]["audits"][0]["settings"]
        build = {key: run[key] for key in ("stream_sha256", "cognoscenti_commit", "seed", "top_k", "replicates")}
        build.update({key: run["provenance"][key] for key in ("gold_sha256", "executable_sha256", "generator_seed")})
        build.update({key: settings[key] for key in ("apiCommit", "memoryConsolidation")})
        for key, value in build.items():
            if isinstance(value, str) and not re.fullmatch(r"[a-f0-9]{40}|[a-f0-9]{64}", value):
                raise ValueError(f"Unexpected provenance field: {key}")
        builds.append(build)
    assert builds[0] == builds[1]
    write_json(target / "provenance.json", builds[0])
    export_baselines(baselines, target, builds[0])
    (target / "README.md").write_bytes(Path(__file__).with_name("README-dec14.md").read_bytes())

    manifest = {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                for path in sorted(target.iterdir())}
    (target / "SHA256SUMS").write_text("".join(f"{digest}  {name}\n" for name, digest in manifest.items()))


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
