//! (lane n48) The AIs' voices as far as they reach the game's ONE random stream: CCharacterType::PlayAt's queue arm
//! (char_type.cpp: `func_003428F0(snd, id, pos, 3.0, 1.0)`, CSndVocalQueue::Add on the global `data_0048DEE0`), the
//! queue's Tick at the end of CSnd::PostTick (zsnd_csnd.cpp 1284: the scheduler's sound_post_tick, 11.0 -- after the
//! jukebox's, before the camera's tick) and its PlayNext, whose entry's Play goes through CSndGroup::PlaySound3D's
//! PickSound (zsnd.h: `rand() * 4.656613e-10`, the cumulative weight walk, the hit's weight times the decay, the
//! weights normalised again). The groups are CSnd::SetupSoundGroups' (`func_00344910`, CMission::Open after the mission's
//! sounds: SP_COMMON, then the mission's teams by its number) from sounds.rdr's GROUPS; each census SEAL's sounds are its
//! character type's `m_arrSoundNames` looked up by AcquireSoundHandles (after the groups).
//!
//! What is NOT known here, refused by name rather than guessed: how long a played voice lasts (CSndQueue::Tick waits on
//! `m_instance->IsPlaying()`: an entry waiting behind a held instance either expires or plays depending on it), the
//! pain path's direct plays (damage and death: CSealPainWait's m_painWait), a sound carrying a LINK (`m_14`'s play).
//! Assumed and said: a played member's instance is made (AcquireSoundInstance / the stream's start succeed).

use std::collections::HashMap;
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
}

static ADDS: Mutex<Vec<Add>> = Mutex::new(Vec::new());

/// `CCharacterType::PlayAt(kind, id, pos)` from a PlayAiSound that played -- taken by the next [`Vocal::tick`].
pub fn play_at(census: usize, kind: usize, pos: Option<[f32; 3]>) {
    ADDS.lock().unwrap().push(Add { census, kinds: vec![kind], pos, why: "" });
}

/// [`play_at`] with one of `kinds`, the site not knowing which (`why`): nothing when none names a sound in the SEAL's
/// type, else refused.
pub fn play_one_of(census: usize, kinds: Vec<usize>, pos: Option<[f32; 3]>, why: &'static str) {
    ADDS.lock().unwrap().push(Add { census, kinds, pos, why });
}

/// The calls since the last tick (a run without the model drops them).
pub fn take() -> Vec<Add> {
    std::mem::take(&mut *ADDS.lock().unwrap())
}

/// A sound by GetSoundByName: one of the mission's sound list, or a group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Snd {
    Plain(usize),
    Group(usize),
}

/// A CSndGroup (zsnd.h 286): its members as LoadCSndGroup resolved them and their weights.
#[derive(Clone, Debug)]
pub struct Group {
    pub name: Vec<u8>,
    pub decay: f32,
    pub members: Vec<Snd>,
    pub weights: Vec<f32>,
}

impl Group {
    /// `NormalizeWeights`.
    fn normalize(&mut self) {
        let mut total = 0.0f32;
        for w in &self.weights {
            total += *w;
        }
        if total == 0.0 {
            let w = 1.0 / self.weights.len() as f32;
            self.weights.iter_mut().for_each(|x| *x = w);
        } else {
            let s = 1.0 / total;
            self.weights.iter_mut().for_each(|x| *x *= s);
        }
    }

    /// `PickSound`: one draw whatever the members.
    fn pick(&mut self, draw: u32) -> Option<Snd> {
        let r = draw as f32 * 4.656_613e-10f32;
        let mut sum = 0.0f32;
        for i in 0..self.members.len() {
            sum += self.weights[i];
            if sum > r {
                self.weights[i] *= self.decay;
                self.normalize();
                return Some(self.members[i]);
            }
        }
        None
    }
}

