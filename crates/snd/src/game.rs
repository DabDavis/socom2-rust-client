//! The game's own (EE-side) sound code -- `gamez/zsnd`'s CSnd (zsnd_csnd.cpp), CSndInstance
//! (zsnd_csndinstance.cpp) and the 989snd.c commands they pack -- sending each command to an
//! [`Iop`] (989SND's server: [`crate::Server`]) with the words 989snd.c packs, so a run's sound is
//! made by the run's own calls. Held to the port's `PLAT_SND_TRACE` of the same run (the client's
//! `tests/snd_fe.rs`, the `[snd]` lines equal call for call at their fields).
//!
//! What is here: CSnd::Init, the bank archive and LoadBank (BankLoadByLoc by BNKSTORE.ZAR's key, the
//! XREFs), LoadSounds/LoadCSnd over sounds.rdr's SETS (AddNewCSnd's hash order, GetSoundByName's
//! CRC-32), PlaySoundVolPanPitch (one-shots as cmd 18, voices as 17 with their handle, streams as
//! 44 through StreamSoundVolPan's VAG index lookups), PlaySound3D's volume and pan from a listener,
//! the voices (CSndInstance: Acquire/Release, Tick's poll 25 and 3D update 33, Stop, SetVol, FadeOut,
//! StopAllSounds), the group volumes (SetGroupVol, the temporary fade), Open/Close/UIOpen, the
//! playback mode, AutoReverb, cmd 103.
//!
//! Not here (the callers' state): the subtitles, the headset (76 only as Close sends it), the
//! vocal queue, the positions tracker (0x34C2F0), the Doppler shift (a parent's DOPPLER flag: its
//! pitch is 0 here, refused by `doppler_refused`).

use std::collections::HashMap;

use crate::trace::Rec;

/// Where the game's commands go: 989SND's two RPC servers.
pub trait Iop {
    /// A command on 0x123456 and its result.
    fn command(&mut self, no: i32, words: &[u32]) -> i32;
    /// The loader's BankLoadByLoc(sector, offset): the bank's handle, 0 on failure.
    fn load_by_loc(&mut self, lsn: u32, offset: u32) -> u32;
}

impl<D: crate::Disc> Iop for crate::Server<D> {
    fn command(&mut self, no: i32, words: &[u32]) -> i32 {
        crate::Server::command(self, no, words).unwrap_or(0)
    }
    fn load_by_loc(&mut self, lsn: u32, offset: u32) -> u32 {
        crate::Server::load_by_loc(self, lsn, offset).unwrap_or(0)
    }
}

/// The port's silent stand-in (socom-port `platform/sif.c` with PLAT_SND off): every result 0 but
/// 54 (1, idle), each bank load a fresh token.
#[derive(Default)]
pub struct StandIn {
    banks: u32,
}

impl Iop for StandIn {
    fn command(&mut self, no: i32, _words: &[u32]) -> i32 {
        if no == 54 { 1 } else { 0 }
    }
    fn load_by_loc(&mut self, _lsn: u32, _offset: u32) -> u32 {
        self.banks += 1;
        0x5B00_0000 | (self.banks << 8)
    }
}

/// A sound (`CSnd`), as LoadCSnd reads its record.
#[derive(Clone, Debug, Default)]
pub struct Sound {
    pub name: Option<Vec<u8>>,
    /// `m_18`: the name's CRC-32 (or the record's first int).
    pub hash: u32,
    pub bank: i32,
    pub id: u32,
    pub vol: f32,
    pub oneshot: bool,
    pub streamed: bool,
    /// `m_mode` (1 conversational, 2 sitrep, 3 death/damage) and `m_soundmode`
    /// (4 an effect, 1 STREAMING_EFX, 2 MUS, 3 a stream).
    pub mode: u8,
    pub soundmode: u8,
    pub ambient: bool,
    pub doppler: bool,
    /// ST's HS, HQ, VQ, PD, PRIORITY, LOOP (`m_socom2_bit3/4/5/6/7/9`).
    pub hs: bool,
    pub hq: bool,
    pub vq: bool,
    pub pd: bool,
    pub priority: bool,
    pub looped: bool,
    pub n1: Option<Vec<u8>>,
    pub n2: Option<Vec<u8>>,
    pub range: (u32, u32),
    /// LINK's sound (resolved when the record is read: GetSoundByName then).
    pub link: Option<usize>,
    /// (lane n48) a CSndGroup (zsnd.h 262): its members and weights -- its four plays pick one and play it
    pub group: Option<SndGroup>,
}

/// (lane n48) CSndGroup's own words: `m_sounds`, `m_weights` (normalised), `m_decay`.
#[derive(Clone, Debug, Default)]
pub struct SndGroup {
    pub members: Vec<usize>,
    pub weights: Vec<f32>,
    pub decay: f32,
}

impl SndGroup {
    /// `NormalizeWeights`.
    pub fn normalize(&mut self) {
        let mut total = 0.0f32;
        for w in &self.weights {
            total += *w;
        }
        if total == 0.0 {
            let w = 1.0 / self.weights.len() as f32;
            self.weights.iter_mut().for_each(|x| *x = w);
        } else {
            let k = 1.0 / total;
            self.weights.iter_mut().for_each(|x| *x *= k);
        }
    }
}

/// `SND_MODE_DIALOG` (3): compared with `m_mode` (PlaySound's Remove: 3 is TYPE_DEATH_DAMAGE) and
/// with `m_soundmode` (StreamSoundVolPan's: 3 is a plain ST stream, the dialog group 2).
pub const MODE_DIALOG: u8 = 3;
/// `m_soundmode` 2: music (a `.VPK`, group 1).
pub const SOUNDMODE_MUSIC: u8 = 2;

/// A bank as LoadBank recorded it (`CSndBank`).
#[derive(Clone, Debug)]
pub struct Bank {
    pub name: Vec<u8>,
    pub loaded: i32,
    pub handle: u32,
}

/// A voice (`CSndInstance`).
#[derive(Clone, Debug, Default)]
pub struct Inst {
    /// `m_handle`: -1 (0xFFFFFFFF) while a command's reply is awaited, 0 none.
    pub handle: u32,
    pub parent: usize,
    pub entity: u32,
    pub vol: f32,
    pub is3d: bool,
    pub pos: [f32; 3],
    pub fade_time: f32,
    pub terminate_on_finish: bool,
    pub terminate_asap: bool,
    pub pause_asap: bool,
    pub continue_asap: bool,
    pub dist: f32,
    /// (lane snd6) `m_forcedLoop` (bit 1): PauseVoice set it, ContinueVoice needs it.
    pub forced_loop: bool,
}

/// (lane snd6) A sound played at a fixed position (zsnd_positions.cpp's `CSndPosition`): the
/// position, the sound and the voice playing it.
#[derive(Clone, Debug)]
pub struct SndPos {
    pub pos: [f32; 3],
    pub sound: usize,
    pub inst: Option<usize>,
}

/// (lane snd6) What CSnd::PostTick reads of the world in a mission: the listener (`m_listener`, the
/// world camera's matrix, row-major as the game's), the camera's room (`m_AbovePolyFlag`) and whether
/// the camera or the player is inside, and the mission's elevation bounds (theMission's 0xF4/0xF8:
/// mission.rdr's `elevation` max and min).
#[derive(Clone, Debug)]
pub struct World {
    pub listener: Option<[[f32; 4]; 4]>,
    pub room: i32,
    pub inside: bool,
    pub elevation: (f32, f32),
}

const PENDING: u32 = 0xFFFF_FFFF;

/// A VAG index (`CSubtitleList`): each file's hash (upper-cased name), data offset and size.
#[derive(Clone, Debug, Default)]
pub struct VagList {
    pub lsn: u32,
    pub files: Vec<(u32, u32, u32)>,
}

impl VagList {
    pub fn find(&self, name: &[u8]) -> Option<(u32, u32)> {
        let h = gamez::crc::crc32_string(name);
        self.files.iter().find(|f| f.0 == h).map(|f| (f.1, f.2))
    }
}

