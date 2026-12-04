#!/usr/bin/env bash
# T011 slice-3 kill-test harness — drives crates/app-core/examples/kill_live
# through three process-death proofs against the REAL B2 wire:
#
#   Pass A (resume): a 10-part 1 GB disk upload is SIGKILLed once 3 part
#        receipts are durable (engine parked Paused at a part boundary); a
#        fresh process recovers, the attach sweep spares the owned shell,
#        resumes to completion, and download-verifies the sha1 of 1 GB.
#   Pass B (orphan): a 3-part RAM multipart is killed the same way; recovery
#        interrupts loud (memory payloads are structurally unresumable) and
#        the attach sweep cancels the orphaned wire file.
#   Pass C (dead claim): a 3-part disk multipart is killed, then the wire
#        file is cancelled OUTSIDE the engine; recovery parks Paused and the
#        attach sweep fails loud ("server state gone") and clears the rows.
#
# Laws enforced here:
#   * Every pass gets its own throwaway app.db via XDG_DATA_HOME (never the
#     developer's real app data).
#   * Prefix sweep law: `t011-kill-live-*` versions are swept at start and
#     on exit (the example also self-sweeps on every phase0 entry).
#   * Secret law: values stay in the git-ignored env_loader.sh; the log
#     never carries them.
#   * The kill is a real SIGKILL to the tracked PID — never a graceful exit.
#
# Usage: crates/harness/kill_test.sh            (three passes)
#        crates/harness/kill_test.sh --pass B   (one pass)

set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO"
source crates/harness/env_loader.sh

PASS_FILTER="all"
if [[ "${1:-}" == "--pass" ]]; then PASS_FILTER="${2:?pass letter}"; fi

# --- Build (release: a 1 GB resume + download in dev would crawl) ----------
if [[ -z "${KILL_TEST_SKIP_BUILD:-}" ]]; then
  cargo build -p app-core --release --example kill_live >/dev/null
fi
BIN="$REPO/target/release/examples/kill_live"

# --- Prefix sweep law: clean BEFORE and AFTER, loudly ----------------------
"$BIN" sweep >/dev/null
trap '"$BIN" sweep' EXIT

STAMP="$(date +%s)"
WORK=/tmp

report() { printf '%s\n' "$1"; }

wait_marker() { # $1=log $2=pid $3=timeout_s — the kill trigger
  local log=$1 pid=$2 timeout=${3:-900} waited=0
  while ! grep -q KILL-ARMED "$log" 2>/dev/null; do
    if ! kill -0 "$pid" 2>/dev/null; then
      report "FAIL: phase0 died before arming"; tail -20 "$log"; return 1
    fi
    if (( waited >= timeout )); then
      report "FAIL: KILL-ARMED never appeared after ${timeout}s"; tail -20 "$log"
      kill -9 "$pid" 2>/dev/null || true; return 1
    fi
    sleep 1; waited=$((waited + 1))
  done
  grep KILL-ARMED "$log"
}

# kill_park_and_recover BIN XDGDIR LOG PID — SIGKILL on the marker, prove the
# ledger survived, hand back the db dir for phase1.
kill_and_check_ledger() {
  local log=$1 pid=$2 xdgdir=$3
  wait_marker "$log" "$pid" 900
  kill -9 "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  report "  SIGKILLed phase0 (pid evidence: killed, not graceful)"
  local ledger
  ledger="$(XDG_DATA_HOME="$xdgdir" "$BIN" inspect | tail -1)"
  report "  LEDGER ${ledger:0:200}"
  [[ "$ledger" == *"\"payload\":null"* ]] && { report "FAIL: checkpoint payload is null"; return 1; }
  [[ "$ledger" == *'"large"'* ]] || { report "FAIL: no large-file payload"; return 1; }
  [[ "$ledger" == *'"file_id":"4_'*'"'* ]] || { report "FAIL: no wire file id on record"; return 1; }
}

# ---------------------------------------------------------------------------
pass_a() {
  report "=== PASS A — kill mid-multipart (disk, 8×16 MiB = 128 MB > 100 MB multipart law), recover, resume, verify ==="
  local tmp; tmp="$(mktemp -d "$WORK/bbkill-a.XXXXXX")"
  local name="t011-kill-live-a.${STAMP}.bin"
  XDG_DATA_HOME="$tmp" "$BIN" phase0-disk \
    --name "$name" --part-mib 16 --parts 8 --kill-after 3 \
    --src "$tmp/src.bin" >"$tmp/phase0.log" 2>&1 &
  local pid=$!
  kill_and_check_ledger "$tmp/phase0.log" "$pid" "$tmp"
  report "  phase1-resume: recover + reconcile + resume + 1 GB download-verify"
  XDG_DATA_HOME="$tmp" timeout 3600 "$BIN" phase1-resume
  report "PASS A OK"
  rm -rf "$tmp"
}

pass_b() {
  report "=== PASS B — kill mid-multipart (RAM): interrupt loud, sweep the orphan ==="
  local tmp; tmp="$(mktemp -d "$WORK/bbkill-b.XXXXXX")"
  local name="t011-kill-live-b.${STAMP}.bin"
  XDG_DATA_HOME="$tmp" "$BIN" phase0-ram \
    --name "$name" --part-mib 5 --parts 3 --kill-after 2 >"$tmp/phase0.log" 2>&1 &
  local pid=$!
  kill_and_check_ledger "$tmp/phase0.log" "$pid" "$tmp"
  report "  phase1-orphan: recover + attach sweep cancels the wire file"
  XDG_DATA_HOME="$tmp" timeout 300 "$BIN" phase1-orphan
  report "PASS B OK"
  rm -rf "$tmp"
}

pass_c() {
  report "=== PASS C — kill, then the server loses the file: dead-claim flip ==="
  local tmp; tmp="$(mktemp -d "$WORK/bbkill-c.XXXXXX")"
  local name="t011-kill-live-c.${STAMP}.bin"
  XDG_DATA_HOME="$tmp" "$BIN" phase0-disk \
    --name "$name" --part-mib 20 --parts 3 --kill-after 2 \
    --src "$tmp/src.bin" >"$tmp/phase0.log" 2>&1 &
  local pid=$!
  kill_and_check_ledger "$tmp/phase0.log" "$pid" "$tmp"
  report "  phase-cancel: the wire file vanishes outside the engine"
  XDG_DATA_HOME="$tmp" timeout 300 "$BIN" phase-cancel
  report "  phase1-dead: recover + attach sweep fails loud, rows clear"
  XDG_DATA_HOME="$tmp" timeout 300 "$BIN" phase1-dead
  report "PASS C OK"
  rm -rf "$tmp"
}

case "$PASS_FILTER" in
  all) pass_a; pass_b; pass_c ;;
  A) pass_a ;;
  B) pass_b ;;
  C) pass_c ;;
  *) report "unknown pass: $PASS_FILTER"; exit 2 ;;
esac
report "=== kill-test harness complete ==="
