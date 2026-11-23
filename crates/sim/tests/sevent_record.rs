//! Lane aibody22: CAiSEvent (`sim::sevent`) held to the EVENT push on a controller's own stack in s37-meet (AI 23,
//! frames 2895-3215: HandleEvent's corpse arm, func_00558AE0) -- frame by frame from the push to the state's own pop,
//! every call the state makes, in order, with its arguments bit for bit: the callout (PlayAiSound's B line, the
//! order's J line), each look call (`l P/T/A/M/F/S/K/X`), each EventWait draw (the `[rand]` line's value is the
//! draw), the goto's plan push (`P + 24 .. sub 1`), the interrupt's PopAll (`P * .. sub 1`) and PopAiState
//! (`P - 25 .. sub 0`).
//!
//! The separation: the AI's own event's look (EventTick, SensorPreTick's) and the state's step-1 look call the same
//! SetLookPosW(AIL_EVENT) every other frame; the state's calls are the lines between the AI's `L` line (func_00556370,
//! PreTick's alert, run before StateTick) and its `t` line (after StateTick). A call nested in another (`dp` > 0:
//! SetLookPosW's SetDefaultLookParams) and the draws before a traced call (its own `nd`) are the callee's.
//! Every state call line in the window must be ours: what is left over parts.
//!
//! Fed: the corpse (AI 6) and its killer (AI 3) -- HandleEvent's corpse event is not traced -- their `b pos` in the
//! push frame and the arm (`SEVENT_ARM`: the killer alive and dead past 5 s: "on_corpse", m_80 0.5); the target at
//! the Tick (the last `tg` group before the `t` line: TargetHeld); m_718 not traced: 0; the goto's answer (the
//! record's push) and the plan's end (`P - 24 .. sub 1` before the window: Finished); GetStance (a J line in the
//! window: standing); each frame's dT (`[sim] F`).
//!
//! Controls (SEVENT_NEG): 1 the other arm (dead 0 with the killer alive: m_80 1), 2 no separation (the whole frame's
//! lines are the state's), 3 a nominal 1/60 dT.
use sim::sevent::{SEvent, Sub};

#[derive(Debug, Clone)]
struct Ln {
    t: Vec<String>,
}

impl Ln {
    fn k(&self) -> &str {
        &self.t[0]
    }
    fn after(&self, tag: &str) -> Option<&[String]> {
        self.t.iter().position(|w| w == tag).map(|i| &self.t[i + 1..])
    }
    fn dp(&self) -> i32 {
        self.after("dp").and_then(|x| x.first()).and_then(|x| x.parse().ok()).unwrap_or(0)
    }
}

struct Fr {
    n: u32,
    dt: f32,
    /// the AI's lines before its L line; the window (L .. t, the [rand] lines in it); lines after t dropped
    pre: Vec<Ln>,
    win: Vec<Ln>,
    pos: std::collections::HashMap<u32, [f32; 3]>,
}

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or(f32::NAN)
}

fn load(log: &str, id: u32, from: u32, to: u32) -> Option<Vec<Fr>> {
    if !gamez::runlog::exists(log) {
        return None;
    }
    let r = gamez::runlog::open(log).ok()?;
    let mut v: Vec<Fr> = vec![];
    let mut inwin = false;
    let mut post = false;
    let me = format!("{id}");
    for l in std::io::BufRead::split(r, b'\n') {
        let l = l.ok()?;
        let l = String::from_utf8_lossy(&l);
        if let Some(r) = l.strip_prefix("[sim] F ") {
            let t: Vec<&str> = r.split_whitespace().collect();
            let n: u32 = t[0].parse().ok()?;
            if n > to {
                break;
            }
            inwin = false;
            post = false;
            v.push(Fr { n, dt: hexf(t[2]), pre: vec![], win: vec![], pos: Default::default() });
            continue;
        }
        let Some(f) = v.last_mut() else { continue };
        if f.n < from {
            continue;
        }
        if let Some(r) = l.strip_prefix("[rand] ") {
            if inwin {
                let mut t = vec!["rand".to_string()];
                t.extend(r.split_whitespace().map(str::to_string));
                f.win.push(Ln { t });
            }
            continue;
        }
        let Some(r) = l.strip_prefix("[ai] ") else { continue };
        let mut w = r.split_whitespace();
        let Some(who) = w.next() else { continue };
        let Some(k) = w.next() else { continue };
        if k == "b" && w.next() == Some("pos") {
            let p: Vec<f32> = w.take(3).map(hexf).collect();
            if let Ok(i) = who.parse() {
                f.pos.insert(i, [p[0], p[1], p[2]]);
            }
            continue;
        }
        if who != me || post {
            continue;
        }
        let mut t = vec![k.to_string()];
        t.extend(r.split_whitespace().skip(2).map(str::to_string));
        match k {
            "L" => {
                inwin = true;
                f.pre.push(Ln { t });
            }
            "t" => {
                inwin = false;
                post = true;
                f.win.push(Ln { t });
            }
            _ if inwin => f.win.push(Ln { t }),
            _ => f.pre.push(Ln { t }),
        }
    }
    Some(v)
}