/// The game's sound state (CSnd's and CSndInstance's statics) and its link to the IOP.
pub struct Game {
    pub iop: Box<dyn Iop + Send>,
    /// The field the calls are made in (the caller's clock), and every call made, when `logging`.
    pub field: u32,
    pub logging: bool,
    pub log: Vec<Rec>,
    pub sounds: Vec<Sound>,
    /// `m_soundlist`: the sounds in AddNewCSnd's order (ascending hash).
    pub list: Vec<usize>,
    pub banks: Vec<Bank>,
    pub cur_bank: i32,
    cur_id: u32,
    rdr: Option<gamez::rdr::Value>,
    sets: Option<gamez::rdr::Value>,
    mission: Option<gamez::rdr::Value>,
    cur_mission: Vec<u8>,
    /// BNKSTORE.ZAR: its first sector and each bank's offset from the archive's start (upper case).
    bnk: Option<(u32, HashMap<Vec<u8>, u32>)>,
    /// The VAG indexes: VAGSTORE.ZAR (`m_lines`, found as 1) and the language's (`m_entries`, 2).
    pub vag_store: VagList,
    pub vag_lang: VagList,
    pub insts: Vec<Inst>,
    /// `m_list` (the voices playing, in order) and `m_pool`.
    pub ilist: Vec<usize>,
    pool: Vec<usize>,
    pub master_vol: f32,
    pub num_streams: i32,
    pub max_vags: i32,
    pub streaming_active: bool,
    /// 989snd.c's `gStreamingInited` (InitVAGStreamingEx's answer).
    pub streaming_inited: bool,
    pub vag_enabled: bool,
    pub has_reverb: bool,
    /// `data_0048DE40`: the reverb's current depth (AutoReverb's, as CSnd keeps it).
    pub reverb_depth: i32,
    pub initialized: bool,
    /// The group fade (`m_fadegroup` ..).
    fade_group: [i32; 7],
    fade_old: [i32; 7],
    fade_new: [i32; 7],
    fade_time: f32,
    /// (lane n48) the game's ONE random stream as PickSound draws on it (newlib's LCG state), handed in by the caller
    /// around the calls that may pick (`None`: a group's play refused -- counted in `unpicked`)
    pub lcg: Option<u64>,
    /// (lane n48) PickSound's draws since the caller last took them, in order
    pub picks: Vec<u32>,
    pub unpicked: u32,
    fade_pct: f32,
    fade_restore: f32,
    fade_held: bool,
    /// The stream held while every stream voice is busy (`data_0048DE28/30/38`).
    held: Option<(usize, usize, Option<[f32; 3]>)>,
    /// The listener (`m_listener`'s matrix, row-major 4x4 as the game's: rows the axes, the
    /// translation the fourth) and its inverse (`m_listenermatrix`).
    pub listener: Option<[[f32; 4]; 4]>,
    listener_inv: [[f32; 4]; 4],
    listener_valid: bool,
    /// (lane snd6) `data_003DFFA8`: set with the listener's validity by PostTick, never cleared (a
    /// dialog stream needs it or PD).
    listener_ever: bool,
    /// Calls this side refused to make (what it cannot answer), counted by kind.
    pub refused: HashMap<&'static str, u32>,
    /// (lane snd6) zsnd_positions.cpp: every record (`data_0049E230`), those in hearing range
    /// (`data_0049E1F0`, by index) and the update's countdown (`data_0049E240`).
    pub positions: Vec<SndPos>,
    pub pos_in_range: Vec<usize>,
    pub pos_countdown: f32,
    /// (lane snd6) LoadReverbs' tables (depth, time) -- indoor (`data_0048DB88/68`) and outdoor
    /// (`data_0048DBC8/A8`) -- and the rooms they were last set for (`data_003DFFB0`, `data_003DFFC0`).
    pub reverbs_in: Vec<(i32, i32)>,
    pub reverbs_out: Vec<(i32, i32)>,
    pub room_in: i32,
    pub room_out: i32,
    /// (lane snd6) The headset (zsnd_headset.cpp, offline: no USB device, `theHeadsetState` 2).
    pub headset: Headset,
    /// (lane snd6) The vocal queue (`data_0048DEE0`, CSndVocalQueue over CSndQueue).
    pub vocal: VocalQueue,
    /// (lane snd6) 989snd.c's `gCaching` (snd_StartCaching: PlaySound3D's, CSndInstance::PostTick's) and the
    /// play commands' callbacks it holds back -- the voice's handle written when the cache is sent and
    /// flushed at the end of CSndInstance::PostTick (the port's IOP answers at once).
    pub caching: bool,
    held_handles: Vec<(usize, i32)>,
}

/// (lane snd6) `Headset` as the offline game drives it (DisconnectedTick: no device is ever found,
/// so a queued sound streams through the speakers on a voice of its own): the 20 entries (the
/// channel, the sound, the volume), the free indices taken from the back, the queue, `m_b`, the
/// request's state (3 idle, 1 playing), its voice (`m_34`), `m_stop`, and the entry playing
/// (`m_c`, `m_sound`, `m_vol`).
#[derive(Clone, Debug)]
pub struct Headset {
    pub entries: [(u32, usize, i32); 20],
    pub free: Vec<usize>,
    pub queue: Vec<usize>,
    pub b: bool,
    pub state: i32,
    pub inst: Option<usize>,
    pub stop: bool,
    pub c: u32,
    pub sound: Option<usize>,
    pub vol: i32,
}

impl Default for Headset {
    fn default() -> Headset {
        Headset { entries: [(0, 0, 0); 20], free: (0..20).collect(), queue: vec![], b: true, state: 3, inst: None, stop: false, c: 0, sound: None, vol: 0 }
    }
}

/// (lane snd6) A vocal queue entry (`CSndVocalQueueEntry`).
#[derive(Clone, Debug)]
pub struct VocalEntry {
    pub sound: usize,
    pub delay: f32,
    pub vol: f32,
    pub id: u32,
    pub pos: Option<[f32; 3]>,
}

/// (lane snd6) `CSndVocalQueue`: the queue, the voice playing (`m_instance`), its sound and channel.
#[derive(Clone, Debug, Default)]
pub struct VocalQueue {
    pub queue: Vec<VocalEntry>,
    pub inst: Option<usize>,
    pub sound: Option<usize>,
    pub id: i32,
}

/// The sounds file (`zrdr_read("sounds.rdr")`): RUN/SOUNDRDR.ZAR's, else the run's reader archives.
pub fn sounds_rdr(files: &mut gamez::files::Files) -> Option<gamez::rdr::Value> {
    files
        .disc_file("run/soundrdr.zar")
        .and_then(|b| {
            let z = gamez::zar::Zar::open(&b, 0, 1)?;
            let k = z.root.find(b"sounds.rdr")?;
            gamez::rdr::create(z.fetch(k)?)
        })
        .or_else(|| gamez::chars::read_rdr(files, b"sounds.rdr"))
}

/// A ZAR's directory read off the disc (`CZAR::Open(path, 0, 33, 16)`: mode 0x21, the data left in
/// the file): its first sector and its root's files (name, offset from the file's start, size),
/// deleted keys (size < 0) skipped.
pub fn zar_dir(disc: &mut iso::Iso, path: &str) -> Option<(u32, Vec<(Vec<u8>, u32, i32)>)> {
    let e = disc.find(path)?;
    let lba = e.lba;
    let mut head = vec![0u8; 2048];
    disc.read_sectors(lba, &mut head).ok()?;
    let rd = |b: &[u8], o: usize| i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let (count, stable, padded) = (rd(&head, 4), rd(&head, 8), rd(&head, 0x10));
    if count < 0 || stable < 0 || padded <= 0 {
        return None;
    }
    let total = 0x64 + stable as usize + count as usize * 16;
    let total = total + padded as usize;
    let mut dir = vec![0u8; total.div_ceil(2048) * 2048];
    disc.read_sectors(lba, &mut dir).ok()?;
    let z = gamez::zar::Zar::open(&dir, 0, 0x21)?;
    let start = zar_data_start(&dir)?;
    let files = z
        .root
        .children
        .iter()
        .filter(|k| k.size >= 0)
        .map(|k| (k.name.clone().unwrap_or_default(), (k.offset + start as i32) as u32, k.size))
        .collect();
    Some((lba, files))
}

/// `m_data_start` of a ZAR opened with mode 0x20: the directory padded to the TAIL's `padded`.
fn zar_data_start(file: &[u8]) -> Option<u32> {
    let rd = |o: usize| i32::from_le_bytes(file[o..o + 4].try_into().unwrap()) as i64;
    let (count, stable, padded) = (rd(4), rd(8), rd(0x10));
    let total = count * 16 + stable + 100;
    let rem = total % padded;
    Some((total + if rem != 0 { padded - rem } else { 0 }) as u32)
}

impl Game {
    /// The sound system's state with nothing loaded: `iop` the server the commands go to.
    pub fn new(iop: Box<dyn Iop + Send>) -> Game {
        Game {
            iop,
            field: 0,
            logging: false,
            log: Vec::new(),
            sounds: Vec::new(),
            list: Vec::new(),
            banks: Vec::new(),
            cur_bank: 0,
            cur_id: 0,
            rdr: None,
            sets: None,
            mission: None,
            cur_mission: Vec::new(),
            bnk: None,
            vag_store: VagList::default(),
            vag_lang: VagList::default(),
            insts: Vec::new(),
            ilist: Vec::new(),
            pool: Vec::new(),
            master_vol: 1.0,
            num_streams: 0,
            max_vags: 0,
            streaming_active: false,
            streaming_inited: false,
            vag_enabled: true,
            has_reverb: false,
            reverb_depth: 0,
            initialized: false,
            fade_group: [-1; 7],
            fade_old: [0; 7],
            fade_new: [0; 7],
            fade_time: 0.0,
            lcg: None,
            picks: Vec::new(),
            unpicked: 0,
            fade_pct: 0.0,
            fade_restore: 100.0,
            fade_held: false,
            held: None,
            listener: None,
            // (lane snd7) CSnd::m_listenermatrix, a static CMatrix: the identity until the first PostTick with a listener
            // (the mission's first sounds' positions update reads it so: every AMBIENT record dropped at once, its voice
            // still waiting for its handle -- no StopSound sent)
            listener_inv: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
            listener_valid: false,
            listener_ever: false,
            refused: HashMap::new(),
            positions: Vec::new(),
            pos_in_range: Vec::new(),
            pos_countdown: 0.0,
            reverbs_in: Vec::new(),
            reverbs_out: Vec::new(),
            room_in: -1,
            room_out: -1,
            headset: Headset::default(),
            vocal: VocalQueue { id: -1, ..Default::default() },
            caching: false,
            held_handles: Vec::new(),
        }
    }

    /// With the disc's tables: sounds.rdr, BNKSTORE.ZAR's directory, the VAG indexes (English).
    pub fn from_disc(iop: Box<dyn Iop + Send>, files: &mut gamez::files::Files) -> Game {
        let mut g = Game::new(iop);
        g.rdr = sounds_rdr(files);
        if let Some((lba, keys)) = zar_dir(&mut files.disc, "RUN/SOUNDS/BNKSTORE.ZAR") {
            g.bnk = Some((lba, keys.into_iter().map(|(n, o, _)| (n.to_ascii_uppercase(), o)).collect()));
        }
        let list = |disc: &mut iso::Iso, p: &str| -> VagList {
            match zar_dir(disc, p) {
                Some((lsn, keys)) => VagList {
                    lsn,
                    files: keys
                        .into_iter()
                        .map(|(n, o, s)| {
                            let up: Vec<u8> = n.iter().take(30).map(u8::to_ascii_uppercase).collect();
                            (gamez::crc::crc32_string(&up), o, s as u32)
                        })
                        .collect(),
                },
                None => VagList::default(),
            }
        };
        g.vag_lang = list(&mut files.disc, "RUN/SOUNDS/VAGS_ENG.ZAR");
        g.vag_store = list(&mut files.disc, "RUN/SOUNDS/VAGSTORE.ZAR");
        g
    }

