#!/usr/bin/env python3
"""crates/viewer/tools/recsuite.py [-j N] [--only NAME,..] [--update] [--bin PATH] [--out DIR]

The recording suite: every port record in recsuite.list replayed through the viewer (`--pad-rec`), each one's
first divergence -- every SEAL's place, velW, quat, m_state and top blend, the menu state and the hits, frame by
frame (`crates/viewer/src/diverge.rs`) -- tabled against recsuite.baseline.json.

A record's harness switches are read out of the record itself, never typed by hand: the RTC seed (its first
`[rand] seed`: SOCOM_SEED), the port's weak player (a `[cb] W` line: CB_PLAYER_WEAK=1), its lifts (`[sim] L`: the
viewer applies them itself). The records are game-derived and stay in ~/.cache; this directory holds only their
names and the baseline's frame numbers.

Exit 1 when any record parts EARLIER than its baseline (the whole world's first frame or the player's) or fails to
run; later is an improvement: --update writes the new numbers (do it in the commit that earned them).

Each run is a release viewer in a memory-capped scope (systemd-run --user, MemoryMax=RECSUITE_MEM, default 8G);
~4-5 min for 1,800 frames. -j defaults to 1: the box has 15 GB of RAM and an 8 GB GPU shared with the desktop (two viewers once starved Xorg of VRAM: corrupted glyphs on screen). SOCOM_GPU_TEX_MB caps each viewer's texture cache (default 512).
"""
import argparse, concurrent.futures as cf, json, os, pathlib, re, subprocess, sys, time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[2]
LIST = HERE / "recsuite.list"
BASE = HERE / "recsuite.baseline.json"


def entries():
    out = []
    for line in LIST.read_text().splitlines():
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        t = line.split()
        name, path, extra = t[0], os.path.expanduser(t[1]), t[2:]
        out.append((name, pathlib.Path(path), extra))
    return out


def harness(rec):
    """The record's own switches: (env, notes)."""
    env, notes = {}, []
    cmd = f"zstd -dc {rec / 'run.log.zst'} | grep -a -E '^\\[rand\\] seed |^\\[cb\\] W ' | head -4"
    if not (rec / "run.log.zst").exists():
        cmd = f"grep -a -E '^\\[rand\\] seed |^\\[cb\\] W ' {rec / 'run.log'} | head -4"
    lines = subprocess.run(cmd, shell=True, capture_output=True, text=True).stdout.splitlines()
    seeds = [l.split()[2] for l in lines if l.startswith("[rand] seed ")]
    if seeds:
        env["SOCOM_SEED"] = seeds[0]
        notes.append(f"seed {seeds[0]}")
    if any(l.startswith("[cb] W ") for l in lines):
        env["CB_PLAYER_WEAK"] = "1"
        notes.append("weak player (the port's harness)")
    return env, notes


def run(name, rec, extra, binary, outdir):
    env, notes = harness(rec)
    env.update(dict(x.split("=", 1) for x in extra if "=" in x))
    if "SOCOM_SEED" not in env:
        # a record without PLAT_RAND_TRACE=1: no seed (the viewer would seed from the wall clock) and no draws for
        # --pad-rec to feed the player's PickVariant (it refuses at frame 0) -- refuse, never default
        return name, None, "refused: the record has no [rand] lines (made without PLAT_RAND_TRACE=1): no seed, and --pad-rec cannot feed the player's PickVariant draws", notes
    full = dict(os.environ)
    if "SOCOM_ISO" not in full:
        # the disc beside the checkout or any directory above it (a lane worktree sits deeper: lanes/<lane>/rust)
        iso = next((d / "SCUS-97275 (1.02).iso" for d in ROOT.parents if (d / "SCUS-97275 (1.02).iso").exists()), None)
        if iso is None:
            return name, None, "no disc: set SOCOM_ISO (none named SCUS-97275 (1.02).iso above the checkout)", notes
        full["SOCOM_ISO"] = str(iso)
    full.update(env)
    js = outdir / f"{name}.json"
    log = outdir / f"{name}.log"
    js.unlink(missing_ok=True)
    mem = os.environ.get("RECSUITE_MEM", "8G")
    argv = ["systemd-run", "--user", "--scope", "-q", "-p", f"MemoryMax={mem}",
            str(binary), "--mission", "m51", "--play", "--bench", "1000000", "--pad-rec", str(rec), "--diverge-out", str(js)]
    t0 = time.time()
    with open(log, "w") as f:
        rc = subprocess.run(argv, env=full, stdout=f, stderr=subprocess.STDOUT).returncode
    secs = time.time() - t0
    if not js.exists():
        tail = log.read_text(errors="replace").splitlines()[-5:]
        return name, None, f"no result (exit {rc}, {secs:.0f} s): " + " | ".join(tail), notes
    return name, json.loads(js.read_text()), f"{secs:.0f} s", notes


