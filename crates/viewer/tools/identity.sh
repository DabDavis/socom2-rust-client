#!/bin/bash
# The viewer's frames held byte for byte across builds (a speed-up must change no pixel and no byte
# of GS memory). Game-derived output: it stays in the cache directory, never in a repository.
#
#   identity.sh ref   VIEWER [DIR]   # the reference set, from the build to hold to
#   identity.sh check VIEWER [DIR]   # the same set from VIEWER into DIR/new, compared with DIR/ref
#   identity.sh bench BASE NEW [DIR] # frames/s, BASE and NEW interleaved (--bench 60 --nosync)
#
# DIR: ~/.cache/socom-view/perf-ref. The set: six maps (MP2 M51 MP1 M62 MP9 M53), two cameras
# each (the map's default and one turned and tilted) for 6 frames with every frame synced and
# read out, one 10-frame run with only its last frame synced (the window's path), and MP1 from
# inside the map; each frame's PNG and GS memory's FNV-1a hash after each read-out
# (`--shot --seq`). The disc: $SOCOM_ISO.
#
# The frames are the exact path's (`--exact-gs`: every batch through VU1 and the GS model, what the references
# made before the native renderer hold); IDENTITY_ARGS replaces that flag (`IDENTITY_ARGS= identity.sh ref ...`:
# a set on the native renderer, held to its own references).
set -e
X=${IDENTITY_ARGS---exact-gs}
mode=$1; V=$2
case $mode in bench) DIR=${4:-$HOME/.cache/socom-view/perf-ref} ;; *) DIR=${3:-$HOME/.cache/socom-view/perf-ref} ;; esac
C=$DIR/cams
mkdir -p "$C"
[ -f "$C/a.json" ] || echo '{}' > "$C/a.json"
[ -f "$C/b.json" ] || echo '{"yaw": 100, "pitch": -25}' > "$C/b.json"
[ -f "$C/mp1in.json" ] || echo '{"eye": [1880, 110, 1130], "yaw": 30, "pitch": 0}' > "$C/mp1in.json"
[ -f "$C/mp2in.json" ] || echo '{"eye": [850, 90, 836], "yaw": 0, "pitch": -5}' > "$C/mp2in.json"
[ -f "$C/m51in.json" ] || echo '{"eye": [619, 20, 470], "yaw": 0, "pitch": -5}' > "$C/m51in.json"
render() { # VIEWER OUT
  local v=$1 o=$2
  mkdir -p "$o"
  for m in MP2 M51 MP1 M62 MP9 M53; do
    for c in a b; do
      "$v" $m --shot "$C/$c.json" "$o/${m}_$c.png" --seq 6 --spin 4 --step 3 $X >/dev/null 2>&1 || echo "FAIL $m $c"
    done
    "$v" $m --shot "$C/a.json" "$o/${m}_ns.png" --seq 10 --spin 9 --step 6 --nosync $X >/dev/null 2>&1 || echo "FAIL $m ns"
  done
  "$v" MP1 --shot "$C/mp1in.json" "$o/MP1_in.png" --seq 6 --spin 5 --step 4 $X >/dev/null 2>&1 || echo "FAIL MP1 in"
}
case $mode in
  ref) rm -rf "$DIR/ref"; render "$V" "$DIR/ref"; ls "$DIR/ref" | wc -l ;;
  check)
    rm -rf "$DIR/new"; render "$V" "$DIR/new"
    bad=0; n=0
    for f in "$DIR"/ref/*; do
      n=$((n + 1))
      cmp -s "$f" "$DIR/new/$(basename "$f")" || { echo "DIFF $(basename "$f")"; bad=$((bad + 1)); }
    done
    echo "$n files, $bad differ"
    [ $bad -eq 0 ] ;;
  bench)
    N=$3
    for m in MP2:mp2in M51:m51in MP1:mp1in MP2:a M51:a MP1:a; do
      for b in "$V" "$N" "$V" "$N"; do
        echo -n "${m%:*} ${m#*:} $(basename "$b"): "
        "$b" ${m%:*} --bench 60 --nosync --cam "$C/${m#*:}.json" $X 2>&1 | grep "frames/s" | sed 's/60 frames, //; s/ over [0-9.]* s; per frame://'
      done
    done ;;
  *) echo "identity.sh ref|check VIEWER [DIR] | bench BASE NEW [DIR]"; exit 2 ;;
esac
