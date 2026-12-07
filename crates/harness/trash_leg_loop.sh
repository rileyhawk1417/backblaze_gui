#!/usr/bin/env bash
# T028 legs waiter — the account's daily download/Class-B cap was exhausted
# by the 5.5 GB T015 byte-verify (403 download_cap_exceeded mid-restore-leg).
# This loop probes the cap every 30 min with a cheap 256 KB ranged GET on the
# capped attempt's leftover probe; on the FIRST success it:
#   1. reruns trash_restore_live (fresh pid-named scratch bucket)
#   2. sweeps the capped attempt's leftover bucket (zz-t028-restore-*)
#   3. arms the timing fixture (trash_timing_live arm)
# Cap probe truth beats guessing the reset convention (UTC midnight vs rolling).
# Logs: var/run/20261208/trash-legs/loop.log — kill strictly by saved PID.
set -u
cd "$(dirname "$0")/../.."   # repo root (script lives in crates/harness)
LOG=var/run/20261208/trash-legs/loop.log
mkdir -p var/run/20261208/trash-legs
source crates/harness/env_loader.sh
LEFTOVER_BUCKET=zz-t028-restore-534892
LEFTOVER_KEY=t028-live/restore-probe.bin
mkdir -p var/run/20261208/trash-legs-timing
export B2UI_T028_TIMING_DIR=var/run/20261208/trash-legs-timing

probe() {
  local RESP tok dl code
  RESP=$(curl -su "$B2_KEY_ID:$B2_APP_KEY" "https://api.backblazeb2.com/b2api/v4/b2_authorize_account")
  tok=$(echo "$RESP" | python3 -c "import sys,json;print(json.load(sys.stdin)['authorizationToken'])")
  dl=$(echo "$RESP" | python3 -c "import sys,json;print(json.load(sys.stdin)['apiInfo']['storageApi']['downloadUrl'])")
  code=$(curl -s -o /dev/null -w '%{http_code}' -r 0-262143 -H "Authorization: $tok" "$dl/file/$LEFTOVER_BUCKET/$LEFTOVER_KEY")
  echo "$code"
}

for i in $(seq 1 52); do
  CODE=$(probe)
  echo "$(date -u '+%F %H:%M') try=$i cap-probe http=$CODE" >> "$LOG"
  if [ "$CODE" = "200" ]; then
    echo "$(date -u '+%F %H:%M') CAP BACK — running restore leg" >> "$LOG"
    timeout 900 ./target/debug/examples/trash_restore_live >> "$LOG" 2>&1
    LEG_RC=$?
    echo "$(date -u '+%F %H:%M') restore-leg rc=$LEG_RC" >> "$LOG"
    if [ "$LEG_RC" = "0" ]; then
      rm -f var/run/20261208/trash-legs/cap-still-blocked
      timeout 900 ./target/debug/examples/trash_timing_live arm >> "$LOG" 2>&1
      echo "$(date -u '+%F %H:%M') timing arm rc=$?" >> "$LOG"
    fi
    # sweep the capped attempt's leftovers either way (probe/marker rows)
    timeout 900 python3 - "$LEFTOVER_BUCKET" >> "$LOG" 2>&1 <<'PY'
import json,subprocess,sys,os
name=sys.argv[1]
def post(tok,ep,host,payload):
    r=subprocess.run(['curl','-s','-H',f'Authorization: {tok}','-X','POST',f'{host}/b2api/v4/{ep}','-d',json.dumps(payload)],capture_output=True,text=True)
    return json.loads(r.stdout) if r.stdout.strip() else {}
RESP=subprocess.run(['curl','-su',os.environ['B2_KEY_ID']+':'+os.environ['B2_APP_KEY'],'https://api.backblazeb2.com/b2api/v4/b2_authorize_account'],capture_output=True,text=True)
d=json.loads(RESP.stdout)
tok=d['authorizationToken']; sa=d['apiInfo']['storageApi']['apiUrl']
acc=d['accountId']
b=post(tok,'b2_list_buckets',sa,{'accountId':acc})
bids=[x for x in b.get('buckets',[]) if x['bucketName']==name]
if not bids: print('sweep: no such bucket'); sys.exit(0)
bid=bids[0]['bucketId']
v=post(tok,'b2_list_file_versions',sa,{'bucketId':bid,'maxFileCount':1000})
for f in v.get('files',[]):
    post(tok,'b2_delete_file_version',sa,{'fileId':f['fileId'],'fileName':f['fileName']})
print('sweep: versions deleted:', len(v.get('files',[])))
print('sweep: bucket delete ->', post(tok,'b2_delete_bucket',sa,{'bucketId':bid}))
PY
    exit 0
  fi
  touch var/run/20261208/trash-legs/cap-still-blocked
  sleep 1800
done
echo "$(date -u '+%F %H:%M') LOOP EXHAUSTED (~26 h) — still capped; check the scheduled observer" >> "$LOG"
