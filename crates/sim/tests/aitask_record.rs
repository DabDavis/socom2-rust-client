//! Lanes ai3/ai4: the AI's ZAnim task commands ([`sim::aitask`]) held to the mission record. ai4's rec25a
//! (socom-port lane ai4: rec24a's run -- `PLAT_AI_TRACE=1 PLAT_SIM_TRACE=1 PLAT_RAND_TRACE=2 PLAT_RAND_STATE=1
//! PAD=test/mstart_region.pad tools/mstart_record.sh` -- with the `[fe] S` line and INSTATE's `[fe] R`); the test
//! reads its slice (AITASK_REC, default ~/.cache/socom-ai4/rec25a-ai.log: `slice.py` beside it keeps the `[sim] F`
//! lines, the ai set's `[fe] C` lines with their `[fe] S` and `[fe] R`, the controllers' `[ai] <id> p|t|P|S|o|Q`
//! heads, the `[ms] Aa` activations, the first census, and each draw made inside an ai set handler with the
//! stream's state before it: `[rand] task <fn> state <hex> <value>`).
//!
//! Each command's tick is run on its block as the record had it BEFORE the tick: the last `[fe] R`'s words of
//! the same command (anim, sequence, offset), else -- a block's first tick -- its words after with a TASK_ENT
//! found put back to by-name (type 1). A command's Begin runs when the last tick of its block was done (or it
//! has none). Compared: done (`[fe] C`), the dT left and the block's words after (`[fe] R`), every draw (ours from
//! the stream's state against the record's value), the SEAL the task binds (ours: the activation's `[ms] Aa` node
//! N3 named in the census, id = place + 2; the record's: `[fe] S`'s id), the controller's m_3f4/m_3f5 after the
//! tick (`[fe] S`'s `a`) where this side ran them unrefused, and SETMODE's sleep on the SEAL's next `p` line.
//! Inputs taken from the record (the AI's own state, not the commands'), counted per command as `fed`: the state
//! stack (`[ai] P`), the sleep bits (`p`), the look mode, top blend, path state, byte 0x5BC, alive, aware and
//! health (`[fe] S`'s `b`, or for the path its `a`), an entity a TASK_ENT names (its id the record's after-tick
//! word: the entity list is not in the slice), the top test (false).
//! Negative controls (each must part; a vacuous one is said): the SEAL mapping shifted by one, the draws from the
//! state one step on, and each of `aitask::Neg`'s.

use sim::aitask::{self, Ctl, Ent, Host, Neg};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Default)]
struct SView {
    st: i32,
    held: i32,
    look: i32,
    top: i32,
    m4: i32,
    m5: i32,
    b5bc: i32,
    alive: i32,
    aware: i32,
    hp: f32,
}

struct SLine {
    id: i32,
    param: i32,
    b: SView,
    a: SView,
}

fn parse_s(l: &str) -> Option<SLine> {
    let t: Vec<&str> = l.split(' ').collect();
    let id = t.get(2)?.parse().ok()?;
    let param = t.get(3)?.parse().ok()?;
    let view = |k: usize| -> Option<SView> {
        let i = |j: usize| t.get(k + j).and_then(|x| x.parse::<i32>().ok());
        Some(SView {
            st: i(0)?,
            held: i(1)?,
            look: i(2)?,
            top: i(3)?,
            m4: i(4)?,
            m5: i(5)?,
            b5bc: i(6)?,
            alive: i(7)?,
            aware: i(8)?,
            hp: hexf(t.get(k + 9)?)?,
        })
    };
    let bi = t.iter().position(|x| *x == "b")?;
    let ai = t.iter().rposition(|x| *x == "a")?;
    Some(SLine { id, param, b: view(bi + 1)?, a: view(ai + 1)? })
}

struct RecHost {
    seal: Option<usize>,
    /// the record's bound SEAL (S's id) and its views
    s: Option<SLine>,
    ent: Option<u32>,
    ctls: BTreeMap<usize, Ctl>,
    anim: String,
    draws: VecDeque<(String, u64, i32)>,
    draw_skip: bool,
    draws_ours: usize,
    draw_bad: Vec<String>,
    fed: usize,
    group_neg: bool,
    groups_asked: usize,
    /// lane aistate3: the census by name (id = place + 2)
    names: BTreeMap<String, usize>,
    /// the census by name asked only by ai::STATE here (SOUND's entity is left unfound, as before: its SEAL's alive is not
    /// in the record)
    names_on: bool,
}

