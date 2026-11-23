//! A body's blends (lane S4), written from the decomp's `zbody/body.cpp` (and zbody.h's
//! ACTIVE_ANIM, CZBodyAnimBlend, CBody::PushBlend / PopBlend) -- the data the blend machine
//! (`crate::machine`) drives and Tick_0 steps: the stack of blends, each a list of anims (eight at
//! most) with their weights, rates and fractions. Every float is the game's single-precision
//! arithmetic in the decomp's order.
//!
//! Nothing here is a SEAL's own: the AI's bodies (lane S5) take the same stack.
//!
//! Not modelled: the body's parts (SaveParts, SmoothAnims: the pose's, `gamez::motion`), the anims'
//! archive callbacks (CallbackTick's ZAnims: flag 1 is kept, its ZAnims are not started), the pools'
//! exhaustion (the stack holds what the game's would).

use gamez::motion::{Common, Motion};

/// A script: its archive (1 the common, 2 the map's) and its index in motion.rdr's animations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptRef {
    pub arch: u8,
    pub rdr: u16,
}

impl ScriptRef {
    /// The script's common, through its archive's `m_byRdr`.
    pub fn get<'m>(&self, m: &'m Motion) -> Option<&'m Common> {
        let a = match self.arch {
            1 => &m.common,
            2 => m.map.as_ref()?,
            // (lane S18: a record's overlay names its script by motion.rdr index alone -- the
            // archive Register marked it in last, the map's over the common's)
            0 => {
                let i = self.rdr as usize;
                return match m.map.as_ref().and_then(|a| a.by_rdr.get(i).copied().flatten().map(|k| &a.commons[k])) {
                    Some(c) => Some(c),
                    None => m.common.commons.get((*m.common.by_rdr.get(i)?)?),
                };
            }
            _ => return None,
        };
        a.commons.get((*a.by_rdr.get(self.rdr as usize)?)?)
    }
}

/// `ACTIVE_ANIM`: an anim playing in a blend.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveAnim {
    pub script: Option<ScriptRef>,
    pub wt: f32,
    pub dfrac: f32,
    /// The overlays hung on it (Tick_0's item anims): their scripts and weights.
    pub overlays: Vec<(Option<ScriptRef>, f32)>,
    pub tfrac: f32,
    pub script_wt: f32,
    pub ffrac: f32,
    pub frame: i16,
    pub id: i16,
    pub playback: f32,
    pub bit0: bool,
    pub bit1: bool,
}

impl ActiveAnim {
    /// `CActiveAnimPool::GetActiveAnim(anim, id)`: cleared, the script and id set, both bits.
    pub fn new(script: ScriptRef, id: i16) -> ActiveAnim {
        ActiveAnim {
            script: Some(script),
            wt: 0.0,
            dfrac: 0.0,
            overlays: Vec::new(),
            tfrac: 0.0,
            script_wt: 1.0,
            ffrac: 0.0,
            frame: 0,
            id,
            playback: 1.0,
            bit0: true,
            bit1: true,
        }
    }

    /// `SetPlayback(rate)`: scaled by the script's `m_14` when it loops.
    pub fn set_playback(&mut self, c: &Common, rate: f32) {
        self.playback = if c.looped { rate * c.tune.rate } else { rate };
    }

    /// `SetFrac(t)`: wrapped into 0..1, split into a frame and the fraction past it, held on the
    /// last frame when the script does not loop.
    pub fn set_frac(&mut self, c: &Common, mut t: f32) {
        while t > 1.0 {
            t -= 1.0;
        }
        while t < 0.0 {
            t += 1.0;
        }
        self.tfrac = t;
        let n = c.frames as i32;
        self.ffrac = t * n as f32;
        let f = self.ffrac.floor();
        self.frame = f as i32 as i16;
        self.ffrac -= f;
        if !c.looped && self.frame as i32 + 1 >= n {
            self.frame = (n - 1) as i16;
            self.ffrac = 0.0;
        }
    }
}

