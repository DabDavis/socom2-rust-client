//! (lane n48) The AIs' voices as far as they reach the game's ONE random stream: CCharacterType::PlayAt's queue arm
//! (char_type.cpp: `func_003428F0(snd, id, pos, 3.0, 1.0)`, CSndVocalQueue::Add on the global `data_0048DEE0`) and
//! CSnd::PostTick (zsnd_csnd.cpp 1210: the scheduler's sound_post_tick, 11.0 -- after the jukebox's tick, before the
//! camera's), whose queue Tick plays an entry through CSndGroup's PickSound (zsnd.h: `rand() * 4.656613e-10`, the
//! weight walk, the winner's weight times the decay, NormalizeWeights).
//!
//! The sound system is `snd::game::Game` itself, on the port's SILENT stand-in server (`snd::game::StandIn`,
//! socom-port's `platform/sif.c` with PLAT_SND off) -- what the records ran: its instances, their callbacks held by the
//! cache, the vocal queue and the headset's queue (whose `IsQueued` gates the vocal queue), the groups loaded where
//! CMission::Open loads them (`Game::setup_sound_groups`). Each census SEAL's sounds are its character type's
//! `m_arrSoundNames` as AcquireSoundHandles looks them up (after the groups): `m_mode` 2 on each, SetDialogMode for
//! the downs, damage and deaths, MALE_DAMAGE / DEATH_SOUNDS where a type names none.
//!
//! What the records show (lane n48): the queue's entries play in Add's order -- cb-die-1's 1443 adds the terrorist's
//! SURPRISED (70, 3D), the Navy squad's ENEMY_AWARE (63, flat: SetTarget's once, func_005EAF20) and ENEMY_SIGHTED
//! (62, 3D); on a port with the listener fixed (rec7) each picks in turn, two ticks apart -- the 3D instance gone at
//! the next tick on the silent server, the headset's member a tick after its queue -- and on the suite's older records
//! only the 63 plays ([`Vocal::old_listener`]). A voice's real length (its VAG) never shows in a record: nothing
//! sounds on the silent server.
//!
//! Not fed here, and so refused or said: the pain path's direct plays (damage and death: CSealPainWait's m_painWait,
//! PlayAt's other arm -- its PickSound inside the AI's tick), the other sounds the game sends the same system (the
//! jukebox's music streams, footfalls, the SEALs' CTSound radio calls, the weapons) -- their instances and the
//! headset entries they hold are not in this Game.

use std::sync::Mutex;

/// A PlayAiSound that PLAYED (past the gap -- data_0066AE80 is InitAi's memset 0, no writer -- and the chance, the SEAL
/// alive): PlayAt's call in the game's order. `pos` the call's m_posW (None: a Navy SEAL's, played from no point).
#[derive(Clone, Debug)]
pub struct Add {
    pub census: usize,
    /// the sound (CHARACTER_SOUND)
    pub kind: usize,
    pub pos: Option<[f32; 3]>,
    /// (a squad's voice, func_005EAF20) the SEALs in the walk's order: the first whose type names the sound plays it
    /// (PlayAt's answer stops the walk) -- `census` unused then
    pub first: Vec<usize>,
}

static ADDS: Mutex<Vec<Add>> = Mutex::new(Vec::new());

/// `CCharacterType::PlayAt(kind, id, pos)` from a PlayAiSound that played -- taken by the next [`Vocal::tick`].
pub fn play_at(census: usize, kind: usize, pos: Option<[f32; 3]>) {
    if std::env::var_os("N65V").is_some() { eprintln!("[n65v] {} play_at census {census} kind {kind} pos {pos:?}\n{}", crate::particles::DT_FRAME.load(std::sync::atomic::Ordering::Relaxed), std::backtrace::Backtrace::force_capture().to_string().lines().filter(|l| l.contains(": ")).take(8).collect::<Vec<_>>().join("\n")); }
    ADDS.lock().unwrap().push(Add { census, kind, pos, first: vec![] });
}

/// `func_005EAF20(unit, kind, false, 1.0)` (seal_unit.cpp, the squad's voice): `seals` the squad's live AI SEALs and
/// then its sub-squads', in the walk's order, each played from no point (all Navy: the caller refuses otherwise) --
/// PlayAiSound's answer is PlayAt's (`GetSound(kind)` non-null), so the first whose type names the sound plays it.
pub fn play_squad(seals: Vec<usize>, kind: usize) {
    ADDS.lock().unwrap().push(Add { census: usize::MAX, kind, pos: None, first: seals });
}