/// The window as a queue of the state's calls.
struct H<'a> {
    q: &'a [Ln],
    i: usize,
    held: bool,
    stand: bool,
    goto_answer: bool,
    gotos: usize,
    scripts: Vec<String>,
    popped: bool,
    err: Option<String>,
}

impl H<'_> {
    /// the next line of kind `k` (op `op` for an l line), skipping the callee's: draws, nested calls, the order's
    /// O / N lines, the stack's words (Wu), the goal's H/G/X and the speed's s, and stack ops of the sub-stack
    fn want(&mut self, k: &str, op: Option<&str>) -> Result<Ln, String> {
        while self.i < self.q.len() {
            let l = &self.q[self.i];
            self.i += 1;
            if l.k() == k && op.is_none_or(|o| l.t.get(1).map(String::as_str) == Some(o)) && l.dp() == 0 {
                return Ok(l.clone());
            }
            let skip = matches!(l.k(), "rand" | "O" | "N" | "Wu" | "H" | "G" | "X" | "s" | "Q" | "Z" | "k" | "v") || l.dp() > 0;
            if !skip {
                return Err(format!("wanted {k} {op:?}, the record has {:?}", &l.t[..l.t.len().min(6)]));
            }
        }
        Err(format!("wanted {k} {op:?}, the window ended"))
    }
    fn look(&mut self, op: &str, args: &[f32]) -> Result<bool, String> {
        let l = self.want("l", Some(op))?;
        let got: Vec<f32> = l.t[3..3 + args.len()].iter().map(|x| hexf(x)).collect();
        if got.iter().zip(args).any(|(a, b)| a.to_bits() != b.to_bits()) {
            return Err(format!("l {op}: ours {args:?}, the record's {got:?}"));
        }
        Ok(l.after("r").and_then(|x| x.first()).map(String::as_str) == Some("1"))
    }
    fn look_u(&mut self, op: &str, look: &str, args: &[u32]) -> Result<(), String> {
        let l = self.want("l", Some(op))?;
        let got: Vec<u32> = l.t[3..3 + args.len()].iter().map(|x| x.parse().unwrap_or(u32::MAX)).collect();
        if l.t[2] != look || got != args {
            return Err(format!("l {op} {look}: ours {args:?}, the record's {:?}", &l.t[2..3 + args.len()]));
        }
        Ok(())
    }
}