/// `ANIM_CALLBACK`: which function a blend calls at its time (the pistol's parenting and the
/// item's; the machine only sets and clears them here).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Callback {
    pub func: u32,
    pub tfrac: f32,
}

pub mod flag {
    /// The anims carry archive callbacks.
    pub const CALLBACKS: u16 = 1;
    /// The step held back once (Propagate).
    pub const HOLD: u16 = 8;
    pub const F10: u16 = 0x10;
    /// Played backwards.
    pub const REVERSE: u16 = 0x20;
    /// Loops.
    pub const LOOPED: u16 = 0x40;
}

/// `CZBodyAnimBlend`.
#[derive(Clone, Debug, PartialEq)]
pub struct Blend {
    pub dpos: [f32; 3],
    pub quit_t: f32,
    pub drot: [f32; 3],
    pub tfrac: f32,
    /// `m_20`: set for a climb's (PopBlend's func_005781C0) -- never set here.
    pub m_20: bool,
    pub flags: u16,
    pub ctrl: i8,
    pub state: i8,
    pub anim_type: i16,
    pub m_2e: i16,
    pub anims: Vec<ActiveAnim>,
    pub callback: Option<Callback>,
    /// `m_homing.m_blend` set.
    pub homing: bool,
}

/// The anims a blend's list holds (`CActiveAnimList(8)`).
pub const MAX_ANIMS: usize = 8;

impl Blend {
    /// `CBlendPool::GetNext`: a cleared blend.
    pub fn cleared() -> Blend {
        Blend {
            dpos: [0.0; 3],
            quit_t: 0.0,
            drot: [0.0; 3],
            tfrac: 0.0,
            m_20: false,
            flags: 0,
            ctrl: 0,
            state: 0,
            anim_type: -1,
            m_2e: 0,
            anims: Vec::new(),
            callback: None,
            homing: false,
        }
    }

    pub fn looped(&self) -> bool {
        self.flags & flag::LOOPED != 0
    }

    /// `Representative()`: the first anim.
    pub fn rep(&self) -> &ActiveAnim {
        &self.anims[0]
    }

