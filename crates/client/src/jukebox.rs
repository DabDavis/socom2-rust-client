//! The music's jukebox: `CSndJukebox` (gamez/zsnd/zsnd_jukebox.cpp) with its playlists' sequences
//! (`CSndSequence`, `CSndSequenceEntry`: zsnd_csndsequence.cpp, zsnd_csndsequenceentry.cpp).
//!
//! Lane M11 counted PlayRandom's draws with nothing playing (every record before decomp ef48ecbd8
//! stored the weights as 0: no pick ever happened). Lane M12 models the whole jukebox: the
//! playlists read from the mission's `sndjukeboxm.rdr` (`LoadPlaylists`/`LoadMusicLists`: four
//! intensities, each sequence weighted `1 / n`), PlayRandom's pick from its draw's value (the
//! caller hands the value: its place in the frame's stream is the census's), the weight cut to a
//! tenth and NormalizeWeights (f32, in the code's order), the sequence's Tick (pauses run down by
//! dT, sounds played), Play from a ZAnim music cue (queued behind a sequence, faded), and the
//! voices as the port's silent sound server answers them: a voice's play command returns handle 0
//! before the next tick, so `IsPlaying` answers false there -- the IsPlaying branch.

/// One step of a sequence (`CSndSequenceEntry`): a sound played to its end, or a pause.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub sound: Option<String>,
    pub pause: f32,
    /// The SNDNAME (lane M13: kept where the sound list does not hold it).
    pub name: Option<String>,
}

/// A voice (`CSndInstance`) as the jukebox holds it: its fade time (`IsFading`: above 0) and
/// whether its play command's reply has come (the handle no longer -1).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Voice {
    pub fade: f32,
    pub pending: bool,
}

impl Voice {
    /// `IsPlaying`: the handle not 0 -- -1 while the play command waits for the server, 0 after
    /// the port's silent server answers (no voice ever sounds).
    fn is_playing(&self) -> bool {
        self.pending
    }
    fn is_fading(&self) -> bool {
        self.fade > 0.0
    }
    /// `FadeOut(time)`: the fade time stored (the volume's command needs the handle: the code
    /// flushes the queue first, which answers it).
    fn fade_out(&mut self, time: f32) {
        self.fade = time;
        self.pending = false;
    }
}

/// (lane snd6) What the jukebox did to a voice, observed for the mission's sound (`snd::game`): the
/// voice by its place (`None`: the jukebox's own `m_instance`; else the playlist, the sequence and
/// the entry), stamped in the order it happened. Nothing here reads them back.
#[derive(Clone, Debug)]
pub enum JbEvent {
    /// the sound's `PlaySound(false, 0, 255)` (by name)
    Play(Option<(usize, usize, usize)>, String),
    /// `ReleaseSoundInstance` (a voice done)
    Release(Option<(usize, usize, usize)>),
    /// `Stop()` and `ReleaseSoundInstance`
    Stop(Option<(usize, usize, usize)>),
    /// `FadeOut(2.0f)`
    FadeOut(Option<(usize, usize, usize)>),
}

static JB_STAMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// (lane snd6) The observed events (stamped); equal to any other (the jukebox's state is not them).
#[derive(Clone, Debug, Default)]
pub struct Events(pub Vec<(u64, JbEvent)>);

impl PartialEq for Events {
    fn eq(&self, _: &Events) -> bool {
        true
    }
}

impl Events {
    fn push(&mut self, e: JbEvent) {
        self.0.push((JB_STAMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed), e));
    }
}

/// A sequence (`CSndSequence`): its entries, the current one (-1 before the first), done and
/// fading; each entry's timer and voice.
#[derive(Clone, Debug, PartialEq)]
pub struct Seq {
    pub name: String,
    pub entries: Vec<Entry>,
    pub current: i32,
    pub done: bool,
    pub fading: bool,
    pub timers: Vec<f32>,
    pub voices: Vec<Option<Voice>>,
    /// (lane snd6) the entries' voices' events (the entry's index: the sequence's place is the
    /// jukebox's, added when they are drained)
    pub events: Events,
}

impl Seq {
    pub fn new(name: String, entries: Vec<Entry>) -> Seq {
        let n = entries.len();
        Seq { name, entries, current: -1, done: false, fading: false, timers: vec![0.0; n], voices: vec![None; n], events: Events::default() }
    }