    // ---- 989snd.c ------------------------------------------------------------------------------

    /// A command sent (alone, waited for, or batched: on the port each completes at once, so the
    /// order and the result are the same either way).
    pub fn send(&mut self, no: i32, words: &[u32]) -> i32 {
        let r = self.iop.command(no, words);
        if self.logging {
            self.log.push(Rec::Cmd { field: self.field, no, words: words.to_vec(), result: r });
        }
        r
    }

    fn bank_load_by_loc(&mut self, lsn: u32, offset: u32) -> u32 {
        let b = self.iop.load_by_loc(lsn, offset);
        if self.logging {
            self.log.push(Rec::LoadLoc { field: self.field, lsn, offset, bank: b });
        }
        b
    }

    pub fn set_master_volume(&mut self, group: i32, vol: i32) {
        self.send(9, &[group as u32, vol as u32]);
    }
    pub fn get_master_volume(&mut self, group: i32) -> i32 {
        self.send(10, &[group as u32])
    }
    pub fn set_playback_mode(&mut self, mode: i32) {
        self.send(11, &[mode as u32]);
    }
    pub fn set_reverb_type(&mut self, core: i32, ty: i32) {
        self.send(14, &[core as u32, ty as u32]);
    }
    pub fn auto_reverb(&mut self, core: i32, depth: i32, delta: i32, channel: i32) {
        self.send(16, &[core as u32, depth as u32, delta as u32, channel as u32]);
    }
    pub fn stop_all_streams(&mut self) {
        self.send(52, &[]);
    }
    /// cmd 103 (`func_003402F0(a, (char)b)`: the byte sign-extended into its word).
    pub fn cmd103(&mut self, a: i32, b: i8) {
        self.send(103, &[a as u32, b as i32 as u32]);
    }
    /// `snd_DoExternCall(id, func, a..e)`.
    pub fn extern_call(&mut self, id: u32, func: i32) {
        self.send(76, &[id, func as u32, 0, 0, 0, 0, 0]);
    }

    // ---- CSnd ----------------------------------------------------------------------------------

    /// `CSnd::Init`'s commands (the bank archive and the tables are [`Game::from_disc`]'s):
    /// StartSoundSystem, cmd 100, the groups' voice ranges, the reverb.
    pub fn init(&mut self) {
        // StartSoundSystem(stats, 0): the status block's EE address -- 0 here (a host address on
        // the port's trace: masked by the comparison)
        self.send(0, &[0, 0]);
        self.send(100, &[1]);
        for g in [1u32, 4, 14, 6, 2] {
            self.send(78, &[g, 24, 47]);
        }
        self.set_reverb_type(2, 3);
        if self.has_reverb {
            self.auto_reverb(2, 0, 240, 3);
            self.has_reverb = false;
        }
        self.initialized = true;
    }

    /// `CSnd::SetGroupVol`: `(int)(1024.0f * vol)`.
    pub fn set_group_vol(&mut self, group: i32, vol: f32) {
        self.set_master_volume(group, (1024.0f32 * vol) as i32);
    }

    /// The system tuners' sound volumes (zui_tuners.cpp): SOUND_VOLUME to groups 0 3 4 5 14,
    /// MUSIC_VOLUME to 1, DIALOG_VOLUME to 2 and 6, HEADSET_CONTROLLER (`headset`) to 7.
    pub fn tuners(&mut self, sound: f32, music: f32, dialog: f32, headset: Option<f32>) {
        for g in [0, 3, 4, 5, 14] {
            self.set_group_vol(g, sound);
        }
        self.set_group_vol(1, music);
        self.set_group_vol(2, dialog);
        self.set_group_vol(6, dialog);
        if let Some(h) = headset {
            self.set_group_vol(7, h);
        }
    }

    /// `CSnd::LoadBank`: the bank's key in BNKSTORE.ZAR, loaded by its sector (the CD boot's
    /// path), recorded loaded or not, the XREFs resolved.
    pub fn load_bank(&mut self, name: &[u8]) -> bool {
        let mut key = name.to_ascii_uppercase();
        key.extend_from_slice(b".BNK");
        let found = self.bnk.as_ref().and_then(|(lsn, keys)| keys.get(&key).map(|o| (*lsn, *o)));
        let handle = match found {
            Some((lsn, o)) => self.bank_load_by_loc(lsn + (o >> 11), o & 0x7FF),
            None => 0,
        };
        let name: Vec<u8> = name.iter().take(15).copied().collect();
        self.banks.push(Bank { name, loaded: if handle != 0 { 1 } else { -1 }, handle });
        self.send(8, &[]);
        handle != 0
    }

    /// `CSnd::LoadSounds(name, bank)`: the bank loaded, its set's records made into sounds; the
    /// bank's number.
    pub fn load_sounds(&mut self, name: &str, bank: &str) -> i32 {
        use gamez::rdr::{findtag, Found};
        self.load_bank(bank.as_bytes());
        self.cur_id = 0;
        let id = self.cur_bank;
        let find = |v: &gamez::rdr::Value, t: &[u8]| match findtag(v, t) {
            Some(Found::Value(x)) => Some(x.clone()),
            _ => None,
        };
        if self.rdr.is_none() {
            self.cur_bank += 1;
            return id;
        }
        if self.sets.is_none() {
            self.sets = find(self.rdr.as_ref().unwrap(), b"SETS");
            if self.sets.is_none() {
                self.cur_bank += 1;
                return id;
            }
        }
        if self.mission.is_none() || self.cur_mission != name.as_bytes() {
            self.cur_mission = name.as_bytes().to_vec();
            self.mission = find(self.sets.as_ref().unwrap(), name.to_ascii_uppercase().as_bytes());
            if self.mission.is_none() {
                if name == bank {
                    self.cur_bank += 1;
                    return id;
                }
                self.mission = self.sets.clone();
            }
        }
        let mut set = self.mission.clone().unwrap();
        if bank != name {
            match find(&set, bank.to_ascii_uppercase().as_bytes()) {
                Some(s) => set = s,
                None => {
                    self.cur_bank += 1;
                    return id;
                }
            }
        }
        for r in set.items() {
            let s = self.load_csnd(r);
            self.add(s);
        }
        self.cur_bank += 1;
        id
    }

    /// `CSnd::LoadCSnd`.
    fn load_csnd(&mut self, r: &gamez::rdr::Value) -> Sound {
        use gamez::rdr::{findtag, Found};
        let has = |v: &gamez::rdr::Value, t: &[u8]| findtag(v, t).is_some();
        let get = |v: &gamez::rdr::Value, t: &[u8]| match findtag(v, t) {
            Some(Found::Value(x)) => Some(x.clone()),
            _ => None,
        };
        let mut s = Sound { range: (160, 430), vol: 1.0, soundmode: 4, mode: 1, ..Default::default() };
        if let Some(i0) = r.item(0) {
            s.hash = i0.int() as u32;
            if let Some(n) = i0.string() {
                s.name = Some(n.to_vec());
                s.hash = gamez::crc::crc32_string(n);
            }
        }
        s.oneshot = has(r, b"ONESHOT");
        if has(r, b"TYPE_CONVERSATIONAL") {
            s.mode = 1;
        }
        if has(r, b"TYPE_SITREP") {
            s.mode = 2;
        }
        if has(r, b"TYPE_DEATH_DAMAGE") {
            s.mode = 3;
        }
        s.ambient = has(r, b"AMBIENT");
        s.doppler = has(r, b"DOPPLER");
        if has(r, b"STREAMING_EFX") {
            s.soundmode = 1;
        }
        if has(r, b"MUS") {
            s.soundmode = 2;
        }
        if let Some(st) = get(r, b"ST") {
            if s.soundmode != 1 && s.soundmode != 2 {
                s.soundmode = 3;
            }
            s.streamed = true;
            s.n1 = get(&st, b"N1").and_then(|t| t.item(0).and_then(|x| x.string().map(<[u8]>::to_vec)));
            s.n2 = get(&st, b"N2").and_then(|t| t.item(0).and_then(|x| x.string().map(<[u8]>::to_vec)));
            s.priority = has(&st, b"PRIORITY");
            s.hs = has(&st, b"HS");
            s.looped = has(&st, b"LOOP");
            s.hq = has(&st, b"HQ");
            s.vq = has(&st, b"VQ");
            s.pd = has(&st, b"PD");
        }
        let mut p = [s.range.0 as f32, s.range.1 as f32];
        gamez::rdr::find_real(r, b"RANGE", &mut p);
        s.range = (p[0] as u32, p[1] as u32);
        let mut v = [s.vol];
        gamez::rdr::find_real(r, b"VOLUME", &mut v);
        s.vol = v[0];
        if let Some(l) = get(r, b"LINK")
            && let Some(n) = l.item(0).and_then(|x| x.string())
        {
            s.link = self.by_name(n);
        }
        s.id = self.cur_id;
        self.cur_id += 1;
        s.bank = self.cur_bank;
        s
    }

    /// `AddNewCSnd`: before the first sound with a higher hash, else at the end.
    fn add(&mut self, s: Sound) {
        let h = s.hash;
        self.sounds.push(s);
        let k = self.sounds.len() - 1;
        let at = self.list.iter().position(|&i| h < self.sounds[i].hash).unwrap_or(self.list.len());
        self.list.insert(at, k);
    }

    /// `CSnd::GetSoundByName`: the name's CRC-32 by the list's binary search (func_00344BF0's:
    /// the lower half kept while the middle's hash is not below the key).
    /// (lane n48) sounds.rdr as `GetSoundRdrFile` answers it (CSndGroup::LoadSoundGroups reads its GROUPS).
    pub fn sounds_file(&self) -> Option<&gamez::rdr::Value> {
        self.rdr.as_ref()
    }

    pub fn by_name(&self, name: &[u8]) -> Option<usize> {
        let key = gamez::crc::crc32_string(name);
        self.by_hash(key)
    }