impl sim::sevent::Host for H<'_> {
    fn navy(&self) -> bool {
        false
    }
    fn target_held(&mut self) -> Result<bool, String> {
        Ok(self.held)
    }
    fn m718(&mut self) -> Result<f32, String> {
        Ok(0.0)
    }
    fn rand(&mut self) -> i32 {
        // the state's own draw: the next line, no skipping
        match self.q.get(self.i) {
            Some(l) if l.k() == "rand" => {
                self.i += 1;
                l.t[2].parse().unwrap_or(0)
            }
            other => {
                self.err.get_or_insert(format!("EventWait's draw: the record has {:?}", other.map(|l| &l.t)));
                0
            }
        }
    }
    fn set_look_pos(&mut self, look: i32, p: [f32; 3]) -> Result<bool, String> {
        let l = self.want("l", Some("P"))?;
        if l.t[2] != look.to_string() {
            return Err(format!("SetLookPosW: look {look}, the record's {}", l.t[2]));
        }
        let got: Vec<f32> = l.t[3..6].iter().map(|x| hexf(x)).collect();
        if got.iter().zip(p).any(|(a, b)| a.to_bits() != b.to_bits()) {
            return Err(format!("SetLookPosW: ours {p:?}, the record's {got:?}"));
        }
        Ok(l.after("r").and_then(|x| x.first()).map(String::as_str) == Some("1"))
    }
    fn set_look_timer(&mut self, t: f32) -> Result<(), String> {
        self.look("T", &[t]).map(|_| ())
    }
    fn set_scan_angle(&mut self, a: f32) -> Result<(), String> {
        self.look("A", &[a]).map(|_| ())
    }
    fn modify_look_flags(&mut self, set: u32, clear: u32) -> Result<(), String> {
        self.look_u("M", "-2", &[set, clear])
    }
    fn set_look_flags(&mut self, f: u32) -> Result<(), String> {
        self.look_u("F", "-2", &[f])
    }
    fn set_scan_rate(&mut self, r: f32) -> Result<(), String> {
        self.look("S", &[r]).map(|_| ())
    }
    fn set_look_rate(&mut self, r: f32) -> Result<(), String> {
        self.look("K", &[r]).map(|_| ())
    }
    fn clear_look(&mut self, look: i32) -> Result<(), String> {
        let l = self.want("l", Some("X"))?;
        if l.t[2] != look.to_string() {
            return Err(format!("ClearLook({look}): the record's {}", l.t[2]));
        }
        Ok(())
    }
    fn stack_flags(&mut self, _: u32, _: u32) -> Result<(), String> {
        Ok(())
    }
    fn play_sound(&mut self, sound: i32, vol: f32) -> Result<(), String> {
        let l = self.want("B", None)?;
        if l.t[1] != sound.to_string() || hexf(&l.t[2]).to_bits() != vol.to_bits() {
            return Err(format!("PlayAiSound({sound}, {vol}): the record's {:?}", &l.t[1..3]));
        }
        Ok(())
    }
    fn stance(&mut self) -> Result<i32, String> {
        Ok(if self.stand { 0 } else { 1 })
    }
    fn order(&mut self, _list: usize, pri: u32, kind: i32) -> Result<(), String> {
        let l = self.want("J", None)?;
        if l.t[2] != pri.to_string() || l.t[3] != kind.to_string() {
            return Err(format!("func_00571010(.., {pri}, {kind}): the record's {:?}", &l.t[1..4]));
        }
        Ok(())
    }
    fn weapon_kind(&mut self, _: i32, _: bool) -> Result<(), String> {
        Err("func_005F6100 (flags 8) not met".into())
    }
    fn weapon_back(&mut self) -> Result<(), String> {
        Err("func_005F6190 (flags 8) not met".into())
    }
    fn location(&mut self, _: [f32; 3]) -> Result<Option<sim::aimap::Loc>, String> {
        Ok(Some(sim::aimap::Loc { map: 0, x: 0, y: 0 }))
    }
    fn here(&mut self) -> Result<sim::aimap::Loc, String> {
        Err("m_mapLocValid (a kind other than 5) not met".into())
    }
    fn goto(&mut self, _: sim::aimap::Loc, kind: i32, step: i32, tol: f32, limit: u32, n: i32) -> Result<bool, String> {
        self.gotos += 1;
        assert_eq!((kind, step, tol, limit, n), (5, 8, 1.0, 10000, 3), "the goto's plan words (flags 8 clear)");
        if self.goto_answer {
            let l = self.want("P", Some("+"))?;
            if l.t[2] != "24" || l.after("sub").and_then(|x| x.first()).map(String::as_str) != Some("1") {
                return Err(format!("the goto's push: the record's {:?}", l.t));
            }
        }
        Ok(self.goto_answer)
    }
    fn pop_sub(&mut self) -> Result<(), String> {
        let l = self.want("P", Some("*"))?;
        if l.after("sub").and_then(|x| x.first()).map(String::as_str) != Some("1") {
            return Err(format!("the interrupt's PopAll: the record's {:?}", l.t));
        }
        Ok(())
    }
    fn aware(&mut self) -> Result<u8, String> {
        Err("GetAiAware (flags 8) not met".into())
    }
    fn set_unaware(&mut self) -> Result<(), String> {
        Err("SetAiAware(UNAWARE) (flags 8) not met".into())
    }
    fn pop_self(&mut self) -> Result<(), String> {
        // the leave's own lines (its sub-stack's PopAll, ClearLook(5), the goals) up to the pop
        while self.i < self.q.len() {
            let l = self.q[self.i].clone();
            self.i += 1;
            if l.k() == "P" && l.t[1] == "-" && l.t[2] == "25" {
                self.popped = true;
                return Ok(());
            }
        }
        Err("PopAiState: no P - 25 in the window".into())
    }
    fn script(&mut self, name: &str) -> Result<(), String> {
        self.scripts.push(name.into());
        Ok(())
    }
}

