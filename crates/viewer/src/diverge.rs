//! `--pad-rec`'s whole-frame comparison (the recording suite, `tools/recsuite.py`): every SEAL the record's
//! `[sim] S` lines list (place, velW, quat, m_state, the top blend's anim type and tfrac -- each as its bits) against
//! the viewer's after the same frame, the first frame each (entity, field) parts kept with both values. The
//! headline is the earliest of them, plus the menu state's and the hits' (`PadRec::compare`'s) first difference.
//!
//! The shared rand stream (`[rand]` lines: the draws a frame, the last value) is compared too but reported apart
//! (`rand`), never the headline: the viewer does not run the overlay's 4,096 draws a frame nor the particles in a
//! live bench (lane pplayer19), so it parts at frame 0 on every record -- the count tells a lane how far off it is.
//!
//! `--diverge-out FILE` writes the result as JSON (the suite's input); the `[diverge]` lines go to stderr always.

use std::collections::BTreeMap;

/// One SEAL after a frame, as bits (the record's `[sim] S` line, or the viewer's own).
#[derive(Clone, Debug, PartialEq)]
pub struct Seal {
    pub id: u32,
    pub pos: [u32; 3],
    pub vel: [u32; 3],
    pub quat: [u32; 4],
    pub st: i32,
    /// the top blend's anim type and tfrac bits (None: no blend; the record's `top -1`)
    pub top: Option<(i32, u32)>,
}

impl Seal {
    /// A record `[sim] S` line's words after the prefix: `ID TYPE pos X Y Z velW X Y Z quat X Y Z W st N top T TFRAC`.
    pub fn parse(t: &[&str]) -> Option<Seal> {
        let at = |w: &str| t.iter().position(|x| *x == w);
        let h = |i: usize| t.get(i).and_then(|v| sim::record::hexf(v)).map(f32::to_bits);
        let (p, v, q, s, tp) = (at("pos")?, at("velW")?, at("quat")?, at("st")?, at("top")?);
        let anim: i32 = t.get(tp + 1)?.parse().ok()?;
        Some(Seal {
            id: t.first()?.parse().ok()?,
            pos: [h(p + 1)?, h(p + 2)?, h(p + 3)?],
            vel: [h(v + 1)?, h(v + 2)?, h(v + 3)?],
            quat: [h(q + 1)?, h(q + 2)?, h(q + 3)?, h(q + 4)?],
            st: t.get(s + 1)?.parse().ok()?,
            top: (anim >= 0).then(|| Some((anim, h(tp + 2)?))).flatten(),
        })
    }

    /// The viewer's SEAL: a `sim::play::Player` under entity id `id`.
    pub fn of(id: u32, p: &sim::play::Player) -> Seal {
        Seal {
            id,
            pos: p.pos.map(f32::to_bits),
            vel: p.vel_w.map(f32::to_bits),
            quat: p.quat.0.map(f32::to_bits),
            st: p.body.stack.state as i32,
            top: p.body.stack.top().map(|t| (t.anim_type as i32, t.tfrac.to_bits())),
        }
    }
}

fn f(v: &[u32]) -> String {
    let s: Vec<String> = v.iter().map(|b| format!("{}", f32::from_bits(*b))).collect();
    format!("[{}]", s.join(", "))
}

fn top(t: Option<(i32, u32)>) -> String {
    t.map_or("none".into(), |(a, b)| format!("{a} {}", f32::from_bits(b)))
}

/// A first difference: the frame, and both sides as text.
#[derive(Clone, Debug)]
pub struct First {
    pub frame: u32,
    pub what: String,
    pub ours: String,
    pub rec: String,
}