    /// `Reset()`: the fraction at the start (the end when reversed), every anim placed.
    pub fn reset(&mut self, m: &Motion) -> Result<(), &'static str> {
        self.flags &= !flag::F10;
        self.ctrl = 0;
        self.quit_t = 1.0;
        self.tfrac = 0.0;
        self.dpos = [0.0; 3];
        self.drot = [0.0; 3];
        for a in &mut self.anims {
            let c = a
                .script
                .ok_or("an anim without a script")?
                .get(m)
                .ok_or("a script the archives lack")?;
            a.set_frac(c, 0.0);
            a.playback = a.playback.abs();
        }
        let c = self.anims[0]
            .script
            .ok_or("no script")?
            .get(m)
            .ok_or("a script the archives lack")?;
        if c.looped {
            self.quit_t = 1.0;
        } else {
            let n = c.frames;
            self.quit_t = if n > 1 {
                let f = n as f32;
                (f - 1.0) / f
            } else {
                1.0
            };
            let q = self.quit_t;
            if self.flags & flag::REVERSE != 0 {
                self.tfrac = q;
                self.anims[0].set_playback(c, -1.0);
                self.anims[0].set_frac(c, q);
            } else {
                self.tfrac = 0.0;
                self.anims[0].set_playback(c, 1.0);
                self.anims[0].set_frac(c, 0.0);
            }
        }
        self.homing = false;
        self.m_20 = false;
        Ok(())
    }

    /// `ReverseDir()`.
    pub fn reverse_dir(&mut self) {
        self.flags |= flag::REVERSE;
        self.anims[0].playback = -self.anims[0].playback.abs();
        if !self.looped() {
            self.tfrac = self.quit_t;
        }
    }

    /// `ThisFoot()`: the fraction in sixtieths.
    pub fn this_foot(&self) -> i32 {
        (self.tfrac * 60.0) as i32
    }

    /// `FindAnim(id)`.
    pub fn find_anim(&self, id: i16) -> Option<usize> {
        self.anims.iter().position(|a| a.id == id)
    }

    /// `Propagate(dT, set)`: the fraction run on through every anim's weighted rate, wrapped when
    /// looping, else held between zero and the end.
    pub fn propagate(&mut self, m: &Motion, mut dt: f32, set: bool) -> Result<f32, &'static str> {
        let mut df = 0.0f32;
        if self.flags & flag::HOLD != 0 {
            self.flags &= !flag::HOLD;
        } else {
            for a in &self.anims {
                let s = a.script_wt;
                if s != 1.0 {
                    dt *= s;
                }
                let c = a.script.ok_or("no script")?.get(m).ok_or("a script the archives lack")?;
                df += dt * (a.wt * a.playback) / (c.time * c.true_loop_time());
            }
        }
        let mut t = df + self.tfrac;
        if self.looped() {
            while t > 1.0 {
                t -= 1.0;
            }
            while t < 0.0 {
                t += 1.0;
            }
        } else if t > self.quit_t {
            t = self.quit_t;
        } else if t < 0.0 {
            t = 0.0;
        }
        if set {
            self.tfrac = t;
        }
        Ok(t)
    }

    /// `Synch()`: every anim and its overlays placed at the blend's fraction plus its own offset.
    pub fn synch(&mut self, m: &Motion) -> Result<(), &'static str> {
        let (tfrac, looped, quit) = (self.tfrac, self.looped(), self.quit_t);
        for a in &mut self.anims {
            let mut t = a.dfrac;
            t += tfrac;
            if looped {
                while t > 1.0 {
                    t -= 1.0;
                }
                while t < 0.0 {
                    t += 1.0;
                }
            } else if t > quit {
                t = quit;
            } else if t < 0.0 {
                t = 0.0;
            }
            let c = a.script.ok_or("no script")?.get(m).ok_or("a script the archives lack")?;
            // (its overlays placed at the same fraction: their frames are not held here -- the
            // pose, which reads them, refuses an anim's overlays)
            a.set_frac(c, t);
        }
        Ok(())
    }

    /// `IsDone(dT)`: half a step past the end, or before the start when reversed.
    pub fn is_done(&self, m: &Motion, dt: f32) -> Result<bool, &'static str> {
        let rep = self.rep();
        let c = rep.script.ok_or("no script")?.get(m).ok_or("a script the archives lack")?;
        let len = c.time * c.true_loop_time();
        let h = 0.5 * (dt * rep.playback / len);
        let t = h + self.tfrac;
        Ok(if self.flags & flag::REVERSE != 0 {
            t < 0.0
        } else {
            t > self.quit_t
        })
    }

    /// `IsTriggerTime(t, t0, t1)`: a time inside the step from t0 to t1, around the wrap when the
    /// blend loops.
    pub fn is_trigger_time(&self, t: f32, t0: f32, t1: f32) -> bool {
        if t0 == t1 {
            return false;
        }
        if self.looped() {
            let reverse = self.rep().playback < 0.0;
            if reverse {
                if t1 <= t0 {
                    return t1 <= t && t <= t0;
                }
                return t1 - self.quit_t <= t && t <= t0;
            }
            if !(t1 < t0) {
                return t0 <= t && t <= t1;
            }
            return t0 - self.quit_t <= t && t <= t1;
        }
        let reverse = self.flags & flag::REVERSE != 0;
        if reverse {
            if t1 <= t0 {
                return t1 <= t && t <= t0;
            }
        } else if !(t1 < t0) {
            return t0 <= t && t <= t1;
        }
        false
    }

    /// `Normalize()`: the weights scaled to sum to one, unless they nearly do or sum to nothing.
    pub fn normalize(&mut self) {
        let sum = self.anims.iter().fold(0.0f32, |s, a| s + a.wt);
        if !close_enough(sum, 1.0, 0.00001) && !(sum <= 0.00001) {
            renorm(&mut self.anims, 1.0 / sum);
        }
    }

    /// `SetBlendAnims(body, list)`: the anims replaced by a list's, the weights normalised, flag 1
    /// set when an anim has callbacks.
    pub fn set_blend_anims(&mut self, m: &Motion, list: Vec<ActiveAnim>) {
        self.anims = list;
        self.normalize();
        self.flags &= !flag::CALLBACKS;
        if self
            .anims
            .iter()
            .any(|a| a.script.and_then(|s| s.get(m)).is_some_and(|c| c.tune.callbacks))
        {
            self.flags |= flag::CALLBACKS;
        }
    }

    /// `GetVelocity`: the anims' root velocities, each at its rate, weighted (`func_00309280`:
    /// sum + v * wt, VU0's multiply-add, per component).
    pub fn velocity(&self, m: &Motion) -> Result<[f32; 3], &'static str> {
        let mut sum = [0.0f32; 3];
        for a in &self.anims {
            let c = a.script.ok_or("no script")?.get(m).ok_or("a script the archives lack")?;
            let root = c.root.and_then(|r| c.objects.get(r)).ok_or("a script without skel_root")?;
            let p = root
                .vel_raw(c, a.frame as i32, a.frame as i32 + 1)
                .ok_or("GetVelRaw read past the track")?;
            let mut v = [p[0] * a.playback, p[1] * a.playback, p[2] * a.playback];
            if !self.looped() && a.script_wt != 1.0 {
                let k = 1.0 / a.script_wt;
                v = v.map(|x| x * k);
            }
            for k in 0..3 {
                sum[k] = v[k] * a.wt + sum[k];
            }
        }
        Ok([sum[0], sum[1], sum[2]])
    }
}