    /// `CSndSequenceEntry::Tick`.
    fn entry_tick(&mut self, i: usize, dt: f32) -> bool {
        if self.entries[i].sound.is_some() {
            match &self.voices[i] {
                Some(v) if v.is_playing() => false,
                _ => {
                    if self.voices[i].take().is_some() {
                        self.events.push(JbEvent::Release(Some((0, 0, i))));
                    }
                    true
                }
            }
        } else {
            self.timers[i] += dt;
            if self.timers[i] > self.entries[i].pause {
                self.timers[i] = 0.0;
                true
            } else {
                false
            }
        }
    }

    /// `CSndSequenceEntry::Play`: a sound's voice made, its play command queued.
    fn entry_play(&mut self, i: usize) {
        if let Some(n) = &self.entries[i].sound {
            self.events.push(JbEvent::Play(Some((0, 0, i)), n.clone()));
            self.voices[i] = Some(Voice { fade: 0.0, pending: true });
        }
    }

    /// `CSndSequence::Tick`: whether it is done.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.done {
            return true;
        }
        let n = self.entries.len() as i32;
        if n <= self.current {
            self.current = 0;
            self.done = true;
            return true;
        }
        let mut next = true;
        if self.current != -1 {
            next = self.entry_tick(self.current as usize, dt);
        }
        if next {
            self.current += 1;
            if self.current >= n || self.fading {
                self.done = true;
                return true;
            }
            self.entry_play(self.current as usize);
        }
        false
    }

    pub fn play(&mut self) {
        self.current = -1;
        self.done = false;
        self.fading = false;
    }

    pub fn stop(&mut self) {
        if self.current != -1 {
            // the entry's Stop: its voice stopped and released
            if self.voices[self.current as usize].take().is_some() {
                self.events.push(JbEvent::Stop(Some((0, 0, self.current as usize))));
            }
        }
        self.current = -1;
        self.done = true;
        self.fading = false;
    }

    pub fn is_fading(&self) -> bool {
        self.current != -1 && self.voices[self.current as usize].as_ref().is_some_and(|v| v.is_fading())
    }

    pub fn fade_out(&mut self) {
        if self.current != -1 {
            let i = self.current as usize;
            match &mut self.voices[i] {
                Some(v) => {
                    v.fade_out(2.0);
                    self.events.push(JbEvent::FadeOut(Some((0, 0, i))));
                }
                None => self.timers[i] = self.entries[i].pause,
            }
            self.fading = true;
        } else {
            self.stop();
        }
    }

    /// The current entry as the record prints it: whether it is a sound, its timer and pause, and
    /// whether it holds a voice.
    pub fn current_entry(&self) -> Option<(bool, f32, f32, bool)> {
        let i = usize::try_from(self.current).ok().filter(|&i| i < self.entries.len())?;
        Some((self.entries[i].sound.is_some(), self.timers[i], self.entries[i].pause, self.voices[i].is_some()))
    }
}

/// The jukebox's statics (`CSndJukebox`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Jukebox {
    pub stopped: bool,
    pub mode: i8,
    pub current: i8,
    pub queued_mode: i8,
    /// The queued sound (`m_queued`): its name, `Some("")` for a sound not named.
    pub queued: Option<String>,
    pub changed: bool,
    /// The sequence playing (`m_sequence`): its list and index.
    pub sequence: Option<(usize, usize)>,
    /// The jukebox's own voice (`m_instance`: a cue's sound).
    pub instance: Option<Voice>,
    pub playlists: [Vec<Seq>; 4],
    pub weights: [Vec<f32>; 4],
    /// (lane snd6) its own voice's events ([`Jukebox::drain_events`] adds the sequences')
    pub events: Events,
}

/// What a tick needs from outside: PlayRandom's draws' values, in order (`None`: not known here).
pub type Draw<'a> = &'a mut dyn FnMut() -> Option<i32>;