    pub fn by_hash(&self, key: u32) -> Option<usize> {
        if self.list.is_empty() {
            return None;
        }
        let (mut lo, mut hi) = (0usize, self.list.len() - 1);
        while lo != hi {
            let mid = lo + (hi - lo) / 2;
            if self.sounds[self.list[mid]].hash < key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        (self.sounds[self.list[lo]].hash == key).then_some(self.list[lo])
    }

    fn bank_ok(&self, s: usize) -> bool {
        let snd = &self.sounds[s];
        snd.bank >= 0
            && (snd.bank as usize) < self.banks.len()
            && (self.banks[snd.bank as usize].loaded == 1 || snd.streamed)
    }

    /// (lane n48) `CSndGroup::PickSound`: `rand() * 4.656613e-10` on the game's stream (one draw whatever the members),
    /// the cumulative walk, the winner's weight times the decay and the weights normalised again; None with no stream
    /// handed in (counted) or past the walk.
    pub fn pick(&mut self, s: usize) -> Option<usize> {
        let Some(st) = self.lcg.as_mut() else {
            self.unpicked += 1;
            return None;
        };
        *st = st.wrapping_mul(6364136223846793005).wrapping_add(1);
        let v = ((*st >> 32) & 0x7FFF_FFFF) as u32;
        self.picks.push(v);
        let r = v as f32 * 4.656_613e-10f32;
        let g = self.sounds[s].group.as_mut()?;
        let mut sum = 0.0f32;
        for i in 0..g.members.len() {
            sum += g.weights[i];
            if sum > r {
                g.weights[i] *= g.decay;
                g.normalize();
                return Some(g.members[i]);
            }
        }
        None
    }

    /// (lane n48) `SetDialogMode` (virtual): a sound's mode 3, a group's passed to each member.
    pub fn set_dialog_mode(&mut self, s: usize) {
        match self.sounds[s].group.as_ref().map(|g| g.members.clone()) {
            Some(m) => m.into_iter().for_each(|x| self.set_dialog_mode(x)),
            None => self.sounds[s].mode = MODE_DIALOG,
        }
    }

    /// (lane n48) `CSndGroup::LoadSoundGroups(name)`: sounds.rdr's GROUPS list of that name, each item a group
    /// (LoadCSndGroup: its name and hash, DYNAMIC_WEIGHTS' decay, ENTRIES' names -- GetSoundByName, the groups loaded
    /// so far included -- with their WEIGHT, NormalizeWeights) added by AddNewCSnd.
    pub fn load_sound_groups(&mut self, name: &str) {
        use gamez::rdr::{find_real, findtag};
        let Some(rdr) = self.rdr.clone() else { return };
        let Some(groups) = findtag(&rdr, b"GROUPS").and_then(|f| f.value()) else { return };
        let Some(list) = findtag(groups, name.as_bytes()).and_then(|f| f.value()) else { return };
        for item in list.items() {
            let gname = item.item(0).and_then(|x| x.string()).map(<[u8]>::to_vec);
            let mut decay = [0.0f32];
            find_real(item, b"DYNAMIC_WEIGHTS", &mut decay);
            let mut g = SndGroup { decay: decay[0], ..Default::default() };
            // (the game reads ENTRIES' count through a null list where there is none: no group on the disc lacks it)
            if let Some(entries) = findtag(item, b"ENTRIES").and_then(|f| f.value()) {
                for e in entries.items() {
                    let mut w = [0.0f32];
                    find_real(e, b"WEIGHT", &mut w);
                    if let Some(m) = e.item(0).and_then(|x| x.string()).and_then(|n| self.by_name(n)) {
                        g.members.push(m);
                        g.weights.push(w[0]);
                    }
                }
            }
            g.normalize();
            // CSnd's constructor's words (m_mode 1, m_soundmode 0, the range 160-430, bank 255)
            let hash = gname.as_deref().map_or(0, gamez::crc::crc32_string);
            let snd = Sound { name: gname, hash, bank: 255, range: (160, 430), vol: 1.0, mode: 1, soundmode: 0, group: Some(g), ..Default::default() };
            self.add(snd);
        }
    }

    /// (lane n48) `func_00344910` (CMission::Open's, after the mission's sounds): a multiplayer map's common and hostage
    /// groups, a campaign mission's common groups and its teams' by the mission's number.
    pub fn setup_sound_groups(&mut self, db: &str) {
        let lists: &[&str] = if db.as_bytes().get(1) == Some(&b'p') {
            &["MP_COMMON", "HOSTAGE"]
        } else {
            let n: i32 = db.get(1..).map(|x| x.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()).and_then(|x| x.parse().ok()).unwrap_or(0);
            match n {
                51 => &["SP_COMMON", "BRAVO_SEAL", "ALBANIAN"],
                52 | 53 => &["SP_COMMON", "BRAVO_SAS", "ALBANIAN"],
                61..=63 => &["SP_COMMON", "BRAVO_SEAL", "BRAZILIAN", "HOSTAGE"],
                71..=73 => &["SP_COMMON", "BRAVO_SEAL", "ALGERIAN", "HOSTAGE"],
                81 | 83 => &["SP_COMMON", "BRAVO_SPET", "RUSSIAN"],
                82 => &["SP_COMMON", "BRAVO_SPET", "RUSSIAN", "HOSTAGE"],
                _ => &["SP_COMMON"],
            }
        };
        for l in lists {
            self.load_sound_groups(l);
        }
    }

    /// `CSnd::PlaySoundVolPanPitch(vol, pan, pitch, inst, entity)`: the voice made (or `inst`
    /// reused), or none.
    pub fn play(&mut self, s: usize, vol: f32, pan: i32, pitch: i32, inst: Option<usize>, entity: u32) -> Option<usize> {
        if self.sounds[s].group.is_some() {
            let m = self.pick(s)?;
            return self.play(m, vol, pan, pitch, inst, entity);
        }
        if let Some(l) = self.sounds[s].link {
            self.play(l, vol, pan, pitch, None, 255);
        }
        if !self.bank_ok(s) {
            return None;
        }
        let snd = self.sounds[s].clone();
        if snd.mode == MODE_DIALOG {
            self.remove(entity, true, true, false);
        }
        let v = (self.master_vol * (1024.0f32 * vol * snd.vol)) as i32;
        if snd.hs {
            // offline (theNetwork's byte 1 is 0): the headset's queue
            self.headset_queue(entity, s, (1024.0f32 * vol) as i32);
            return None;
        }
        if snd.oneshot && !snd.streamed {
            let b = self.banks[snd.bank as usize].handle;
            self.send(18, &[b, snd.id, v as u32, pan as u32, pitch as u32, 0]);
            return None;
        }
        let i = match inst {
            Some(i) => {
                self.insts[i].parent = s;
                i
            }
            None => self.acquire(PENDING, s),
        };
        self.insts[i].entity = entity;
        if snd.streamed {
            if self.num_streams >= self.max_vags && snd.priority {
                self.held = Some((s, i, None));
                return Some(i);
            }
            if !self.stream(s, v, pan, i, false) {
                self.insts[i].handle = 0;
                self.release(i);
                return None;
            }
            return Some(i);
        }
        let b = self.banks[snd.bank as usize].handle;
        let h = self.send(17, &[b, snd.id, v as u32, pan as u32, pitch as u32, 0]);
        self.callback_handle(i, h);
        Some(i)
    }

    /// `PlaySound(oneShot, inst, flags)` and the other wrappers: the one-shot flag overridden for
    /// the call.
    pub fn play_as(&mut self, s: usize, oneshot: bool, vol: f32, pan: i32, pitch: i32, inst: Option<usize>, entity: u32) -> Option<usize> {
        let old = self.sounds[s].oneshot;
        self.sounds[s].oneshot = oneshot;
        let r = self.play(s, vol, pan, pitch, inst, entity);
        self.sounds[s].oneshot = old;
        r
    }

    /// `CSnd::CalcVol`.
    fn calc_vol(&self, s: usize, dist: f32, vol: f32) -> i32 {
        let (lo, hi) = (self.sounds[s].range.0 as f32, self.sounds[s].range.1 as f32);
        let att = if dist <= lo {
            1.0f32
        } else if dist <= hi {
            1.0 - (dist - lo) / (hi - lo)
        } else {
            0.0
        };
        (vol * (1024.0f32 * att * self.master_vol)) as i32
    }

    /// `CSnd::CalcVolPan`: (vol, pan, distance).
    pub fn calc_vol_pan(&self, s: usize, pos: [f32; 3], vol: f32) -> (i32, i32, f32) {
        if !self.listener_valid {
            return (0, 0, 0.0);
        }
        let m = &self.listener_inv;
        let p: [f32; 3] = std::array::from_fn(|c| pos[0] * m[0][c] + pos[1] * m[1][c] + pos[2] * m[2][c] + m[3][c]);
        let dist = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        let v = self.calc_vol(s, dist, vol);
        let mut pan = (57.29578f32 * p[0].atan2(-p[2])) as i32;
        if pan < 0 {
            pan += 360;
        }
        (v, pan, dist)
    }

    /// The listener's matrix (CSnd's `m_listener`): its inverse (Vu0MatrixInverseWithUniformScale)
    /// kept for CalcVolPan. `None` takes the listener away.
    pub fn set_listener(&mut self, m: Option<[[f32; 4]; 4]>) {
        self.listener = m;
        if let Some(m) = m {
            // a rotation with a uniform scale: the transpose over the scale squared
            let s2 = m[0][0] * m[0][0] + m[0][1] * m[0][1] + m[0][2] * m[0][2];
            let mut inv = [[0.0f32; 4]; 4];
            for r in 0..3 {
                for c in 0..3 {
                    inv[r][c] = m[c][r] / s2;
                }
            }
            for c in 0..3 {
                inv[3][c] = -(m[3][0] * inv[0][c] + m[3][1] * inv[1][c] + m[3][2] * inv[2][c]);
            }
            inv[3][3] = 1.0;
            self.listener_inv = inv;
        }
    }

    /// `CSnd::PlaySound3D(pos, vol, pitch, inst, entity)`.
    pub fn play_3d(&mut self, s: usize, pos: [f32; 3], vol: f32, pitch: i32, inst: Option<usize>, entity: u32) -> Option<usize> {
        if self.sounds[s].group.is_some() {
            let m = self.pick(s)?;
            return self.play_3d(m, pos, vol, pitch, inst, entity);
        }
        if let Some(l) = self.sounds[s].link {
            self.play_3d(l, pos, vol, pitch, None, 255);
        }
        if !self.bank_ok(s) {
            return None;
        }
        let snd = self.sounds[s].clone();
        let (iv, ipan, _) = self.calc_vol_pan(s, pos, vol * snd.vol);
        if snd.oneshot && iv == 0 {
            return None;
        }
        self.caching = true;
        if snd.mode == MODE_DIALOG {
            self.remove(entity, true, true, false);
        }
        if snd.hs {
            self.headset_queue(entity, s, iv.wrapping_mul(1024));
            return None;
        }
        let v = (self.master_vol * (iv as f32 * snd.vol)) as i32;
        if snd.oneshot && !snd.streamed {
            let b = self.banks[snd.bank as usize].handle;
            self.send(18, &[b, snd.id, v as u32, ipan as u32, pitch as u32, 0]);
            return None;
        }
        let i = match inst {
            Some(i) => {
                self.insts[i].parent = s;
                i
            }
            None => self.acquire(PENDING, s),
        };
        self.insts[i].vol = vol;
        self.insts[i].is3d = true;
        self.insts[i].pos = pos;
        self.insts[i].entity = entity;
        if snd.streamed {
            if self.num_streams >= self.max_vags && snd.priority {
                self.held = Some((s, i, Some(pos)));
                return Some(i);
            }
            if !self.stream(s, v, ipan, i, true) {
                self.insts[i].handle = 0;
                self.release(i);
                return None;
            }
            if snd.ambient {
                self.position_add(i);
                return None;
            }
            return Some(i);
        }
        let b = self.banks[snd.bank as usize].handle;
        let h = self.send(17, &[b, snd.id, v as u32, ipan as u32, pitch as u32, 0]);
        self.callback_handle(i, h);
        if snd.ambient {
            self.position_add(i);
            return None;
        }
        Some(i)
    }

    /// (lane n48) StreamSoundVolPan's file lookups alone (N1's `.VAG`, N2's `.vag`; a music sound's `.VPK`/`.vpk`): whether
    /// either is found -- the stream starts (and the instance is kept) only then.
    pub fn stream_found(&self, s: usize) -> bool {
        let snd = &self.sounds[s];
        let music = snd.soundmode == SOUNDMODE_MUSIC;
        let look = |n: &Option<Vec<u8>>, upper: bool| -> bool {
            let Some(n) = n.as_ref() else { return false };
            let mut f = n.clone();
            f.extend_from_slice(match (music, upper) {
                (true, true) => b".VPK",
                (false, true) => b".VAG",
                (true, false) => b".vpk",
                (false, false) => b".vag",
            });
            let up = f.to_ascii_uppercase();
            self.vag_store.find(&up).is_some() || (self.vag_lang.find(&up).is_some() && self.vag_lang.lsn != 0)
        };
        look(&snd.n1, true) || look(&snd.n2, false)
    }

    /// `CSnd::StreamSoundVolPan`: true when the stream started.
    fn stream(&mut self, s: usize, vol: i32, pan: i32, inst: usize, flag: bool) -> bool {
        let snd = self.sounds[s].clone();
        if snd.oneshot {
            self.insts[inst].terminate_on_finish = true;
        }
        // a dialog stream offline: allowed by data_003DFFA8 (the listener made valid: 1 once
        // PostTick ran) or the sound's PD
        if snd.soundmode == MODE_DIALOG && !self.listener_ever && !snd.pd {
            return false;
        }
        let music = snd.soundmode == SOUNDMODE_MUSIC;
        let look = |g: &Game, n: &Option<Vec<u8>>, upper: bool| -> Option<(u32, u32)> {
            let n = n.as_ref()?;
            let mut f = n.clone();
            let ext: &[u8] = match (music, upper) {
                (true, true) => b".VPK",
                (false, true) => b".VAG",
                (true, false) => b".vpk",
                (false, false) => b".vag",
            };
            f.extend_from_slice(ext);
            let up = f.to_ascii_uppercase();
            if let Some((o, _)) = g.vag_store.find(&up) {
                return Some(((o >> 11) + g.vag_store.lsn, o & 0x7FF));
            }
            if let Some((o, _)) = g.vag_lang.find(&up) {
                return (g.vag_lang.lsn != 0).then(|| ((o >> 11) + g.vag_lang.lsn, o & 0x7FF));
            }
            None
        };
        let f1 = look(self, &snd.n1, true);
        let f2 = look(self, &snd.n2, false);
        if f1.is_none() && f2.is_none() {
            return false;
        }
        self.num_streams += 1;
        let group = if music {
            1
        } else if snd.hq {
            6
        } else if snd.soundmode == MODE_DIALOG {
            2
        } else {
            0
        };
        let mut flags = 0u32;
        if snd.looped {
            flags |= 4;
        }
        if flag && !snd.hs {
            flags |= 2;
        }
        if snd.hq && !self.fade_held {
            self.set_group_vol_temp(1e9, 0.6, [0, 1, 2, 3, 4, 5, -1]);
            self.fade_held = true;
        }
        let (loc1, off1) = f1.unwrap_or((0, 0));
        // the second file's offset is the caller's stack where none was found (the port's
        // 0xFFFF): the port's taken
        let (loc2, off2) = f2.unwrap_or((0, 0xFFFF));
        let words = [
            loc1,
            loc2,
            ((vol as u32) << 16) | (off1 & 0xFFFF),
            ((pan as u32) << 16) | (off2 & 0xFFFF),
            group,
            0,
            0,
            flags,
        ];
        let h = self.send(44, &words);
        self.callback_handle(inst, h);
        true
    }

    /// `CSnd::Open` (the mission's: six stream voices).
    pub fn open(&mut self) {
        self.streaming_active = true;
        self.max_vags = 6;
        self.init_streaming(6);
        self.headset_init_stream();
    }

    /// `snd_InitVAGStreamingEx(n, 0xB000, 0, 1)`: its answer is `gStreamingInited` (not sent again
    /// while inited).
    fn init_streaming(&mut self, n: u32) {
        if !self.streaming_inited {
            self.streaming_inited = self.send(42, &[n, 0xB000, 0, 1]) != 0;
        }
    }

    /// `CSnd::UIOpen`: four stream voices, when VAG streaming is on and none are open.
    pub fn ui_open(&mut self) {
        if self.max_vags == 0 && self.vag_enabled {
            self.streaming_active = true;
            self.max_vags = 4;
            self.init_streaming(4);
        }
    }

    /// `CSnd::Close`.
    pub fn close(&mut self) {
        self.max_vags = 0;
        self.extern_call(0x12C4_E67A, 6);
        self.stop_all_streams();
        // snd_CloseVAGStreaming: only once InitVAGStreamingEx answered (gStreamingInited)
        if self.streaming_inited {
            self.send(53, &[]);
            self.streaming_inited = false;
        }
        self.streaming_active = false;
        self.auto_reverb(2, 0, 240, 3);
        self.reverb_depth = 0;
        self.positions_clear();
        self.headset_reset();
    }

    /// `CSnd::UnloadAllSounds`: every voice stopped, every loaded bank unloaded, every sound
    /// deleted, the XREFs resolved.
    pub fn unload_all(&mut self) {
        self.stop_all_sounds();
        for i in 0..self.banks.len() {
            if self.banks[i].loaded == 1 {
                let h = self.banks[i].handle;
                self.send(6, &[h]);
            }
        }
        self.banks.clear();
        self.sounds.clear();
        self.list.clear();
        self.send(8, &[]);
        self.cur_bank = 0;
        self.cur_id = 0;
        self.ilist.clear();
        self.pool.clear();
        self.insts.clear();
        self.mission = None;
        self.positions_clear();
    }

    /// A mission's sounds loaded (func_00344450, CMission::Open's): the interface's, the music's
    /// and the radio's, the mission's own five files, then a multiplayer map's shared sounds or a
    /// campaign mission's headquarters', ABLE's and its teams' by the mission's number.
    pub fn mission_sounds(&mut self, db: &str) {
        let mp = db.as_bytes().get(1) == Some(&b'p');
        for b in ["HUDUI", "SMUS", "TCM_ECHO"] {
            self.load_sounds(b, b);
        }
        for suf in ["vc", "fx", "am", "svo", "smu"] {
            self.load_sounds(db, &format!("{db}_{suf}"));
        }
        let groups: &[&str] = if mp {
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
            self.load_sounds(b, b);
        }
    }

    /// The headset's `InitStream` (CSnd::Open's, offline: DoExternCall(headset, 0, 61440, 1024,
    /// 22050, 16, 0) as the port's trace shows it).
    pub fn headset_init_stream(&mut self) {
        self.send(76, &[0x12C4_E67A, 0, 61440, 1024, 22050, 16, 0]);
    }

    // ---- the group fade -----------------------------------------------------------------------

    pub fn set_group_vol_temp(&mut self, time: f32, pct: f32, groups: [i32; 7]) {
        if self.fade_time > 0.0 {
            if time > self.fade_time {
                self.fade_time = time;
            }
            return;
        }
        if self.fade_restore < 1.0 {
            self.fade_restore = 1.0;
            self.reset_group_vol_temp(0.0);
        }
        self.fade_pct = pct;
        self.fade_time = time;
        self.fade_group = groups;
        self.fade_restore = 0.0;
        for i in 0..7 {
            if self.fade_group[i] != -1 {
                let vol = self.get_master_volume(self.fade_group[i]);
                let low = (vol as f32 * self.fade_pct) as i32;
                self.fade_new[i] = low;
                self.fade_old[i] = vol;
                self.set_master_volume(self.fade_group[i], low);
            }
        }
    }

    /// `TickGroupVolTemp` (CMenuState::Tick's; PostTick's own step).
    pub fn tick_group_vol_temp(&mut self, dt: f32) {
        if self.fade_time > 0.0 && self.fade_time != 1e9 {
            self.fade_time -= dt;
        } else if self.fade_restore < 1.0 && self.fade_time <= 0.0 {
            self.reset_group_vol_temp(dt);
        }
    }

    fn reset_group_vol_temp(&mut self, dt: f32) {
        self.fade_restore += dt / 5.0;
        if self.fade_restore > 1.0 {
            self.fade_restore = 1.0;
        }
        for i in 0..7 {
            if self.fade_group[i] != -1 {
                let d = (self.fade_old[i] - self.fade_new[i]) as f32;
                let v = d * self.fade_restore;
                self.set_group_vol(self.fade_group[i], (v + self.fade_new[i] as f32) / 1024.0);
            }
        }
        if self.fade_restore >= 1.0 {
            self.fade_pct = 0.0;
            self.fade_time = 0.0;
            self.fade_group = [-1; 7];
        }
    }

    pub fn end_group_vol_temp(&mut self) {
        if self.fade_time != 0.0 || self.fade_time == 1e9 {
            self.fade_restore = 1.0;
            self.reset_group_vol_temp(0.01);
        }
    }

    fn release_group_vol_temp(&mut self) {
        if self.fade_held {
            self.fade_held = false;
            if self.fade_time == 1e9 {
                self.fade_time = 0.01;
            }
        }
    }

    // ---- CSndInstance --------------------------------------------------------------------------

    fn acquire(&mut self, handle: u32, parent: usize) -> usize {
        let i = match self.pool.pop() {
            Some(i) => i,
            None => {
                self.insts.push(Inst::default());
                self.insts.len() - 1
            }
        };
        self.insts[i] = Inst { handle, parent, vol: 1.0, ..Default::default() };
        self.ilist.push(i);
        i
    }

    /// `ReleaseSoundInstance`.
    pub fn release(&mut self, i: usize) {
        if self.insts[i].handle == PENDING {
            self.insts[i].terminate_asap = true;
            self.insts[i].terminate_on_finish = true;
            return;
        }
        if self.pool.contains(&i) {
            return;
        }
        let p = self.insts[i].parent;
        if self.sounds.get(p).is_some_and(|s| s.streamed) {
            self.num_streams -= 1;
            let other = self.ilist.iter().any(|&j| j != i && self.sounds.get(self.insts[j].parent).is_some_and(|s| s.hq));
            if !other {
                self.release_group_vol_temp();
            }
        }
        self.pool.push(i);
        if let Some(k) = self.ilist.iter().position(|&j| j == i) {
            self.ilist.remove(k);
        }
    }

    /// `CSndInstance::Stop`.
    pub fn stop(&mut self, i: usize) {
        let h = self.insts[i].handle;
        if h == PENDING {
            self.insts[i].terminate_asap = true;
            self.insts[i].terminate_on_finish = true;
        } else {
            self.send(21, &[h]);
        }
    }

    /// `CSndInstance::SetVol` (a 2D voice's volume command: CalcVol(vol) with the parent's range
    /// at distance 0).
    pub fn set_vol(&mut self, i: usize, vol: f32) {
        self.insts[i].vol = vol;
        if !self.insts[i].is3d && self.insts[i].handle != PENDING {
            let v = self.calc_vol(self.insts[i].parent, 0.0, vol);
            let h = self.insts[i].handle;
            self.send(27, &[h, v as u32, (-2i32) as u32]);
        }
    }

    pub fn set_pan(&mut self, i: usize, pan: i32) {
        let h = self.insts[i].handle;
        self.send(27, &[h, 0x7FFF_FFFF, pan as u32]);
    }

    pub fn set_pitch(&mut self, i: usize, pitch: i32) {
        let h = self.insts[i].handle;
        self.send(30, &[h, pitch as u32]);
    }

    /// `CSndInstance::FadeOut(time)`: AutoVol to CalcVol(0) over 240 ticks a second, then stop.
    pub fn fade_out(&mut self, i: usize, time: f32) {
        self.insts[i].fade_time = time;
        if self.insts[i].handle != PENDING {
            self.insts[i].vol = 0.0;
            let v = self.calc_vol(self.insts[i].parent, 0.0, 0.0);
            let h = self.insts[i].handle;
            self.send(34, &[h, v as u32, (240.0f32 * time) as i32 as u32, 2]);
        }
    }

    pub fn terminate_on_finish(&mut self, i: usize) {
        self.insts[i].terminate_on_finish = true;
    }

    /// `CSndInstance::Remove(entity, efx, music, all)`.
    pub fn remove(&mut self, entity: u32, efx: bool, music: bool, all: bool) {
        for k in 0..self.ilist.len() {
            let i = self.ilist[k];
            // IsMode is `m_parent ? false : m_parent->m_mode == n` (zsnd.h): false for every voice
            // with a parent -- only `all` stops one
            let _ = (efx, music);
            if self.insts[i].entity == entity && all {
                self.stop(i);
            }
        }
    }

    /// `CSndInstance::Tick`: true when the voice is done.
    fn inst_tick(&mut self, i: usize, dt: f32) -> bool {
        let h = self.insts[i].handle;
        if h == PENDING {
            return false;
        }
        if h == 0 {
            return true;
        }
        if self.insts[i].terminate_asap {
            self.send(21, &[h]);
            self.insts[i].handle = 0;
            return true;
        }
        if self.insts[i].pause_asap {
            self.send(19, &[h]);
            self.insts[i].pause_asap = false;
            return false;
        }
        if self.insts[i].continue_asap {
            self.send(20, &[h]);
            self.insts[i].continue_asap = false;
        }
        if self.insts[i].fade_time > 0.0 {
            self.insts[i].fade_time -= dt;
            if self.insts[i].fade_time <= 0.0 {
                self.send(21, &[h]);
                self.insts[i].handle = 0;
                return true;
            }
        }
        self.insts[i].handle = PENDING;
        let r = if self.insts[i].is3d {
            let p = self.insts[i].parent;
            if self.sounds[p].doppler && self.insts[i].dist != 0.0 {
                *self.refused.entry("doppler").or_default() += 1;
            }
            let (v, pan, dist) = self.calc_vol_pan(p, self.insts[i].pos, self.insts[i].vol);
            self.insts[i].dist = dist;
            self.send(33, &[h, 5, v as u32, pan as u32, 0, 0])
        } else {
            self.send(25, &[h])
        };
        self.insts[i].handle = r as u32;
        false
    }

    /// `CSndInstance::PostTick`: each voice ticked, the finished ones that terminate released.
    pub fn insts_tick(&mut self, dt: f32) {
        let mut done = Vec::new();
        for k in 0..self.ilist.len() {
            let i = self.ilist[k];
            if self.inst_tick(i, dt) && self.insts[i].terminate_on_finish {
                done.push(i);
            }
        }
        for i in done {
            self.release(i);
            if let Some(k) = self.ilist.iter().position(|&j| j == i) {
                self.ilist.remove(k);
            }
        }
        // snd_SendCache, then snd_FlushSoundCommands: the held callbacks
        self.caching = false;
        for (i, h) in std::mem::take(&mut self.held_handles) {
            self.insts[i].handle = h as u32;
        }
    }

    /// A play command's callback (CSndInstance::PlaySoundCallback): the voice's handle, held back
    /// while the commands are cached.
    fn callback_handle(&mut self, i: usize, h: i32) {
        if self.caching {
            self.insts[i].handle = PENDING;
            self.held_handles.push((i, h));
        } else {
            self.insts[i].handle = h as u32;
        }
    }

    /// `CSndInstance::StopAllSounds`: the group fade ended, cmd 24, every voice's handle zeroed and
    /// released.
    pub fn stop_all_sounds(&mut self) {
        self.end_group_vol_temp();
        self.send(24, &[]);
        let all = self.ilist.clone();
        for &i in &all {
            self.insts[i].handle = 0;
        }
        for i in all {
            self.release(i);
        }
        self.insts_tick(0.0);
    }

    /// `CSndInstance::FadeOutAllSounds`: each voice faded over 1.5 s.
    pub fn fade_out_all(&mut self) {
        for k in 0..self.ilist.len() {
            let i = self.ilist[k];
            self.fade_out(i, 1.5);
        }
    }

    /// `CSnd::PostTick`'s sound side: the listener made valid, the group fade, the voices, a held
    /// stream; the music depth (cmd 103) from `depth` when there is a listener (the mission's:
    /// `floor(255 * range(theMission, y)) - 128`, the caller's). The jukebox's tick is the caller's
    /// (between the voices and the held stream).
    pub fn post_tick(&mut self, dt: f32, jukebox: &mut dyn FnMut(&mut Game)) {
        self.listener_valid = true;
        self.listener_ever = true;
        if self.fade_time > 0.0 && self.fade_time != 1e9 {
            self.fade_time -= dt;
        } else if self.fade_restore < 1.0 && self.fade_time <= 0.0 {
            self.reset_group_vol_temp(dt);
        }
        self.insts_tick(dt);
        jukebox(self);
        if self.num_streams < self.max_vags
            && let Some((s, i, pos)) = self.held.take()
        {
            match pos {
                Some(p) => self.play_3d(s, p, 1.0, 0, Some(i), 255),
                None => self.play(s, 1.0, 0, 0, Some(i), 255),
            };
        }
    }

    /// The music depth's cmd 103 (`func_003402F0(2, depth)`), clamped as PostTick does.
    pub fn music_depth(&mut self, depth: f64) {
        let d = (depth.floor() + -128.0) as i32;
        let d = d.clamp(-128, 127);
        self.cmd103(2, d as i8);
    }
}

/// (lane snd6) The mission's side of the sound code: zsnd_positions.cpp's tracker, LoadReverbs,
/// CSnd::PostTick with a listener (the room's reverb, the listener's inverse, the positions' tick,
/// the music depth) and the voices paused and continued (the films', the pause menu's, the mission
/// cameras' by mode).
impl Game {
    /// `m_listenermatrix.Transform(p)`: a row vector through the listener's inverse.
    fn to_listener(&self, p: [f32; 3]) -> [f32; 3] {
        let m = &self.listener_inv;
        std::array::from_fn(|c| p[0] * m[0][c] + p[1] * m[1][c] + p[2] * m[2][c] + m[3][c])
    }