impl RecHost {
    fn view(&self, s: usize, after: bool) -> Option<SView> {
        self.s.as_ref().filter(|x| x.id >= 0 && x.id as usize == s).map(|x| if after { x.a } else { x.b })
    }
}

impl Host for RecHost {
    fn arg_seal(&mut self, index: i32) -> Option<usize> {
        if index == 0 { self.seal } else { None }
    }
    fn anim_name(&self, _i: u16) -> Option<Vec<u8>> {
        Some(b"?".to_vec())
    }
    fn anim(&self) -> String {
        self.anim.clone()
    }
    fn entity_by_name(&self, name: &[u8]) -> Option<Ent> {
        // a TASK_ENT's: the record's id after the tick; else (lane aistate3: ai::STATE's follow master) the census by name
        self.ent
            .or_else(|| self.names.get(std::str::from_utf8(name).ok()?).map(|&i| i as u32).filter(|_| self.names_on))
            .map(|id| Ent { id, seal: Some(id as usize), bit13: false })
    }
    fn entity_by_id(&self, id: u32) -> Option<Ent> {
        (id != u32::MAX).then_some(Ent { id, seal: Some(id as usize), bit13: false })
    }
    fn seal_count(&self) -> usize {
        39
    }
    fn seal_team(&self, _s: usize) -> u32 {
        0
    }
    fn ctl(&mut self, s: usize) -> Option<&mut Ctl> {
        // the player (id 2) has no AI
        if s == 2 { None } else { Some(self.ctls.entry(s).or_default()) }
    }
    fn on_top(&mut self, _s: usize) -> Option<bool> {
        Some(false)
    }
    fn rand(&mut self) -> i32 {
        let Some((f, st, v)) = self.draws.pop_front() else {
            self.draw_bad.push("a draw of ours the record does not have".into());
            return 0;
        };
        let mut g = sim::ai::Lcg(st);
        if self.draw_skip {
            g.rand();
        }
        let ours = g.rand();
        if ours != v {
            self.draw_bad.push(format!("{f}'s draw: ours {ours}, the record's {v}"));
        } else {
            self.draws_ours += 1;
        }
        ours
    }
    fn path_free(&mut self, s: usize) -> Option<bool> {
        let a = self.view(s, true)?;
        self.fed += 1;
        Some(!((a.held == 1 && a.st == 4) || (1..=3).contains(&a.st)))
    }
    fn ai_5bc(&mut self, s: usize) -> Option<i8> {
        let b = self.view(s, false)?;
        self.fed += 1;
        Some(b.b5bc as i8)
    }
    fn top_anim(&mut self, s: usize) -> Option<i32> {
        let b = self.view(s, false)?;
        self.fed += 1;
        Some(b.top)
    }
    fn health(&mut self, s: usize) -> Option<f32> {
        let b = self.view(s, false)?;
        self.fed += 1;
        Some(b.hp)
    }
    fn aware(&mut self, s: usize) -> Option<i32> {
        let b = self.view(s, false)?;
        self.fed += 1;
        Some(b.aware)
    }
    fn alive(&mut self, s: usize) -> Option<bool> {
        let b = self.view(s, false)?;
        self.fed += 1;
        Some(b.alive == 1)
    }
    fn in_group(&mut self, s: usize) -> Option<bool> {
        // lane ai5: computed (the controller's m_group: the constructor's 0, only a GROUP sets it); the control
        // puts every AI in a group
        if self.group_neg {
            return Some(true);
        }
        let g = self.ctl(s)?.group;
        self.groups_asked += 1;
        g
    }
    fn paint(&mut self, _loc: u32, _value: u16, _flags: u32, _mode: u8) -> Result<(), String> {
        Ok(())
    }
}

fn hexw(s: &str) -> Option<u32> {
    u32::from_str_radix(s, 16).ok()
}
fn hexf(s: &str) -> Option<f32> {
    // %a
    let neg = s.starts_with('-');
    let s = s.trim_start_matches('-').strip_prefix("0x")?;
    let (mant, exp) = s.split_once('p')?;
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let mut v = u64::from_str_radix(int, 16).ok()? as f64;
    let mut scale = 1.0 / 16.0;
    for c in frac.chars() {
        v += c.to_digit(16)? as f64 * scale;
        scale /= 16.0;
    }
    let v = v * 2f64.powi(exp.parse().ok()?);
    Some((if neg { -v } else { v }) as f32)
}