fn run(log: &str, id: u32, from: u32, to: u32, neg: u32) -> Result<(usize, usize), String> {
    let Some(fr) = load(log, id, from, to) else { return Err("no record".into()) };
    let mut st: Option<SEvent> = None;
    let mut sub = Sub::None;
    let mut ticks = 0;
    let mut calls = 0;
    for f in fr.iter().filter(|f| f.n >= from) {
        let is_p = |l: &Ln, op: &str, kind: &str, s: &str| {
            l.k() == "P" && l.t[1] == op && l.t[2] == kind && l.after("sub").and_then(|x| x.first()).map(String::as_str) == Some(s)
        };
        if st.is_none() {
            if !f.pre.iter().chain(&f.win).any(|l| is_p(l, "+", "25", "0")) {
                continue;
            }
            let corpse = *f.pos.get(&6).ok_or("the corpse's b pos")?;
            let killer = *f.pos.get(&3).ok_or("the killer's b pos")?;
            let dead = if neg == 1 { 0.0 } else { 10.0 };
            st = Some(SEvent::corpse(corpse, Some((killer, true)), dead));
        }
        let s = st.as_mut().unwrap();
        // the plan's end before the state's frame: Finished
        let win: Vec<Ln> = if neg == 2 { f.pre.iter().chain(&f.win).cloned().collect() } else { f.win.clone() };
        let mut q = &win[..];
        if sub == Sub::Running
            && let Some(i) = q.iter().position(|l| is_p(l, "-", "24", "1"))
        {
            sub = Sub::Finished;
            q = &q[i + 1..];
            s.update_phase(5);
        }
        let tg = f
            .pre
            .iter()
            .chain(&f.win)
            .filter(|l| l.k() != "t")
            .filter_map(|l| l.after("tg"))
            .last()
            .map(|g| sim::target::Tg::parse(&g.iter().map(String::as_str).collect::<Vec<_>>()));
        let held = tg.flatten().is_some_and(|t| t.held());
        let mut h = H {
            q,
            i: 0,
            held,
            stand: q.iter().any(|l| l.k() == "J"),
            goto_answer: q.iter().any(|l| is_p(l, "+", "24", "1")),
            gotos: 0,
            scripts: vec![],
            popped: false,
            err: None,
        };
        let dt = if neg == 3 { 1.0 / 60.0 } else { f.dt };
        let before = sub;
        let popped = s.stack_tick(sub, dt, &mut h).map_err(|e| format!("frame {}: {e}", f.n))?;
        if let Some(e) = h.err {
            return Err(format!("frame {}: {e}", f.n));
        }
        // what is left in the window must be no call of the state's
        let rest: Vec<&Ln> = h.q[h.i..]
            .iter()
            .filter(|l| matches!(l.k(), "l" | "B" | "J") && l.dp() == 0)
            .filter(|l| !(before == Sub::Running && l.k() == "l"))
            .collect();
        if let Some(l) = rest.first() {
            return Err(format!("frame {} (step {}): the record's {:?} not ours", f.n, s.phase, &l.t[..l.t.len().min(6)]));
        }
        if before != Sub::Running {
            ticks += 1;
        }
        calls += h.i;
        if h.gotos > 0 && h.goto_answer {
            sub = Sub::Running;
        } else if sub == Sub::Finished {
            sub = Sub::None;
        }
        if h.popped {
            assert!(!popped);
            assert_eq!(h.scripts, vec!["on_corpse".to_string()], "the script told the event's name");
            assert_eq!(f.n, to, "the pop's frame");
            return Ok((ticks, calls));
        }
        if popped {
            return Err(format!("frame {}: ours popped by the stack", f.n));
        }
    }
    Err("no pop".into())
}

#[test]
fn s37_meet_ai23_event() {
    let home = std::env::var("HOME").unwrap();
    let log = format!("{home}/.cache/socom-ai/s37-meet/run.log");
    if !gamez::runlog::exists(&log) {
        eprintln!("skipped: no {log}");
        return;
    }
    let neg: u32 = std::env::var("SEVENT_NEG").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    let r = run(&log, 23, 2895, 3215, neg);
    eprintln!("[ab] sevent s37-meet AI 23 neg {neg}: {r:?}");
    if neg == 0 {
        let (ticks, calls) = r.unwrap();
        assert!(ticks > 100 && calls > 20);
    } else {
        assert!(r.is_err(), "the control must part");
    }
}