/// (lane n50) CSealCtrlAi::PlayAiSound's gap: `data_0066AD20[sound]` the clock (theMission+0xE0) the sound last went out
/// from ANY AI -- one table for all, zeroed by AcquireDatabaseHandles' memset at the mission's start -- and the gaps
/// `data_0066AE80[sound]` that function writes after its own memset (seal_ai.cpp: 5 0.15, 59 1.25, 60 and 61 1.5, 64 3,
/// 66 3, 71 3.5, 72 2.5, 74 5, 75 3; every other 0). `clock - last < gap` refuses; past it the caller's chance and the
/// SEAL's life decide, and a sound that goes out (played or not) stamps `last`: call [`ai_sound_gap`] first and
/// [`ai_sound_stamp`] when the rest passed. cb-shoot-5: Road1's 59 at 1577 refused, SEAL 7's at 1530 47 frames earlier
/// (1.18 s); bravo1's 66 at 1582 refused, its 1576 one 6 frames before. Control N50_NO_GAP=1 (delete at merge).
pub fn ai_sound_gap(kind: usize, clock: f32) -> bool {
    if std::env::var_os("N50_NO_GAP").is_some() {
        return true;
    }
    let gap = match kind {
        5 => 0.15f32,
        59 => 1.25,
        60 | 61 => 1.5,
        64 | 66 | 75 => 3.0,
        71 => 3.5,
        72 => 2.5,
        74 => 5.0,
        _ => 0.0,
    };
    let last = AI_SOUND_LAST.lock().unwrap().get(&kind).copied().unwrap_or(0.0);
    !(clock - last < gap)
}

pub fn ai_sound_stamp(kind: usize, clock: f32) {
    AI_SOUND_LAST.lock().unwrap().insert(kind, clock);
}

static AI_SOUND_LAST: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<usize, f32>>> = std::sync::LazyLock::new(Default::default);

/// The calls since the last tick (a run without the model drops them).
pub fn take() -> Vec<Add> {
    std::mem::take(&mut *ADDS.lock().unwrap())
}

/// CHARACTER_SOUND numbers AcquireSoundHandles sets to dialogue: TEAMMATE_DOWN, PLAYER_DOWN, DAMAGE, DEATH, DEATH_QUIET.
const DIALOG_KINDS: [usize; 5] = [57, 58, 59, 60, 61];

pub struct Vocal {
    pub sounds: ui::sound::Sounds,
    /// each census SEAL's `m_sounds` (CHRSND_MAX long; empty: its type not read)
    pub types: Vec<Vec<Option<usize>>>,
    pub refused: Option<String>,
    /// the PickSound draws made, in order
    pub picks: Vec<u32>,
    /// `PORT_OLD_LISTENER=1`: the record was made by a port before socom-port 652e46a (decomp-patches 0029, 2026-12-01),
    /// whose CSnd::PostTick read the camera node from its vtable pointer -- every row one down, row 0 the pointer's words
    /// (near zero: the inverse's scale 0, every distance NaN, every 3D sound's volume 0). In such a record no 3D entry
    /// of the queue ever plays (CanPlay drops it) and only the flat ones pick: cb-die-1's 1443 is the Navy SEAL's
    /// ENEMY_AWARE alone (its 70 and 62 dropped), where the fixed port's rec7 picks at 1443, 1445 and 1447. A
    /// description of the RECORD (recsuite.list tags each one made before the fix), not of the game.
    pub old_listener: bool,
    /// (lane n50) each census SEAL's CSealPainWait `m_painWait` (CZSealBody 0x424: the constructor's 0, PreTick's
    /// `-= dT` floored at 0 -- [`Vocal::pre_tick`] --, 3.0 when PlayAt's pain arm plays)
    pub pain_wait: Vec<f32>,
}

impl Vocal {
    /// The sound system as the mission's start leaves it on the silent server (msound's attach: CSnd::Init, the tuners,
    /// the menus' banks, CMission::Open's sounds and groups, the mission's reverbs), then AcquireSoundHandles over each
    /// census SEAL's type (`types`: its names, None where the type was not read).
    pub fn open(files: &mut gamez::files::Files, db: &str, mission: Option<&gamez::rdr::Value>, types: &[Option<Vec<Option<Vec<u8>>>>]) -> Vocal {
        let mut sounds = ui::sound::Sounds::new(Box::new(snd::game::StandIn::default()), files);
        sounds.boot();
        sounds.game.menus_ticked();
        sounds.mission_start(db);
        sounds.mission_begin(mission);
        let old_listener = std::env::var("PORT_OLD_LISTENER").is_ok_and(|v| v == "1");
        let mut v = Vocal { sounds, types: vec![], refused: None, picks: vec![], old_listener, pain_wait: vec![] };
        for t in types {
            let s = match t {
                Some(names) => v.acquire(names),
                None => vec![],
            };
            v.types.push(s);
        }
        v
    }