    /// Whether a record's position lies within 1.15 of its sound's far range of the listener.
    fn position_heard(&self, k: usize) -> bool {
        let p = &self.positions[k];
        let d = self.to_listener(p.pos);
        let r = 1.15f32 * (self.sounds[p.sound].range.1 as u16 as i32) as f32;
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < r * r
    }

    /// `func_0034C2F0`: a voice's sound and place recorded once (an AMBIENT sound's PlaySound3D),
    /// listed in range, and the update run at once with two seconds.
    pub fn position_add(&mut self, i: usize) {
        let (sound, pos) = (self.insts[i].parent, self.insts[i].pos);
        if self.positions.iter().any(|p| p.sound == sound && p.pos == pos) {
            return;
        }
        self.positions.push(SndPos { pos, sound, inst: Some(i) });
        self.pos_in_range.push(self.positions.len() - 1);
        self.positions_tick(2.0);
    }

    /// `func_0034BEC0(dT)`: every two seconds of the countdown, the voices in range now out of it
    /// stopped and released, and every record out of range now within it played again in 3D.
    pub fn positions_tick(&mut self, dt: f32) {
        self.pos_countdown -= dt;
        if self.pos_countdown > 0.0 {
            return;
        }
        self.pos_countdown = 2.0;
        let mut dropped = vec![];
        for k in 0..self.pos_in_range.len() {
            let p = self.pos_in_range[k];
            if let Some(i) = self.positions[p].inst
                && !self.position_heard(p)
            {
                self.stop(i);
                self.positions[p].inst = None;
                self.release(i);
                dropped.push(p);
            }
        }
        for p in dropped {
            if let Some(k) = self.pos_in_range.iter().position(|&x| x == p) {
                self.pos_in_range.remove(k);
            }
        }
        for p in 0..self.positions.len() {
            if !self.pos_in_range.contains(&p) && self.position_heard(p) {
                let (s, pos) = (self.positions[p].sound, self.positions[p].pos);
                self.positions[p].inst = self.play_3d(s, pos, 1.0, 0, None, 255);
                self.pos_in_range.push(p);
            }
        }
    }