/// `_close_enough(a, b, eps)`: |a - b| <= eps.
pub fn close_enough(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

/// `RenormAnims(list, scale)`.
pub fn renorm(list: &mut [ActiveAnim], scale: f32) {
    for a in list {
        a.wt = scale * a.wt;
    }
}

/// Where a weapon hangs (lane S18): the lower spine (slung), the right hand, the right thigh
/// (holstered).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hang {
    Spinelo,
    RHand,
    RThigh,
}

/// What the machine does to the body's parts (lane S18), in its order, for the pose to replay
/// (`crate::pose::Parts::apply`). Items: 1 the rifle (`m_rifle`), 2 the pistol (`m_pistol`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PartEv {
    /// `CBody::SaveParts()` (PushBlend, PopBlend, the quadrant's snap).
    Save,
    /// `func_005765F0`: the twenty parts' poses saved (the overlay's start and end).
    SaveOverlay,
    /// The item's part reparented (DeleteChild / AddChild: its node moves with it).
    Hang(u8, Hang),
    /// `SetBodyPart(the item's own id, the item's part or none)`.
    Slot(u8, bool),
    /// `SetBodyPart(the weapon's id, 0)`.
    NoWeapon,
    /// `SetActive(false)` on the item's part.
    Inactive(u8),
    /// (lane pplayer12) `m_root->SetActive(false)`: func_00588BC0's push of 0x3DEEF0 / 0x3DEEE8 (a hurt landing's).
    RootInactive,
    /// `SetPartAsGear(m_item_gear[item].m_part, its gear)`: the gear's offset and rotation, the
    /// node placed, its own slot cleared.
    AsGear(u8),
    /// A callback taken from a record (its function not named there).
    Unknown,
    /// Lane combat3: the death's callback (func_005A2680 -> func_005A0040): the kit dropped as pickups.
    DropKit,
    /// Lane S20: the aim and fire points looked up again (`GetFirepointNode("aimpoint")` and
    /// `("firepoint")` at the end of func_005A64C0 and func_005A60D0) with the kit's current fire
    /// class: the parts unchanged, the aim's nodes the class's.
    FindPoints(u8),
}