/// A command's TASK_ENT offset (the blocks' layouts, seal_tasks.cpp)
fn ent_off(ty: u16) -> Option<usize> {
    match ty {
        aitask::SIGNAL | aitask::INSTATE | aitask::STATE => Some(0xC),
        aitask::PARAM | aitask::SETANIMSET => Some(0x10),
        aitask::ANIMATE => Some(0x24),
        aitask::LOOKAT => Some(0x28),
        _ => None,
    }
}

#[derive(Default)]
struct Out {
    /// per command: same, ticks, fed inputs, refused
    stats: BTreeMap<String, [usize; 4]>,
    bad: Vec<String>,
    map: [usize; 3],
    mode: [usize; 2],
    draws: usize,
    sleeps: usize,
    refusals: BTreeMap<String, usize>,
    /// lane ai5: InGroup asked (computed) and GROUP commands seen
    in_group: usize,
    groups: usize,
    /// lane aistate3: func_005605A0's speed (m_speed after SETANIMSET) against the SEAL's next `p` line: same, not
    speed: [usize; 2],
    /// lane aistate3: ai::STATE's push / pop against the record's P line made by it (the stack after, m_c, m_10): same, not;
    /// and the follow's master against the record's entity
    state: [usize; 2],
}

struct Opts {
    neg: Neg,
    shift: usize,
    draw_skip: bool,
    group_neg: bool,
}

/// The disc's constants func_005605A0 reads: data_0066AD00 (FindAnimKind over m51's anim sets) and data_00650020.
fn kinds() -> Option<(Option<[i32; 7]>, Option<f32>)> {
    let disc = oracle::disc()?;
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb"))?;
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game))?;
    let mut d2 = oracle::disc()?;
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).ok()?;
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec()))?;
    let motion = gamez::motion::Motion::load(&mut files, "m51")?;
    let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion)?;
    let c = aitask::Consts::new(&ovl.zsealetc)?.with_kinds(&sets);
    Some((c.kinds, c.speed_lo))
}

