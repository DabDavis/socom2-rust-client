#!/bin/sh
# rr.sh (lane n31, N4): Rust against Rust on the virtual LAN -- the viewer as the LAN HOST (instance 0: REC/0's pad, its
# SEAL 3) and the viewer as the LAN JOINER (instance 1: REC/1's pad, its SEAL 102) on one DIR/lan.sock, no port. Each
# side's harness (`vlan_join`, on a thread of its viewer) moves every field as the port does -- its list out, then the
# peer's in -- checks what arrives against its record's `in` lines, and leaves at its record's last field.
#
#   SOCOM_ISO=<the disc> REC=<a LAN record pair: ctc4> OUT=<dir> [HREF=host.feed JREF=join.feed] sh crates/viewer/tools/rr.sh
#
# Build `-p viewer`, `-p ui --example vlan_join` and `-p net --example netcmp` first.
# Records are game-derived: keep them (and OUT) out of the repository. Each viewer is capped at 3 GB without swap:
# a harness that never stops exchanging grows without bound (lane n31's rr03 took 7 GB each before the end field).
[ -n "$REC" ] && [ -n "$OUT" ] && [ -f "$SOCOM_ISO" ] || { echo "SOCOM_ISO (the disc), REC and OUT must be set"; exit 1; }
export SOCOM_ISO
bin=${BIN:-$(dirname "$0")/../../../target/release/viewer}
rm -rf "$OUT"; mkdir -p "$OUT"
cap="systemd-run --user --scope -q -p MemoryMax=3G -p MemorySwapMax=0"
# (lane n33) each side's RTC seed its record's first `[rand] seed` (recsuite.py's SOCOM_SEED): unset, the viewer seeds
# the mission's stream from the wall clock -- the shots' PerturbAimVector and the death anim's pick drew differently
# run to run (rk05 / rk06: death anim 142 against 141)
seed() { grep -am1 '^\[rand\] seed ' "$1/run.log" | awk '{print $3}'; }
SOCOM_SEED=$(seed "$REC/0") PADREC_REMOTE=102 PADREC_PLAYER_ID=3 PADREC_FEED="$OUT/host.feed" PADREC_SPAWN=0,0 \
  timeout 3600 $cap "$bin" --mission mp2 --play --bench ${HBENCH:-2451} --pad-rec "$REC/0" --vlan "$OUT" \
  > "$OUT/host.in" 2> "$OUT/host.err" &
ph=$!
sleep 4
SOCOM_SEED=$(seed "$REC/1") PADREC_REMOTE=3 PADREC_PLAYER_ID=102 PADREC_FEED="$OUT/join.feed" PADREC_SPAWN=2,1 \
  timeout 3600 $cap "$bin" --mission mp2 --play --bench ${JBENCH:-3872} --pad-rec "$REC/1" --vlan "$OUT" \
  > "$OUT/join.in" 2> "$OUT/join.err"
wait $ph
for s in host join; do
  echo "== $s"
  grep -a '^vlan_join: .*fields to\|own objects\|connection closed\|leaves the virtual' "$OUT/$s.err" | sed 's/.*own objects/own objects/' | cut -c1-200
  echo "DIVERGED: $(grep -ac DIVERGED "$OUT/$s.err")"
done
i=0
for s in host join; do
  grep -a '^\[net\] [0-9]* in ' "$REC/$i/run.log" > "$OUT/$s.rec.in"
  grep -a '^\[net\] [0-9]* in ' "$OUT/$s.in" > "$OUT/$s.live.in"
  cmp -s "$OUT/$s.rec.in" "$OUT/$s.live.in" && echo "$s: every datagram received identical to the record's ($(wc -l < "$OUT/$s.live.in"))" \
    || { echo "$s: received datagrams differ from the record's in bytes; netcmp (the never-written bytes masked):"
         "$(dirname "$bin")/examples/netcmp" "$OUT/$s.rec.in" "$OUT/$s.live.in" | head -4; }
  i=1
done
[ -n "$HREF" ] && cmp "$HREF" "$OUT/host.feed" && echo "host ticks identical to $HREF"
[ -n "$JREF" ] && cmp "$JREF" "$OUT/join.feed" && echo "joiner ticks identical to $JREF"
exit 0