#[derive(Clone, Debug)]
struct Entry {
    census: usize,
    snd: Snd,
    pos: Option<[f32; 3]>,
    delay: f32,
}

/// CSnd's constructor's range (a group's: LoadCSndGroup reads none).
const GROUP_RANGE: (u32, u32) = (160, 430);

pub struct Vocal {
    game: snd::game::Game,
    pub groups: Vec<Group>,
    hashes: HashMap<u32, usize>,
    /// each census SEAL's `m_sounds` (CHRSND_MAX long; empty: its type not read)
    pub sounds: Vec<Vec<Option<Snd>>>,
    queue: Vec<Entry>,
    /// `m_instance` held: the sound played (its length decides the queue from here)
    pub playing: Option<String>,
    pub refused: Option<String>,
    /// the PickSound draws made: (census, the draw)
    pub picks: Vec<(usize, u32)>,
}

impl Vocal {
    /// The mission's sound list (func_00344450's, on the silent stand-in), its groups (func_00344910's) and each census
    /// SEAL's sounds (`types`: its type's names, None where the type was not read).
    pub fn open(files: &mut gamez::files::Files, db: &str, types: &[Option<Vec<Option<Vec<u8>>>>]) -> Vocal {
        let mut game = snd::game::Game::from_disc(Box::new(snd::game::StandIn::default()), files);
        game.mission_sounds(db);
        let mut v = Vocal { game, groups: vec![], hashes: HashMap::new(), sounds: vec![], queue: vec![], playing: None, refused: None, picks: vec![] };
        let lists: &[&str] = if db.as_bytes().get(1) == Some(&b'p') {
            &["MP_COMMON", "HOSTAGE"]
        } else {
            let n: i32 = db.get(1..).map(|x| x.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()).and_then(|x| x.parse().ok()).unwrap_or(0);
            match n {
                51 => &["SP_COMMON", "BRAVO_SEAL", "ALBANIAN"],
                52 | 53 => &["SP_COMMON", "BRAVO_SAS", "ALBANIAN"],
                61..=63 => &["SP_COMMON", "BRAVO_SEAL", "BRAZILIAN", "HOSTAGE"],
                71..=73 => &["SP_COMMON", "BRAVO_SEAL", "ALGERIAN", "HOSTAGE"],
                _ => {
                    v.refused = Some(format!("SetupSoundGroups for mission {db}: only 51-73's lists written"));
                    &[]
                }
            }
        };
        for l in lists {
            v.load_groups(l);
        }
        for t in types {
            let s = match t {
                Some(names) => {
                    let mut s: Vec<Option<Snd>> = names.iter().map(|n| n.as_deref().and_then(|n| v.by_name(n))).collect();
                    if s[59].is_none() {
                        s[59] = v.by_name(b"MALE_DAMAGE");
                    }
                    if s[60].is_none() {
                        s[60] = v.by_name(b"DEATH_SOUNDS");
                    }
                    s
                }
                None => vec![],
            };
            // N48 TEMP: each census SEAL's sounds as groups / plain
            if !s.is_empty() {
                let g: Vec<usize> = (0..s.len()).filter(|&k| matches!(s[k], Some(Snd::Group(_)))).collect();
                let p: Vec<usize> = (0..s.len()).filter(|&k| matches!(s[k], Some(Snd::Plain(_)))).collect();
                eprintln!("[vocal] census {}: groups {g:?} plain {p:?}", v.sounds.len());
            }
            v.sounds.push(s);
        }
        eprintln!("[vocal] {} groups", v.groups.len());
        v
    }

    /// `CSnd::GetSoundByName`: the list's binary search finds the FIRST of a hash -- a plain sound before a group of
    /// the same hash (AddNewCSnd inserts after equals).
    pub fn by_name(&self, name: &[u8]) -> Option<Snd> {
        self.game.by_name(name).map(Snd::Plain).or_else(|| self.hashes.get(&gamez::crc::crc32_string(name)).map(|&g| Snd::Group(g)))
    }

