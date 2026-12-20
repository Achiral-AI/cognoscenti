"""Start and end receipts for a benchmark run against a frozen serving checkout.

usage:
  run_receipts.py start  <serving-dir> <container> <binary> <out.json>
  run_receipts.py end    <serving-dir> <container> <binary> <out.json>
  run_receipts.py verify <start.json> <end.json>

`start` and `end` refuse to write a receipt if the serving tree has any
uncommitted or untracked file. `verify` exits non-zero unless both receipts
exist and agree on the commit, executable, container start time and restart
count. A run is confirmatory only if `verify` passes.
"""
import datetime
import hashlib
import json
import pathlib
import subprocess
import sys

SAME = ["serving_commit", "executable_sha256", "StartedAt", "RestartCount"]


class NotFrozen(Exception):
    pass


def _git(tree, *args):
    return subprocess.run(["git", "-C", str(tree), *args], check=True, capture_output=True, text=True).stdout.strip()


def _docker_inspect(container):
    out = subprocess.run(
        ["docker", "inspect", container, "--format", "{{.State.StartedAt}} {{.RestartCount}}"],
        check=True, capture_output=True, text=True,
    ).stdout.split()
    return {"StartedAt": out[0], "RestartCount": int(out[1])}


def take(tree, container, binary, inspect=_docker_inspect):
    dirty = _git(tree, "status", "--porcelain", "--untracked-files=all")
    if dirty:
        raise NotFrozen(f"serving tree {tree} is not clean:\n{dirty}")
    return {
        "taken_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "serving_dir": str(tree),
        "serving_commit": _git(tree, "rev-parse", "HEAD"),
        "container": container,
        "executable_sha256": hashlib.sha256(pathlib.Path(binary).read_bytes()).hexdigest(),
        **inspect(container),
    }


def verify(start, end):
    if end is None:
        return ["end receipt missing"]
    if start is None:
        return ["start receipt missing"]
    return [f"{k} changed: {start.get(k)} -> {end.get(k)}" for k in SAME if start.get(k) != end.get(k)]


def _load(path):
    p = pathlib.Path(path)
    return json.loads(p.read_text()) if p.exists() else None


def main(argv):
    cmd = argv[0]
    if cmd == "verify":
        problems = verify(_load(argv[1]), _load(argv[2]))
        for p in problems:
            print("FAIL:", p, file=sys.stderr)
        return 1 if problems else 0
    tree, container, binary, out = argv[1:5]
    try:
        receipt = take(tree, container, binary)
    except NotFrozen as e:
        print("FAIL:", e, file=sys.stderr)
        return 1
    pathlib.Path(out).write_text(json.dumps(receipt, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