    /// `func_0034BE10`: every record dropped (CSnd::Close, UnloadAllSounds).
    pub fn positions_clear(&mut self) {
        self.positions.clear();
        self.pos_in_range.clear();
    }

    /// `CSnd::LoadReverbs(mission.rdr)`: IndoorReverb's and OutdoorReverb's items, each Depth as
    /// `(int)(32767 * depth)` and Seconds as `(int)(240 * seconds)`; the rooms forgotten.
    pub fn load_reverbs(&mut self, rdr: &gamez::rdr::Value) {
        let list = |tag: &[u8]| -> Vec<(i32, i32)> {
            let Some(l) = gamez::rdr::findtag(rdr, tag).and_then(|t| t.value()) else { return vec![] };
            if l.ty != gamez::rdr::ARRAY {
                return vec![];
            }
            l.items()
                .iter()
                .map(|it| {
                    let (mut d, mut t) = ([0.0f32], [0.0f32]);
                    gamez::rdr::find_real(it, b"Depth", &mut d);
                    gamez::rdr::find_real(it, b"Seconds", &mut t);
                    ((32767.0f32 * d[0]) as i32, (240.0f32 * t[0]) as i32)
                })
                .collect()
        };
        self.reverbs_in = list(b"IndoorReverb");
        self.reverbs_out = list(b"OutdoorReverb");
        self.room_in = -1;
        self.room_out = -1;
    }

