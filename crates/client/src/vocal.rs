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
    /// the sound; several when the site does not know which (taken only when none of them names a sound)
    pub kinds: Vec<usize>,
    pub pos: Option<[f32; 3]>,
    /// what the site did not compute, for several kinds
    pub why: &'static str,
    /// (a squad's voice, func_005EAF20) the SEALs in the walk's order: the first whose type names the sound plays it
    /// (PlayAt's answer stops the walk) -- `census` unused then
    pub first: Vec<usize>,
}

static ADDS: Mutex<Vec<Add>> = Mutex::new(Vec::new());

/// `CCharacterType::PlayAt(kind, id, pos)` from a PlayAiSound that played -- taken by the next [`Vocal::tick`].
pub fn play_at(census: usize, kind: usize, pos: Option<[f32; 3]>) {
    ADDS.lock().unwrap().push(Add { census, kinds: vec![kind], pos, why: "", first: vec![] });
}

/// `func_005EAF20(unit, kind, false, 1.0)` (seal_unit.cpp, the squad's voice): `seals` the squad's live AI SEALs and
/// then its sub-squads', in the walk's order, each played from no point (all Navy: the caller refuses otherwise) --
/// PlayAiSound's answer is PlayAt's (`GetSound(kind)` non-null), so the first whose type names the sound plays it.
pub fn play_squad(seals: Vec<usize>, kind: usize) {
    ADDS.lock().unwrap().push(Add { census: usize::MAX, kinds: vec![kind], pos: None, why: "", first: seals });
}

/// [`play_at`] with one of `kinds`, the site not knowing which (`why`): nothing when none names a sound in the SEAL's
/// type, else refused.
pub fn play_one_of(census: usize, kinds: Vec<usize>, pos: Option<[f32; 3]>, why: &'static str) {
    ADDS.lock().unwrap().push(Add { census, kinds, pos, why, first: vec![] });
}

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
        let mut v = Vocal { sounds, types: vec![], refused: None, picks: vec![], old_listener };
        for t in types {
            let s = match t {
                Some(names) => v.acquire(names),
                None => vec![],
            };
            v.types.push(s);
        }
        // N48 TEMP: the kinds the records' first adds name
        for (c, s) in v.types.iter().enumerate() {
            for k in [62usize, 63, 70] {
                if let Some(Some(i)) = s.get(k) {
                    let x = &v.sounds.game.sounds[*i];
                    eprintln!("[vocal] census {c} kind {k}: {} group {:?} hs {} hq {} vq {} streamed {} mode {}", String::from_utf8_lossy(x.name.as_deref().unwrap_or(b"?")), x.group.as_ref().map(|g| g.members.iter().map(|&m| (String::from_utf8_lossy(v.sounds.game.sounds[m].name.as_deref().unwrap_or(b"?")).into_owned(), v.sounds.game.sounds[m].hs)).collect::<Vec<_>>()), x.hs, x.hq, x.vq, x.streamed, x.mode);
                }
            }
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

    /// The frame's CSnd::PostTick on the silent server: the PlayAt calls since the last queued (CSndVocalQueue::Add,
    /// the SEAL's m_id the census place + 2), then PostTick whole -- `listener` the camera node's matrix it reads (the
    /// world camera's last tick). PickSound draws on a copy of the game's stream (`state`); each draw is then taken from
    /// the stream itself (`draw`) and checked to be the same value.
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
                    if s.get(a.kinds[0]).copied().flatten().is_some() {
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
            let named: Vec<usize> = a.kinds.iter().copied().filter(|&k| s.get(k).copied().flatten().is_some()).collect();
            if named.is_empty() {
                continue;
            }
            if a.kinds.len() > 1 {
                self.refused = Some(format!("PlayAt: census {}'s sound one of {:?} ({} named) -- {}", a.census, a.kinds, named.len(), a.why));
                return;
            }
            let kind = a.kinds[0];
            if matches!(kind, 59..=61) {
                self.refused = Some(format!("PlayAt({kind}): the pain path's direct play (m_painWait) not written"));
                return;
            }
            let snd = s[kind].unwrap();
            // N48 TEMP: each queued call
            eprintln!("[vocal] add census {} kind {kind} pos {:?}", a.census, a.pos);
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
        let before = (g.vocal.inst, g.vocal.sound, g.vocal.queue.len(), g.headset.queue.len(), g.headset.sound, g.headset.state);
        g.post_tick_world(dt, &w, &mut |_| {});
        // N48 TEMP: the queue's and the headset's changes
        let after = (g.vocal.inst, g.vocal.sound, g.vocal.queue.len(), g.headset.queue.len(), g.headset.sound, g.headset.state);
        if before != after {
            let nm = |x: Option<usize>| x.map(|i| String::from_utf8_lossy(g.sounds[i].name.as_deref().unwrap_or(b"?")).into_owned());
            eprintln!("[vocal] tick: inst {:?} sound {:?} queue {} | headset queue {} sound {:?} state {} -> inst {:?} sound {:?} queue {} | headset queue {} sound {:?} state {}", before.0, nm(before.1), before.2, before.3, nm(before.4), before.5, after.0, nm(after.1), after.2, after.3, nm(after.4), after.5);
        }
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