fn run(lines: &[&str], o: &Opts, k: (Option<[i32; 7]>, Option<f32>)) -> Out {
    let mut out = Out::default();
    let c = aitask::Consts { glance: 0.0, cqb: None, look: None, neg: o.neg, script_waits: None, courage: None, flee: None, under: None, difficulty_table: None, difficulty: 1, kinds: k.0, speed_lo: k.1, cell: 0.1 };
    // lane aistate3: m_speed ours after a SETANIMSET, held to the SEAL's next p line
    let mut speed_due: BTreeMap<usize, (f32, String)> = BTreeMap::new();
    // lane aistate3: per SEAL, its stack before the P lines printed since the last C line, and the last P's after
    let mut p_before: BTreeMap<usize, sim::stack::Stack> = BTreeMap::new();
    let mut p_after: BTreeMap<usize, (sim::stack::Stack, Option<[u32; 3]>)> = BTreeMap::new();
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    let mut anim_seal: BTreeMap<String, String> = BTreeMap::new();
    let mut stacks: BTreeMap<usize, sim::stack::Stack> = BTreeMap::new();
    let mut bits: BTreeMap<usize, u32> = BTreeMap::new();
    let mut ctls: BTreeMap<usize, Ctl> = BTreeMap::new();
    let mut last_r: BTreeMap<(String, String, String), Vec<u32>> = BTreeMap::new();
    let mut last_done: BTreeMap<(String, String, String), bool> = BTreeMap::new();
    let mut pending_sleep: Vec<(usize, usize)> = vec![];
    let mut draws: VecDeque<(String, u64, i32)> = VecDeque::new();
    let mut frame = 0usize;
    if let Some(l) = lines.iter().find(|l| l.starts_with("[ms] Ce ")) {
        let t: Vec<&str> = l.split(' ').collect();
        let n: usize = t[4].parse().unwrap();
        for e in 0..n {
            ids.insert(t[5 + 14 * e].to_string(), e + 2);
        }
    }
    let mut k = 0;
    while k < lines.len() {
        let l = lines[k];
        k += 1;
        let t: Vec<&str> = l.split(' ').collect();
        if let Some(r) = l.strip_prefix("[sim] F ") {
            frame = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        if let Some(r) = l.strip_prefix("[rand] task ") {
            let t: Vec<&str> = r.split(' ').collect();
            draws.push_back((t[0].to_string(), u64::from_str_radix(t[2], 16).unwrap(), t[3].parse().unwrap()));
            continue;
        }
        if l.starts_with("[ms] Aa ") {
            if let Some(p) = t.iter().position(|x| *x == "N3") {
                anim_seal.insert(t[3].to_string(), t[p + 2].to_string());
            }
            continue;
        }
        if l.starts_with("[ai] ") && t.len() > 3 {
            let Ok(id) = t[1].parse::<usize>() else { continue };
            match t[2] {
                "P" => {
                    if let Some(p) = sim::stack::parse_p(&t[3..]) {
                        let mut s = sim::stack::Stack { kinds: p.stack.clone(), ..Default::default() };
                        s.update(false);
                        // lane aistate3: the stack before this command's P lines (a P line prints before its C line)
                        let before = stacks.get(&id).cloned().unwrap_or_default();
                        p_before.entry(id).or_insert(before);
                        p_after.insert(id, (s.clone(), p.words));
                        stacks.insert(id, s);
                    }
                }
                "p" => {
                    if let Some((ours, at)) = speed_due.remove(&id) {
                        let rec = t.iter().position(|x| *x == "stn").and_then(|i| hexf(t[i - 1]));
                        if rec.is_some_and(|r| r.to_bits() == ours.to_bits()) {
                            out.speed[0] += 1;
                        } else {
                            out.speed[1] += 1;
                            out.bad.push(format!("{at}: SEAL {id}'s m_speed ours {ours}, the next p line's {rec:?}"));
                        }
                    }
                    let b = t.iter().position(|x| *x == "bits").and_then(|i| hexw(t[i + 1])).unwrap();
                    bits.insert(id, b);
                    pending_sleep.retain(|&(sid, f)| {
                        if sid != id || f >= frame {
                            return true;
                        }
                        out.sleeps += 1;
                        if b & 0x100 == 0 {
                            out.bad.push(format!("frame {frame}: SEAL {id} not asleep after SETMODE (bits {b:x})"));
                        }
                        false
                    });
                }
                _ => {}
            }
            continue;
        }
        if !l.starts_with("[fe] C ") {
            continue;
        }
        let (anim, seq, pc, ty, done) = (t[2], t[3], t[4], u16::from_str_radix(t[5], 16).unwrap(), t[7] == "1");
        let sl = lines.get(k).and_then(|x| x.starts_with("[fe] S ").then(|| parse_s(x)).flatten());
        if sl.is_some() {
            k += 1;
        }
        let r = lines.get(k).and_then(|x| x.strip_prefix("[fe] R "));
        if r.is_some() {
            k += 1;
        }
        if ty == aitask::GROUP {
            // lane ai5: a GROUP's Begin this side does not run -- every AI's InGroup unknown from here (none in rec25a)
            out.groups += 1;
            for c in ctls.values_mut() {
                c.group = None;
            }
        }
        if !aitask::runs(ty) {
            draws.clear();
            continue;
        }
        let name = aitask::name(ty).unwrap();
        let key = (anim.to_string(), seq.to_string(), pc.to_string());
        let seal = anim_seal.get(anim).and_then(|n| ids.get(n)).map(|&s| s + o.shift);
        let st = out.stats.entry(name.to_string()).or_default();
        st[1] += 1;
        // the SEAL mapping against the record's
        if let Some(s) = &sl
            && s.param == 0
        {
            if seal.map_or(-1, |x| x as i32) == s.id {
                out.map[0] += 1;
            } else {
                out.map[1] += 1;
                if out.map[1] <= 3 {
                    out.bad.push(format!("frame {frame}: {l}: the task's SEAL ours {seal:?}, the record's {}", s.id));
                }
            }
        } else {
            out.map[2] += 1;
        }
        let Some(r) = r else {
            out.bad.push(format!("frame {frame}: {l} has no R line"));
            continue;
        };
        let (a, b) = r.split_once(" | ").unwrap();
        let w: Vec<&str> = a.split(' ').collect();
        let (dt_in, dt_out) = (hexf(w[0]).unwrap(), hexf(w[1]).unwrap());
        let after: Vec<u32> = b.split(' ').filter_map(hexw).collect();
        let mut before = match last_r.get(&key) {
            Some(v) => v.clone(),
            None => {
                let mut v = after.clone();
                if let Some(e) = ent_off(ty)
                    && v.len() > e / 4
                    && v[e / 4] & 0xFFFF == 2
                {
                    v[e / 4] = (v[e / 4] & !0xFFFF) | 1;
                }
                v
            }
        };
        let mut host = RecHost {
            seal,
            s: sl,
            ent: None,
            ctls: std::mem::take(&mut ctls),
            anim: anim.to_string(),
            draws: std::mem::take(&mut draws),
            draw_skip: o.draw_skip,
            draws_ours: 0,
            draw_bad: vec![],
            fed: 0,
            group_neg: o.group_neg,
            groups_asked: 0,
            names: ids.clone(),
            names_on: ty == aitask::STATE,
        };
        if let Some(e) = ent_off(ty)
            && after.len() > e / 4 + 1
            && after[e / 4] & 0xFFFF == 2
        {
            host.ent = Some(after[e / 4 + 1]);
            if before[e / 4] & 0xFFFF == 1 {
                host.fed += 1;
            }
        }
        // the controllers' inputs from the record: the stack, the sleep bits, the look mode and the mode words
        let mut script_fed = 0;
        for s in seal.into_iter().chain(host.ent.map(|e| e as usize)) {
            // ai::STATE's SEAL: its stack before the push its own P line printed
            let stack = if ty == aitask::STATE { p_before.get(&s).or(stacks.get(&s)).cloned().unwrap_or_default() } else { stacks.get(&s).cloned().unwrap_or_default() };
            let script_top = stack.is(sim::stack::SCRIPT);
            let bv = host.view(s, false);
            let b = bits.get(&s).copied();
            let ctl = host.ctls.entry(s).or_default();
            ctl.stack = Some(stack);
            // lane aistate3: a script on top fed its words as ActivateEx left them (no anim index here, m_bit3 clear: no
            // route taken before the STATE)
            if script_top && ctl.script.is_none() {
                let keep = ctl.stack.take();
                ctl.push_script(None);
                ctl.stack = keep;
                script_fed += 1;
            }
            ctl.refused = None;
            ctl.effects.clear();
            if let Some(b) = b {
                ctl.asleep = b & 0x100 != 0;
                ctl.snoozing = b & 0x200 != 0;
            }
            if let Some(v) = bv
                && v.m4 >= 0
            {
                ctl.look_mode = Some(v.look as u8);
                ctl.mode = v.m4 as u8;
                ctl.mode_prev = v.m5 as u8;
            } else {
                ctl.look_mode = None;
            }
        }
        host.fed += script_fed;
        let mut bytes: Vec<u8> = before.iter().flat_map(|x| x.to_le_bytes()).collect();
        let first = last_done.get(&key).copied().unwrap_or(true);
        let mut refused = None;
        if first && let Err(e) = aitask::begin(ty, &mut bytes, &c, &mut host) {
            refused = Some(format!("Begin: {e}"));
        }
        let mut dt = dt_in;
        let got = aitask::tick(ty, &mut bytes, &mut dt, &c, &mut host);
        if got.as_ref().is_ok_and(|&d| d) {
            let _ = aitask::end(ty, &mut bytes, &c, &mut host);
        }
        st[2] += host.fed;
        out.in_group += host.groups_asked;
        out.draws += host.draws_ours;
        for d in host.draw_bad.drain(..) {
            out.bad.push(format!("frame {frame}: {l}: {d}"));
        }
        if !host.draws.is_empty() {
            out.bad.push(format!("frame {frame}: {l}: {} draws of the record's not ours ({:?})", host.draws.len(), host.draws.front()));
        }
        // the controller's mode words after, where ours ran unrefused
        if let Some(s) = seal
            && let Some(av) = host.view(s, true)
            && let Some(ctl) = host.ctls.get(&s)
            && av.m4 >= 0
        {
            if let Some(why) = &ctl.refused {
                *out.refusals.entry(format!("{name}: {why}")).or_default() += 1;
            } else if (ctl.mode as i32, ctl.mode_prev as i32) == (av.m4, av.m5) {
                out.mode[0] += 1;
            } else {
                out.mode[1] += 1;
                out.bad.push(format!("frame {frame}: {l}: SEAL {s}'s mode ours {} {}, the record's {} {}", ctl.mode, ctl.mode_prev, av.m4, av.m5));
            }
        }
        ctls = host.ctls;
        if ty == aitask::STATE
            && let Some(s) = host.ent.map(|e| e as usize).or(seal)
            && let Some(ctl) = ctls.get(&s)
            && ctl.refused.is_none()
        {
            let ours = ctl.stack.clone().unwrap_or_default();
            let rec = p_after.get(&s).cloned();
            let master_ok = match ctl.effects.iter().rev().find_map(|e| if let aitask::Effect::FollowMaster { master, .. } = e { Some(*master) } else { None }) {
                // the record's name at 0x2C: the census's id of it
                Some(m) => before.get(11..).map(|w| w.iter().flat_map(|x| x.to_le_bytes()).take_while(|&b| b != 0).collect::<Vec<u8>>()).and_then(|n| ids.get(std::str::from_utf8(&n).ok()?).copied()) == Some(m),
                None => true,
            };
            if rec.as_ref().is_some_and(|(r, w)| r.kinds == ours.kinds && w.is_none_or(|w| w[0] == ours.c && w[1] == ours.m10)) && master_ok {
                out.state[0] += 1;
            } else {
                out.state[1] += 1;
                out.bad.push(format!("frame {frame}: {l}: SEAL {s}'s stack ours {:?} {:x} {:x} (master ok {master_ok}), the record's P {rec:?}", ours.kinds, ours.c, ours.m10));
            }
        }
        p_before.clear();
        p_after.clear();
        if ty == aitask::SETANIMSET {
            for (&s, ctl) in &ctls {
                if ctl.effects.iter().any(|e| matches!(e, aitask::Effect::WeaponKind(_))) {
                    speed_due.insert(s, (ctl.speed, format!("frame {frame}: {l}")));
                }
            }
        }
        let ours: Vec<u32> = bytes.chunks(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).collect();
        match (got, refused) {
            (Err(e), _) | (_, Some(e)) => {
                st[3] += 1;
                *out.refusals.entry(format!("{name} (the walk): {e}")).or_default() += 1;
            }
            (Ok(d), None) => {
                if d == done && dt.to_bits() == dt_out.to_bits() && ours == after {
                    st[0] += 1;
                } else {
                    out.bad.push(format!("frame {frame}: {l}: ours done {d} dT {dt} words {ours:08x?}; the record's dT {dt_out} words {after:08x?}"));
                }
            }
        }
        // lane aistate3: a COMM 27 (the unit's wake: CTComm's SetSleeping(false) over the team's SEALs -- the team not fed
        // here) wakes the SEALs a SETMODE slept: their next p line is awake, so a sleep pending is not checked past it
        if ty == aitask::COMM && after.get(3) == Some(&27) {
            pending_sleep.clear();
        }
        if ty == aitask::SETMODE
            && let Some(s) = seal
            && ctls.get(&s).is_some_and(|c| c.asleep)
            && !bits.get(&s).is_some_and(|b| b & 0x100 != 0)
        {
            pending_sleep.push((s, frame));
        }
        last_done.insert(key.clone(), done);
        before.clear();
        last_r.insert(key, after);
    }
    out
}

#[test]
fn aitask_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = std::env::var("AITASK_REC").unwrap_or(format!("{home}/.cache/socom-ai4/rec25a-ai.log"));
    let Ok(log) = gamez::runlog::read(&path) else {
        println!("SKIP: {path}");
        return;
    };
    let log = String::from_utf8_lossy(&log);
    let lines: Vec<&str> = log.lines().collect();
    let k = kinds().expect("the disc's anim kinds and speed floor (oracle::disc)");
    println!("data_0066AD00 (the kinds' anim kinds) {:?}, data_00650020 {:?}", k.0, k.1);
    let o = run(&lines, &Opts { neg: Neg::default(), shift: 0, draw_skip: false, group_neg: false }, k);
    for (n, s) in &o.stats {
        println!("ai::{n}: {}/{} ticks as the record (inputs fed {}, refused {})", s[0], s[1], s[2], s[3]);
    }
    println!("the task's SEAL: {} as the record's [fe] S, {} not, {} with no S line or another argument", o.map[0], o.map[1], o.map[2]);
    println!("the controller's m_3f4/m_3f5 after: {} as the record's, {} not", o.mode[0], o.mode[1]);
    println!("draws ours from the stream: {}; SETMODE's sleep seen on {} next p lines", o.draws, o.sleeps);
    println!("func_005605A0's m_speed after SETANIMSET: {} as the SEAL's next p line, {} not", o.speed[0], o.speed[1]);
    println!("ai::STATE's push / pop: {} as the record's P line, {} not", o.state[0], o.state[1]);
    println!("InGroup computed {}x (the controller's m_group; GROUP commands in the record: {})", o.in_group, o.groups);
    for (r, n) in &o.refusals {
        println!("refused {n}x: {r}");
    }
    for b in o.bad.iter().take(20) {
        println!("{b}");
    }
    let ok = o.bad.is_empty();
    // the negative controls
    let negs: Vec<(&str, Opts)> = vec![
        ("the SEAL mapping shifted by one", Opts { neg: Neg::default(), shift: 1, draw_skip: false, group_neg: false }),
        ("the draws from the state one step on", Opts { neg: Neg::default(), shift: 0, draw_skip: true, group_neg: false }),
        ("SETMODE's sleep left out", Opts { neg: Neg { setmode_no_sleep: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("DEBUG/COMM/SIGNAL's dT kept", Opts { neg: Neg { dt_kept: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("a TASK_ENT not written back", Opts { neg: Neg { ent_no_write: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("HOLD's timer not run down", Opts { neg: Neg { hold_no_rundown: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("INSTATE's whole-stack flag ignored", Opts { neg: Neg { instate_top_only: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("ANIMATE's blocking ignored", Opts { neg: Neg { animate_no_block: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("GOTO's route test ignored", Opts { neg: Neg { goto_path_ignored: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("LOOKAT's look mode ignored", Opts { neg: Neg { lookat_mode_ignored: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("every AI in a group (InGroup true)", Opts { neg: Neg::default(), shift: 0, draw_skip: false, group_neg: true }),
        ("STANCE's timer not run down", Opts { neg: Neg { stance_no_rundown: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("COMM 27/28's unit command left out", Opts { neg: Neg { comm_unit_skipped: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("SETANIMSET's func_005605A0 not run", Opts { neg: Neg { weapon_kind_unrun: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
        ("ai::STATE not run", Opts { neg: Neg { state_unrun: true, ..Default::default() }, shift: 0, draw_skip: false, group_neg: false }),
    ];
    let mut neg_held = vec![];
    for (n, opts) in &negs {
        let x = run(&lines, opts, k);
        let first = x.bad.first().cloned().unwrap_or_default();
        // ai::STATE's control refuses the controller: its pushes are then not compared -- it parts by the count held
        if *n == "ai::STATE not run" {
            println!("control ({n}): pushes held {} (ours {})", x.state[0], o.state[0]);
            if x.state[0] >= o.state[0] {
                neg_held.push(*n);
            }
            continue;
        }
        println!("control ({n}): {} differ{}", x.bad.len(), if x.bad.is_empty() { " -- VACUOUS on this record".to_string() } else { format!("; first {}", &first[..first.len().min(160)]) });
        if x.bad.is_empty() {
            neg_held.push(*n);
        }
    }
    assert!(ok, "{} ticks differ", o.bad.len());
    // the mapping and the draws must part; the rest are said
    assert!(!neg_held.contains(&"the SEAL mapping shifted by one"), "the SEAL mapping's control held");
    assert!(!neg_held.contains(&"the draws from the state one step on"), "the draws' control held");
    assert!(!neg_held.contains(&"every AI in a group (InGroup true)"), "InGroup's control held");
    assert!(!neg_held.contains(&"SETANIMSET's func_005605A0 not run"), "func_005605A0's control held");
    assert!(o.speed[0] > 0 && o.speed[1] == 0, "func_005605A0's speed");
    assert!(!neg_held.contains(&"ai::STATE not run"), "ai::STATE's control held");
    assert!(o.state[0] > 0, "ai::STATE's pushes");
}