    /// The reverb of the room the camera is in (PostTick's, with a listener).
    fn room_reverb(&mut self, room: i32, inside: bool) {
        let (cur, table) = if inside { (self.room_in, &self.reverbs_in) } else { (self.room_out, &self.reverbs_out) };
        if room <= -1 || (cur == room && cur != -1) {
            return;
        }
        let entry = table.get(room as usize).copied();
        if inside {
            self.room_in = room;
            self.room_out = -1;
        } else {
            self.room_out = room;
            self.room_in = -1;
        }
        match entry {
            None => {
                if self.has_reverb {
                    self.auto_reverb(2, 0, 240, 3);
                    self.reverb_depth = 0;
                    self.has_reverb = false;
                    self.room_in = -1;
                    self.room_out = -1;
                }
            }
            Some((depth, time)) => {
                self.auto_reverb(2, depth, time, 3);
                self.reverb_depth = depth;
                self.has_reverb = true;
            }
        }
    }

    /// `CSnd::PostTick(dT)` in a mission: the listener made valid; with a listener the room's
    /// reverb and the listener's inverse; the group fade, the voices, the jukebox (the caller's), a
    /// held stream, the positions' tick and, with a listener, the music depth (cmd 103) from its
    /// height through the elevation's bounds. The vocal queue and the headset's tick send nothing
    /// here.
    pub fn post_tick_world(&mut self, dt: f32, w: &World, jukebox: &mut dyn FnMut(&mut Game)) {
        self.listener_valid = true;
        self.listener_ever = true;
        if let Some(m) = w.listener {
            self.room_reverb(w.room, w.inside);
            self.set_listener(Some(m));
        }
        if self.fade_time > 0.0 && self.fade_time != 1e9 {
            self.fade_time -= dt;
        } else if self.fade_restore < 1.0 && self.fade_time <= 0.0 {
            self.reset_group_vol_temp(dt);
        }
        self.insts_tick(dt);
        jukebox(self);
        if self.num_streams < self.max_vags
            && let Some((s, i, pos)) = self.held.take()
        {
            match pos {
                Some(p) => self.play_3d(s, p, 1.0, 0, Some(i), 255),
                None => self.play(s, 1.0, 0, 0, Some(i), 255),
            };
        }
        self.positions_tick(dt);
        if let Some(m) = w.listener {
            // func_002ACA30: where the height lies in the bounds (put in order first), 0 to 1
            let (mut top, mut bottom) = w.elevation;
            if top < bottom {
                std::mem::swap(&mut top, &mut bottom);
            }
            let x = m[3][1];
            let f = if !(x <= top) {
                1.0f32
            } else if x < bottom {
                0.0
            } else if top - bottom != 0.0 {
                (x - bottom) / (top - bottom)
            } else {
                0.5
            };
            self.music_depth((255.0f32 * f) as f64);
        }
        self.vocal_tick(dt);
        self.headset_tick();
    }

    /// `Headset::Queue(id, sound, vol)`: the sound queued in the last free entry; a mode-2 or 3
    /// sound drops the channel's older entries.
    pub fn headset_queue(&mut self, id: u32, s: usize, vol: i32) -> bool {
        let h = &mut self.headset;
        if h.free.is_empty() {
            return false;
        }
        let (mode, bit6) = (self.sounds[s].mode, self.sounds[s].pd);
        if !h.b && mode != 3 && !bit6 {
            return true;
        }
        let idx = h.free.pop().unwrap();
        h.entries[idx] = (id, s, vol);
        h.queue.push(idx);
        if mode == 2 {
            self.headset_remove(id, true, false);
        } else if mode == 3 {
            self.headset_remove(id, true, true);
        }
        true
    }

    /// `Headset::Remove(id, a, b)`.
    pub fn headset_remove(&mut self, id: u32, a: bool, b: bool) {
        let sounds = &self.sounds;
        let h = &mut self.headset;
        let mut k = 0;
        while k < h.queue.len() {
            let idx = h.queue[k];
            let (eid, es, _) = h.entries[idx];
            let m = sounds.get(es).map_or(0, |x| x.mode);
            if eid == id && ((a && m == 1) || (b && m == 2)) {
                h.queue.remove(k);
                h.free.push(idx);
            } else {
                k += 1;
            }
        }
        let m = h.sound.and_then(|x| sounds.get(x)).map(|x| x.mode);
        if h.c == id && ((a && m == Some(1)) || (b && m == Some(2))) && matches!(h.state, 0..=2) {
            h.stop = true;
        }
    }

    /// `Headset::IsQueued(sound)` (a sound group's members not kept here).
    pub fn headset_is_queued(&self, s: Option<usize>) -> bool {
        let Some(s) = s else { return false };
        // (lane n48) a group's members first (GetNumSounds / GetSound)
        if let Some(g) = self.sounds[s].group.as_ref()
            && g.members.iter().any(|&m| self.headset_is_queued(Some(m)))
        {
            return true;
        }
        let h = &self.headset;
        h.queue.iter().any(|&i| h.entries[i].1 == s) || (h.sound == Some(s) && matches!(h.state, 0..=2))
    }

    /// `Headset::Flush` (CCinematicState::Init): offline, the queue emptied and `m_b` set.
    pub fn headset_flush(&mut self) {
        let h = &mut self.headset;
        while !h.queue.is_empty() {
            let idx = h.queue.remove(0);
            let (c, s, v) = h.entries[idx];
            h.c = c;
            h.sound = Some(s);
            h.vol = v;
            h.free.push(idx);
        }
        h.b = true;
    }

    /// (lane n50) `Headset::Interrupt` (the player's offline OnDeath): `m_b` cleared, and the sound it holds -- neither
    /// dialog (mode 3) nor bit 6 -- stopped at the next tick (`m_stop`). A stopped stream answers false to IsQueued,
    /// so the voice queue's next entry plays then.
    pub fn headset_interrupt(&mut self) {
        let h = &mut self.headset;
        h.b = false;
        if let Some(s) = h.sound
            && self.sounds.get(s).is_some_and(|x| x.mode != 3 && !x.pd)
        {
            h.stop = true;
        }
    }