/// The parts' events since the pose last took them (equal to any other: not the machine's state).
#[derive(Clone, Debug, Default)]
pub struct PartLog(pub Vec<PartEv>);

impl PartialEq for PartLog {
    fn eq(&self, _: &PartLog) -> bool {
        true
    }
}

/// The body's side of the blends (`CBody`): the stack and the two interpolation times.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stack {
    pub blends: Vec<Blend>,
    pub interp1: f32,
    pub interp2: f32,
    /// `CBody::m_state` as the stack sets it (BodySetState).
    pub state: i32,
    /// SaveParts calls (the pose's: counted, not done).
    pub saved: u32,
    /// Lane S18: SaveParts and the weapons' part changes, in order, for the pose.
    pub log: PartLog,
}

impl Stack {
    /// `CBody::SaveParts()`: counted, and logged for the pose.
    pub fn note_save(&mut self) {
        self.saved += 1;
        self.log.0.push(PartEv::Save);
    }
    pub fn top(&self) -> Option<&Blend> {
        self.blends.last()
    }
    pub fn top_mut(&mut self) -> Option<&mut Blend> {
        self.blends.last_mut()
    }

    /// `CBody::PushBlend(anim, id, state)`: the top's homing reset, a blend started on the script
    /// and pushed -- its fraction carried over when both loop, else held once; the interpolations
    /// set to the script's blend-in time.
    pub fn push(&mut self, m: &Motion, script: ScriptRef, id: i16, state: i32) -> Result<(), &'static str> {
        let c = script.get(m).ok_or("a script the archives lack")?;
        let mut looped = false;
        let mut tfrac = 0.0;
        if let Some(t) = self.blends.last_mut() {
            looped = t.looped();
            tfrac = t.tfrac;
            t.homing = false;
        }
        let mut b = Blend::cleared();
        let mut a = ActiveAnim::new(script, id);
        b.anims.push(a.clone());
        b.flags = 0;
        b.anim_type = -1;
        b.reset(m)?;
        if c.looped {
            b.flags |= flag::LOOPED;
        }
        if c.tune.callbacks {
            b.flags |= flag::CALLBACKS;
        }
        b.anims[0].wt = 1.0;
        let _ = &mut a;
        b.callback = None;
        b.anim_type = id;
        b.state = state as i8;
        if looped && b.looped() {
            b.tfrac = tfrac;
        }
        if !b.looped() {
            b.flags |= flag::HOLD;
        }
        self.blends.push(b);
        if self.interp1 > 0.0 {
            self.note_save();
        }
        self.interp1 = c.tune.blend_time;
        self.interp2 = c.tune.blend_time;
        Ok(())
    }

    /// `CBody::PopBlend()`: the top popped; the new top's state set, its fraction carried over when
    /// both loop, else held once; the interpolations set to its first anim's blend-in time. False
    /// when the stack is left empty.
    pub fn pop(&mut self, m: &Motion) -> Result<bool, &'static str> {
        if self.blends.is_empty() {
            return Err("a pop of an empty stack");
        }
        if self.interp1 > 0.0 {
            self.note_save();
        }
        let b = self.blends.last().ok_or("a pop of an empty stack")?;
        let looped = b.looped();
        let tfrac = b.tfrac;
        self.blends.pop();
        let Some(top) = self.blends.last_mut() else { return Ok(false) };
        let c = top
            .anims
            .first()
            .and_then(|a| a.script)
            .ok_or("no script")?
            .get(m)
            .ok_or("a script the archives lack")?;
        self.interp1 = c.tune.blend_time;
        self.interp2 = c.tune.blend_time;
        self.state = top.state as i32;
        if looped && top.looped() {
            top.tfrac = tfrac;
        } else {
            top.flags |= flag::HOLD;
        }
        Ok(true)
    }
}