    /// `CSndGroup::LoadSoundGroups(name)`: GROUPS' list of that name, each item a group (LoadCSndGroup, AddNewCSnd).
    fn load_groups(&mut self, name: &str) {
        use gamez::rdr::{find_real, findtag};
        let Some(rdr) = self.game.sounds_file().cloned() else { return };
        let Some(groups) = findtag(&rdr, b"GROUPS").and_then(|f| f.value()) else { return };
        let Some(list) = findtag(groups, name.as_bytes()).and_then(|f| f.value()) else { return };
        for item in list.items() {
            let gname = item.item(0).and_then(|x| x.string()).unwrap_or_default().to_vec();
            let mut decay = [0.0f32];
            find_real(item, b"DYNAMIC_WEIGHTS", &mut decay);
            let mut g = Group { name: gname.clone(), decay: decay[0], members: vec![], weights: vec![] };
            if let Some(entries) = findtag(item, b"ENTRIES").and_then(|f| f.value()) {
                for e in entries.items() {
                    let mut w = [0.0f32];
                    find_real(e, b"WEIGHT", &mut w);
                    if let Some(s) = e.item(0).and_then(|x| x.string()).and_then(|n| self.by_name(n)) {
                        g.members.push(s);
                        g.weights.push(w[0]);
                    }
                }
            } else {
                self.refused.get_or_insert(format!("LoadCSndGroup {}: no ENTRIES (the game reads a null list)", String::from_utf8_lossy(&gname)));
            }
            g.normalize();
            self.groups.push(g);
            self.hashes.entry(gamez::crc::crc32_string(&gname)).or_insert(self.groups.len() - 1);
        }
    }

    fn name(&self, s: Snd) -> String {
        match s {
            Snd::Plain(i) => match self.game.sounds[i].name.as_deref() {
                Some(n) => String::from_utf8_lossy(n).into_owned(),
                // a record whose name was not kept (LoadCSnd: the hash alone)
                None => format!("sound {:08x}", self.game.sounds[i].hash),
            },
            Snd::Group(g) => String::from_utf8_lossy(&self.groups[g].name).into_owned(),
        }
    }

    fn range(&self, s: Snd) -> (u32, u32) {
        match s {
            Snd::Plain(i) => self.game.sounds[i].range,
            Snd::Group(_) => GROUP_RANGE,
        }
    }