    /// AcquireSoundHandles for one type: each name by GetSoundByName, `m_mode` 2 on what it finds and SetDialogMode for
    /// the dialogue kinds; MALE_DAMAGE and DEATH_SOUNDS where the type has no damage or death sound.
    fn acquire(&mut self, names: &[Option<Vec<u8>>]) -> Vec<Option<usize>> {
        let g = &mut self.sounds.game;
        let mut s: Vec<Option<usize>> = names.iter().map(|n| n.as_deref().and_then(|n| g.by_name(n))).collect();
        for (k, x) in s.iter().enumerate() {
            if let Some(i) = *x {
                g.sounds[i].mode = 2;
                if DIALOG_KINDS.contains(&k) {
                    g.set_dialog_mode(i);
                }
            }
        }
        for (k, n) in [(59, b"MALE_DAMAGE".as_slice()), (60, b"DEATH_SOUNDS".as_slice())] {
            if s[k].is_none() {
                s[k] = g.by_name(n);
                if let Some(i) = s[k] {
                    g.set_dialog_mode(i);
                }
            }
        }
        s
    }

    /// (lane n50) CZSealBody::PreTick's first lines on every SEAL: `m_424 -= dT`, floored at 0 (seal.cpp's PreTick; the
    /// bodies tick before the rounds land, so the caller runs this ahead of the frame's hits).
    pub fn pre_tick(&mut self, dt: f32) {
        for w in self.pain_wait.iter_mut() {
            *w -= dt;
            if *w < 0.0 {
                *w = 0.0;
            }
        }
    }

    /// (lane n50) `CSndInstance::Remove(m_id, true, true, all)`: OnSetHealth's (`all` false) and OnDeath's (true) before
    /// their cry.
    pub fn remove(&mut self, census: usize, all: bool) {
        self.sounds.game.remove(census as u32 + 2, true, true, all);
    }

    /// (lane n50) CZSealBody::OnDeath's `func_003428A0(m_id)` (seal.cpp 6094, after CEntity::OnDeath ran the controller's):
    /// `Headset::Remove(id, true, true)` -- the SEAL's queued mode-1/2 headset entries dropped, its stream stopped if it is
    /// one -- then `CSndVocalQueue::Remove(id)`: the queue stopped (its instance, `m_sound`) when the entry playing is the
    /// SEAL's, and every entry of the SEAL's dropped. Every SEAL's death, the player's too (0x547B1C is the one call).
    pub fn body_death(&mut self, census: usize) {
        if self.refused.is_some() {
            return;
        }
        let id = census as u32 + 2;
        self.sounds.game.headset_remove(id, true, true);
        self.sounds.game.vocal_remove(id as i32);
    }

    /// (lane n50) Whether PlayAt(kind)'s pain arm would draw for this SEAL now (a landing's pain cry, drawn inside the
    /// body's tick): its sound a CSndGroup and its m_painWait 0. None: its character type not read.
    pub fn pain_draws(&self, census: usize, kind: usize) -> Option<bool> {
        let s = self.types.get(census).filter(|s| !s.is_empty())?;
        let Some(snd) = s.get(kind).copied().flatten() else { return Some(false) };
        let wait = self.pain_wait.get(census).copied().unwrap_or(0.0);
        Some(wait == 0.0 && self.sounds.game.sounds[snd].group.is_some())
    }