    /// `Headset::Reset` (CSnd::Close's).
    pub fn headset_reset(&mut self) {
        let h = &mut self.headset;
        h.inst = None;
        h.stop = false;
        h.b = true;
        h.state = 3;
        h.c = 0;
        h.sound = None;
        h.vol = 0;
    }

    /// `Headset::DisconnectedTick`: the voice of a finished or stopped request let go; once idle the
    /// next entry dequeued and -- no device is found offline -- streamed on a voice of its own
    /// (StreamSoundVolPan(vol, 0, voice, 0)).
    pub fn headset_tick(&mut self) {
        let mut ready = false;
        if self.headset.state == 4 {
            self.headset.inst = None;
            self.headset.state = 3;
        }
        if self.headset.state == 3 {
            ready = true;
        } else if self.headset.state == 1 {
            if let Some(i) = self.headset.inst
                && self.headset.stop
            {
                self.stop(i);
                self.release(i);
                self.headset.inst = None;
                self.headset.stop = false;
                self.headset.state = 3;
            } else if let Some(i) = self.headset.inst
                && self.insts[i].handle == 0
            {
                self.release(i);
                self.headset.inst = None;
                self.headset.state = 3;
            }
        }
        if !ready || self.headset.queue.is_empty() {
            return;
        }
        let idx = self.headset.queue.remove(0);
        self.headset.free.push(idx);
        let (c, s, v) = self.headset.entries[idx];
        self.headset.c = c;
        self.headset.sound = Some(s);
        self.headset.vol = v;
        let (mode, bit6) = (self.sounds[s].mode, self.sounds[s].pd);
        if !self.headset.b && mode != 3 && !bit6 {
            self.headset.state = 3;
            self.headset.inst = None;
            return;
        }
        let i = self.acquire(PENDING, s);
        self.headset.inst = Some(i);
        if !self.stream(s, v, 0, i, false) {
            self.insts[i].handle = 0;
            self.release(i);
            self.headset.inst = None;
            self.headset.state = 3;
            return;
        }
        self.headset.state = 1;
    }

    /// `func_003428F0(sound, id, pos, delay, vol)`: an entry on the vocal queue.
    pub fn vocal_add(&mut self, s: usize, id: u32, pos: Option<[f32; 3]>, delay: f32, vol: f32) {
        if self.vocal.queue.len() >= 80 {
            return;
        }
        self.vocal.queue.push(VocalEntry { sound: s, delay, vol, id, pos });
    }

    /// `CSndVocalQueue::Remove(id)`.
    pub fn vocal_remove(&mut self, id: i32) {
        if self.vocal.id == id {
            self.vocal_stop();
        }
        self.vocal.queue.retain(|e| e.id as i32 != id);
    }

    /// `CSndVocalQueue::Stop`.
    pub fn vocal_stop(&mut self) {
        if let Some(i) = self.vocal.inst.take() {
            self.stop(i);
        }
        self.vocal.sound = None;
        self.vocal.id = -1;
    }

    fn vocal_play_next(&mut self) {
        loop {
            let Some(e) = self.vocal.queue.first().cloned() else { return };
            let can = match e.pos {
                Some(p) => self.calc_vol_pan(e.sound, p, 1.0).0 != 0,
                None => true,
            };
            if e.delay <= 0.0 || !can {
                self.vocal.queue.remove(0);
                continue;
            }
            let inst = match e.pos {
                Some(p) => self.play_3d_as(e.sound, p, false, e.vol, 0, None, e.id),
                None => self.play(e.sound, e.vol, -1, 0, None, e.id),
            };
            self.vocal.inst = inst;
            self.vocal.sound = None;
            self.vocal.queue.remove(0);
            if inst.is_some() || self.headset_is_queued(Some(e.sound)) {
                self.vocal.id = e.id as i32;
                self.vocal.sound = Some(e.sound);
                return;
            }
        }
    }

    /// `CSndQueue::Tick(dT)`.
    pub fn vocal_tick(&mut self, dt: f32) {
        if let Some(i) = self.vocal.inst {
            if self.insts[i].handle == 0 {
                self.release(i);
                self.vocal.inst = None;
                self.vocal.sound = None;
            }
        } else if !self.vocal.queue.is_empty() && !self.headset_is_queued(self.vocal.sound) {
            self.vocal_play_next();
        }
        for e in self.vocal.queue.iter_mut() {
            e.delay -= dt;
            if e.delay < 0.0 {
                e.delay = 0.0;
            }
        }
    }

    /// `PlaySound3D(pos, oneShot, vol, pitch, inst, id)`: the one-shot flag overridden for the call.
    pub fn play_3d_as(&mut self, s: usize, pos: [f32; 3], oneshot: bool, vol: f32, pitch: i32, inst: Option<usize>, entity: u32) -> Option<usize> {
        let old = self.sounds[s].oneshot;
        self.sounds[s].oneshot = oneshot;
        let r = self.play_3d(s, pos, vol, pitch, inst, entity);
        self.sounds[s].oneshot = old;
        r
    }

    /// `data_003DFFA8` as the menus' PostTicks leave it (1): for a mission started without the
    /// front end's frames run here.
    pub fn menus_ticked(&mut self) {
        self.listener_ever = true;
    }

    /// `CSnd::m_listenerIsValid = false` (CMission::Start, after CSnd::Open; CMission::Close).
    pub fn invalidate_listener(&mut self) {
        self.listener_valid = false;
    }

    /// `CSndInstance::PauseAllSounds()` (0x346740: the films' CCinematicState::Init, the pause
    /// menu): cmd 22 with -1.
    pub fn pause_all(&mut self) {
        self.send(22, &[0xFFFF_FFFF]);
    }

    /// `CSndInstance::ResumeAllSounds()` (0x3466F0): cmd 23 with -1.
    pub fn resume_all(&mut self) {
        self.send(23, &[0xFFFF_FFFF]);
    }

    /// `CSndInstance::PauseAllSounds(mode)`: each voice of the sound mode paused (PauseVoice: its
    /// PauseSound, or the pause queued while its play command waits). The headset's pause sends
    /// nothing here.
    pub fn pause_mode(&mut self, mode: u8) {
        for k in 0..self.ilist.len() {
            let i = self.ilist[k];
            if self.sounds.get(self.insts[i].parent).is_some_and(|s| s.soundmode == mode) {
                self.insts[i].forced_loop = true;
                if self.insts[i].handle == PENDING {
                    self.insts[i].continue_asap = false;
                    self.insts[i].pause_asap = true;
                } else {
                    let h = self.insts[i].handle;
                    self.send(19, &[h]);
                }
            }
        }
    }

    /// `CSndInstance::ResumeAllSounds(mode)`: each paused voice of the mode continued.
    pub fn resume_mode(&mut self, mode: u8) {
        for k in 0..self.ilist.len() {
            let i = self.ilist[k];
            if self.sounds.get(self.insts[i].parent).is_some_and(|s| s.soundmode == mode) && self.insts[i].forced_loop {
                if self.insts[i].handle == PENDING {
                    if self.insts[i].pause_asap {
                        self.insts[i].pause_asap = false;
                    } else {
                        self.insts[i].continue_asap = true;
                    }
                } else {
                    let h = self.insts[i].handle;
                    self.send(20, &[h]);
                }
            }
        }
    }
}

/// A server shared with whoever mixes it (the viewer's audio thread, a WAV writer).
impl<D: crate::Disc + Send> Iop for std::sync::Arc<std::sync::Mutex<crate::Server<D>>> {
    fn command(&mut self, no: i32, words: &[u32]) -> i32 {
        self.lock().unwrap().command(no, words).unwrap_or(0)
    }
    fn load_by_loc(&mut self, lsn: u32, offset: u32) -> u32 {
        self.lock().unwrap().load_by_loc(lsn, offset).unwrap_or(0)
    }
}

/// A call as the comparison sees it: (field, kind, words with the host's pointers masked).
pub fn key(r: &Rec) -> Option<(u32, i32, Vec<u32>)> {
    match r {
        Rec::Cmd { field, no, words, .. } => {
            let mut w = words.clone();
            // StartSoundSystem's status block and StreamSafeCdRead's buffer: EE (host) addresses
            if *no == 0 && !w.is_empty() {
                w[0] = 0;
            }
            if *no == 56 && w.len() > 2 {
                w[2] = 0;
            }
            Some((*field, *no, w))
        }
        Rec::LoadLoc { field, lsn, offset, .. } => Some((*field, -3, vec![*lsn, *offset])),
        Rec::LoadName { field, offset, .. } => Some((*field, -2, vec![*offset])),
        Rec::Mix { .. } => None,
    }
}

/// A call's result (a bank load's handle).
pub fn result(r: &Rec) -> i64 {
    match r {
        Rec::Cmd { result, .. } => *result as i64,
        Rec::LoadLoc { bank, .. } | Rec::LoadName { bank, .. } => *bank as i64,
        Rec::Mix { .. } => 0,
    }
}

/// Two runs' calls compared in order: how many lead equal (key and result) and the first that
/// differs (index, the port's, ours).
pub fn compare(port: &[Rec], ours: &[Rec]) -> (usize, Option<(usize, Option<Rec>, Option<Rec>)>) {
    let p: Vec<&Rec> = port.iter().filter(|r| key(r).is_some()).collect();
    let o: Vec<&Rec> = ours.iter().filter(|r| key(r).is_some()).collect();
    for i in 0..p.len().max(o.len()) {
        match (p.get(i), o.get(i)) {
            (Some(a), Some(b)) if key(a) == key(b) && result(a) == result(b) => continue,
            (a, b) => return (i, Some((i, a.map(|x| (*x).clone()), b.map(|x| (*x).clone())))),
        }
    }
    (p.len(), None)
}
