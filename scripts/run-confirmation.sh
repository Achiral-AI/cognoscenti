#!/usr/bin/env bash
# Confirmation-cohort run with enforced receipts. Local Docker only.
# Usage: SERVING_DIR=<frozen worktree> BIN=<frozen binary> SECRETS=<dir with keys-<arm>, users-<arm>.json> \
#        run-confirmation.sh <arm> <n> <stream> <replicates> <out-prefix> <consolidation true|false>
# Exits non-zero, and the run does not count, if the serving tree is dirty at start,
# the harness fails, or the start and end receipts disagree.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ARM=$1 N=$2 STREAM=$3 REPS=$4 P=$5 CONS=$6
: "${SERVING_DIR:?}" "${BIN:?}" "${SECRETS:?}"
name=bench-api-$ARM
RR="python3 -I $HERE/run_receipts.py"
export COGNOSCENTI_ACHIRAL_BASE_URL=http://127.0.0.1:$((7100 + N))
export COGNOSCENTI_ACHIRAL_API_KEYS="$(paste -sd, "$SECRETS/keys-$ARM")"
export COGNOSCENTI_ACHIRAL_USER_MAP_FILE="$SECRETS/users-$ARM.json"
export COGNOSCENTI_ACHIRAL_SETTLE_MS=15000 COGNOSCENTI_ACHIRAL_CONFIRM_MS=1800000
unset COGNOSCENTI_ACHIRAL_CONSOLIDATE_URL
[ "$CONS" = true ] && export COGNOSCENTI_ACHIRAL_CONSOLIDATE_URL=http://127.0.0.1:$((7200 + N))
$RR start "$SERVING_DIR" "$name" "$BIN" "$P.start.json" || exit 1
echo "stream sha256 $(shasum -a 256 "$STREAM" | cut -d' ' -f1); replicates $REPS; consolidation trigger $CONS" >> "$P.start"
"$BIN" --replay-stream "$STREAM" --systems achiral --top-k 3 --replicates "$REPS" --seed 0 \
  --label "$ARM" --results-json "$P.results.json" --replicate-log "$P.replicates.log" ${RESUME:+--resume} >> "$P.out" 2>> "$P.err"
harness=$?
echo "exit $harness" > "$P.exit"
$RR end "$SERVING_DIR" "$name" "$BIN" "$P.end.json"; ended=$?
$RR verify "$P.start.json" "$P.end.json" || { echo "RECEIPTS DISAGREE" >> "$P.exit"; exit 1; }
[ $harness -eq 0 ] || exit $harness
exit $ended
