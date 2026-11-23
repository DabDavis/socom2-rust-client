#!/bin/bash
# The record-free mission's simulation held bit for bit run to run (lane aibody17): the game's own sim is a fixed
# 60 Hz tick off the pad, so one headless `--play --bench` with a fixed seed must write the same state every time,
# whatever the load and the threads. Runs the bench twice -- the second with the GS and VIF1/VU1 threads off
# (VIEW_THREADS=0 VIEW_VU_THREAD=0), at the same time as the first, so the two see different timing -- with
# PLAY_STATE_DUMP (a line a tick: the game's stream, the player, every census SEAL and its controller's words, the
# follower bodies, the combat counters) and compares them line for line; the first differing tick is printed.
#
#   determinism.sh VIEWER [FRAMES] [PAD] [SEED]   # FRAMES 600, PAD --full-pad, SEED 37; AB_PLACE etc. passed through
#
# The disc: $SOCOM_ISO. Output in $DIR (default ~/.cache/socom-view/determinism): game-derived, never in a repository.
set -e
V=$1; N=${2:-600}; PAD=${3:---full-pad}; SEED=${4:-37}
[ -x "$V" ] || { echo "usage: determinism.sh VIEWER [FRAMES] [PAD] [SEED]"; exit 2; }
DIR=${DIR:-$HOME/.cache/socom-view/determinism}
mkdir -p "$DIR"
run() { # NAME ENV...
  local n=$1; shift
  env "$@" PLAY_STATE_DUMP="$DIR/$n.txt" SOCOM_SEED=$SEED "$V" --mission m51 --play $PAD --skip-cam --bench "$N" >/dev/null 2>"$DIR/$n.err"
}
run a VIEW_THREADS=1 &
pa=$!
run b VIEW_THREADS=0 VIEW_VU_THREAD=0 &
pb=$!
wait $pa; wait $pb
la=$(wc -l <"$DIR/a.txt"); lb=$(wc -l <"$DIR/b.txt")
if cmp -s "$DIR/a.txt" "$DIR/b.txt"; then
  echo "same: $la ticks ($PAD, seed $SEED)"
  exit 0
fi
first=$(cmp "$DIR/a.txt" "$DIR/b.txt" | sed -n 's/.* line \([0-9]*\)$/\1/p')
echo "DIFFER at tick line ${first:-?} ($la / $lb ticks; $DIR/a.txt, $DIR/b.txt)"
exit 1