def frame(x):
    return None if x is None else x["frame"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("-j", type=int, default=1)
    ap.add_argument("--only")
    ap.add_argument("--update", action="store_true")
    ap.add_argument("--bin", default=str(ROOT / "target/release/viewer"))
    ap.add_argument("--out", default=os.path.expanduser("~/.cache/socom-recsuite/last"))
    a = ap.parse_args()
    outdir = pathlib.Path(a.out)
    outdir.mkdir(parents=True, exist_ok=True)
    todo = [e for e in entries() if not a.only or e[0] in a.only.split(",")]
    missing = [e for e in todo if not e[1].is_dir()]
    for n, p, _ in missing:
        print(f"{n}: the record {p} is not here (records are per box: ~/.cache)")
    todo = [e for e in todo if e[1].is_dir()]
    print(f"{len(todo)} records, -j {a.j}, {a.bin}; logs and JSON in {outdir}", flush=True)
    results = {}
    with cf.ThreadPoolExecutor(a.j) as ex:
        futs = [ex.submit(run, n, p, x, a.bin, outdir) for n, p, x in todo]
        for f in cf.as_completed(futs):
            n, r, said, notes = f.result()
            results[n] = (r, said, notes)
            print(f"  done {n} ({said})", flush=True)
    base = json.loads(BASE.read_text()) if BASE.exists() else {}
    bad = bool(missing)
    print()
    print(f"{'record':<14} {'frames':>6} {'held%':>6} {'world':>6} {'player':>6}  {'rows':>4}  base held%/w/p     first row (world)")
    new = dict(base)
    for n, _, _ in todo:
        r, said, notes = results[n]
        if r is None:
            print(f"{n:<14} FAILED {said}")
            bad = True
            continue
        if r["seal_frames"] == 0:
            # made without SIM=2: no SEAL compared -- never counted as held
            print(f"{n:<14} {r['frames']:>6}    n/a  NOT COMPARED: no [sim] S lines in the record (re-record it with SIM=2)")
            bad = True
            continue
        w, p = frame(r["first"]), frame(r["player_first"])
        b = base.get(n, {})
        bw, bp = b.get("world"), b.get("player")
        held = round(100.0 * r["seal_frames_held"] / max(1, r["seal_frames"]), 2)
        bh = b.get("held")
        mark = ""

        inf = lambda x: 1 << 30 if x is None else x  # None: held to the record's end
        if n in base and (inf(w) < inf(bw) or inf(p) < inf(bp) or (bh is not None and held < bh)):
            mark, bad = "  REGRESSED", True
        elif n in base and (inf(w) > inf(bw) or inf(p) > inf(bp) or (bh is not None and held > bh)):
            mark = "  better"
        elif n not in base:
            mark = "  (new)"
        first = r["first"]
        what = "held" if first is None else f"{first['what']}"
        fmt = lambda x: "held" if x is None else str(x)
        print(f"{n:<14} {r['frames']:>6} {held:>6} {fmt(w):>6} {fmt(p):>6}  {len(r['entities']):>4}  {fmt(bh):>5}/{fmt(bw)}/{fmt(bp):<6} {what}{mark}")
        new[n] = {"frames": r["frames"], "held": held, "world": w, "player": p, "rows": len(r["entities"])}
    print()
    print("held%: the SEAL-frames held (each SEAL to its first difference) -- the progress measure; a drop is a regression;")
    print("world: the first frame anything parts (every SEAL, menu state, hits); player: the player's own first frame;")
    print("rows: SEALs/comparisons that part at all. Per-record detail: the .log's [diverge] lines, the .json's entities.")
    if a.update:
        BASE.write_text(json.dumps(new, indent=1, sort_keys=True) + "\n")
        print(f"baseline written: {BASE}")
    sys.exit(1 if bad and not a.update else 0)


if __name__ == "__main__":
    main()