#[derive(Default)]
pub struct Diverge {
    /// (entity id, field) -> its first frame parted
    seals: BTreeMap<(u32, &'static str), First>,
    /// the record's entities the viewer does not have (id -> the first frame)
    absent: BTreeMap<u32, u32>,
    /// the draws: the first frame the count or the last value parts
    rand: Option<First>,
    rand_parted_frames: u32,
    /// the other comparisons' first difference (the menu state, the hits)
    other: Vec<First>,
    /// frames compared
    pub frames: u32,
    /// every SEAL id the record listed (the held ones too): the SEAL-frames measure's denominator
    ids: std::collections::BTreeSet<u32>,
}

impl Diverge {
    /// Frame `k`: the record's SEALs against the viewer's (by id).
    pub fn frame(&mut self, k: u32, rec: &[Seal], ours: &[Seal]) {
        self.frames = self.frames.max(k + 1);
        for r in rec {
            self.ids.insert(r.id);
            let Some(o) = ours.iter().find(|o| o.id == r.id) else {
                self.absent.entry(r.id).or_insert(k);
                continue;
            };
            let neg = |q: [u32; 4]| q.map(|b| b ^ 0x8000_0000);
            let parts: [(&'static str, bool, String, String); 5] = [
                ("pos", o.pos != r.pos, f(&o.pos), f(&r.pos)),
                ("velW", o.vel != r.vel, f(&o.vel), f(&r.vel)),
                // q and -q are the same turn but not the same bits: said apart
                (
                    if o.quat == neg(r.quat) { "quat(-q)" } else { "quat" },
                    o.quat != r.quat,
                    f(&o.quat),
                    f(&r.quat),
                ),
                ("st", o.st != r.st, o.st.to_string(), r.st.to_string()),
                ("top", o.top != r.top, top(o.top), top(r.top)),
            ];
            for (field, parted, ours, rec) in parts {
                if parted {
                    self.seals.entry((r.id, field)).or_insert(First {
                        frame: k,
                        what: format!("SEAL {} {field}", r.id),
                        ours,
                        rec,
                    });
                }
            }
        }
    }

    /// Frame `k`'s draws: the record's count and last value against the viewer's.
    pub fn rand(&mut self, k: u32, rec: (u32, Option<i32>), ours: (u32, Option<i32>)) {
        if rec != ours {
            self.rand_parted_frames += 1;
            if self.rand.is_none() {
                let s = |(n, v): (u32, Option<i32>)| format!("{n} draws, last {v:?}");
                self.rand = Some(First {
                    frame: k,
                    what: "rand".into(),
                    ours: s(ours),
                    rec: s(rec),
                });
            }
        }
    }

    /// Another comparison's first difference (the menu state, the hits).
    pub fn other(&mut self, frame: u32, what: &str, ours: String, rec: String) {
        if !self.other.iter().any(|o| o.what == what) {
            self.other.push(First {
                frame,
                what: what.into(),
                ours,
                rec,
            });
        }
    }

    /// Every first difference but the draws', earliest first (the absent entities as `absent`).
    fn firsts(&self) -> Vec<First> {
        let mut v: Vec<First> = self.seals.values().cloned().collect();
        v.extend(self.absent.iter().map(|(id, k)| First {
            frame: *k,
            what: format!("SEAL {id} absent"),
            ours: "none".into(),
            rec: "listed".into(),
        }));
        v.extend(self.other.iter().cloned());
        v.sort_by(|a, b| a.frame.cmp(&b.frame).then(a.what.cmp(&b.what)));
        v
    }

    /// Each entity's first frame and the fields parted at it (the absent and the other comparisons as their own
    /// rows), earliest first.
    fn entities(&self) -> Vec<(u32, String, Vec<String>)> {
        let mut by: BTreeMap<String, (u32, Vec<String>)> = BTreeMap::new();
        for x in self.firsts() {
            let (who, field) = match x.what.strip_prefix("SEAL ") {
                Some(r) => {
                    let (id, f) = r.split_once(' ').unwrap_or((r, ""));
                    (format!("SEAL {id}"), f.to_string())
                }
                None => (x.what.clone(), String::new()),
            };
            let e = by.entry(who).or_insert((x.frame, vec![]));
            if x.frame == e.0 && !field.is_empty() {
                e.1.push(field);
            }
        }
        let mut v: Vec<_> = by.into_iter().map(|(w, (k, f))| (k, w, f)).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        v
    }

    /// The SEAL-frames held: each SEAL the record lists counts the frames before its first difference (all of them
    /// when it never parts) -- (held, of). Moves with every fix, where the earliest frame stays 0 while any one SEAL
    /// parts at the start.
    fn seal_frames(&self) -> (u64, u64) {
        let firsts = self.firsts();
        let held: u64 = self
            .ids
            .iter()
            .map(|id| {
                firsts
                    .iter()
                    .find(|x| x.what.starts_with(&format!("SEAL {id} ")))
                    .map_or(self.frames, |x| x.frame) as u64
            })
            .sum();
        (held, self.ids.len() as u64 * self.frames as u64)
    }

    /// The player's (entity `id`) first difference, if any.
    fn first_of(&self, id: u32) -> Option<First> {
        self.firsts().into_iter().find(|x| x.what.starts_with(&format!("SEAL {id} ")))
    }

    /// The `[diverge]` lines and, when asked, the JSON. `player`: the player's entity id.
    pub fn report(&self, name: &str, player: u32, out: Option<&std::path::Path>) {
        let firsts = self.firsts();
        match firsts.first() {
            None if self.ids.is_empty() => eprintln!(
                "[diverge] {name}: no difference in the menu state and the hits over {} frames (no SEAL compared)",
                self.frames
            ),
            None => eprintln!(
                "[diverge] {name}: HELD over {} frames (every SEAL, the menu state, the hits)",
                self.frames
            ),
            Some(h) => eprintln!(
                "[diverge] {name}: FIRST frame {} {}: ours {} rec {}",
                h.frame, h.what, h.ours, h.rec
            ),
        }
        let pf = self.first_of(player);
        if self.ids.is_empty() {
            // a record made without SIM=2 lists no SEAL: nothing was compared -- never "held"
            eprintln!("[diverge] {name}: NOT COMPARED: the record has no [sim] S lines (made without SIM=2; record it again)");
        }
        match &pf {
            None if !self.ids.contains(&player) => {
                eprintln!("[diverge] {name}: the player (SEAL {player}) NOT COMPARED: the record does not list it")
            }
            None => eprintln!("[diverge] {name}: the player (SEAL {player}) HELD over {} frames", self.frames),
            Some(h) => eprintln!(
                "[diverge] {name}: the player FIRST frame {} {}: ours {} rec {}",
                h.frame, h.what, h.ours, h.rec
            ),
        }
        let (held, of) = self.seal_frames();
        eprintln!(
            "[diverge] {name}: SEAL-frames held {held} of {of} ({:.1}%: {} SEALs x {} frames, each to its first difference)",
            100.0 * held as f64 / of.max(1) as f64,
            self.ids.len(),
            self.frames
        );
        let ents = self.entities();
        eprintln!(
            "[diverge] {name}: {} rows parted over {} frames (each row's first frame, the fields parted then):",
            ents.len(),
            self.frames
        );
        for (k, who, f) in &ents {
            eprintln!("[diverge]   {k:>5} {who} {}", f.join(" "));
        }
        if let Some(r) = &self.rand {
            eprintln!(
                "[diverge] rand (not the headline): first frame {}: ours {} rec {}; {} of {} frames parted",
                r.frame, r.ours, r.rec, self.rand_parted_frames, self.frames
            );
        }
        let Some(out) = out else { return };
        let js = |s: &str| {
            let mut o = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => o += "\\\"",
                    '\\' => o += "\\\\",
                    c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
                    c => o.push(c),
                }
            }
            o + "\""
        };
        let first = |x: &First| {
            format!(
                "{{\"frame\":{},\"what\":{},\"ours\":{},\"rec\":{}}}",
                x.frame,
                js(&x.what),
                js(&x.ours),
                js(&x.rec)
            )
        };
        let list: Vec<String> = firsts.iter().map(first).collect();
        let ents: Vec<String> = ents
            .iter()
            .map(|(k, w, f)| {
                format!(
                    "{{\"frame\":{k},\"who\":{},\"fields\":[{}]}}",
                    js(w),
                    f.iter().map(|x| js(x)).collect::<Vec<_>>().join(",")
                )
            })
            .collect();
        let s = format!(
            "{{\"name\":{},\"frames\":{},\"player\":{player},\"player_compared\":{},\"seal_frames_held\":{held},\"seal_frames\":{of},\"first\":{},\"player_first\":{},\"entities\":[{}],\"firsts\":[{}],\"rand\":{},\"rand_parted_frames\":{}}}\n",
            js(name),
            self.frames,
            self.ids.contains(&player),
            firsts.first().map_or("null".into(), first),
            pf.as_ref().map_or("null".into(), first),
            ents.join(","),
            list.join(","),
            self.rand.as_ref().map_or("null".into(), first),
            self.rand_parted_frames
        );
        std::fs::write(out, s).unwrap_or_else(|e| panic!("--diverge-out {}: {e}", out.display()));
    }
}
