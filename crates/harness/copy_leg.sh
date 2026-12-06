#!/usr/bin/env bash
# T016 S2 + T015 merged leg (Leg W) — drives crates/app-core/examples/copy_live
# through two process-death proofs against the REAL B2 wire on ONE synthetic
# ~5.2 GiB budget:
#
#   Pass A (directory): the tree (5.2 GiB pattern + 3 smalls + 0-byte) is
#        uploaded as an `enqueue_upload_directory` batch through the real
#        facade; the process is SIGKILLed MID-FLIGHT (big child ≥2 durable
#        part receipts, ≥1 small child settled); recovery repairs the
#        persisted batch registry (slice-3 law), resume_batch completes all
#        children, small files are download-hash verified.
#   Pass B (sliced copy): the >5 GB source is server-side copied via the
#        real CopyLarge routing; SIGKILL after ≥2 durable slice receipts;
#        recovery resumes at the first non-absorbed slice, finishes, and the
#        destination is length-verified.
#
# Laws inherited from kill_test.sh:
#   * Every pass gets its own throwaway app.db via XDG_DATA_HOME.
#   * Prefix sweep: t016-copy-live/ swept at start, on EXIT, and after.
#   * Values stay in the git-ignored env_loader.sh; logs never carry them.
#   * The kill is a real SIGKILL to the tracked PID.
#   * State/logs live under var/run/ (repo-local; /tmp banned for state).
#
# Usage: crates/harness/copy_leg.sh [--skip-build] [--skip-kill-a|--skip-kill-b]

set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO"
source crates/harness/env_loader.sh

SKIP_BUILD=0; PASS_A=1; PASS_B=1
for arg in "$@"; do
  case "$arg" in
    --skip-build) SKIP_BUILD=1 ;;
    --skip-kill-a) PASS_A=0 ;;
    --skip-kill-b) PASS_B=0 ;;
    *) echo "unknown arg $arg" >&2; exit 2 ;;
  esac
done

BIN="$REPO/target/release/examples/copy_live"
STAMP="$(date +%s)"
WORK="$REPO/var/run/20261207/copy-leg"
LOGS="$WORK/logs"
mkdir -p "$LOGS"

report() { printf '%s\n' "$1"; }

# --- Build -----------------------------------------------------------------
if [[ "$SKIP_BUILD" != "1" ]]; then
  cargo build -p app-core --release --example copy_live >/dev/null
fi

# --- Prefix sweep law: clean BEFORE and AFTER, loudly ----------------------
"$BIN" sweep | { read -r line; report "  PRE-SWEEP $line"; }
trap '"$BIN" sweep >> "$LOGS/exit-sweep.log" 2>&1 || true' EXIT
tree_dir() { echo "$REPO/var/run/20261207/copy-leg/tree"; }
db_dir()   { echo "$WORK/db-$1"; }

wait_marker() { # $1=log $2=pid $3=marker $4=timeout_s
  local log=$1 pid=$2 marker=$3 timeout=${4:-5400} waited=0
  while ! grep -q "$marker" "$log" 2>/dev/null; do
    if ! kill -0 "$pid" 2>/dev/null; then
      report "FAIL: phase0 died before arming"; tail -20 "$log"; return 1
    fi
    if (( waited >= timeout )); then
      report "FAIL: $marker never appeared after ${timeout}s"; tail -20 "$log"
      kill -9 "$pid" 2>/dev/null || true; return 1
    fi
    sleep 2; waited=$((waited + 2))
  done
  grep "$marker" "$log"
}

# ---------------------------------------------------------------------------
if [[ "$PASS_A" == "1" ]]; then
  DIR_DB="$(db_dir a)"; mkdir -p "$DIR_DB" "$(tree_dir)"
  report "=== PASS A — directory batch killed mid-flight, registry repair, resume, verify ==="
  report "  db=$DIR_DB tree=$(tree_dir)"
  XDG_DATA_HOME="$DIR_DB" timeout 7200 "$BIN" phase0-dir \
    --src "$(tree_dir)" > "$LOGS/a-phase0.log" 2>&1 &
  pid=$!
  wait_marker "$LOGS/a-phase0.log" "$pid" KILL-ARMED-DIR 5400
  report "  marker armed; SIGKILL pid=$pid"
  kill -9 "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  report "  ledger after kill:"
  XDG_DATA_HOME="$DIR_DB" timeout 60 "$BIN" inspect | tail -2 | sed 's/^/    /'
  report "  phase1-dir: recover + registry repair + resume_batch + verify"
  XDG_DATA_HOME="$DIR_DB" timeout 7200 "$BIN" phase1-dir 2>&1 | tee "$LOGS/a-phase1.log" | sed 's/^/    /'
  report "PASS A OK"
else
  report "=== PASS A skipped (existing tree + db reused) ==="
fi

# ---------------------------------------------------------------------------
if [[ "$PASS_B" == "1" ]]; then
  COPY_DB="$(db_dir b)"; mkdir -p "$COPY_DB"
  report "=== PASS B — sliced CopyLarge killed after 2 slice receipts, resume-at-first-non-absorbed ==="
  report "  db=$COPY_DB"
  XDG_DATA_HOME="$COPY_DB" timeout 1800 "$BIN" phase0-copy \
    --dest "copy-target.$STAMP.bin" > "$LOGS/b-phase0.log" 2>&1 &
  pid=$!
  wait_marker "$LOGS/b-phase0.log" "$pid" KILL-ARMED-COPY 1800
  report "  marker armed; SIGKILL pid=$pid"
  kill -9 "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  report "  ledger after kill:"
  XDG_DATA_HOME="$COPY_DB" timeout 60 "$BIN" inspect | tail -2 | sed 's/^/    /'
  report "  phase1-copy: recover + resume at first non-absorbed slice + verify"
  XDG_DATA_HOME="$COPY_DB" timeout 1800 "$BIN" phase1-copy 2>&1 | tee "$LOGS/b-phase1.log" | sed 's/^/    /'
  report "PASS B OK"
  report "  final sweep:"
  XDG_DATA_HOME="$COPY_DB" timeout 300 "$BIN" sweep | sed 's/^/    /'
fi

report "LEG W DONE — both proofs live"