impl Jukebox {
    /// The four intensities' playlists (`LoadPlaylists`: STEALTH, FIGHT, MED_FIGHT, HEAVY_FIGHT
    /// as 0-3) and their weights (`LoadMusicLists`: `1.0f / size`).
    pub fn with_playlists(playlists: [Vec<Seq>; 4]) -> Jukebox {
        let weights = std::array::from_fn(|m| {
            let n = playlists[m].len();
            vec![1.0f32 / n as f32; n]
        });
        Jukebox { stopped: true, current: -1, queued_mode: -1, playlists, weights, ..Default::default() }
    }

    fn seq(&mut self) -> Option<&mut Seq> {
        let (l, i) = self.sequence?;
        self.playlists[l].get_mut(i)
    }

    /// `NormalizeWeights(mode)`.
    fn normalize(&mut self, m: usize) {
        let w = &mut self.weights[m];
        let mut total = 0.0f32;
        for x in w.iter() {
            total += *x;
        }
        if total == 0.0 {
            let v = 1.0f32 / w.len() as f32;
            w.iter_mut().for_each(|x| *x = v);
        } else {
            let scale = 1.0f32 / total;
            w.iter_mut().for_each(|x| *x *= scale);
        }
    }

    /// `PlayRandom(mode)`: one draw, the weights walked for the pick.
    fn play_random(&mut self, mode: i8, draws: &mut u32, draw: Draw) -> Result<(), String> {
        *draws += 1;
        let v = draw().ok_or("PlayRandom's draw: its value not known")?;
        let r = 4.656613e-10f32 * v as f32;
        let m = mode as usize;
        let mut sum = 0.0f32;
        for i in 0..self.weights[m].len() {
            sum += self.weights[m][i];
            if sum > r {
                self.weights[m][i] *= 0.1f32;
                self.normalize(m);
                if i < self.playlists[m].len() {
                    self.playlists[m][i].play();
                    self.instance = None;
                    self.sequence = Some((m, i));
                    self.current = if mode > 0 { 2 } else { 0 };
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// `FadeOut`.
    pub fn fade_out(&mut self) {
        if let Some(s) = self.seq() {
            if !s.is_fading() {
                s.fade_out();
            }
            return;
        }
        if let Some(v) = &mut self.instance
            && !v.is_fading()
        {
            v.fade_out(2.0);
            self.events.push(JbEvent::FadeOut(None));
        }
    }

    pub fn clear_queue(&mut self) {
        self.queued = None;
        self.queued_mode = -1;
    }

    /// (lane n40) `Stop()` (OVL1 0x348860, an automatched draft; _OnMissionComplete's): stopped, the sequence's Stop
    /// (its entry's voice let go, the sequence done -- `m_sequence` itself is KEPT: the next Tick after a Start finds
    /// it done and plays at random), the instance stopped and released, the queue emptied.
    pub fn stop(&mut self) {
        self.stopped = true;
        if let Some(s) = self.seq() {
            s.stop();
        }
        if self.instance.take().is_some() {
            self.events.push(JbEvent::Stop(None));
        }
        self.clear_queue();
    }

    /// (lane n40) `Start()` (CMission::Open's and OnMissionStart's): running again, the queue emptied.
    pub fn start(&mut self) {
        self.stopped = false;
        self.clear_queue();
    }

    /// `Play(mode, sound)`: `sound` the cue's sound by name (None: Play's null, PlayQueued's own).
    pub fn play(&mut self, m: i8, sound: Option<String>, draws: &mut u32, draw: Draw) -> Result<(), String> {
        if self.current < m {
            self.fade_out();
        }
        if let Some(s) = self.seq() {
            if !s.is_fading() {
                s.fade_out();
            }
            if m >= self.queued_mode {
                self.queued_mode = m;
                self.queued = sound;
            }
            return Ok(());
        }
        if let Some(v) = &mut self.instance {
            if !v.is_fading() {
                v.fade_out(2.0);
                self.events.push(JbEvent::FadeOut(None));
            }
            if m >= self.queued_mode {
                self.queued_mode = m;
                self.queued = sound;
            }
            return Ok(());
        }
        match m {
            0 => {
                if self.current < 0 {
                    self.play_random(0, draws, draw)?;
                }
            }
            1 | 3 => {
                if m == 3 || self.current <= 0 {
                    if let Some(s) = self.seq() {
                        s.stop();
                    }
                    self.sequence = None;
                    // the sound's PlaySound: a voice, its play command queued
                    let Some(name) = &sound else {
                        return Err(format!("Play({m}) of no sound"));
                    };
                    if self.instance.is_some() {
                        self.events.push(JbEvent::Release(None));
                    }
                    self.events.push(JbEvent::Play(None, name.clone()));
                    self.instance = Some(Voice { fade: 0.0, pending: true });
                    self.current = m;
                }
            }
            2 => {
                if self.current < 2 {
                    self.play_random(self.mode, draws, draw)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// `PlayQueued`.
    fn play_queued(&mut self, draws: &mut u32, draw: Draw) -> Result<(), String> {
        if self.queued_mode > 2 {
            let (m, s) = (self.queued_mode, self.queued.clone());
            self.play(m, s, draws, draw)?;
            self.clear_queue();
        } else if self.mode > 0 {
            self.play(2, None, draws, draw)?;
        } else if self.queued_mode > 0 {
            if self.queued_mode != 2 {
                self.fade_out();
                let (m, s) = (self.queued_mode, self.queued.clone());
                self.play(m, s, draws, draw)?;
                self.clear_queue();
            } else {
                self.clear_queue();
            }
        } else if self.mode == 0 {
            self.fade_out();
            self.play(0, None, draws, draw)?;
        }
        Ok(())
    }

    /// The voices' play commands answered (the sound task's flush before the jukebox's tick: the
    /// port's server replies with handle 0).
    pub fn answer_voices(&mut self) {
        if let Some(v) = &mut self.instance {
            v.pending = false;
        }
        for l in self.playlists.iter_mut() {
            for s in l.iter_mut() {
                for v in s.voices.iter_mut().flatten() {
                    v.pending = false;
                }
            }
        }
    }

    /// (lane snd6) Every event since the last drain, the sequences' with their places, in the order
    /// they happened.
    pub fn drain_events(&mut self) -> Vec<JbEvent> {
        let mut all: Vec<(u64, JbEvent)> = std::mem::take(&mut self.events.0);
        for (l, list) in self.playlists.iter_mut().enumerate() {
            for (k, s) in list.iter_mut().enumerate() {
                for (t, e) in std::mem::take(&mut s.events.0) {
                    let at = |x: Option<(usize, usize, usize)>| x.map(|(_, _, i)| (l, k, i));
                    all.push((
                        t,
                        match e {
                            JbEvent::Play(x, n) => JbEvent::Play(at(x), n),
                            JbEvent::Release(x) => JbEvent::Release(at(x)),
                            JbEvent::Stop(x) => JbEvent::Stop(at(x)),
                            JbEvent::FadeOut(x) => JbEvent::FadeOut(at(x)),
                        },
                    ));
                }
            }
        }
        all.sort_by_key(|x| x.0);
        all.into_iter().map(|x| x.1).collect()
    }

    /// (lane n48) `SetIntensity(level)` (zsnd_jukebox.cpp): under 1 calm, up to 1 under 3, up to 2 from 3 under 5, 3 from 5;
    /// the change noted (`m_modeChanged`).
    pub fn set_intensity(&mut self, level: f32) {
        let old = self.mode;
        if level < 1.0 {
            self.mode = 0;
        } else if level < 3.0 && self.mode < 1 {
            self.mode = 1;
        } else if level >= 3.0 && level < 5.0 && self.mode < 2 {
            self.mode = 2;
        } else if level >= 5.0 {
            self.mode = 3;
        }
        self.changed = self.mode != old;
    }

    /// `Tick(dT)`: the draws it made.
    pub fn tick(&mut self, dt: f32, draw: Draw) -> Result<u32, String> {
        let mut draws = 0;
        if self.stopped {
            return Ok(0);
        }
        if let Some(s) = self.seq() {
            if s.tick(dt) {
                self.sequence = None;
                self.current = -1;
                self.play_queued(&mut draws, draw)?;
            }
        } else if self.instance.as_ref().is_some_and(|v| !v.is_playing()) {
            self.current = -1;
            self.instance = None;
            self.events.push(JbEvent::Release(None));
            self.play_queued(&mut draws, draw)?;
        } else if self.instance.is_none() {
            self.current = -1;
            self.play_queued(&mut draws, draw)?;
        }
        if self.current == 1 && self.mode != 0 {
            self.play_queued(&mut draws, draw)?;
        }
        if (self.current == -1 || self.current == 0 || (self.current == 2 && self.changed)) && self.mode != 0 {
            self.play_queued(&mut draws, draw)?;
            self.changed = false;
        } else if (self.current == 2 || self.current == -1) && self.mode == 0 {
            self.fade_out();
            self.play_queued(&mut draws, draw)?;
        }
        Ok(draws)
    }
}

/// The mission's playlists out of its `sndjukeboxm.rdr` (CSndSequence::CreateSequence: each
/// sequence's items from the third on, a PAUSETIME's real or a SNDNAME's sound).
pub fn playlists(rdr: &gamez::rdr::Value) -> Result<[Vec<Seq>; 4], String> {
    use gamez::rdr::Data;
    let items = |v: &gamez::rdr::Value| -> Vec<gamez::rdr::Value> {
        match &v.data {
            Data::Array(a) => a.clone(),
            _ => vec![],
        }
    };
    let find = |v: &[gamez::rdr::Value], tag: &str| -> Option<gamez::rdr::Value> {
        let k = v.iter().position(|x| matches!(&x.data, Data::Str(s) if s.eq_ignore_ascii_case(tag.as_bytes())))?;
        v.get(k + 1).cloned()
    };
    let top = items(rdr);
    let jb = find(&top, "JUKEBOX").ok_or("no JUKEBOX")?;
    let jb = items(&jb);
    let mut out: [Vec<Seq>; 4] = Default::default();
    for (m, tag) in ["STEALTH_MUSIC", "FIGHT_MUSIC", "MED_FIGHT_MUSIC", "HEAVY_FIGHT_MUSIC"].iter().enumerate() {
        let Some(list) = find(&jb, tag) else { continue };
        for s in items(&list) {
            let it = items(&s);
            let name = find(&it, "SEQ_NAME")
                .and_then(|v| items(&v).first().cloned())
                .and_then(|v| if let Data::Str(t) = v.data { Some(String::from_utf8_lossy(&t).into_owned()) } else { None })
                .unwrap_or_default();
            let mut entries = vec![];
            for item in it.iter().skip(2) {
                let e = items(item);
                let val = |tag: &str| find(&e, tag).and_then(|v| items(&v).first().cloned());
                let pause = match val("PAUSETIME") {
                    Some(v) => match v.data {
                        Data::Word(w) if v.ty == 2 => f32::from_bits(w),
                        Data::Word(w) => w as i32 as f32,
                        _ => 0.0,
                    },
                    None => 0.0,
                };
                let sound = val("SNDNAME").and_then(|v| if let Data::Str(t) = v.data { Some(String::from_utf8_lossy(&t).into_owned()) } else { None });
                entries.push(Entry { name: sound.clone(), sound, pause });
            }
            out[m].push(Seq::new(name, entries));
        }
    }
    Ok(out)
}

/// The mission's `sndjukeboxm.rdr` (CMission::Open's: the map's reader archive `readerm.zar`) read
/// into its playlists, each SNDNAME resolved against the mission's sound list (lane M13:
/// [`sound_list`]; CSndSequence::CreateSequence's GetSoundByName -- a name it does not find is an
/// entry with no sound, a pause of its PAUSETIME).
pub fn load(files: &mut gamez::files::Files, db: &str) -> Result<[Vec<Seq>; 4], String> {
    let mut p = load_unresolved(files, db)?;
    let list = sound_list(files, db)?;
    let nc = std::env::var("MZ_NC").is_ok_and(|v| v.split(',').any(|x| x == "sndall"));
    for q in p.iter_mut().flatten() {
        for e in q.entries.iter_mut() {
            if e.sound.as_ref().is_some_and(|n| !nc && !list.has(n)) {
                e.sound = None;
            }
        }
    }
    Ok(p)
}

/// The playlists with every SNDNAME taken as a sound (no sound list: lane M12's).
pub fn load_unresolved(files: &mut gamez::files::Files, db: &str) -> Result<[Vec<Seq>; 4], String> {
    let dir = if db.starts_with("mp") { "mp" } else { "sp" };
    let b = files.open(&format!("/run/{dir}/{db}/readerm.zar")).ok_or("no readerm.zar")?;
    let z = gamez::zar::Zar::open(&b, 0, 1).ok_or("readerm.zar")?;
    let key = z.root.find(b"sndjukeboxm.rdr").ok_or("no sndjukeboxm.rdr")?;
    let r = gamez::rdr::create(z.fetch(key).ok_or("sndjukeboxm.rdr's data")?).ok_or("sndjukeboxm.rdr")?;
    playlists(&r)
}

/// The sound list `CSnd::m_soundlist` as CMission::Open leaves it (lane M13): UnloadAllSounds, then
/// func_00344450's LoadSounds calls -- HUDUI, SMUS, TCM_ECHO, the mission's `_vc`, `_fx`, `_am`,
/// `_svo`, `_smu`, then a multiplayer map's MULTI and HOSTAGE, or a campaign mission's HQ, ABLE and
/// its teams' by its number. Each hash a record's first item (a name: its CRC-32); the sets found
/// as LoadSounds finds them -- `zrdr_findtag` depth first, so a set's name met first as a flag inside
/// an earlier record (an `ST`'s `HQ`) answers the item after that flag -- and the mission's set
/// cached by name between calls.
#[derive(Clone, Debug, Default)]
pub struct SoundList {
    /// The hashes, in the list's order (AddNewCSnd: ascending).
    pub hashes: Vec<u32>,
    /// Each LoadSounds call: its name and bank, and the records it added (`None`: no set found).
    pub calls: Vec<(String, String, Option<usize>)>,
}

impl SoundList {
    /// `CSnd::GetSoundByName`: the name's CRC-32 in the list (its binary search over the sorted
    /// hashes).
    pub fn has(&self, name: &str) -> bool {
        self.hashes.binary_search(&gamez::crc::crc32_string(name.as_bytes())).is_ok()
    }
}

/// The mission's sound list (`SoundList`) out of `sounds.rdr` (`zrdr_read`'s: the run's reader
/// archives). `Err` where the game would read memory the file does not describe (a set found past
/// its array's end, a record that is not an array).
pub fn sound_list(files: &mut gamez::files::Files, db: &str) -> Result<SoundList, String> {
    // the reader archive the sound system registers (RUN/SOUNDRDR.ZAR), else the run's
    let rdr = files
        .disc_file("run/soundrdr.zar")
        .and_then(|b| {
            let z = gamez::zar::Zar::open(&b, 0, 1)?;
            let k = z.root.find(b"sounds.rdr")?;
            gamez::rdr::create(z.fetch(k)?)
        })
        .or_else(|| gamez::chars::read_rdr(files, b"sounds.rdr"))
        .ok_or("no sounds.rdr")?;
    sound_list_of(&rdr, db)
}

pub fn sound_list_of(rdr: &gamez::rdr::Value, db: &str) -> Result<SoundList, String> {
    use gamez::rdr::{findtag, Found, Value};
    let found = |v: &Value, tag: &str| -> Result<Option<Value>, String> {
        match findtag(v, tag.as_bytes()) {
            None => Ok(None),
            Some(Found::Value(x)) => Ok(Some(x.clone())),
            Some(Found::PastEnd) => Err(format!("sounds.rdr: {tag} is its array's last item (the game reads past it)")),
        }
    };
    let sets = found(rdr, "SETS")?.ok_or("sounds.rdr: no SETS")?;
    let mut out = SoundList::default();
    // the statics CMenuState::Init's LoadSounds("sounds.rdr", ..) leave: the name cached, the
    // mission's set SETS (no SETS entry "SOUNDS.RDR")
    let mut cur = "sounds.rdr".to_string();
    let mut mission: Option<Value> = Some(sets.clone());
    let mut load = |name: &str, bank: &str, out: &mut SoundList| -> Result<(), String> {
        if mission.is_none() || name != cur {
            cur = name.to_string();
            mission = found(&sets, &name.to_ascii_uppercase())?;
            if mission.is_none() {
                if name == bank {
                    out.calls.push((name.into(), bank.into(), None));
                    return Ok(());
                }
                mission = Some(sets.clone());
            }
        }
        let m = mission.clone().unwrap();
        let set = if bank != name {
            match found(&m, &bank.to_ascii_uppercase())? {
                Some(s) => s,
                None => {
                    out.calls.push((name.into(), bank.into(), None));
                    return Ok(());
                }
            }
        } else {
            m
        };
        for r in set.items() {
            let h = r.item(0).ok_or_else(|| format!("{bank}: a record that is not an array (LoadCSnd's Item(0) is null)"))?;
            let hash = match h.string() {
                Some(s) => gamez::crc::crc32_string(s),
                None => h.int() as u32,
            };
            // AddNewCSnd: before the first with a higher hash, else at the end
            let at = out.hashes.iter().position(|&x| hash < x).unwrap_or(out.hashes.len());
            out.hashes.insert(at, hash);
        }
        out.calls.push((name.into(), bank.into(), Some(set.count())));
        Ok(())
    };
    for b in ["HUDUI", "SMUS", "TCM_ECHO"] {
        load(b, b, &mut out)?;
    }
    for suf in ["vc", "fx", "am", "svo", "smu"] {
        load(db, &format!("{db}_{suf}"), &mut out)?;
    }
    let groups: &[&str] = if db.as_bytes().get(1) == Some(&b'p') {
        &["MULTI", "HOSTAGE"]
    } else {
        let n: i32 = db.get(1..).map(|x| x.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()).and_then(|x| x.parse().ok()).unwrap_or(0);
        match n {
            51 => &["HQ", "ABLE", "BRAVO_SEAL", "ALBANIAN"],
            52 | 53 => &["HQ", "ABLE", "BRAVO_SAS", "ALBANIAN"],
            61..=63 => &["HQ", "ABLE", "BRAVO_SEAL", "BRAZILIAN", "HOSTAGE"],
            71..=73 => &["HQ", "ABLE", "BRAVO_SEAL", "ALGERIAN", "HOSTAGE"],
            81 | 83 => &["HQ", "ABLE", "BRAVO_SPET", "RUSSIAN"],
            82 => &["HQ", "ABLE", "BRAVO_SPET", "RUSSIAN", "HOSTAGE"],
            _ => &["HQ", "ABLE"],
        }
    };
    for b in groups {
        load(b, b, &mut out)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mission's sound list off the disc (lane M13): every LoadSounds call, the jukebox's names
    /// resolved and not.
    #[test]
    fn m51_sound_list() {
        let Some(disc) = oracle::disc() else {
            assert!(std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1"), "no disc");
            println!("SKIP: no disc");
            return;
        };
        let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).unwrap();
        let mut files = gamez::files::Files::new(disc);
        files.mount(Some(&game)).unwrap();
        let l = sound_list(&mut files, "m51").unwrap();
        for c in &l.calls {
            println!("LoadSounds({}, {}): {:?}", c.0, c.1, c.2);
        }
        println!("{} sounds", l.hashes.len());
        let p = load_unresolved(&mut files, "m51").unwrap();
        let mut un = vec![];
        for q in p.iter().flatten() {
            for e in &q.entries {
                if let Some(n) = &e.sound {
                    println!("{} {n}: {}", q.name, l.has(n));
                    if !l.has(n) {
                        un.push(n.clone());
                    }
                }
            }
        }
        println!("unresolved: {un:?}");
    }

    /// PlayRandom's cut and NormalizeWeights over ten weights of 1/10, the third picked: the port's
    /// `[ms] Jw` after its first pick (lane M12's trial) -- 0x3de10e10 each, 0x3c340b41 the cut one.
    #[test]
    fn cut_and_normalize() {
        let seqs: Vec<Seq> = (0..10).map(|i| Seq::new(format!("s{i}"), vec![Entry { sound: None, pause: 1.0, name: None }])).collect();
        let mut j = Jukebox::with_playlists([seqs, vec![], vec![], vec![]]);
        j.stopped = false;
        j.mode = 0;
        // a value whose r lands in the third weight: r = 0.25
        let v = (0.25f32 / 4.656613e-10f32) as i32;
        let mut n = 0;
        j.play(0, None, &mut n, &mut || Some(v)).unwrap();
        assert_eq!(n, 1);
        assert_eq!(j.sequence, Some((0, 2)));
        let bits: Vec<u32> = j.weights[0].iter().map(|x| x.to_bits()).collect();
        assert_eq!(bits[2], 0x3c340b41);
        assert!(bits.iter().enumerate().all(|(i, &b)| i == 2 || b == 0x3de10e10), "{bits:08x?}");
    }
}