    /// The frame's CSnd::PostTick tail: the PlayAt calls since the last (`take`) queued, then CSndQueue::Tick(dT).
    /// `listener` the camera node's matrix PostTick reads (the world camera's last tick).
    pub fn tick(&mut self, dt: f32, listener: Option<[f32; 16]>, draw: &mut dyn FnMut() -> u32) {
        let adds = take();
        if self.refused.is_some() {
            return;
        }
        for a in adds {
            // CCharacterType::PlayAt: GetSound (0 out of range), the pain path for damage and death, else the queue
            let Some(s) = self.sounds.get(a.census) else {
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
            let snd = s[kind].unwrap();
            if matches!(kind, 59..=61) {
                self.refused = Some(format!("PlayAt({kind}): the pain path's direct play (m_painWait) not written"));
                return;
            }
            // CSndVocalQueue::Add: one of 80 free entries (refused past them: GetFreeEntry's 0 drops the call)
            if self.queue.len() >= 80 {
                self.refused = Some("CSndVocalQueue::Add: the 80 entries used".into());
                return;
            }
            self.queue.push(Entry { census: a.census, snd, pos: a.pos, delay: 3.0 });
        }
        // CSndQueue::Tick
        if self.playing.is_some() {
            if !self.queue.is_empty() {
                self.refused = Some(format!(
                    "CSndQueue::Tick: {} queued behind {} -- whether its instance still plays (the voice's length) not known",
                    self.name(self.queue[0].snd),
                    self.playing.as_deref().unwrap_or("?")
                ));
                return;
            }
        } else if !self.queue.is_empty() {
            // the headset's IsQueued(m_sound): m_sound is 0 with no instance held
            if let Err(e) = self.play_next(listener, draw) {
                self.refused = Some(e);
                return;
            }
        }
        for e in &mut self.queue {
            e.delay -= dt;
            if e.delay < 0.0 {
                e.delay = 0.0;
            }
        }
    }

    /// CSndVocalQueueEntry::CanPlay: a 3D entry's CalcVolPan(pos, 1.0) volume not 0.
    fn can_play(&self, e: &Entry, listener: Option<[f32; 16]>) -> Result<bool, String> {
        let Some(pos) = e.pos else { return Ok(true) };
        let m = listener.ok_or("CanPlay: the listener (the camera node) not known")?;
        // CalcVolPan: the point into the listener's frame (Vu0MatrixInverseWithUniformScale), the distance, CalcVol's
        // attenuation over the sound's range, `(int)(vol * 1024 * att * mastervol)` (mastervol 1)
        let s2 = m[0] * m[0] + m[1] * m[1] + m[2] * m[2];
        let mut inv = [[0.0f32; 4]; 4];
        for r in 0..3 {
            for c in 0..3 {
                inv[r][c] = m[c * 4 + r] / s2;
            }
        }
        for c in 0..3 {
            inv[3][c] = -(m[12] * inv[0][c] + m[13] * inv[1][c] + m[14] * inv[2][c]);
        }
        let p: [f32; 3] = std::array::from_fn(|c| pos[0] * inv[0][c] + pos[1] * inv[1][c] + pos[2] * inv[2][c] + inv[3][c]);
        let dist = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        let (lo, hi) = self.range(e.snd);
        let (lo, hi) = (lo as f32, hi as f32);
        let att = if dist <= lo {
            1.0f32
        } else if dist <= hi {
            1.0 - (dist - lo) / (hi - lo)
        } else {
            0.0
        };
        Ok((1024.0f32 * att) as i32 != 0)
    }

    /// CSndQueue::PlayNext: the front dropped while due or unplayable, then played -- kept as the instance, else dropped
    /// and the next tried.
    fn play_next(&mut self, listener: Option<[f32; 16]>, draw: &mut dyn FnMut() -> u32) -> Result<(), String> {
        while let Some(e) = self.queue.first() {
            if e.delay <= 0.0 || !self.can_play(e, listener)? {
                self.queue.remove(0);
            } else {
                break;
            }
        }
        if self.queue.is_empty() {
            return Ok(());
        }
        let e = self.queue.remove(0);
        match self.play(e.snd, e.census, draw)? {
            Some(played) => self.playing = Some(played),
            None => return self.play_next(listener, draw),
        }
        Ok(())
    }

    /// The entry's Play (PlaySound3D / PlaySoundVol): a group picks (one draw) and plays the member; a plain sound makes
    /// its instance (assumed). The instance's sound's name, None when none was made.
    fn play(&mut self, s: Snd, census: usize, draw: &mut dyn FnMut() -> u32) -> Result<Option<String>, String> {
        match s {
            Snd::Group(g) => {
                let d = draw();
                self.picks.push((census, d));
                match self.groups[g].pick(d) {
                    Some(m) => self.play(m, census, draw),
                    None => Ok(None),
                }
            }
            Snd::Plain(i) => {
                let snd = &self.game.sounds[i];
                if snd.link.is_some() {
                    return Err(format!("PlaySound3D: {} carries a LINK (m_14's play) -- not written", self.name(s)));
                }
                let loaded = usize::try_from(snd.bank).ok().and_then(|b| self.game.banks.get(b)).is_some_and(|b| b.loaded == 1);
                if !(loaded || snd.streamed) {
                    return Ok(None);
                }
                Ok(Some(self.name(s)))
            }
        }
    }
}