    /// (lane n50) A PlayAiSound of a pain kind that played (the gap 0, the chance 1 or more: OnSetHealth's 59, OnDeath's
    /// 60/61) -- `CCharacterType::PlayAt`'s damage and death arm, played at once (not queued): `GetSound(kind)` null,
    /// nothing; else only while the SEAL's `m_painWait` is 0, which it sets to 3.0 -- at `pos` (PlaySound3D) or, a Navy
    /// SEAL's, from no point (PlaySound(true, 0, id)), TerminateOnFinish on the instance. A group's PickSound draws on a
    /// copy of the game's stream (`state`), each draw then taken from the stream itself (`draw`) and checked. Ok(the
    /// draws taken).
    pub fn pain(&mut self, census: usize, kind: usize, pos: Option<[f32; 3]>, state: u64, draw: &mut dyn FnMut() -> u32) -> Result<usize, String> {
        let Some(s) = self.types.get(census) else {
            return Err(format!("PlayAt({kind}): census {census} not in the model"));
        };
        if s.is_empty() {
            return Err(format!("PlayAt({kind}): census {census}'s character type not read"));
        }
        let Some(snd) = s.get(kind).copied().flatten() else { return Ok(0) };
        if self.pain_wait.len() < self.types.len() {
            self.pain_wait.resize(self.types.len(), 0.0);
        }
        if self.pain_wait[census] != 0.0 {
            return Ok(0);
        }
        self.pain_wait[census] = 3.0;
        let id = census as u32 + 2;
        let g = &mut self.sounds.game;
        g.lcg = Some(state);
        g.picks.clear();
        let inst = match pos {
            Some(p) => g.play_3d(snd, p, 1.0, 0, None, id),
            None => g.play_as(snd, true, 1.0, -1, 0, None, id),
        };
        if let Some(i) = inst {
            g.terminate_on_finish(i);
        }
        g.lcg = None;
        let picks = std::mem::take(&mut g.picks);
        for &v in &picks {
            let d = draw();
            if d != v {
                return Err(format!("PlayAt({kind})'s PickSound: the stream handed back {d}, the pick drew {v}"));
            }
            self.picks.push(v);
        }
        Ok(picks.len())
    }

    /// The frame's CSnd::PostTick on the silent server: the PlayAt calls since the last queued (CSndVocalQueue::Add,
    /// the SEAL's m_id the census place + 2), then PostTick whole -- `listener` the camera node's matrix it reads (the
    /// world camera's last tick). PickSound draws on a copy of the game's stream (`state`); each draw is then taken from
    /// the stream itself (`draw`) and checked to be the same value.
    /// (lane n50) The player's offline OnDeath: `Headset::Interrupt` (seal.cpp 6134).
    pub fn headset_interrupt(&mut self) {
        if self.refused.is_none() {
            self.sounds.game.headset_interrupt();
        }
    }

    pub fn tick(&mut self, dt: f32, listener: Option<[f32; 16]>, state: u64, draw: &mut dyn FnMut() -> u32) {
        let adds = take();
        if self.refused.is_some() {
            return;
        }
        for mut a in adds {
            if !a.first.is_empty() {
                let mut who = None;
                for &c in &a.first {
                    let s = self.types.get(c).filter(|s| !s.is_empty());
                    let Some(s) = s else {
                        self.refused = Some(format!("the squad's voice: census {c}'s character type not read"));
                        return;
                    };
                    if s.get(a.kind).copied().flatten().is_some() {
                        who = Some(c);
                        break;
                    }
                }
                let Some(c) = who else { continue };
                a.census = c;
            }
            let Some(s) = self.types.get(a.census) else {
                self.refused = Some(format!("PlayAt: census {} not in the model", a.census));
                return;
            };
            if s.is_empty() {
                self.refused = Some(format!("PlayAt: census {}'s character type not read", a.census));
                return;
            }
            let kind = a.kind;
            // PlayAt: GetSound(kind) null -- nothing
            if s.get(kind).copied().flatten().is_none() {
                continue;
            }
            if matches!(kind, 59..=61) {
                self.refused = Some(format!("PlayAt({kind}): the pain path's direct play (m_painWait) not written"));
                return;
            }
            let snd = s[kind].unwrap();
            self.sounds.game.vocal_add(snd, a.census as u32 + 2, a.pos, 3.0, 1.0);
        }
        let g = &mut self.sounds.game;
        g.lcg = Some(state);
        g.picks.clear();
        let w = snd::game::World {
            listener: listener.map(|m| {
                let l: [[f32; 4]; 4] = std::array::from_fn(|r| std::array::from_fn(|k| m[r * 4 + k]));
                if self.old_listener { [[0.0; 4], l[0], l[1], l[2]] } else { l }
            }),
            room: -1,
            inside: false,
            elevation: (127.0, -127.0),
        };
        g.post_tick_world(dt, &w, &mut |_| {});
        g.lcg = None;
        for v in std::mem::take(&mut g.picks) {
            let d = draw();
            if d != v {
                self.refused = Some(format!("PickSound: the stream handed back {d}, the pick drew {v}"));
                return;
            }
            self.picks.push(v);
        }
    }
}
