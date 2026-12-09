//! A map viewer on the client's frame pipeline: the world loaded off the disc (`gamez`), each
//! frame's packets built (`pkt`), run through VU1 on the game's own microcode (`vu`, started from
//! the disc by `client::vu1init`), the XGKICKs into the GS (`gs`) drawn on the GPU (`render`),
//! and the displayed buffer -- DISPFB2/DISPLAY2 as zVid_Swap leaves them -- shown in a window.
//!
//! ```text
//! cargo run --release -p viewer                        # the front end (from the boot screen) in a window
//! cargo run --release -p viewer -- --fe-script "wait 3 tap down shot tap cross wait 4" [--out DIR]
//!                                                       # headless: the menus driven, PNGs written
//! cargo run --release -p viewer -- MP1                  # a map in a window
//! cargo run --release -p viewer -- --list               # the maps on the disc
//! cargo run --release -p viewer -- M51 --shot cam.json out.png   # headless: one frame to a PNG
//! cargo run --release -p viewer -- MP1 --bench 60       # headless: 60 frames timed
//! ```
//!
//! The world's geometry is drawn by the native renderer (`client::native`, render's `vs_native`: the batches
//! VU1 would transform, transformed and drawn without it -- within 8 of the exact path on every map, 26 of 34
//! identical); `--exact-gs` draws every batch through VU1 and the GS model instead (the path the image test and
//! `identity.sh` hold to the port).
//!
//! The frame is RenderWorld's whole (`Pipeline::world_frame`, held to op 17: the grid's cells and
//! clutter, the entities in ring order from the camera, the landmarks, the alpha pass in depth order
//! with its own texture list). The disc: `$SOCOM_ISO`, else `run/socom.iso`. `VIEW_OP15=1`: op 15's
//! walk instead (every atom, no cells or clutter); with it `VIEW_NO_CULL=1` drops RenderNode's FOV
//! cull (op 15's flags 2, as the end-to-end test walks). Controls: W/S forward/back, A/D left/right,
//! Space/C up/down (Shift: 4x faster), the mouse with the left button held (or the arrow keys)
//! turns, `[` / `]` the previous / next map, P prints the camera as `--shot` JSON, F12 saves a
//! PNG to `~/.cache/socom-view/`, Esc quits. The SEALs (`chars.rs`): N spawns one ahead, T /
//! Shift+T cycles its type, M / Shift+M the last one's animation, `,` / `.` scrubs its time, K
//! plays it. `--seal TYPE[:ANIM[:T]]` (with `--shot`) spawns one before the frames.
//!
//! The front end (`fe.rs`): the menus as `ui::fe` runs them and `client::front` draws them, from
//! the boot screen (dlgIntroScreen; `FE_START=dlgMenu.rdr` the main menu); the arrows the d-pad, Enter / X cross, Backspace / T triangle, C circle, S
//! square, F1 start; a gamepad by position (`pad.rs`). DEPLOY hands its mission's map to the map
//! mode. `--fe-script` writes its PNGs to `~/.cache/socom-fe/rust/` (or `--out DIR`).
//!
//! `cam.json`: `{"eye": [x, y, z], "yaw": degrees, "pitch": degrees, "regions": n}` (yaw 0
//! looks along +z, pitch up; regions the bit mask the camera may see, default all; any key may
//! be left out: the map's default camera then supplies it).
//!
//! Textures: the texture manager (`texmgr`, CTexManager) behind the pipeline's seam
//! (`client::textures::TexMgr`): the world's buffer loaded on PATH3 and its selects rewritten
//! as RenderWorld's FIFO commands do. `--untextured` draws every primitive with TME off (its
//! vertex colour, Gouraud, fog and blend as the GS has them); `--no-texmgr` runs without the
//! manager (a draw samples GS memory as it stands where Read's TEX0 points: mostly nothing).

// (lane n23) the live harness (`--vlan`): vlan_join's code as a module; its `oracle::` the disc's (the crate under
// another name: this crate has a feature called `oracle`)
extern crate oracle_disc as oracle;
#[allow(dead_code)]
#[path = "../../ui/examples/vlan_join.rs"]
mod vlan_join;
mod netgame;
mod lanremote;
mod aibody;
mod chars;
mod collide;
mod combat;
mod fe;
mod hear;
mod follow;
mod hud;
mod lod;
mod mission;
mod pad;
mod diverge;
mod padrec;
mod play;
mod msound;
mod sound;
mod tlist;
mod world;

use client::camera::Fly;
use client::pipeline::{FrameStats, Pipeline};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Nanoseconds spent in the GPU back end's kick (the rest of the GS stage is the CPU GS).
static HOOK_NS: AtomicU64 = AtomicU64::new(0);
/// Nanoseconds of the stages run on the GS thread after a frame (`Pipeline::after_gs`): the
/// GPU waited for (`--bench --nosync`), the present (the window).
static SYNC_NS: AtomicU64 = AtomicU64::new(0);
static PRESENT_NS: AtomicU64 = AtomicU64::new(0);
/// (lane loop2) F11: the next presented frame read back off the window's surface texture (what the window is
/// handed: the blit's output) into `shots_dir()` -- the window checked where the display cannot be photographed
/// (Xvfb: no DRI3, lavapipe presents black)
/// zvid_fade at rest: the picture alone (PMODE 0x62)
const NO_FADE: [u32; 4] = [0, 0, 0, 255];
static GRAB: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct Scene {
    files: gamez::files::Files,
    ovl: overlay::Overlays,
    maps: Vec<String>,
    map: usize,
    engine: gamez::world::Engine,
    world: Option<gamez::world::World>,
    pipe: Pipeline,
    /// The GPU back end: the GS's kick hook draws with it on the GS thread
    /// (`Pipeline::set_threaded`), this thread between frames once settled.
    gpu: Arc<Mutex<render::GpuGs>>,
    grey: bool,
    texmgr: bool,
    regions: u32,
    /// TexBufParams' boundary as the last map's load left it
    boundary: Option<f32>,
    /// The next load is the mission's from the front end (DEPLOY): dyntex.rdr not read.
    from_menus: bool,
    /// (lane pplayer8) DEPLOY's loadout, when the run came through the front end: the record-free
    /// `--play`'s player takes UiVehicles[0]'s (UiCharType1) from it instead of [`PLAY_LOADOUT`].
    deploy_loadout: Vec<ui::fe::Loadout>,
    /// The record's frame being drawn (`mission_fields`): its tick state.
    rec_frame: Option<mission::Frame>,
    /// The SEALs spawned into the world (`chars.rs`): None until the map's characters are read.
    chars: Option<chars::Chars>,
    /// The HUD's draws from the record's `[hd]` leaves (`hud.rs`).
    hud: hud::Hud,
    /// (lane hud) `--play`'s computed HUD leaves for the next frame (`hud::Hud::play_leaves`).
    hud_leaves: Option<Vec<mission::HudLeaf>>,
    /// (lane pworld10) the pop-ups opened so far (the log's)
    popups_seen: usize,
    /// (lane pworld10) the mission read a weapon_overrides primary or secondary (HandleNewZoom's `scoped`)
    weapon_overrides: bool,
    /// The mission's AI maps (`sim::aimap`: the shade's GetInterpolatedShadow), read at the load.
    aimaps: Option<sim::aimap::AiMaps>,
    /// (lane aibody3) the sensor rays' frame: the frame's dT, mission.rdr's vision and SensorTick's constants, the
    /// map's materials (func_0060B120's opacities), the world's light grid (EntityLight)
    sn4_dt: f32,
    /// (lane pplayer20) the video thread's brightness ring with no record (`live_post`): the sixteen samples
    /// (data_004A4560), the newest's place (data_004A45A0), the grid's phase (data_004B45D0, data_004B45D8)
    post_ring: ([f32; 16], i32, i32, i32),
    /// (lane vu1native) the last frame's sample on its way from the GS thread: its ring slot, the answer
    post_pending: Option<(i32, std::sync::mpsc::Receiver<PostSample>)>,
    /// (lane vu1native) PP20_POST_VERIFY=1: the samples checked against the settled read so far
    post_verified: u32,
    /// (lane pplayer17) `--pad-rec`: every SEAL ticks once a frame on the frame's dT (the port record's), not 1/60
    replay_dt: bool,
    /// (lane aibody7) the player's view as its PreTick reads it: the camera's matrix (its last SetMatrix: the previous
    /// frame's; None without the game camera), m_zoom_range, IsUsingItem(190) (the binoculars or a scope)
    pview: Option<(Option<[f32; 16]>, f32, bool)>,
    /// (lane snd6) the mission's sound (`msound`), when asked for
    msound: Option<msound::MissionSound>,
    /// (lane aibody7) theMission's m_ai_active_limit / m_ai_unsnoozable_limit (mission.rdr)
    snooze_limits: Option<(i32, i32)>,
    /// (lane n50) theMission's ai_params.recycle_time (a corpse's time in the target lists)
    recycle_time: Option<f32>,
    /// (lane n50) HandleBloodDrip's m_blooddriptexhandles' count (None: decals.rdr not read)
    blood_textures: Option<usize>,
    sight_k: Option<(sim::sight::Vision, sim::vis::Consts)>,
    sight_mats: Option<sim::material::Materials>,
    light_grid: Option<pkt::frame::LightGrid>,
    /// Each SEAL's node place on the frame before (the shade's m_posW: PostCheckDIDown runs before
    /// the frame's move reaches the node).
    seal_prev: std::collections::HashMap<String, [f32; 3]>,
    /// The water ripples (lane M7), made from the MZANIM at the mission's start.
    ripples: Option<client::tick::Ripples>,
    /// The record carries `[ms] Wt` lines (the ripples' ticks).
    rec_has_wt: bool,
    /// The mission's ZAnim (lane M9: client::mzanim), the record's walks, the next to run, and
    /// the post effect's colour its tick left for the frame (mode, rgba, the register's halves).
    mz: Option<client::mzanim::Mission>,
    /// (lane loop2) The mission played again (the exit screen's ReplayMission, the pause menu's restart): the stream
    /// and the valves the next start takes (`Scene::replay_state`).
    replay: Option<Replay>,
    /// (lane n29) a LAN record's online game valves (`lanremote::online_valves`): the mission's ZAnim starts with them
    lan_valves: Vec<ui::exec::Valve>,
    /// (lane n35) this side the LAN round's client (`lanremote::online_valves`): its team valves the host's game object's
    lan_client: bool,
    /// (lane n35) the LAN round's CZNetGame (`netgame`), and on a client the game objects the harness received by frame
    net_game: Option<netgame::NetGame>,
    /// (lane n35) the player as made at the round's start and the spawn's matrix: what RemoteRespawn makes again
    respawn_c: Option<(sim::play::Created, Option<[f32; 16]>)>,
    lan_game: Option<std::sync::mpsc::Receiver<(usize, Vec<u8>)>>,
    /// (lane n41) the record path's game object by the frame that reads it (`lanremote::record_objects`), oldest first
    rec_game: std::collections::VecDeque<(usize, Vec<u8>)>,
    /// (lane loop2) CCoreState::Tick's `hide`: the camera's entity (the player) taken out of RenderWorld while the
    /// camera is in first person (`m_camera_mode == 3`) -- the world child to hide, set by each play frame.
    hide_child: Option<usize>,
    /// (lane ai5) the AI SEALs' world children whose nodes their controllers hold off (`Ctl::node_active`: the suspended
    /// state's Tick, CAiSSuspended flag 1 -- a film's SetAiEnabled(false) -- and `Ctl::entity_on`: SetSleeping), set by
    /// each play frame and taken out of RenderWorld
    hide_off: Vec<usize>,
    /// Lane pworld5: the `--mission` AI SEALs' bodies computed with no record (`aibody.rs`).
    ai_bodies: Option<aibody::Bodies>,
    /// Lane combat: `--play`'s shots at the mission's SEALs (`combat.rs`).
    combat: Option<combat::Combat>,
    /// lane ai9: the Navy SEALs following the player, their bodies driven by their controllers
    followers: Vec<follow::Follower>,
    /// (lane ai31) each vehicles.rdr entry's `display` by its name (CVehicleRdrEntry: SetDisplayName at LoadVehicles)
    /// -- the dead HUD's killer line
    displays: std::collections::HashMap<Vec<u8>, Vec<u8>>,
    followers_tried: bool,
    /// (lane aibody) UpdateLODFlags live
    lod: lod::LodLive,
    /// (lane aibody) the enemies' drives this frame (lane ai15 fills it: census -> throttles, stance, fudges)
    #[allow(dead_code)]
    pub(crate) enemy_drive: std::collections::HashMap<usize, follow::Drive>,
    /// (lane aifirst) each controller's PreTick answer as the frame's PreTickAll saw it, before the walk (`followers_pre`):
    /// (held by the suspended arm, asleep or dozing or held, dozing under the suspended state) -- CZSealBody::PreTick's
    /// m_doPostTick, which the body's Tick obeys though the walk (priority 3.0, after PreTick's 1.0) puts it to sleep
    pub(crate) pre_sleep: Option<(Vec<bool>, Vec<Option<bool>>, Vec<bool>)>,
    /// (lane aiframe1) the controllers' outs this frame's walk dropped after their PreTick made them (StopThrottles: a
    /// film's SetAiEnabled(false), a snooze's push) -- CZSealBody::PreTick (1.0) took the throttles before the walk
    /// (3.0) zeroed them: the body's frame runs on them (`world_tick` fills it, `followers_tick` takes it)
    pub(crate) walk_stopped: std::collections::BTreeMap<usize, sim::followai::Out>,
    ab: follow::AbCounts,
    /// lane ai13: CollidePlayers live (`collide.rs`)
    collide: follow::CollideState,
    /// lane sense4: the target lists live (`tlist.rs`; None: no free walk or the turrets not read)
    tlive: Option<tlist::Live>,
    /// (lane n26) a LAN round's remote SEAL (`--pad-rec` with PADREC_REMOTE)
    lanr: Option<lanremote::Live>,
    /// (lane n33) the Hits the live harness's receiving half handed HitPacketHandler, by the frame that sees them
    /// (`vlan_join::HitSink`), and those numbered past the frame taken so far
    lan_hits: Option<(std::sync::mpsc::Receiver<(usize, Vec<net::app::Msg>)>, Vec<(usize, Vec<net::app::Msg>)>)>,
    /// (lane n35) the Push Blends the live harness's receiving half took in (`vlan_join::BlendSink`), numbered as the Hits,
    /// and those numbered past the state the remote's frame took so far
    lan_blends: Option<(std::sync::mpsc::Receiver<(usize, Vec<net::app::PushBlend>)>, Vec<(usize, Vec<net::app::PushBlend>)>)>,
    /// (lane ai18) each placed AI's SEAL_AI_PARAMS trigger by name (`sim::mstart::made` over its making's draws)
    ai_trig: std::collections::HashMap<Vec<u8>, Result<sim::airand::Trigger, String>>,
    /// (lane aifirst) each placed SEAL's TeleportTo quaternion (LoadVehicle's GetDirQuat: the turn, then turned half
    /// round -- w negative on most), by name: the body's m_quat as made, which the node's matrix only loses (ToQuat of
    /// it answers the other sign, rounded otherwise)
    census_quat: std::collections::HashMap<Vec<u8>, [f32; 4]>,
    /// (lane ai4) each placed SEAL's first blink wait (CBlink's constructor: `2 + 6 r`, `mstart::made`), by name
    pub(crate) blink_made: std::collections::HashMap<String, f32>,
    /// (lane aifirst) `--pad-rec`'s draws before the mission (`padrec::pre_draws`) and, once found, how many of them come
    /// before LoadVehicles' first (the front end's): the mission's start takes the stream from there
    pre_draws: Option<Vec<(u32, i32)>>,
    seed_skip: Option<usize>,
    /// (lane n37) `--pad-rec`'s last `[ms] Zr` before the mission (`padrec::pre_zr`, a LAN record's: none in the suite's):
    /// the mission's first frame takes the stream from it (`world_start`) -- what the front end, the lobby and the load
    /// drew after LoadVehicles is wall-clock paced (ckl1: 17,071 draws more than the seed's walk)
    pre_zr: Option<(u64, u64, u64)>,
    /// (lane ai28) each AI's look after InitAiBrain's ClearLook (mstart_made's draws), by name
    ai_brain: std::collections::HashMap<Vec<u8>, Result<sim::goal::Look, String>>,
    /// lane sense5: the AI event pool and the AIs' hearing
    hear: hear::Hearing,
    /// lane sense4: the camera's m_mid_plane this frame (the world's plus SeeFarther's factor; None: not known)
    sn4_far: Option<f32>,
    /// (lane n50) the player's view range and FOV tan as its controller's constructor set them (`follow.rs`'s sense pass)
    player_vis: Option<(f32, f32)>,
    /// The sky's place computed (translate_sky) against [ms] V's: equal, differing.
    sky_check: (usize, usize),
    mz_rec: Vec<client::mzanim::RecFrame>,
    mz_at: usize,
    mz_post: Option<(u32, [u32; 4])>,
    /// The frame number of the last RenderWorld this side ran, and the nodes it drew.
    last_render: Option<u32>,
    /// RandomizeOverlay's last pixels (computed), the clock zSysInit seeded rand from
    /// (PLAT_CLOCK, the record script's 1068508800), and the computed frames equal to the
    /// record's [ms] Z / compared.
    noise_prev: Option<Vec<u8>>,
    rand_clock: i64,
    noise_check: (usize, usize),
}

/// Seconds spent in each stage of a frame.
#[derive(Default, Clone, Copy)]
struct Times {
    pkt: f64,
    vu: f64,
    gs: f64,
    sync: f64,
    readout: f64,
    present: f64,
    n: u32,
}

/// (lane n24) A map's directory under RUN: an MP map's files are RUN/MP/<MAP>/ (in its package), a campaign map's
/// RUN/SP/<MAP>/ -- `run/sp/` everywhere had left every MP map's mission data unread.
fn run_dir(db: &str) -> &'static str {
    if db.to_ascii_lowercase().starts_with("mp") { "mp" } else { "sp" }
}

fn map_name(p: &str) -> String {
    p.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_ascii_uppercase()
}

impl Scene {
    fn new(iso_path: &std::path::Path, gpu: render::GpuGs, grey: bool, texmgr: bool) -> Result<Scene, String> {
        Self::with_gpu(iso_path, Arc::new(Mutex::new(gpu)), grey, texmgr)
    }

    /// (lane loop2) A replay's scene: everything the mission made torn down (the bodies, the followers, the combat,
    /// the ZAnim -- each made once, lazily, so a second start on the old scene kept the first's), the GPU kept (the
    /// window's present and the front ends share it), the stream and valves carried (`replay`).
    fn renewed(&self, iso_path: &std::path::Path, replay: Option<Replay>) -> Result<Scene, String> {
        let mut s = Self::with_gpu(iso_path, self.gpu.clone(), self.grey, self.texmgr)?;
        s.replay = replay;
        Ok(s)
    }

    fn with_gpu(iso_path: &std::path::Path, gpu: Arc<Mutex<render::GpuGs>>, grey: bool, texmgr: bool) -> Result<Scene, String> {
        let mut disc = iso::Iso::open(iso_path).map_err(|e| format!("the disc at {}: {e}", iso_path.display()))?;
        let ovl = overlay::overlays(&mut disc).map_err(|e| format!("the overlays: {e}"))?;
        let mut maps: Vec<String> = disc
            .entries()
            .iter()
            .map(|e| e.path.to_ascii_lowercase())
            .filter(|p| p.ends_with(".zdb") && !p.ends_with("apache00.zdb"))
            .collect();
        maps.sort();
        let files = gamez::files::Files::new(disc);
        let pipe = Pipeline::new(&ovl)?;
        let mut s = Scene {
            files,
            ovl,
            maps,
            map: 0,
            engine: gamez::world::Engine::new(),
            world: None,
            pipe,
            gpu,
            grey,
            texmgr,
            regions: u32::MAX,
            boundary: None,
            from_menus: false,
            deploy_loadout: vec![],
            rec_frame: None,
            hud: hud::Hud::default(),
            hud_leaves: None,
            popups_seen: 0,
            weapon_overrides: false,
            aimaps: None,
            sn4_dt: 0.0,
            post_ring: ([0.0; 16], 0, 0, 0),
            post_pending: None,
            post_verified: 0,
            replay_dt: false,
            pview: None,
            msound: None,
            snooze_limits: None,
            recycle_time: None,
            blood_textures: None,
            sight_k: None,
            sight_mats: None,
            light_grid: None,
            seal_prev: Default::default(),
            ripples: None,
            rec_has_wt: false,
            mz: None,
            replay: None,
            hide_child: None,
            hide_off: vec![],
            ai_bodies: None,
            combat: None,
            followers: Vec::new(),
            displays: Default::default(),
            followers_tried: false,
            lod: Default::default(),
            enemy_drive: Default::default(),
            pre_sleep: None,
            walk_stopped: Default::default(),
            ab: Default::default(),
            collide: Default::default(),
            tlive: None,
            lanr: None,
            lan_hits: None,
            lan_blends: None,
            respawn_c: None,
            lan_valves: vec![],
            lan_client: false,
            net_game: None,
            lan_game: None,
            rec_game: Default::default(),
            ai_trig: Default::default(),
            census_quat: Default::default(),
            blink_made: Default::default(),
            pre_draws: None,
            seed_skip: None,
            pre_zr: None,
            ai_brain: Default::default(),
            hear: Default::default(),
            sn4_far: None,
            player_vis: None,
            sky_check: (0, 0),
            mz_rec: vec![],
            mz_at: 0,
            mz_post: None,
            last_render: None,
            noise_prev: None,
            rand_clock: std::env::var("PLAT_CLOCK").ok().and_then(|v| v.parse().ok()).unwrap_or(1068508800),
            noise_check: (0, 0),
            chars: None,
        };
        s.hook();
        Ok(s)
    }

    fn hook(&mut self) {
        self.pipe.settle();
        // the GS and the GPU back end on a thread of their own, a frame behind the packets
        // (`VIEW_THREADS=0`: one thread). SAFETY: the hook captures only an Arc<Mutex<GpuGs>>
        // and a static.
        unsafe { self.pipe.set_threaded(std::env::var("VIEW_THREADS").map_or(true, |v| v != "0")) };
        // (lane vujit2) VIF1/VU1 on a thread of their own too: `--play`'s (Scene::start_play), else `VIEW_VU_THREAD=1`
        // (its frames' VIF/VU counts and times are then not counted). SAFETY: as above.
        unsafe { self.pipe.set_vu_threaded(std::env::var("VIEW_VU_THREAD").is_ok_and(|v| v == "1")) };
        let g = self.gpu.clone();
        if self.grey {
            // (no native hook here: every batch through VU1)
            client::native::vertex::set_gpu(false);
            // TME off, the context otherwise as drawn (one copy per context the GS resolves)
            let mut last: Option<(Arc<gs::DrawCtx>, Arc<gs::DrawCtx>)> = None;
            self.pipe.gs.kick_hook = Some(Box::new(move |_n, kind, ctx, v, mem, clut| {
                if !ctx.tme {
                    return g.lock().unwrap().kick(mem, clut, kind, ctx, v);
                }
                let off = match &last {
                    Some((a, b)) if Arc::ptr_eq(a, ctx) => b.clone(),
                    _ => {
                        let mut c = (**ctx).clone();
                        c.tme = false;
                        c.texture = None;
                        let b = Arc::new(c);
                        last = Some((ctx.clone(), b.clone()));
                        b
                    }
                };
                g.lock().unwrap().kick(mem, clut, kind, &off, v)
            }));
        } else {
            // (lane r0) textures over the GPU's buffers decoded by the GPU back end, not first on the CPU by the GS
            self.pipe.gs.gpu_fb_textures = true;
            // (lane r1) the native renderer's draws (the world's geometry without VU1, docs/native-render-scope.md) to
            // the same GPU back end, in the stream's order; `--exact-gs` leaves every batch to VU1 and the GS path
            // (the checks held to VU1 -- NATIVE_VERTEX_CHECK, NATIVE_STATE_CHECK -- need VU1 to run: off under them)
            let checking = client::native::vertex::check::on() || client::native::state::on();
            client::native::vertex::set_gpu(!checking && !std::env::args().any(|a| a == "--exact-gs"));
            let gn = g.clone();
            self.pipe.gs.native_hook = Some(Box::new(move |ctx, d, mem, clut| {
                let t = std::time::Instant::now();
                gn.lock().unwrap().draw_native(mem, clut, ctx, d);
                HOOK_NS.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
            }));
            self.pipe.gs.kick_hook = Some(Box::new(move |_n, kind, ctx, v, mem, clut| {
                let t = std::time::Instant::now();
                g.lock().unwrap().kick(mem, clut, kind, ctx, v);
                HOOK_NS.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
            }));
        }
    }

    /// The map by name ("mp1"); its default camera.
    fn load(&mut self, name: &str) -> Result<Fly, String> {
        let i = self
            .maps
            .iter()
            .position(|p| map_name(p).eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("no map {name} on the disc (--list)"))?;
        self.map = i;
        let game = self.maps[i].clone();
        let db = map_name(&game).to_ascii_lowercase();
        self.files.mount(Some(&game)).ok_or("the package did not mount")?;
        self.engine = gamez::world::Engine::new();
        let w = self.engine.load_world(&mut self.files, &db).flatten().ok_or("LoadWorld refused")?;
        self.world = Some(w);
        // the renderer as the engine leaves it at a world's first frame
        self.pipe = Pipeline::new(&self.ovl)?;
        if std::env::var_os("VIEW_NO_CULL").is_some() {
            self.pipe.walk_flags = 2;
        }
        if self.texmgr {
            // dyntex.rdr's boundary, as a mission's load reads it; TexBufParams is a static, so a
            // map without one keeps the last map's
            //
            // From DEPLOY (`from_menus`): LoadThreadEntry's doSetupBuffers runs before testLoad
            // mounts the mission's readers, so its zrdr_read("dyntex.rdr") finds none and the
            // buffers take TexBufParams as they stand -- the constructor's 0.2 after the front end
            // (M51: the port's TexShadow:A ends at 0x2FCB, not the map's 0.24's 0x309B)
            if !self.from_menus {
                self.boundary = gamez::world::dyntex_boundary(&mut self.files, &db).or(self.boundary);
            }
            match client::textures::TexMgr::new(&self.engine.assets, self.boundary) {
                Ok(t) => self.pipe.set_textures(Box::new(t), &self.engine.assets),
                Err(r) => eprintln!("{name}: the texture manager refused ({r:?}): untextured"),
            }
        }
        self.chars = chars::Chars::new(&mut self.files, &self.ovl, &self.engine.assets, &db);
        self.aimaps = sim::aimap::AiMaps::load(&mut self.files, &db, &self.ovl.zsealetc)
            .map_err(|e| eprintln!("{name}: the AI maps: {e}"))
            .ok();
        // (lane aibody3) the sensor rays' inputs
        self.sight_k = (|| {
            let f = self.files.open(&format!("run/{}/{db}/readerm.zar", run_dir(&db)))?;
            let z = gamez::zar::Zar::open(&f, 0, 1)?;
            let m = z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create)?;
            Some((sim::sight::Vision::read(&m), sim::vis::Consts::new(&self.ovl.zsealetc)?))
        })();
        // (lane aibody5) theMission's ai_params.ambient_noise (HandleEvent's CanSeePoint range factor)
        self.hear.ambient = (|| {
            let f = self.files.open(&format!("run/{}/{db}/readerm.zar", run_dir(&db)))?;
            let z = gamez::zar::Zar::open(&f, 0, 1)?;
            let m = z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create)?;
            Some(sim::handle::ambient_noise(&m))
        })();
        // (lane aibody14) theMission's ai_params.stealth_noise (the footstep's factor)
        self.hear.stealth_noise = (|| {
            let f = self.files.open(&format!("run/{}/{db}/readerm.zar", run_dir(&db)))?;
            let z = gamez::zar::Zar::open(&f, 0, 1)?;
            let m = z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create)?;
            Some(sim::aievent::stealth_noise(&m))
        })();
        // (lane n50) CZSealBody::InitDecalHandles' blood drips: decals.rdr's BLOOD_DRIP_DECALS whose TEXTURENAME the
        // libraries hold (CWorld::GetTexHandle)
        self.blood_textures = gamez::chars::read_rdr(&mut self.files, b"decals.rdr").map(|d| {
            gamez::rdr::findtag(&d, b"BLOOD_DRIP_DECALS").and_then(|f| f.value()).map_or(0, |l| {
                l.items()
                    .iter()
                    .filter(|e| gamez::rdr::find_string(e, b"TEXTURENAME").flatten().is_some_and(|t| self.engine.assets.find_texture(t).is_some()))
                    .count()
            })
        });
        eprintln!("[n50] blood drip textures: {:?}", self.blood_textures);
        // (lane n50) theMission's ai_params.recycle_time (PostMortemPreTick's times[3])
        self.recycle_time = (|| {
            let f = self.files.open(&format!("run/{}/{db}/readerm.zar", run_dir(&db)))?;
            let z = gamez::zar::Zar::open(&f, 0, 1)?;
            let m = z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create)?;
            Some(sim::handle::recycle_time(&m))
        })();
        // (lane aibody7) theMission's AI limits (the snoozer's)
        self.snooze_limits = (|| {
            let f = self.files.open(&format!("run/{}/{db}/readerm.zar", run_dir(&db)))?;
            let z = gamez::zar::Zar::open(&f, 0, 1)?;
            let m = z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create)?;
            Some(sim::snooze::limits(&m))
        })();
        if let Some(w) = self.world.as_ref() {
            self.sight_mats = sim::material::Materials::load(&mut self.files, &db, w.default_material.as_deref());
            self.light_grid = Some(pkt::frame::LightGrid::new(w));
        }
        self.seal_prev.clear();
        self.gpu.lock().unwrap().reset();
        self.hook();
        Ok(self.default_camera())
    }

    /// Over the world's atoms' centre from the south-west, above (pkt's tests' first camera).
    fn default_camera(&self) -> Fly {
        let pts: Vec<[f32; 3]> = self
            .world
            .as_ref()
            .unwrap()
            .tree
            .children
            .iter()
            .filter(|n| n.ty() != 10)
            .map(|n| {
                let m = n.matrix();
                [m[12], m[13], m[14]]
            })
            .collect();
        let k = pts.len().max(1) as f32;
        let c = pts
            .iter()
            .fold([0f32; 3], |a, p| [a[0] + p[0] / k, a[1] + p[1] / k, a[2] + p[2] / k]);
        Fly::looking([c[0] - 300.0, c[1] + 120.0, c[2] - 300.0], c)
    }

    /// One frame, the picture left where it was drawn (the GPU's buffer).
    /// `--play` (lane pplayer): the player SEAL made in the loaded map and seeded from the record
    /// `seed` (`play.rs`). With `mission` (lane pplayer2: `--mission DB --play`, the RTC seed's
    /// stand-in) the player starts at the mission's start where LoadVehicles puts it
    /// (`computed_start`'s player: `sim::play::Player::start`, the record the template of the
    /// first tick's state).
    fn start_play(&mut self, seed: &std::path::Path, mission: Option<u32>) -> Result<play::Play, String> {
        // (lane vujit2) the play's frames with VIF1/VU1 on their own thread (`VIEW_VU_THREAD=0`: on this one).
        // SAFETY: the kick hook as `hook`'s.
        unsafe { self.pipe.set_vu_threaded(std::env::var("VIEW_VU_THREAD").map_or(true, |v| v != "0")) };
        // (lane pplayer7) `--mission DB --play` with no `--seed`: no record at all -- the player made,
        // created and ticked from its creation (`sim::play::Player::created`)
        if seed.as_os_str().is_empty() {
            return self.start_play_created(mission.ok_or("--play with no seed record needs --mission")?);
        }
        let rec = play::read_seed(seed)?;
        let db = map_name(&self.maps[self.map]).to_ascii_lowercase();
        let place = match mission {
            Some(s) => {
                let (seals, _, place, teams, rand) = self.computed_start(&db, s)?;
                // lane pworld3: the mission's ZAnim with no record (PW_WORLD=0: not run); the other SEALs are not
                // made in --play: the walk's census has them where the start put them
                if std::env::var("PW_WORLD").map_or(true, |v| v != "0") {
                    self.world_start(&db, &seals, &teams, rand);
                }
                // lane ai5: the other SEALs made where the start put them (LoadVehicles' AI entries, their own types:
                // no loadout) and each one's first frame computed (`ai_bodies_start`); ticked on by the walk's AI in
                // `world_tick` (PW_AI_BODIES=0: not made)
                if std::env::var("PW_AI_BODIES").map_or(true, |v| v != "0") {
                    let crew = self.crew(&db, &[]);
                    self.make_ai_seals(&seals, &crew);
                    self.ai_bodies_start(1.0 / 60.0);
                }
                Some(place.ok_or("LoadVehicles placed no player")?)
            }
            None => None,
        };
        let wz = gamez::zar::Zar::open(&self.files.disc_file("run/zweapon.zar").ok_or("ZWEAPON.ZAR")?, 0, 1).ok_or("ZWEAPON.ZAR")?;
        let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?);
        let model = |id: u8| wl.list.iter().find(|w| w.id == id).map(|w| w.model.clone());
        let world = self.world.as_ref().ok_or("no world")?;
        // M51's loadout as the front end's pad leaves it: the rifle 62 and the pistol 16
        let mut setup = sim::play::Setup::load(&mut self.files, &self.ovl, world, &self.engine.assets, &db, &rec, &[62, 16], &model)?;
        // lane pplayer2: the kit run (swap, reload): zweapon.rdr's list, the max range by WorldScaled (OVL1 0x3DFE10)
        setup.kit_weapons = kit_weapons(&self.ovl, &wl);
        // the rifle's and the pistol's gear poses (SetPartAsGear: character.rdr's), the swap's end
        let gear = gamez::chars::read_rdr(&mut self.files, b"character.rdr")
            .map(|r| sim::pose::gear_of(&gamez::chars::Characters::open(&r, &mut gamez::chars::BodyIds::default())))
            .unwrap_or([None; 3]);
        let vu0 = sim::body::Vu0::new(&self.ovl.ftscore).ok_or("the VU0 microcode")?;
        let ch = self.chars.as_mut().ok_or("no characters in this map")?;
        let ty = ch.current_type().ok_or("no character type's model in this world")?;
        let w = self.world.as_mut().unwrap();
        let child = ch.spawn_at(&mut self.engine.assets, w, &mut self.pipe, ty, "player", gamez::chars::Control::Player, &gamez::chars::IDENTITY)?;
        let peek = sim::camera::Camera::peek_decay_rate(&mut self.files).unwrap_or(0.0);
        let cam = match (sim::body::Vu0::new(&self.ovl.ftscore), sim::body::Vu0::new(&self.ovl.ftscore)) {
            (Some(a), Some(b)) => {
                let mut c = sim::camera::Camera::new(peek, sim::camera::KindRule::Ps2).with_presets(sim::camera::Camera::view_presets(&mut self.files));
                // (lane pplayer10) SeeFarther's factors (the scope's sight; `None`: the cast refused under it)
                c.see_factors = sim::camera::SeeFactors::load(&mut self.files, &self.ovl, &db);
                Some((c, a, b))
            }
            _ => None,
        };
        let p = play::Play::new(setup, &rec, child, vu0, cam, place, gear)?;
        self.hear.frame0 = Some(p.frame0);
        eprintln!("[play] {} seeded from {} at {:?}{}", ch.type_name(), seed.display(), p.player.pos, if place.is_some() { " (the mission's start)" } else { "" });
        Ok(p)
    }

    /// (lane pplayer7) `--mission DB --play` with no record: the mission started as `computed_start`
    /// makes it, the player's SEAL made as ftsCreateSeal makes it (the loadout's custom type
    /// UiCharType1 over the entry's type: [`PLAY_LOADOUT`]), its parts as created and bound
    /// (`aipose::created_parts`, the kit's first frame), the setup with no record
    /// (`Setup::load_created`), the kit `Kit::created`, and `Player::created` at LoadVehicles' place
    /// -- its first tick the run's first (held bit for bit to the records' frame 0 from the same
    /// creation: `tests/play_record.rs` PLAY_START=created). The loadout: DEPLOY's for UiVehicles[0]
    /// (`deploy_loadout`, lane pplayer8: `--fe-script S --play`, `--fe --play`), else the documented
    /// default [`PLAY_LOADOUT`] (`--mission` with no front end). STAND-IN, said: the player's targets.
    fn start_play_created(&mut self, mission: u32) -> Result<play::Play, String> {
        let db = map_name(&self.maps[self.map]).to_ascii_lowercase();
        let (seals, _, place, teams, rand) = self.computed_start(&db, mission)?;
        if std::env::var("PW_WORLD").map_or(true, |v| v != "0") {
            self.world_start(&db, &seals, &teams, rand);
        }
        // lane ai9: the other SEALs made where the start put them and their first frame (as `start_play`'s, lane ai5;
        // PW_AI_BODIES=0: not made) -- the created run made none, so its Navy SEALs had no body to follow with
        if std::env::var("PW_AI_BODIES").map_or(true, |v| v != "0") {
            let crew = self.crew(&db, &[]);
            self.make_ai_seals(&seals, &crew);
            self.ai_bodies_start(1.0 / 60.0);
        }
        let (mut pos, mut quat, _) = place.ok_or("LoadVehicles placed no player")?;
        // (lane n30) the LAN spawn's matrix: the teleport leaves it on the node until the first PrePostTick rebuilds the
        // node from the quaternion -- UpdateLocalSeal's first heading reads it (0x8001 from (-0, -0, -1), not 0x7fff)
        let mut spawn_m: Option<[f32; 16]> = None;
        // (lane n21) PADREC_SPAWN=KIND,CLIENT: a LAN round's spawn (func_002B8100: lan::seal::spawn_matrix), not the
        // map's single-player start -- the host's contact record starts at kind 0, client 0
        if let Some((kind, client)) = std::env::var("PADREC_SPAWN").ok().and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))
        }) {
            let maps = sim::aimap::AiMaps::load(&mut self.files, &db, &self.ovl.zsealetc)?;
            let m = lan::seal::spawn_matrix(&maps, kind, client).ok_or("no such spore")?;
            let (p, q) = sim::play::teleport_place(&m);
            eprintln!("[play] (lane n21) the LAN spawn kind {kind} client {client}: {p:?} (the map's start {pos:?})");
            pos = p;
            quat = q.0;
            spawn_m = Some(m);
        }
        let wz = gamez::zar::Zar::open(&self.files.disc_file("run/zweapon.zar").ok_or("ZWEAPON.ZAR")?, 0, 1).ok_or("ZWEAPON.ZAR")?;
        let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?);
        let model = |id: u8| wl.list.iter().find(|w| w.id == id).map(|w| w.model.clone());
        let gear = gamez::chars::read_rdr(&mut self.files, b"character.rdr")
            .map(|r| sim::pose::gear_of(&gamez::chars::Characters::open(&r, &mut gamez::chars::BodyIds::default())))
            .unwrap_or([None; 3]);
        // (lane n28) a LAN record's player is made as the record's own SEAL was: its type and items from the record's
        // first SealState FullUpdate out (`follow::lan_own_seal`) -- the host's and the joiner's differ
        let own = if std::env::var("PADREC_REMOTE").is_ok()
            && let Some(d) = std::env::args().skip_while(|a| a != "--pad-rec").nth(1)
        {
            let read = |va: u32, n: usize| self.ovl.zsealetc.at(va, n).map(|b| b.to_vec());
            let key = net::crypt::KeyPair::software(read).ok_or("OVL2's software key pair")?;
            let b = gamez::runlog::read(format!("{d}/run.log")).map_err(|e| e.to_string())?;
            let r = follow::lan_own_seal(&String::from_utf8_lossy(&b), key)?;
            eprintln!("[n28] the record's own SEAL: type {:?}, items {:?}", String::from_utf8_lossy(&r.0), r.1);
            Some(r)
        } else {
            None
        };
        let ch = self.chars.as_mut().ok_or("no characters in this map")?;
        let base = match &own {
            Some((name, _)) => ch.cast.chars.types.iter().position(|t| &t.name == name).ok_or("the record's SEAL's type not in character.rdr")?,
            None => ch.current_type().ok_or("no character type's model in this world")?,
        };
        let base_name = ch.cast.chars.types[base].name.clone();
        // (lane pplayer8) DEPLOY's loadout for the player's entry (UiVehicles[0]: crew's UiCharType1) when the
        // run came through the front end; else the documented default
        let mut ids: Vec<u8> = match self.deploy_loadout.iter().find(|l| l.index == 0) {
            Some(l) => l.weapons.iter().map(|w| w.0).collect(),
            None => PLAY_LOADOUT.to_vec(),
        };
        // (lane n21) PADREC_LOADOUT=ID,ID,..: the record's kit (a LAN record's player came through its own front end);
        // (lane n28) by default a LAN record's own SEAL's items
        if let Some((_, items)) = &own {
            ids = items.clone();
        }
        if let Ok(v) = std::env::var("PADREC_LOADOUT") {
            ids = v.split(',').filter_map(|x| x.parse().ok()).collect();
        }
        eprintln!("[play] the loadout {ids:?} ({})", if self.deploy_loadout.is_empty() { "PLAY_LOADOUT: no DEPLOY" } else { "DEPLOY's" });
        let weapons: Vec<gamez::chars::Weapon> = ids
            .iter()
            .map(|&id| wl.list.iter().find(|w| w.id == id).map(|w| (w.name.clone(), None, 0, 0)).ok_or("a loadout item zweapon.rdr lacks"))
            .collect::<Result<_, _>>()?;
        let ty = ch.cast.chars.create_custom(b"UiCharType1", &base_name, weapons).ok_or("the custom type")?;
        if ch.cast.weapons.is_empty() {
            ch.cast.weapons = wl.list.iter().map(|x| (x.name.clone(), x.id, x.model.clone())).collect();
        }
        let world = self.world.as_mut().ok_or("no world")?;
        let made = ch.cast.make(&mut self.engine.assets, world, ty, b"player", gamez::chars::Control::Player, &gamez::chars::IDENTITY).ok_or("the player not made")?;
        let mut bound = made.clone();
        bound.orient_bind(ch.cast.motion.as_ref().ok_or("no motion")?, false).ok_or("the bind")?;
        let kitm: Vec<Option<[f32; 16]>> = made.kit.iter().map(|n| n.as_ref().map(|n| n.matrix())).collect();
        let mut parts = sim::aipose::created_parts(&made, &bound, false);
        sim::aipose::kit_first_frame(&mut parts, &made.items, &kitm, gear)?;
        parts.gear = gear;
        let world = self.world.as_ref().unwrap();
        let kit_ids: Vec<i32> = made.items.iter().map(|&i| i as i32).collect();
        let mut setup = sim::play::Setup::load_created(&mut self.files, &self.ovl, world, &self.engine.assets, &db, &parts, &kit_ids, &model)?;
        // (lane n28) the body's anim set the type's first (as lan::seal::Remote's), not load_created's "Seal anim set": a
        // terrorist type's set has other variants (the LAN joiner, mp2_terror1, refused its first tick on the SEALs')
        let tset = self.chars.as_ref().and_then(|c| c.cast.chars.types[ty].anim_sets.first().cloned()).ok_or("the type's anim sets")?;
        setup.set = setup.sets.find(&tset).ok_or("the type's anim set")?;
        setup.kit_weapons = kit_weapons(&self.ovl, &wl);
        let items: Vec<(sim::kit::KitWeapon, i32, i32)> = made
            .items
            .iter()
            .map(|&id| {
                let w = setup.kit_weapons.iter().find(|x| x.id == id).copied().ok_or("an item the kit's list lacks")?;
                let e = wl.list.iter().find(|x| x.id == id).ok_or("an item zweapon.rdr lacks")?;
                Ok((w, e.ammo_capacity, e.num_mags))
            })
            .collect::<Result<_, &str>>()?;
        let kit = sim::kit::Kit::created(&items, setup.kit_buttons.ok_or("the layout's buttons")?)?;
        let first_frame = made.items.first().map(|&i| if gamez::chars::fire_class(i) == 1 { 1 } else { 2 });
        let c = sim::play::Created { parts, place: pos, quat, aim_pitch: None, kit, aim_on: true, first_frame };
        let vu0 = sim::body::Vu0::new(&self.ovl.ftscore).ok_or("the VU0 microcode")?;
        let ch = self.chars.as_mut().unwrap();
        let w = self.world.as_mut().unwrap();
        let child = ch.spawn_at(&mut self.engine.assets, w, &mut self.pipe, ty, "player", gamez::chars::Control::Player, &gamez::chars::IDENTITY)?;
        let peek = sim::camera::Camera::peek_decay_rate(&mut self.files).unwrap_or(0.0);
        let cam = match (sim::body::Vu0::new(&self.ovl.ftscore), sim::body::Vu0::new(&self.ovl.ftscore)) {
            (Some(a), Some(b)) => {
                let mut c = sim::camera::Camera::new(peek, sim::camera::KindRule::Ps2).with_presets(sim::camera::Camera::view_presets(&mut self.files));
                // (lane pplayer10) SeeFarther's factors (the scope's sight; `None`: the cast refused under it)
                c.see_factors = sim::camera::SeeFactors::load(&mut self.files, &self.ovl, &db);
                Some((c, a, b))
            }
            _ => None,
        };
        self.respawn_c = Some((c.clone(), spawn_m));
        let mut p = play::Play::created(setup, c, child, vu0, cam)?;
        if spawn_m.is_some() {
            p.player.node_m = spawn_m;
        }
        self.hear.frame0 = Some(p.frame0);
        // (lane pworld10) hud.rdr's message pop-ups (hudInit)
        match client::popup::Popups::load(&mut self.files) {
            Ok(x) => p.popups = Some(x),
            Err(e) => eprintln!("[play] the pop-ups: {e} (HUD_TRIGGER_POPUP refused)"),
        }
        eprintln!("[play] the player created at the mission's start {pos:?} (no record): its first tick the run's");
        // (lane snd6) the mission's sound, when asked for (VIEW_SND_PORT / VIEW_SOUND / VIEW_SOUND_WAV)
        if let Some(mz) = self.mz.as_mut() {
            let iso = std::env::var_os("SOCOM_ISO").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("run/socom.iso"));
            let mission = (|| {
                let f = self.files.open(&format!("run/{}/{db}/readerm.zar", run_dir(&db)))?;
                let z = gamez::zar::Zar::open(&f, 0, 1)?;
                z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create)
            })();
            self.msound = msound::MissionSound::attach(&iso, &db, mission, mz);
            // (lane snd7) the camera node before its first tick, as frame 0's PostTick reads it: CAppCamera::AttachTo's
            // (the third view's preset tie and aim carried by the player's matrix)
            if let (Some(ms), Some((c, _, _))) = (self.msound.as_mut(), p.cam.as_ref()) {
                let mut c = c.clone();
                if c.attach_to(&p.player.node_matrix()) {
                    ms.first_listener(c.matrix);
                }
            }
        }
        Ok(p)
    }

    /// One `--play` frame's simulation: the pad into the player's ticks, the SEAL posed.
    /// (lane aibody17) The tick's simulation state for `PLAY_STATE_DUMP` (a bench run twice must write the same lines):
    /// the game's stream, the player, every census SEAL (place, alive, its controller's words hashed), every follower
    /// body, the combat counters.
    fn state_dump(&self, p: &play::Play, k: u32, d: &mut StateDump) {
        let Some(w) = d.out.as_mut() else { return };
        let h = |s: String| s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        let mut line = format!(
            "{k} seed {:?} player {:?} m {:?} st {} item {}",
            self.mz.as_ref().and_then(|m| m.seed),
            p.player.pos,
            p.player.node_matrix(),
            p.player.body.stack.state,
            p.player.body.item
        );
        if let Some(c) = self.combat.as_ref() {
            line += &format!(" cb {} {} {}", c.rounds, c.hits, c.deaths.len());
        }
        if let Some(f) = self.mz.as_ref().and_then(|m| m.free.as_ref()) {
            for (i, x) in f.seals.iter().enumerate() {
                let ctl = f.ctls.get(i).and_then(|c| c.as_ref()).map(|c| h(format!("{c:?}")));
                let hp = self.combat.as_ref().and_then(|c| c.health_of(i));
                line += &format!(" | {i} {:?} {} {hp:?} {ctl:x?}", x.pos, x.alive);
                if d.full {
                    line += &format!(" {:?}", f.ctls.get(i));
                }
            }
        }
        for x in &self.followers {
            line += &format!(" || {} {:?} {:?} {} {}", x.idx, x.play.player.pos, x.play.player.node_matrix(), x.play.player.body.stack.state, x.play.player.body.item);
        }
        let _ = std::io::Write::write_all(w, (line + "\n").as_bytes());
    }

    /// (lane loop2) CCoreState::Tick around RenderWorld: `pEntNode->SetActive(false)` while `hide`, its old state back
    /// after (`on` false: hide, giving the old flag; true: put back).
    fn hide_camera_entity(&mut self, back: Option<bool>) -> Option<bool> {
        let i = self.hide_child?;
        let n = self.world.as_mut()?.tree.children.get_mut(i)?;
        let was = n.flags() & gamez::node::F_ACTIVE != 0;
        let f = n.flags() & !gamez::node::F_ACTIVE;
        match back {
            None => n.set_flags(f),
            Some(a) => n.set_flags(if a { f | gamez::node::F_ACTIVE } else { f }),
        }
        Some(was)
    }

    /// (lane ai5) The AI SEALs' nodes their controllers hold off (`hide_off`) out of RenderWorld (`back` None: off,
    /// giving each one's old flag; Some: put back).
    fn hide_ai_nodes(&mut self, back: Option<Vec<bool>>) -> Vec<bool> {
        let Some(w) = self.world.as_mut() else { return vec![] };
        let mut was = vec![];
        for (k, &i) in self.hide_off.iter().enumerate() {
            let Some(n) = w.tree.children.get_mut(i) else {
                was.push(false);
                continue;
            };
            was.push(n.flags() & gamez::node::F_ACTIVE != 0);
            let f = n.flags() & !gamez::node::F_ACTIVE;
            match &back {
                None => n.set_flags(f),
                Some(b) => n.set_flags(if b.get(k).copied().unwrap_or(false) { f | gamez::node::F_ACTIVE } else { f }),
            }
        }
        was
    }

    /// (lane pplayer13) `Combat::land` and its effects (moved from before the AI's frame: an AI victim reacted in the
    /// frame its round landed, the game's in the next).
    fn combat_land(&mut self, p: &mut play::Play, dt: f32) {
        // (lane n50) every body's PreTick ran this frame before the rounds land: its m_painWait run down
        if let Some(v) = self.mz.as_mut().and_then(|m| m.vocal.as_mut()) {
            v.pre_tick(dt);
        }
        if let (Some(mut cb), Some(mut mz)) = (self.combat.take(), self.mz.take()) {
            // (lane n50) each AI's own target for CSealCtrlAi::OnWeaponHit's noise
            if let Some(live) = self.tlive.as_ref() {
                cb.own_targets = (0..live.ins.len()).map(|c| (c, live.own_tg(c).ent)).collect();
            }
            // (lane n50) each hit's body work in its place (the flinch, the death's stance and fall)
            cb.land(p, &mut mz, &mut |ev, mz| self.body_event(ev, mz));
            // (lane n50) CSealCtrlAi::OnWeaponHit's enemy arm, each hit in order (seal_ai.cpp 1894-1913)
            for (j, shooter, sc) in std::mem::take(&mut cb.owh_enemy) {
                if let Err(e) = self.owh_enemy(&mut mz, j, shooter, sc) {
                    cb.refuse(&format!("CSealCtrlAi::OnWeaponHit: {e}"));
                }
            }
            // the falls were made as the deaths landed
            cb.fallen = cb.deaths.len();
            // (lane n50) each AI death's CleanupDiPool (OnDeath's last call), in order
            for i in std::mem::take(&mut cb.di_cleanups) {
                if std::env::var("N50_NO_CLEANUP").is_err()
                    && let Some(l) = self.tlive.as_mut()
                {
                    l.cleanup_di_pool(i);
                }
            }
            self.combat = Some(cb);
            self.mz = Some(mz);
        }
        self.player_hit_effects(p);
    }

    /// (lane n50) An AI's death's kit drop, right after the followers' tick (inside the body's Tick in the game:
    /// its drop_item in the next walk).
    fn ai_kit_drops(&mut self) {
        // (lane n50) an AI's death's kit drop: func_005A2680's callback crossed in a follower's body tick (its parts count
        // it, as the player's), func_005A0040 here with the follower's kit, team and place -- offline, the mission's own
        // pickups listed (ftsFixupAiMap: IsWeaponNear and the ids). cb-shoot-5 1583: SEAL 7 (killed at 1530) drops its
        // box and both weapons (`Kd 7`, `Kp 7 9 12` / `8 13` / `8 14`), drop_item's RANDOM_WEIGHTs in the next walk.
        // Control N50_NO_AI_DROP=1 (delete at merge)
        if std::env::var_os("N50_NO_AI_DROP").is_none()
            && let Some(cb) = self.combat.as_mut()
        {
            let teams: Vec<u32> = self.mz.as_ref().and_then(|m| m.free.as_ref()).map_or(vec![], |f| f.seals.iter().map(|s| s.team).collect());
            for x in self.followers.iter_mut() {
                if x.play.player.ps.parts.kit_drops.0 == 0 {
                    continue;
                }
                x.play.player.ps.parts.kit_drops = Default::default();
                let r = match teams.get(x.idx) {
                    None => Err("the death's kit drop: the AI's team not known"),
                    Some(&team) => {
                        let (pos, quat) = (x.play.player.pos, x.play.player.quat.0);
                        let (parts, vu0) = (&mut x.play.player.ps.parts, &mut x.play.vu0);
                        let mut place = |n: &'static str| sim::pickup::part_place(parts, vu0, n, pos, quat);
                        let s = sim::pickup::Dying {
                            id: x.idx as u32 + 2,
                            team,
                            remote: false,
                            online: false,
                            spectator: false,
                            ghost: false,
                            respawns: false,
                            pos,
                            quat,
                            place: &mut place,
                        };
                        sim::pickup::death_drop(&mut cb.pickups, &mut x.play.player.body.kit, s)
                    }
                };
                if let (Ok(made), Some(mz)) = (&r, self.mz.as_mut().filter(|m| m.free.is_some())) {
                    for m in made {
                        if let sim::pickup::Made::Ammo { pickup } | sim::pickup::Made::Weapon { pickup, .. } = m {
                            combat::pickup_anim(pickup, mz, &|i| pickup_box(&self.engine.assets, self.chars.as_ref().map(|c| &c.cast.weapons[..]), i));
                        }
                    }
                }
                match r {
                    Ok(made) => eprintln!("[combat] {}: its kit dropped: {made:?}", x.name),
                    Err(e) => {
                        eprintln!("[combat] {}: its kit drop refused: {e}", x.name);
                        *cb.refused.entry(format!("an AI's death's kit drop: {e}")).or_insert(0) += 1;
                    }
                }
            }
        }
    }

    /// (lane n50) CSealCtrlAi::OnWeaponHit's enemy arm after its noise (the caller's draws): func_0055FEE0(2) -- an
    /// AIE_VOICE event at the victim's m_posW (CreateAiEvent, the default range: `Live::voices`); the shooter's entry in
    /// the victim's target list flagged 0x400; `m_dicipline *= data_0064FE20`; and, the projectile not a grenade's or an
    /// explosive's (the rounds landed here are bullets), func_00572240(this, shooter, 0): data_0064FDD8 on m_underfire,
    /// m_724 the shooter's GetTargetPosW (spinehi), m_730, ScaleRange (`Ctl::take_alert`). cb-shoot-5 1577: bravo1's
    /// round into Road1 -- the record's `Uf .. ra` OnWeaponHit +2.5 before OnWeaponEvent's +1.01, and the SHOTAT push
    /// (`Q 19`) at 1578.
    fn owh_enemy(&mut self, mz: &mut client::mzanim::Mission, j: usize, shooter: u32, sc: Option<usize>) -> Result<(), String> {
        let live = self.tlive.as_mut().ok_or("the target lists not set up")?;
        let pos = self.followers.iter().find(|x| x.idx == j).map(|x| x.play.player.pos).ok_or("the victim's body not a follower")?;
        live.voices.push((j, pos, sim::aievent::AIE_POINT));
        if let Some(t) = live.lists.targets.get_mut(&live.seal_id(j)).and_then(|v| v.iter_mut().find(|t| t.id == shooter)) {
            t.flags |= 0x400;
        }
        let k = sim::airand::GateConsts::new(&self.ovl.zsealetc).ok_or("data_0064FE20 not read")?;
        if let Some(a) = live.attack.get_mut(&j) {
            a.dicipline.value *= k.dicipline_hit;
        }
        let sc = sc.ok_or("func_00572240: the shooter not in the census")?;
        let mut vu0 = sim::body::Vu0::new(&self.ovl.ftscore);
        let vu0 = vu0.as_mut().ok_or("the VU0 microcode")?;
        let b = self.collide.bodies.iter().find(|b| b.id == sc as u32 + 1).and_then(|b| b.src.as_ref()).ok_or("GetTargetPosW: the shooter's body not posed")?;
        let spot = b.part_w(vu0, "spinehi")?.0;
        let f = mz.free.as_mut().ok_or("no free walk")?;
        let consts = f.ai_consts.ok_or("the AI's constants not read")?;
        let c = f.ctls.get_mut(j).and_then(|c| c.as_mut()).ok_or("the victim's controller not made")?;
        c.take_alert(&consts, shooter, spot, 0.0)
    }

    /// (lane n50) A hit's question to an AI body (`combat::BodyEv`), its draws on the mission's stream.
    fn body_event(&mut self, ev: combat::BodyEv, mz: &mut client::mzanim::Mission) -> Result<combat::BodyAns, String> {
        use combat::{BodyAns, BodyEv};
        match ev {
            BodyEv::Stance(name) => {
                let Some(x) = self.followers.iter().find(|x| x.name.as_bytes() == name && x.refused.is_none()) else { return Ok(BodyAns::None) };
                let st = x.play.player.body.clone().damage_stance(&x.play.setup.ctx()).map_err(str::to_string)?;
                Ok(BodyAns::Stance(st))
            }
            BodyEv::DeadStance(name) => {
                let Some(x) = self.followers.iter().find(|x| x.name.as_bytes() == name) else { return Ok(BodyAns::None) };
                let st = x.play.player.body.stack.blends.iter().rev().map(|b| b.state).find(|s| (0..=2).contains(s)).unwrap_or(0);
                Ok(BodyAns::Stance(st as usize))
            }
            BodyEv::Pos(name) => Ok(self.followers.iter().find(|x| x.name.as_bytes() == name).map_or(BodyAns::None, |x| BodyAns::Pos(x.play.player.pos))),
            BodyEv::Flinch(name, w, da) => self.ai_body_flinch(&name, w, da, mz).map(BodyAns::Anim),
            BodyEv::Die(name, a) => self.ai_body_die(&name, a, mz).map(|_| BodyAns::None),
            BodyEv::Twitch(name, da, mate, st) => self.ai_body_twitch(&name, da, mate, st, mz),
        }
    }

    /// The player's part of a frame's hits: each flinch (FindRandomDamageAnim, WeaponHitAnim's push), SetHealth's OnDeath,
    /// the fall. (lane n34) Also run as the network's Hits are taken (`lan_hits`): HitPacketHandler acts in the update
    /// BEFORE the frame's tick, so its flinch plays in that tick (ckl1's joiner: the Hit taken at 13084, frame 1123's `b`
    /// line already moving -- run after the tick, the position went out a frame late, 13088).
    fn player_hit_effects(&mut self, p: &mut play::Play) {
        // (lane combat4) the player's flinches: FindRandomDamageAnim and WeaponHitAnim's push on its own machine (the
        // picks on the mission's stream, as the AI bodies'); its death refused past the valve
        if let (Some(cb), Some(mz)) = (self.combat.as_mut(), self.mz.as_mut()) {
            for w in std::mem::take(&mut cb.player_flinches) {
                let Some(da) = cb.death_anims.as_ref() else { break };
                combat::player_flinch(p, mz, da, w);
            }
        }
        if let (Some(cb), Some(mz)) = (self.combat.as_mut(), self.mz.as_mut()) {
            // (lane n50) the fall is taken at the killing impact (`combat::player_death_at`); here only under the control
            // N50_LATE_PLAYER_FALL=1 (the old place) or where the impact could not
            if cb.player_dead && p.player.body.alive {
                combat::player_on_death(p, mz, cb.net_killer.is_some());
            }
            if let (Some(w), Some(da)) = (cb.player_death.take(), cb.death_anims.as_ref()) {
                combat::player_fall(p, mz, da, w);
            }
        }
    }

    /// (lane pplayer14) the death camera's step -- GetDeadCamPoints' UpdateDeathCamState, in the camera's own tick
    /// (camera.cpp): run just before the frame's camera tick, after the rounds landed (`combat_land`), so a death in
    /// the frame's last pass starts its camera that frame, as the game's (before, in the combat step ahead of the walk:
    /// with the rounds landed after the walk the camera found the player dead and no step, and was dropped)
    fn death_cam_step(&mut self, p: &mut play::Play, dt: f32) {
        let death_k = sim::deathcam::DeathK::read(&|a| self.ovl.ftscore.at(a, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())));
        // (lane n36) a LAN round is a network game (`theNetwork.m_9`); its killer is the remote SEAL (state 3 watches its
        // m_posW)
        let online = self.lanr.is_some();
        let remote_pos = self.lanr.as_ref().and_then(|l| l.body.remote.as_ref()).map(|r| r.player.pos);
        let Some(cb) = self.combat.as_mut() else { return };
        // (lane n36) the camera's tick turned state 3's DeltaRot: taken back before the state machine runs again
        if let Some((c, _, _)) = p.cam.as_mut() {
            c.online = online;
            if let (Some(w), Some(dc)) = (c.watched.take(), cb.death_cam.as_mut()) {
                dc.delta_rot = w.delta_rot;
                dc.delta_aim = w.delta_aim;
            }
        }
        // the killer's world child: the victims' (FreeSeal's `child` is never filled)
        let killer_child = cb.killer_idx.and_then(|i| cb.child_of(i));
        // (lane loop) held while the camera stays in first person (the player down zoomed: the tether, and with it
        // SetDeathState(1), comes up once CameraZoom's dead arm has turned the view back)
        let dc_runs = p.death_cam_runs();
        if !dc_runs && cb.death_cam.as_ref().is_some_and(|d| d.state == 1) {
            eprintln!("[combat] the death camera: held, first person still up ({})", p.cam_dbg());
        }
        if let (Some(dc), Some(k), true) = (cb.death_cam.as_mut(), death_k, dc_runs) {
            // (lane ai30) the SEAL followed (the player's id 2, or the killer's) and its look; then GetDeadCamPoints'
            // turns for the camera's tick (deathview_record on cb-die-1: 613/613)
            let bc = if cb.dc_follow.is_some() { cb.killer } else { Some(2) };
            // (lane pplayer16) the followed SEAL's m_state (the player's own, or 8 for a dead killer -- the stick test asks
            // 8 alone), the camera's player controller's throttles, the killed player's m_fwdlook
            let bc_state = if bc == Some(2) {
                p.player.body.stack.state
            } else {
                let dead = killer_child.and_then(|c| self.ai_bodies.as_ref().and_then(|b| b.camera_read(c))).is_some_and(|x| x.1);
                if dead { 8 } else { 0 }
            };
            let stick = [p.player.ctrl.throttle[2], p.player.ctrl.throttle[3]];
            let i = sim::deathcam::DcIn {
                bc,
                bc_state,
                last_hit_by: cb.killer,
                controller: true,
                stick,
                fwdlook_x: p.player.fwdlook_x(),
                online,
                bc_is_player: cb.dc_follow.is_none(),
            };
            let mut refollowed = false;
            let mut head_turns = vec![];
            let r = dc.update(&k, &i, dt).and_then(|evs| {
                for e in evs {
                    match e {
                        sim::deathcam::Ev::HeadTurn(r) => head_turns.push(r),
                        sim::deathcam::Ev::Follow { id, .. } => {
                            refollowed = true;
                            cb.dc_follow = if Some(id) == cb.killer && id != 2 { Some(cb.killer_idx.ok_or("the death camera: Follow of a killer whose SEAL is not known")?) } else { None };
                            eprintln!("[combat] the death camera: {e:?} (state {})", dc.state);
                        }
                        // (lane ai31) the HUD's flashes and CMission's end fade
                        sim::deathcam::Ev::Flash { a, out, faded, fade_in } => {
                            p.hud_flashes.push([a, out, faded, fade_in]);
                            eprintln!("[combat] the death camera: {e:?} (state {})", dc.state);
                        }
                        sim::deathcam::Ev::FadeToEndMission(t) => {
                            p.end_fade.start(t, 0);
                            eprintln!("[combat] the death camera: {e:?} (state {})", dc.state);
                        }
                        e => eprintln!("[combat] the death camera: {e:?} (state {})", dc.state),
                    }
                }
                // the SEAL now followed as the camera reads it: another's world node and skeleton root, its look
                // the identity (an AI's m_fwdlook: RotateHead's callers are the player's), its pitch held once dead
                let other = match cb.dc_follow {
                    None => None,
                    Some(_) => {
                        let child = killer_child.ok_or("the death camera: the killer's node")?;
                        let world = self.world.as_ref().ok_or("the death camera: no world")?;
                        // its body: aibody's posed SEALs, else a follower's (a driven enemy's own Play: its player's
                        // parts, as the camera reads the player's)
                        let follower = || {
                            let pl = &self.followers.iter().find(|f| f.play.child == child)?.play.player;
                            let root = sim::pose::named(&pl.ps.parts, "skel_root").and_then(|i| pl.ps.parts.parts[i].as_ref()).map(|p| p.pos)?;
                            Some((root, !pl.body.alive))
                        };
                        let (root, dead) = self.ai_bodies.as_ref().and_then(|b| b.camera_read(child)).or_else(follower).ok_or("the death camera: the killer's body (its skeleton root)")?;
                        let node = world.tree.children[child].matrix();
                        let pos = [node[12], node[13], node[14]];
                        let st = if dead { 8 } else { 0 };
                        Some(sim::camera::Followed {
                            node,
                            pos_w: pos,
                            root,
                            aim_pitch: 0.0,
                            head_pitch: None,
                            state: st,
                            top_state: st,
                            desired_peek: 2,
                            is_player: false,
                            alive: !dead,
                            inwater: false,
                            mounted_or_ladder: false,
                            m_1344: [0.0, 1.0, 0.0],
                            aim_point: [0.0; 3],
                            fp_no_pullback: None,
                        })
                    }
                };
                let low = other.as_ref().is_none_or(|o| !o.alive);
                // (lane n36) online: state 3's look is the camera tick's (from its point); state 7's ease is refused
                let (euler, watch) = match dc.state {
                    3 => {
                        let killer_pos = remote_pos.ok_or("the death camera's watch: the killer's m_posW (no remote SEAL)")?;
                        ([0.0; 3], Some(sim::camera::Watch { dc: dc.clone(), killer_pos, pitch_low: low }))
                    }
                    7 if online => return Err("the death camera online in state 7: GetTetherCamPoints' ease (m_44) not written"),
                    _ => (dc.look(dt, low, stick)?, None),
                };
                p.dead_view = Some(play::DeadView { other, refollowed, euler, head_turns, watch });
                Ok(())
            });
            if let Err(e) = r {
                eprintln!("[combat] the death camera refused: {e}");
                cb.death_cam = None;
            }
        }
    }

    /// (lane pplayer18) The mission's walk (the scheduler's CZAnims, priority 3.0) and what its films and pop-ups
    /// read of the player and left: between the player's PreTick and Tick (`Play::resume_pre`), or after its step where
    /// no tick ran this frame.
    fn walk_run(&mut self, p: &mut play::Play, pad: &play::Pad, dt: f32, cross: bool) {
        let last = self.mz.as_ref().and_then(|m| m.last_cam).unwrap_or_else(|| p.camera().matrix());
        // (lane pplayer5) PLAYER_INDOORS: the player body's m_inside as its tick left it (`None`
        // until it has stood on a polygon flagged 26: the command refuses)
        if let Some(f) = self.mz.as_mut().and_then(|m| m.free.as_mut()) {
            // (lane snd7) a player the mission made (CMission's: no seed record) has the constructor's m_inside until its first
            // stand on a polygon flagged 26 -- clear (the port answers PLAYER_INDOORS 0 from frame 0: check_camera_inside_state1
            // starts outside_noise at once)
            f.player_inside = p.player.inside.or(p.player.gate_computed.then_some(false));
            f.third_person = p.cam.as_ref().map(|(c, _, _)| c.mode != sim::camera::MODE_FP);
            // (lane pworld9) CameraZoom::Tick's lens block: the zoom ticks since the last walk (the walk takes them
            // after its scheduler); the pause menu's HoldLensFx(2) / ReleaseLensFx(2) as the camera took them
            // (lane pworld10) a weapon's zoom state's lens by the kit's goggles, the night, the mission's overrides
            let night = self.world.as_ref().is_some_and(|w| w.night_mission);
            f.lensfx.weapon = client::mzfree::WeaponLens::from_kit(&p.player.body.kit, night, self.weapon_overrides);
            // (lane n38) a LAN round is a network game: OnMissionStart's ReInit_Init resets the lens effects
            f.lensfx.net = self.lanr.is_some();
            if let Some(c) = p.cam.as_mut() {
                f.lensfx.zoom.extend(std::mem::take(&mut c.0.lens_zoom));
                f.lensfx.pause.extend(std::mem::take(&mut c.0.lens_pause));
            }
        }
        // lane ai8: what the followers' Ticks read of the player this frame
        // (lane ai2) the body's node (`m_node->m_matrix`: what GetDuckStance's facing and the rush read), not the render
        // tree's child -- which holds the load's unit matrix until the first tick poses it: frame 0's followers saw the
        // player facing +z (SEAL 3's SetStanceDelayed asked prone at frame 0, crouch again at 1: an extra draw)
        let row2 = self.world.as_ref().and_then(|w| w.tree.children.get(p.child)).map(|_| p.player.node_matrix());
        if let (Some(m), Some(r)) = (self.mz.as_mut(), row2)
            && let (Some(maps), Some(f)) = (m.aimaps.as_ref(), m.free.as_mut())
        {
            f.player_place(maps, p.player.pos, p.player.vel_w, [r[8], r[9], r[10]]);
            // (lane ai27) what the rush reads of its target: the node's row 0, GetStance(false), m_inside
            f.follow.player_more = Some(([r[0], r[1], r[2]], p.player.body.stack.state as i32, p.player.inside));
        }
        // (lane ai7) "ai_pre_tick" (0.9): the snoozer's pass before entity_pre_tick -- the bodies' PreTicks read its doze
        self.snooze_in_now();
        if let Some(m) = self.mz.as_mut() {
            m.snooze_pre(dt);
        }
        // lane ai9: the followers' bodies as their AI reads them this frame (made before the frame's PreTickAll: below)
        if let Some(r) = row2 {
            self.followers_pre(p, [r[8], r[9], r[10]]);
        }
        // (lane pworld8) the films' inputs: the player's menu state, input switch, life, zoom state, the cross
        if let Some(f) = self.mz.as_mut().and_then(|m| m.film.as_mut()) {
            f.menu = p.player.gate.menustate;
            f.input_enabled = p.player.gate.input_enabled;
            f.owner_alive = Some(p.player.body.alive);
            f.zoom_state = Some(p.player.zoom.state as i32);
            f.cross_rising = cross;
        }
        // (lane pworld10) the pop-ups lent to the walk (HUD_TRIGGER_POPUP: hudOpenPopup's state, the player's)
        if let Some(m) = self.mz.as_mut() {
            m.popups = p.popups.take();
            if let Some(x) = m.popups.as_mut() {
                let g = x.gate.get_or_insert(client::popup::Gate { menu: 0, owner_alive: true, help: None, abort: None });
                g.menu = p.player.gate.menustate;
                g.owner_alive = p.player.body.alive;
            }
        }
        // (lane n48) CMission::TickInFirefight's danger (CMission::Tick, ahead of the AIs': the lists, alertness and targets
        // as the last frame left them), handed to the jukebox's tick
        if let (Some(m), Some(live)) = (self.mz.as_mut(), self.tlive.as_ref())
            && let Some(f) = m.free.as_mut()
            && live.seeded
        {
            let me = f.seals.iter().position(|s| s.player);
            let ctls = &f.ctls;
            let ai = |j: usize| -> Option<Result<(bool, f32, u8), String>> {
                let k = ctls.get(j)?.as_ref()?;
                Some(match &k.refused {
                    Some(r) => Err(format!("its controller refused ({r})")),
                    None => Ok((!(k.asleep || k.snoozing), k.aware.decay.value, k.aware.pending)),
                })
            };
            f.firefight = Some(match me {
                Some(me) => live.player_danger(me, &ai),
                None => Ok(0.0),
            });
        }
        self.world_tick(dt, last);
        if let Some(m) = self.mz.as_mut() {
            p.popups = m.popups.take();
            // (a film's menu state is written back below; without a film the pop-up's)
            if m.film.is_none()
                && let Some(g) = p.popups.as_ref().and_then(|x| x.gate)
            {
                p.player.gate.menustate = g.menu;
            }
            if let Some(x) = p.popups.as_ref().and_then(|x| x.shown()) {
                if p.popups.as_ref().is_some_and(|y| y.opened.len() > self.popups_seen) {
                    self.popups_seen = p.popups.as_ref().unwrap().opened.len();
                    eprintln!("[play] tick {}: the pop-up {:?} opened (menu state {:?}: the world paused)", p.ticks, String::from_utf8_lossy(&x.text_id), p.popups.as_ref().and_then(|y| y.gate).map(|g| g.menu));
                }
            }
        }
        // (lane pworld8) what the walk's films left: the menu state, the controllers' switch, the camera's dynamics,
        // the camera's hold, the pad's flush
        self.film_back(p, pad);
    }

    /// (lane pworld8) What a film left (the walk's, or its HudTick's): the menu state, the controllers' switch, the
    /// camera's dynamics, the camera's hold, the pad's flush.
    fn film_back(&mut self, p: &mut play::Play, pad: &play::Pad) {
        if let Some(f) = self.mz.as_mut().and_then(|m| m.film.as_mut()) {
            p.player.gate.menustate = f.menu;
            p.ctrl_switch = f.ctrl_switch;
            p.cam_controlled = f.dynamics;
            for h in std::mem::take(&mut f.cam_hold) {
                if let Some(c) = p.cam.as_mut() {
                    let r = if h { c.0.film_hold() } else { c.0.film_release() };
                    if let Err(e) = r {
                        eprintln!("[play] the film's camera: {e}");
                        p.refused.get_or_insert(e);
                    }
                }
            }
            // (lane pplayer18) PlayCamera's StopRumbler (the pad at dT 0, CInput::Flush)
            if std::mem::take(&mut f.stop_rumbler) {
                p.stop_rumbler(pad.raw);
            }
            if std::mem::take(&mut f.pad_flush) {
                p.pad_flush(pad.raw);
            }
        }
    }

    /// (lane n29) Frame `k`'s start (its tick `tick`): the remote SEAL's object freed by the update that ended the frame
    /// before (its client left: NetClientLeaves) -> RemoteSealDeletionCallback -> CZSealBody::Destroy -- dead, team 0, id
    /// invalid, state 8, ticked no more -- before the frame's target lists and sensing read it (ctc4/1: 16856's update,
    /// frame 3638).
    /// (lane n33) Frame `tick`'s start (after `lan_gone`): the Hits HitPacketHandler took in the updates before it (every
    /// update numbered `tick`: waited for), on this console's player (`Combat::net_hit`) -- only in play
    /// (major state 3; the abort valve is not modelled: 0); the player's health then as UpdateLocalSeal sends it.
    fn lan_hits(&mut self, p: &mut play::Play, tick: usize) {
        // every update numbered `tick` done: the harness's close of the states below tick + 1 (sent before it waits on
        // this frame's tick), so every Hit numbered `tick` has been handed (sent before its update's state). Not once the
        // remote SEAL is gone: its client left, no Hit comes after the state that freed it, and the harness sends no
        // more states or closes for it (rrg: the joiner waited at frame 3638, the host's leave, until rr.sh's timeout)
        // (lane n35) and that state's fields applied as RemoteSealUpdateCallback does inside the update, before the frame's
        // scripts: its health bytes' OnDeath refreshes the team valves the frame's objectives read (ckl1's host: the
        // death and objectives' seq 3 in one frame, 1163; in the remote's tick the script saw it a frame late)
        if let Some(l) = self.lanr.as_mut().filter(|l| l.body.gone.is_none())
            && let Some(v) = l.vlan.as_mut()
            && let (Some((obj, _, fields)), _) = v(tick, true)
            && let Some(r) = l.body.remote.as_mut()
        {
            for f in fields {
                let _ = r.field(f, &obj);
            }
        }
        self.lan_credit(p);
        self.lan_death();
        // (lane n36) a dead player's kit drop runs in its own tick (func_005A2680's callback, before UpdateAimParams): its
        // inputs armed here, before the frame's tick, the pickups lent (taken back after the tick)
        if p.player.kit_drop.is_none()
            && let Some(cb) = self.combat.as_mut()
            && cb.player_dead
        {
            let team = self.mz.as_ref().and_then(|m| m.free.as_ref()).and_then(|f| f.seals.iter().find(|s| s.player)).map_or(1, |s| s.team);
            match self.mz.as_ref().and_then(|m| netgame::valve(&m.z, b"mp_allow_respawn")) {
                Some(v) => {
                    p.player.kit_drop = Some(sim::pickup::KitDrop {
                        pickups: std::mem::take(&mut cb.pickups),
                        id: 2,
                        team,
                        online: true,
                        spectator: false,
                        ghost: false,
                        respawns: v != 0,
                        done: vec![],
                    })
                }
                None => {
                    let why = "the death's kit drop online: the game's respawns (mp_allow_respawn) not known";
                    *cb.refused.entry(why.to_string()).or_insert(0) += 1;
                }
            }
        }
        // (lane n35) a client's RemoteGameUpdateCallback on each game object received in the updates numbered through
        // `tick` (sent before their numbers' closes), then CMission::Tick's client arm
        // (lane n41) on the record path the record's own (`rec_game`): the updates numbered through this frame
        if let (Some(g), Some(m)) = (self.net_game.as_mut(), self.mz.as_mut())
            && !g.master
        {
            let k = play::PADREC_FRAME.load(std::sync::atomic::Ordering::Relaxed) as usize;
            let taken: Vec<Vec<u8>> = match self.lan_game.as_ref() {
                Some(rx) => rx.try_iter().map(|(_, d)| d).collect(),
                None => {
                    let n = self.rec_game.iter().take_while(|(f, _)| *f <= k).count();
                    self.rec_game.drain(..n).map(|(_, d)| d).collect()
                }
            };
            for d in taken {
                // (lane n36) OnMissionComplete's every entity told (CSealCtrl::OnMissionEnd: m_input_enabled cleared): the
                // frame's tick puts the weapon away (ControlTick's menu arm, SetWeaponState(2): field 13 = 2)
                if g.client_take(&mut m.z, &d, k) {
                    p.player.player_controls(true);
                    // (lane n39) _OnMissionComplete before this frame's scripts
                    if let Some(f) = m.free.as_mut() {
                        f.round_over = true;
                    }
                }
            }
        }
        let Some((rx, held)) = self.lan_hits.as_mut() else { return };
        held.extend(rx.try_iter());
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(held).into_iter().partition(|(t, _)| *t <= tick);
        *held = later;
        let me = self.lanr.as_ref().map(|l| l.pid as u16);
        // the --play round is in play from its first frame (major state 3: the records' play starts there)
        let major = 3;
        if let (Some(cb), Some(mz), Some(me)) = (self.combat.as_mut(), self.mz.as_mut(), me) {
            for m in now.into_iter().flat_map(|(_, h)| h) {
                match m {
                    net::app::Msg::Hit(h) => {
                        if lan::hit::handled(0, major) {
                            cb.net_hit(&h, me, mz);
                        }
                    }
                    m => cb.net_pickup(&m, mz, &|i| pickup_box(&self.engine.assets, self.chars.as_ref().map(|c| &c.cast.weapons[..]), i)),
                }
            }
            p.net_health = cb.player_net();
        }
        self.player_hit_effects(p);
    }

    fn lan_gone(&mut self, k: usize, tick: usize) {
        let Some(l) = self.lanr.as_mut() else { return };
        if l.body.remote.is_none() || l.body.gone.is_some() {
            return;
        }
        let gone = match l.vlan.as_mut() {
            Some(v) => v(tick, false).1,
            None => l.gone.is_some_and(|g| k >= g),
        };
        if !gone {
            return;
        }
        eprintln!("[n29] the remote SEAL {} deleted at frame {k} (its client left: NetClientLeaves freed the object; CZSealBody::Destroy)", l.idx);
        l.body.gone = Some(k);
        if let Some(r) = l.body.remote.as_mut() {
            r.destroy();
        }
        let my_team = self.collide.lan.as_mut().map(|s| {
            s.destroyed = true;
            s.my_team
        });
        // (lane n35) a client whose master left is the session master now (zDoClientLeavesCallback, in the update that
        // freed the object -- before this frame's Destroy): its RefreshTeamValves counts again. Two consoles: the one
        // left is the master (ctc4/1's 16856: Master { client: 1 }); with more, the record's Master event would decide
        if let Some(g) = self.net_game.as_mut().filter(|g| !g.master) {
            g.master = true;
            if let Some(m) = self.mz.as_mut() {
                m.set_lan_master();
            }
            eprintln!("[n35] frame {k}: the master left -- this side the session master (RefreshTeamValves counts again)");
        }
        // Destroy's theMission.RefreshTeamValves(): its team mask 0 -- counted on none
        if let (Some(m), Some(t)) = (self.mz.as_mut(), my_team) {
            m.set_lan_teams(t, None);
            eprintln!(
                "[n29] frame {k}: the team valves after the Destroy: {}",
                m.z.valves.iter().filter(|v| v.name.starts_with(b"aiteam") && v.value != 0).map(|v| format!("{}={}", String::from_utf8_lossy(&v.name), v.value)).collect::<Vec<_>>().join(" ")
            );
        }
    }

    /// (lane n35) After a frame: the round over in it (OnMissionComplete's CMPExitState pushed: `NetGame::over_at`), the
    /// pause between rounds, which the play's ticks never see -- the master's ReplayMission (`MPMajorGameState(5)`), then
    /// CMPExitState::Tick's case 5: every SEAL's RemoteRespawn(false), OnMissionStart (func_002A6C50: mp_winner 64, the
    /// launch time, the major state 3 on the master). The harness is handed both game objects and the respawned SEAL's
    /// (`vlan_join::Pause`), numbered by the frame's last tick; every other frame hands None.
    /// Not modelled: the scripts' restart (the mission's anim sets' UnInit and Start), the stats kept, the pickups, the HUD.
    fn round_pause(&mut self, p: &mut play::Play) {
        let k = p.ticks.saturating_sub(1) as usize;
        let frame = play::PADREC_FRAME.load(std::sync::atomic::Ordering::Relaxed) as usize;
        let ended = self.net_game.as_ref().is_some_and(|g| g.over_at == Some(frame) && g.major == netgame::MAJOR_ROUNDOVER);
        let mut pause = None;
        let mut exit = None;
        if ended {
            // (lane n36) CMPExitState::Init (the frame after the push; nothing ticks between): the round's credit, the game's
            // stats, UpdateLocalSeal
            if let (Some(mz), Some(team)) = (self.mz.as_ref(), self.collide.lan.as_ref().map(|s| s.my_team)) {
                let winner = netgame::valve(&mz.z, b"mp_winner").map_or(64, i32::from);
                exit = p.mp_exit(winner, team);
                let n = &p.net_life;
                eprintln!("[n36] frame {frame}: CMPExitState::Init: winner {winner}, the round's score {} -- the game's deaths/kills/score {:?}", n.score, n.game);
            }
            match self.respawn_c.clone() {
                Some((c, m)) => match p.respawn(c, m) {
                    Ok(()) => {
                        eprintln!("[n35] frame {frame}: RemoteRespawn(false): the player made again at {:?} (tick {k})", p.player.pos);
                        // (lane n36) ReCreate's fresh m_targets: the player's own list rebuilt at the next update
                        if let Some(l) = self.tlive.as_mut() {
                            l.recreate(|s| s.player);
                        }
                        if let Some(cb) = self.combat.as_mut() {
                            cb.player_respawned();
                        }
                        let master = self.net_game.as_ref().is_some_and(|g| g.master);
                        let (mut replay, mut start) = (None, None);
                        // ReplayMission's major 5 goes out before CMPExitState's case 5 respawns anyone: its team valves
                        // are the round's end (the dead SEAL's team 08 still 0), not the respawn's recount
                        if master && let (Some(g), Some(mz)) = (self.net_game.as_ref(), self.mz.as_ref()) {
                            let mut r = g.state(&mz.z);
                            r.major = 5;
                            replay = Some(r);
                        }
                        // (lane n40) ReCreate's constructor: CBlink::CBlink's first wait, 2 + 6 r, on the mission's stream (a
                        // making's draw at the round's start, taken before the stream begins there) -- the player's
                        if let Some(mz) = self.mz.as_mut().filter(|m| m.free.is_some()) {
                            let r = mz.draw();
                            p.player.blink = Some(sim::pose::Blink::new(2.0f32 + 6.0f32 * (4.656_613e-10f32 * r as f32)));
                        }
                        self.lan_respawn_remote(frame);
                        // (lane n40) OnMissionStart's CHUD::ReInit_Init (online): StopShake
                        if let (Some(cb), Some(mz)) = (self.combat.as_mut(), self.mz.as_mut().filter(|m| m.free.is_some())) {
                            cb.hud_reinit(mz);
                        }
                        if let (Some(g), Some(mz)) = (self.net_game.as_mut(), self.mz.as_mut()) {
                            // a client's round stays over until its game object's major state leaves 4 (`client_take`)
                            if master {
                                g.over_at = None;
                                g.major = netgame::MAJOR_PLAY;
                            }
                            g.delay = -1.0;
                            // OnMissionStart's outcome valves shut, func_002A6C50's mp_winner 64 and scores
                            for v in [&b"mission_complete"[..], b"mission_failure", b"mission_abort", b"mission_timeout", b"mp_game_over"] {
                                netgame::set_valve(&mut mz.z, v, 0);
                            }
                            netgame::set_valve(&mut mz.z, b"mp_winner", 64);
                            if master {
                                let mut st = g.state(&mz.z);
                                st.launch = true;
                                start = Some(st);
                            }
                        }
                        // (lane n39) OnMissionStart's scripts and lens effects, and UnInit's restart of them, before the
                        // next walk
                        if let Some(f) = self.mz.as_mut().and_then(|m| m.free.as_mut()) {
                            f.round_restart = true;
                        }
                        pause = Some(vlan_join::Pause { replay, start, exit: exit.take(), seal: Some(p.respawn_obj()) });
                        // (lane n36) CMPExitState::UnInit at the pop, after the respawn's update: the next tick's object
                        // carries the round's stats reset
                        p.mp_uninit();
                    }
                    Err(e) => eprintln!("[n35] frame {frame}: the respawn refused: {e}"),
                },
                None => eprintln!("[n35] frame {frame}: the round ended, no start to respawn the player from"),
            }
        }
        if let Some(tx) = play::VLAN_PAUSE.get() {
            let _ = tx.lock().unwrap().send((k, pause));
        }
    }

    /// (lane n35) RemoteRespawn(false) on the LAN round's remote SEAL (`lan::seal::Remote::respawn`: ReCreate from its
    /// object, `func_002B8100`'s spawn for its client -- kind 0: not a respawning game type --, the controller's kept
    /// place), then the player and it counted again (RefreshTeamValves). Two consoles: the remote's client is the one
    /// this side (PADREC_SPAWN's) is not.
    fn lan_respawn_remote(&mut self, frame: usize) {
        let my_team = self.collide.lan.as_ref().map(|s| s.my_team);
        let mut its_team = None;
        if let Some(l) = self.lanr.as_mut()
            && l.body.gone.is_none()
            && let (Some(r), Some(data), Some(w)) = (l.body.remote.as_mut(), l.body.last_obj.clone(), self.world.as_ref())
        {
            let db = self.hud.db.clone().unwrap_or_default();
            let its = self.collide.lan.as_ref().map(|s| s.its_team);
            let mine = std::env::var("PADREC_SPAWN").ok().and_then(|v| v.split_once(',').and_then(|(_, c)| c.parse::<u32>().ok())).unwrap_or(0);
            let res = sim::aimap::AiMaps::load(&mut self.files, &db, &self.ovl.zsealetc).map_err(|e| e.to_string()).and_then(|maps| {
                // RemoteRespawn(false)'s kind: func_002C30B0 ? 2 : 0 -- func_002C30B0 has no source in the decomp; on ckl1 the
                // SEALs' side (TEAM_SEALS 0x80000100, the joiner) spawns at kind 2 and the terrorists' (the host) at 0:
                // read here as the SEALs' bit, a prediction one record's two sides agree with
                let kind = if its.is_some_and(|t| t & 0x8000_0000 != 0) { 2 } else { 0 };
                let m = lan::seal::spawn_matrix(&maps, kind, 1 - mine.min(1)).ok_or("no such spore")?;
                r.respawn(&mut self.files, &self.ovl, &mut self.engine.assets, w, &db, l.idx, &data, &m).map_err(|e| e.to_string())?;
                Ok(m)
            });
            match res {
                Ok(m) => {
                    l.died = None;
                    l.respawned = true;
                    // (lane n40) ReCreate's CBlink: its first wait drawn
                    if let Some(mz) = self.mz.as_mut().filter(|m| m.free.is_some()) {
                        let v = mz.draw();
                        r.player.blink = Some(sim::pose::Blink::new(2.0f32 + 6.0f32 * (4.656_613e-10f32 * v as f32)));
                    }
                    its_team = self.collide.lan.as_ref().map(|s| s.its_team);
                    eprintln!("[n35] frame {frame}: the remote SEAL {} respawned at {:?}", l.idx, [m[12], m[13], m[14]]);
                    // (lane n36) its ReCreate's fresh m_targets
                    if let Some(t) = self.tlive.as_mut() {
                        t.recreate(|s| s.remote);
                    }
                }
                Err(e) => eprintln!("[n35] frame {frame}: the remote SEAL's respawn refused: {e}"),
            }
        }
        if let (Some(m), Some(t)) = (self.mz.as_mut(), my_team) {
            m.lan_respawn(t, its_team);
        }
    }

    /// (lane n36) HandleKiller's credit on the remote SEAL (its field 24, `lan::seal::Remote::credited`) when the killer is
    /// this console's player: CSealStats::Kill (an enemy: the kills, the score up 2) or func_00545C10 (a team-mate: the
    /// score down 2) on the player's stats -- StatCounts takes the killer's own console only. The kill valve and
    /// func_00544D60's are not modelled here.
    fn lan_credit(&mut self, p: &mut play::Play) {
        let Some(l) = self.lanr.as_mut() else { return };
        let Some(k) = l.body.remote.as_mut().and_then(|r| r.credited.take()) else { return };
        if k != l.pid {
            return;
        }
        let mate = self.collide.lan.as_ref().is_some_and(|s| s.my_team & s.its_team != 0);
        if mate {
            p.net_life.score -= 2;
        } else {
            p.net_life.kills += 1;
            p.net_life.score += 2;
        }
        eprintln!("[n36] the remote SEAL {}'s kill credited to the player {k}: kills {} score {}", l.idx, p.net_life.kills, p.net_life.score);
    }

    /// (lane n33) The remote SEAL's health bytes killed it (func_005A5790's UpdateHealth -> SetHealth's OnDeath): the
    /// mission's RefreshTeamValves counts it no more (its team mask cleared, as Destroy's). (lane n35) Run where its fields
    /// are applied: the update before the frame on `--vlan` (`lan_hits`), the remote's tick on a record.
    fn lan_death(&mut self) {
        let Some(l) = self.lanr.as_mut() else { return };
        if l.died.is_some() || l.body.gone.is_some() || !l.body.remote.as_ref().is_some_and(|r| !r.health.alive) {
            return;
        }
        let k = play::PADREC_FRAME.load(std::sync::atomic::Ordering::Relaxed) as usize;
        l.died = Some(k);
        let idx = l.idx;
        let my_team = self.collide.lan.as_ref().map(|s| s.my_team);
        if let (Some(m), Some(t)) = (self.mz.as_mut(), my_team) {
            m.set_lan_teams(t, None);
        }
        eprintln!(
            "[n33] frame {k}: the remote SEAL {idx} died (its health bytes); the team valves: {}",
            self.mz.as_ref().map_or(String::new(), |m| m.z.valves.iter().filter(|v| v.name.starts_with(b"aiteam") && v.value != 0).map(|v| format!("{}={}", String::from_utf8_lossy(&v.name), v.value)).collect::<Vec<_>>().join(" "))
        );
    }

    /// (lane n37) A LAN round's remote SEAL's PreTick (`lanremote::Body::tick_pre`), at the entities' PreTick after the
    /// local SEAL's and before the frame's scripts: the frame's object -- the record's, or the live harness's (every
    /// field taken up; the state numbered `ticks`, the frame not yet counted) -- taken up and the body's PreTick run.
    fn lan_pre(&mut self, p: &mut play::Play, dt: f32) {
        let Some(mut l) = self.lanr.take() else { return };
        if self.collide.lan.is_some() {
            let k = play::PADREC_FRAME.load(std::sync::atomic::Ordering::Relaxed) as usize;
            let o = match l.vlan.as_mut() {
                // (lane n28) its draws (PickVariant, the blink: lane n44) the record's for the frame, as the player's are live (`rec_draws`)
                Some(v) => {
                    let draws = l.objs.get(k).and_then(|o| o.as_ref()).map(|o| o.draws.clone()).unwrap_or_default();
                    let n = p.ticks as usize;
                    // (lane n35) the Push Blends of the updates through this state: PushBlendPacketHandler on the other
                    // side's SEAL (its flinch, WeaponHitAnim's message), as the record's path takes them
                    let mut blends = vec![];
                    if let Some((rx, held)) = self.lan_blends.as_mut() {
                        held.extend(rx.try_iter());
                        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(held).into_iter().partition(|(t, _)| *t <= n);
                        *held = later;
                        blends = now.into_iter().flat_map(|(_, b)| b).filter(|m| m.m_0 == l.idx).collect();
                    }
                    // (lane n35) the update's fields were applied where RemoteSealUpdateCallback runs (`lan_hits`, before
                    // the frame's scripts): any left are a later state's
                    v(n, true).0.map(|(obj, now, fields)| lanremote::RecObj { fields, blends, obj, now, draws, pose: None, lod: None, pickups: vec![] })
                }
                None => l.objs.get_mut(k).and_then(|o| o.take()),
            };
            // (lane n37) a record's pickups this frame's update took (the live harness's come with its Hits: `lan_hits`)
            let mut o = o;
            if let Some(o) = o.as_mut()
                && let (Some(cb), Some(mz)) = (self.combat.as_mut(), self.mz.as_mut())
            {
                for m in std::mem::take(&mut o.pickups) {
                    cb.net_pickup(&m, mz, &|i| pickup_box(&self.engine.assets, self.chars.as_ref().map(|c| &c.cast.weapons[..]), i));
                }
            }
            // (lane n29) destroyed (`lan_gone`, at the frame's start): ticked no more
            let o = o.filter(|_| l.body.gone.is_none());
            // (lane n27) the camera SEAL's UpdateLODFlags on it this frame (lod_frame ran in the player's PreTick)
            l.body.lod = self.lod.remote.map(|f| (f & sim::tlist::LOD_INTERP != 0, f & sim::tlist::LOD_LEAN != 0, f & sim::tlist::LOD_RECOIL != 0));
            l.body.blink_eyes = self.lod.remote.map(|f| f & sim::tlist::LOD_BLINK != 0);
            if l.body.remote.is_none() && l.body.blink_made.is_none() {
                l.body.blink_made = remote_blink_wait(self.pre_draws.as_deref(), &self.blink_made, self.mz.as_ref());
            }
            if let (Some(o), Some(w)) = (o, self.world.as_ref()) {
                let db = self.hud.db.clone().unwrap_or_default();
                let rand = self.mz.as_mut().filter(|m| m.free.is_some()).map(|m| &mut m.ps.rand);
                l.body.tick_pre(&mut self.files, &self.ovl, &mut self.engine.assets, w, &db, l.idx, &o, dt, rand);
            }
            // (lane n37) the shots its PreTick played (CRemoteCtrl::PreTick's FireCur): the rounds, the fire anims
            if let Some(r) = l.body.remote.as_mut()
                && let (Some(cb), Some(mz)) = (self.combat.as_mut(), self.mz.as_mut())
            {
                let shots = std::mem::take(&mut r.shots);
                let a = &r.player.aim;
                let q = r.player.quat.mul(&sim::body::Quat(a.fire_rot)).normalize().0;
                let mut fm = gamez::chars::IDENTITY;
                gamez::chars::quat_to_matrix(&q, &mut fm);
                for k in 0..3 {
                    fm[12 + k] = a.fire_node[k] + r.player.pos[k];
                }
                for s in &shots {
                    cb.remote_shot(s, l.pid, fm, a.fire_local, mz);
                }
            }
        }
        self.lanr = Some(l);
    }

    /// (lane n26) A LAN round's remote SEAL's frame (`lanremote`): the frame's object -- the record's, or the live harness's
    /// (every field taken up) -- its body ticked with the local SEAL as its online CollidePlayers target (its node's place
    /// as the last frame ended, `local_pos`), then its posed body handed to the camera's reticle cast.
    /// (lane n37) A body's archive callbacks this tick (`sim::machine::ZCalls`: CZBodyAnimBlend::CallbackTick's
    /// `ActivateArg(1, 2, node)` on the root part's parent -- the SEAL's node, at its place and turn), queued for the next
    /// walk: the entities tick at 4.6, past the anims' 3.0 (ckl1's dead remote's death anim: toss_radio at 1174).
    fn body_zcalls(mz: Option<&mut client::mzanim::Mission>, key: &str, pl: &mut sim::play::Player, vu0: Option<&mut sim::body::Vu0>) {
        let calls = std::mem::take(&mut pl.body.zcalls.0);
        let Some(mz) = mz.filter(|m| m.free.is_some()) else { return };
        // (lane n50) the parts an anim looked up under the SEAL's node, where this frame's tick put them (every part when
        // a callback is about to run: its anims look under the node at their first walk)
        if let Some(vu0) = vu0 {
            let all = !calls.is_empty();
            mz.host_parts(key.as_bytes(), all, |want| Self::seal_part_matrices(pl, vu0, want));
        }
        if calls.is_empty() {
            return;
        }
        let mut m = gamez::chars::IDENTITY;
        gamez::chars::quat_to_matrix(&pl.quat.0, &mut m);
        m[12] = pl.pos[0];
        m[13] = pl.pos[1];
        m[14] = pl.pos[2];
        let node = mz.host_node(key.as_bytes(), m);
        for c in calls {
            mz.queue_anim(&String::from_utf8_lossy(&c), Some(vec![ui::exec::Arg::Node(2, node)]));
        }
    }

    /// (lane n50) The SEAL's parts' world matrices (each part's node under the body's: PartInSpace's place turned by the
    /// body, its turn the body's on the part's), those `want` names. Not the game's node chain bit for bit (its
    /// OrientParts matrices multiplied down): a particle source's place and range test read it.
    fn seal_part_matrices(pl: &sim::play::Player, vu0: &mut sim::body::Vu0, want: &mut dyn FnMut(&str) -> bool) -> Vec<(String, [f32; 16])> {
        let mut bm = gamez::chars::IDENTITY;
        gamez::chars::quat_to_matrix(&pl.quat.0, &mut bm);
        let mut out = vec![];
        for (id, part) in pl.ps.parts.parts.iter().enumerate() {
            let Some(part) = part else { continue };
            if !want(&part.name) {
                continue;
            }
            let Ok((p, q)) = pl.ps.parts.part_in_space(vu0, id, None) else { continue };
            let w: [f32; 3] = std::array::from_fn(|c| p[0] * bm[c] + p[1] * bm[4 + c] + p[2] * bm[8 + c]);
            let rq = pl.quat.mul(&sim::body::Quat(q)).normalize().0;
            let mut m = gamez::chars::IDENTITY;
            gamez::chars::quat_to_matrix(&rq, &mut m);
            m[12] = w[0] + pl.pos[0];
            m[13] = w[1] + pl.pos[1];
            m[14] = w[2] + pl.pos[2];
            out.push((part.name.clone(), m));
        }
        out
    }

    fn lan_frame(&mut self, p: &mut play::Play, local_pos: [f32; 3]) {
        let Some(mut l) = self.lanr.take() else { return };
        if self.collide.lan.is_some() {
            if let Some(w) = self.world.as_ref() {
                let me = p.player.collide_other(false);
                let rand = self.mz.as_mut().filter(|m| m.free.is_some()).map(|m| &mut m.ps.rand);
                l.body.tick_rest(w, &self.engine.assets, Some((l.pid, local_pos, me.state, me.weight)), rand);
            }
            if let Some(r) = l.body.remote.as_mut() {
                Self::body_zcalls(self.mz.as_mut(), "#seal_remote", &mut r.player, None);
            }
            self.lanr = Some(l);
            self.lan_credit(p);
            self.lan_death();
            l = self.lanr.take().unwrap();
            p.cast_chars = l.body.node(self.collide.person).into_iter().collect();
            // (lane n33) and a round's target: func_005A5A80's online arm reports a hit on it (the Hit message)
            p.cast_remote = (!p.cast_chars.is_empty()).then(|| l.body.remote.as_ref().map(|r| (l.idx, l.pid as u16, r.player.pos, r.health.alive))).flatten();
            // (lane n27) its body in the world, posed from its parts: the render stamps it (Rendered(2))
            if let (Some(r), Some(ch), Some(w)) = (l.body.remote.as_ref().filter(|_| l.body.refused.is_none()), self.chars.as_mut(), self.world.as_mut()) {
                if l.body.child.is_none() {
                    self.pipe.settle();
                    match client::seals::place(r.made.clone(), &mut self.engine.assets, w, &mut [&mut self.pipe]) {
                        Ok(pl) => {
                            eprintln!("[n27] the remote SEAL entered the world (child {})", pl.child);
                            l.body.child = Some(pl.child);
                            ch.seals.push((pl, 0, 0.0));
                        }
                        Err(e) => {
                            eprintln!("[n27] the remote SEAL not entered into the world: {e}");
                            l.body.child = Some(usize::MAX);
                        }
                    }
                }
                if let Some(c) = l.body.child
                    && let Some(s) = ch.seals.iter_mut().find(|s| s.0.child == c)
                {
                    play::pose_player(&r.player, &mut s.0.seal);
                    w.tree.children[c] = s.0.seal.node.clone();
                    for (k, m) in s.0.seal.palette().into_iter().enumerate() {
                        self.pipe.chars.palettes.insert((c, k as u32), m);
                    }
                }
            }
        }
        self.lanr = Some(l);
    }

    fn play_frame(&mut self, p: &mut play::Play, pad: &play::Pad, dt: f32) -> [f32; 16] {
        // (lane n26) the local SEAL's node as the last frame ended (the remote's online CollidePlayers target)
        let local_pos = p.player.pos;
        // (lane pplayer4) camera_jiggle's node (the mission ZAnim's, the last walk's) on the camera
        let effects = self.mz.as_ref().filter(|m| m.free.is_some()).and_then(|m| m.camera_effects());
        // (lane pworld8) the last tick's cross for the films' HudTick (CHUD::Tick after that frame: here before the walk)
        let cross = p.cross_rising;
        // (lane pworld9) the frame's last camera tick after the walk (the game's scheduler: the anims, then the camera)
        p.defer_camera = self.mz.as_ref().is_some_and(|m| m.free.is_some());
        // (lane ai13) the SEALs at the frame's PreTickAll (the target lists' places), then the player's ticks with
        // CollidePlayers between their halves against the followers as their last tick left them
        self.sn4_far = (|| Some(sim::play::world_mid_plane(self.world.as_ref()?)? + p.cam.as_ref()?.0.see_farther?))();
        self.sn4_dt = dt;
        // lane ai9: the followers' bodies made once the walk runs free -- (lane aibody7) before the first frame's
        // PreTickAll, as every SEAL is in the game (the player's first SensorPreTick perceives its teammates)
        if !self.followers_tried && self.mz.as_ref().is_some_and(|m| m.free.is_some()) && std::env::var("AI9_FOLLOW").map_or(true, |v| v != "0") {
            self.followers_tried = true;
            self.followers_setup();
        }
        self.pview = Some((p.cam.as_ref().map(|c| c.0.matrix), p.player.zoom.range, p.player.zoom.scope() || p.player.zoom.binocs()));
        // (lane aibody14) the player's footstep this frame's EventTicks read: the last tick's PrePostTick (the frame
        // before's; the bound where none is recorded for it)
        self.hear.player_foot = p.foot[1].filter(|(t, _)| *t == p.ticks).map(|(_, x)| x);
        // (lane aibody15) each driven AI body's the same (its own last tick's PrePostTick reading)
        self.hear.ai_foot = self.followers.iter().filter(|x| x.refused.is_none()).filter_map(|x| Some((x.idx, x.play.foot[1].filter(|(t, _)| *t == x.play.ticks)?.1))).collect();
        // (lane aibody17, lane loop's finding) CHUD::PauseGame -- the pause menu, a pop-up, CCoreState's fade: the
        // scheduler does not run, so no entity's PreTickAll either -- the target lists, the AIs' sensing and hearing
        // pass (SensorChance's draws on the game's stream), UpdateLODFlags; they had run on every paused frame. The
        // state the frame starts in, as the step's tick reads it (`Play::step_with`: a paused tick runs the menus only)
        let paused0 = p.paused();
        // (lane rand1) the scheduler's ParticleTick (0.2): the frame's first task, before the AIs' PreTicks
        if !paused0
            && let (Some(m), Some(w)) = (self.mz.as_mut(), self.world.as_mut())
            && m.free.is_some()
        {
            m.particle_tick(&mut w.tree, dt);
        }
        let seen = if paused0 { None } else { self.collide_seen(&mut p.player, p.child, &p.setup.mats) };
        // (lane ai3) the player's PreTick's sensing (UpdateViewCone, its base SensorPreTick) first of the SEALs' PreTicks;
        // each AI's runs at its turn in the walk's ai_tick, after the player's PreTick picks (`Scene::sense_pass`)
        if !paused0
            && let Some(mut mz) = self.mz.take()
        {
            if let Some(f) = mz.free.as_mut() {
                let (mut r, c) = (mz.ps.rand, f.follow.clock);
                self.sense_pass(follow::SensePart::PlayerPre, f, mz.aimaps.as_ref(), &mut r, c);
                mz.ps.rand = r;
            }
            self.mz = Some(mz);
        }
        // (lane aibody) the player's PreTick's UpdateLODFlags over its list as just updated, the last render's stamps
        if self.mz.as_ref().is_some_and(|m| m.free.is_some()) {
            if paused0 {
                // the paused frames still render (the world behind the menu): the next tick reads the last of them
                self.lod.renders = Some(self.pipe.renders);
                // (lane n27) and the stamps' last two renders (Rendered(2))
                self.lod_seen();
            } else {
                self.lod_frame(p);
            }
        }
        // (lane ai4) the player's m_blink_eyes: UpdateLODFlags sets it when its node was drawn (never clears it)
        if !paused0 && self.mz.as_ref().is_some_and(|m| m.free.is_some()) {
            let name = self.mz.as_ref().and_then(|m| m.free.as_ref()).and_then(|f| f.seals.iter().find(|s| s.player)).map(|s| s.name.clone());
            if p.player.blink.is_none()
                && let Some(t) = name.and_then(|n| self.blink_made.get(String::from_utf8_lossy(&n).as_ref()).copied())
            {
                p.player.blink = Some(sim::pose::Blink::new(t));
            }
            if let Some(b) = p.player.blink.as_mut() {
                b.eyes |= self.lod.own_blink;
            }
        }
        // (lane sense4) the player's m_targetSum, computed while no enemy came within its sight range (`tlist.rs`)
        let ts = self.player_target_sum(p);
        // (lane n24) each change said (the record's own is its `Wa` line's ws group)
        if p.target_sum_live.as_ref().and_then(|r| r.as_ref().ok()) != ts.as_ref().ok() {
            eprintln!("[n24] frame {}: the player's m_targetSum {:?}", play::PADREC_FRAME.load(std::sync::atomic::Ordering::Relaxed) as i64, ts);
        }
        p.target_sum_live = Some(ts);
        let k = self.collide.k;
        let pid = seen.as_ref().and_then(|s| s.iter().find(|x| !x.ai)).map(|x| x.id);
        // (lane sense4) the player's live target list's order (Err: refused -- every order tried, as before)
        let porder = pid.ok_or_else(|| "no player".to_string()).and_then(|id| self.live_order(id as usize - 1));
        let ticked = p.ctrl_switch;
        let mut last_check = self.collide.player_check;
        let mut pc = None;
        let mut probe_n = 0usize;
        // (lane pplayer18) made again for the Tick half after the walk (`Play::resume_pre`): the walk borrows the viewer
        macro_rules! make_hook {
            () => {{
                let (bodies, clean, person) = (&self.collide.bodies, &self.collide.clean, self.collide.person);
                let (probes, last_check, pc, seen, porder) = (&mut probe_n, &mut last_check, &mut pc, &seen, &porder);
                move |pl: &mut sim::play::Player, cx: &sim::machine::Ctx, m: &mut sim::play::Mid| -> Result<bool, &'static str> {
            let (Some(k), Some(seen), Some(id)) = (k, seen.as_ref(), pid) else { return Ok(false) };
            let check = pl.ctl_check_collision(cx, ticked, *last_check)?;
            *last_check = check;
            let me = pl.collide_me(cx, m, id, check, true)?;
            let others: Vec<([f32; 3], f32)> = seen.iter().filter(|s| s.id != id).map(|s| (s.pos, s.reach)).collect();
            let call = me.state != 8 && check && collide::moving(me.f44, k.stop_sq);
            let order = porder.as_ref().ok().map(|v| v.as_slice());
            let o = if call { Some(collide::collide_one(&me, seen, k.meet, order)?) } else { None };
            pl.collide_apply(m, o.as_ref(), &others);
            // (lane ai14) the bodies near the down probe posed into its batch
            if m.alt_chars && !m.chars_far
                && let Some(person) = person
            {
                let f = sim::play::Player::mid_f44(m);
                let pc = collide::probe_chars(bodies, clean, person, id, pl.pos, (f[0] * f[0] + f[2] * f[2]).sqrt());
                m.chars_stand = pc.as_ref().map(|p| p.1.clone()).unwrap_or_default();
                m.chars = pc.map(|p| p.0);
                *probes += 1;
            }
            let mut at = pl.collide_other(false);
            at.ai = false;
            let reach = seen.iter().find(|s| s.id == id).map_or(f32::INFINITY, |s| s.reach);
            *pc = Some((me, o, collide::Seen { id, pos: at.pos, state: at.state, weight: Some(at.weight), ai: false, alive: pl.body.alive, reach }));
            Ok(false)
                }
            }};
        }
        let w = self.world.as_ref().unwrap();
        // (lane pplayer12) PLAY_LIFT=T:H[,T:H] -- a harness switch, NOT the game (the port's PLAT_SIM_LIFT): at play tick T
        // the player teleported H units up (TeleportTo(pos, NULL)), so the game's fall and landing follow
        if let Ok(v) = std::env::var("PLAY_LIFT") {
            for (t, h) in v.split(',').filter_map(|x| x.split_once(':')).filter_map(|(t, h)| Some((t.parse::<u64>().ok()?, h.parse::<f32>().ok()?))) {
                if p.ticks == t {
                    let mut q = p.player.pos;
                    q[1] += h;
                    p.player.teleport_pos(q);
                    eprintln!("[play] tick {t}: PLAY_LIFT (NOT the game): the player lifted {h} to {q:?}");
                }
            }
        }
        // (lane pplayer11) the player's health in and out of its ticks (a landing's HandleFallingDamage)
        p.player.body.fall_health = self.combat.as_ref().and_then(|c| c.player_health());
        // (lane n50) HandleBloodDrip on the player's PrePostTick (its health known: the combat's)
        // (lane n50) a landing's SetHealth: CSealCtrl::OnSetHealth's pain cry -- whether its PickSound draws (the body draws
        // it in its tick, in place)
        p.player.body.fall_pain = self.mz.as_ref().and_then(|m| {
            let me = m.free.as_ref()?.seals.iter().position(|x| x.player)?;
            let v = m.vocal.as_ref()?;
            Some([v.pain_draws(me, 59)?, v.pain_draws(me, 60)?])
        });
        if p.player.blood.is_none() && p.player.body.fall_health.is_some() {
            p.player.blood = self.blood_textures.map(|textures| sim::play::BloodDrip { textures, ..Default::default() });
        }
        // (lane pplayer18) the walk -- the mission's CZAnims, priority 3.0 -- between the player's PreTick
        // (entity_pre_tick 1.0) and its Tick (entity_tick 4.6), st_core.cpp's AddTask list: the tick parked after
        // PreTick, the walk run, the Tick on what it left (m51bs's otc_init: the controllers off, the menu state 5)
        let split = self.mz.as_ref().is_some_and(|m| m.free.is_some());
        p.split_pre = split;
        // (lane n50) the player's HandleBloodDrip at the PrePostTick pass, after the followers' Ticks (below). Control
        // N50_NO_BLOOD_LATER=1
        p.player.blood_later = split && std::env::var_os("N50_NO_BLOOD_LATER").is_none();
        // (lane pplayer19) PickVariant's rand() is the game's one stream: the player's draws taken from the world's
        // (the walk's and the AIs') at its place in the frame, not a stream of its own
        let rand_in = |p: &mut play::Play, mz: &Option<client::mzanim::Mission>| {
            if let Some(m) = mz.as_ref() {
                p.player.rand = sim::ai::Lcg(m.ps.rand.state);
            }
        };
        let rand_out = |p: &play::Play, mz: &mut Option<client::mzanim::Mission>, at: &str| {
            if let Some(m) = mz.as_mut() {
                let mut n = 0u64;
                let mut g = sim::ai::Lcg(m.ps.rand.state);
                let mut v = vec![];
                while g.0 != p.player.rand.0 && n < 4096 {
                    v.push(g.rand());
                    n += 1;
                }
                if std::env::var("PP19_RAND_LOG").is_ok_and(|v| v == "1") && n > 0 {
                    eprintln!("[pp19] frame {}: the player's {at} drew {v:?} after {} draws", play::PADREC_FRAME.load(std::sync::atomic::Ordering::Relaxed), m.ps.rand.draws);
                }
                m.ps.rand.state = p.player.rand.0;
                m.ps.rand.draws += n;
            }
        };
        if std::env::var("PP19_TASKS").is_ok_and(|v| v.parse::<u64>().ok() == Some(play::PADREC_FRAME.load(std::sync::atomic::Ordering::Relaxed)))
            && let Some(m) = self.mz.as_ref()
        {
            let mut t: Vec<String> = m.z.task_names().into_iter().collect();
            t.sort();
            eprintln!("[pp19] tasks {t:?} effects {:?}", m.camera_effects());
        }
        rand_in(p, &self.mz);
        // (lane n36) online, theMission's clock for the PreTick's ground watch (`Player::m420`): the frame's as the walk
        // holds it -- the stamp and the watch read the same value, so where CMission::Tick's += dT falls cancels
        p.player.clock = p.player.online.as_ref().and(self.mz.as_ref().and_then(|m| m.free.as_ref()).map(|f| f.follow.clock));
        {
            let mut hook = make_hook!();
            p.step_with(pad, dt, w, &self.engine.assets, effects, &mut hook);
        }
        rand_out(p, &mut self.mz, "PreTick");
        // (lane n37) the remote SEAL's PreTick after the local SEAL's (the entities' order), before the scripts
        self.lan_pre(p, dt);
        // (lane n37) its fields were applied in that PreTick (a record's): a death they carried clears its team valve
        // before the frame's scripts (ckl1 1163: objectives' aiteam_08 test reads the death in the walk)
        self.lan_credit(p);
        self.lan_death();
        // (lane n37) weapon_pre_tick (3.0): CZProjectileList::PreTick's flyout machine, before the walk's anims
        if !p.paused()
            && let (Some(cb), Some(m)) = (self.combat.as_mut(), self.mz.as_mut())
            && m.free.is_some()
        {
            cb.flyout_tick(dt, m);
        }
        p.split_pre = false;
        let walked = p.parked_pre.is_some();
        if walked {
            if !p.paused() {
                self.walk_run(p, pad, dt, cross);
            }
            let w = self.world.as_ref().unwrap();
            let mut hook = make_hook!();
            rand_in(p, &self.mz);
            p.resume_pre(w, &self.engine.assets, effects, &mut hook);
            rand_out(p, &mut self.mz, "Tick");
            Self::body_zcalls(self.mz.as_mut(), "#seal_player", &mut p.player, Some(&mut p.vu0));
            // the window's further ticks of this frame (no record's dT): unsplit, as before
            if p.tick_dt.is_none() && p.parked.is_none() {
                p.step_with(pad, 0.0, w, &self.engine.assets, effects, &mut hook);
            }
        }
        // (lane ai7) HandleWater's ripple anims, where the player's Tick asked them
        let ev = std::mem::take(&mut p.player.water);
        if let Some(m) = self.mz.as_mut().filter(|m| m.free.is_some()) {
            m.seal_water(0, &ev);
        }
        if let (Some(cb), Some(h)) = (self.combat.as_mut(), p.player.body.fall_health.take()) {
            if cb.player_health().is_some_and(|o| o.ffc != h.ffc) {
                eprintln!("[play] tick {}: a landing's damage at speed {} (HandleFallingDamage): {:?} health {} alive {}", p.ticks, p.player.body.fall.speed, h.ffc, h.health, h.alive);
            }
            cb.set_player_health(h);
        }
        // (lane n50) the landing's pain cry drawn in the tick: PlayAt's pain arm played on that draw (m_painWait 3, the
        // group's weights), at the player's m_posW
        if let Some((kind, state, v)) = p.player.body.fall_pain_drawn.take() {
            let pos = p.player.pos;
            let r = self.mz.as_mut().ok_or("the mission not loaded").and_then(|m| {
                let me = m.free.as_ref().and_then(|f| f.seals.iter().position(|x| x.player)).ok_or("the player's census place not known")?;
                let voc = m.vocal.as_mut().ok_or("the voices not loaded")?;
                let mut once = Some(v as u32);
                voc.pain(me, kind, Some(pos), state, &mut || once.take().unwrap_or(u32::MAX)).map_err(|_| "the landing's pain cry: the voices' pick and the tick's draw differ")
            });
            if let Err(e) = r {
                p.refused.get_or_insert(e);
            }
        }
        // (lane pplayer12) a landing that killed the player: its credit and kind, the valve, the death camera; then
        // OnDeath's local arm (the body's m_isAlive the landing cleared; the zoom here, after the tick)
        if std::mem::take(&mut p.player.body.fall_death)
            && let (Some(cb), Some(mz)) = (self.combat.as_mut(), self.mz.as_mut())
        {
            cb.player_fell_dead(mz);
            p.on_death();
            if let Some(f) = mz.free.as_mut() {
                f.lensfx.died = true;
            }
            mz.listener_death();
        }
        self.collide.counts.probe_chars += probe_n;
        self.collide.player_check = last_check;
        if let Some(x) = pc {
            self.collide.player = Some(x);
        }
        // (lane combat) the rounds the player's kit fired cast at the mission's SEALs; a death to the walk's valves
        if self.combat.is_none()
            && let (Some(f), Some(ch)) = (self.mz.as_ref().and_then(|m| m.free.as_ref()), self.chars.as_ref())
        {
            // each SEAL's body: the world child aibody posed under its name (FreeSeal's `child` is the census's, made
            // before the bodies)
            let wt = self.world.as_ref().map(|w| &w.tree);
            let health: Vec<Option<([[f32; 6]; 3], usize)>> = f
                .seals
                .iter()
                .map(|s| {
                    let (pl, _, _) = ch.seals.iter().find(|(pl, _, _)| wt.and_then(|t| t.children.get(pl.child)).is_some_and(|n| n.name == s.name))?;
                    Some((ch.cast.chars.types.get(pl.seal.ty)?.health, pl.child))
                })
                .collect();
            // (lane combat4) the player's body: the play's world child, the health its custom type's (UiCharType1)
            let me = ch.cast.chars.types.iter().find(|t| t.name == b"UiCharType1").map(|t| (t.health, p.child));
            let mut cb = combat::Combat::new(&f.seals, &health, &mut self.files, &self.ovl, ch.cast.animsets.as_ref(), me);
            cb.set_tracer_models(self.engine.assets.find_model(b"tracer_ally").is_some(), self.engine.assets.find_model(b"tracer_enemy").is_some());
            // (lane n50) CMission::Open's ftsFixupAiMap on every AI map: the mission's own pickups listed
            if std::env::var_os("N50_NO_AI_DROP").is_none()
                && let Some(am) = self.aimaps.as_ref()
            {
                let owner = f.seals.iter().position(|s| s.player).map_or(0, |c| c as u32 + 2);
                let made = mission_pickups(am, &ch.cast.weapons, &|m| self.engine.assets.find_model(m).is_some(), owner);
                eprintln!("[combat] ftsFixupAiMap: {} pickups listed: {:?}", made.list.len(), made.list.iter().map(|p| (p.id, p.kind, p.item, p.pos)).collect::<Vec<_>>());
                cb.pickups = made;
            }
            self.combat = Some(cb);
        }
        // (lane combat4) SetCurAccuracy's inputs: the world camera's scrZ, the game camera's matrix and zoom aspect (its
        // [1] the same where zVid's aspect is 1), GetZ's two depths, the HUD's spread as last ticked
        let mut fire_later: Option<Option<sim::accuracy::AccIn>> = None;
        let acc = (|| {
            let (c, _, _) = p.cam.as_ref()?;
            if c.zoom.vid_aspect != 1.0 {
                return None;
            }
            let scr_z = self.mz.as_ref()?.campar.as_ref()?.cam.scrz;
            let k = self.hud.kit_ret()?;
            // (a scope's or binoculars' class -- 4 and up -- takes the sniper's drift: not modelled, refused)
            let zc = i8::try_from(p.player.zoom.state).ok().filter(|z| *z < 4)?;
            let m = p.player.node_matrix();
            let get_z = |q: [f32; 3]| {
                let cm = &c.matrix;
                let d = [(cm[12] - q[0]) * cm[8], (cm[13] - q[1]) * cm[9], (cm[14] - q[2]) * cm[10]];
                let mut a = 1.0f32 * d[0];
                a += 1.0 * d[1];
                a += 1.0 * d[2];
                a
            };
            let fp = p.player.aim.firepos;
            Some(sim::accuracy::AccIn {
                scr_z,
                aspect: c.zoom.aspect,
                zoom_class: zc,
                za: get_z(p.player.aim.point),
                zb: get_z([fp[0] + m[12], fp[1] + m[13], fp[2] + m[14]]),
                ret: k.offset,
                size: k.retsize,
                sniper: [0.0, 0.0],
                eb8: false,
                screen: (640, 448),
            })
        })();
        if let (Some(cb), Some(mz), Some(w)) = (self.combat.as_mut(), self.mz.as_mut(), self.world.as_ref()) {
            // (lane n50) the player's satchel at its first frame (follow's `src` fills the map only where it poses bodies)
            self.collide.satchel.entry(p.child).or_insert_with(|| collide::satchel_worn(&p.player.body.kit));
            cb.satchels = self.collide.satchel.iter().filter(|x| *x.1).map(|x| *x.0).collect();
            // (lane n50) the player's fire is its PrePostTick's (m_kit.Tick), after every body's Tick: here only the rounds'
            // registration; the shots at the player's turn in the PrePostTick pass below. Control N64_FIRE_EARLY=1 (delete
            // at merge): fired here, as before
            if std::env::var_os("N64_FIRE_EARLY").is_some() {
                cb.frame(p, w, &self.engine.assets, mz, acc);
            } else {
                cb.cast_only(p, w, &self.engine.assets);
                fire_later = Some(acc);
            }
            // (lane ai16) the AIs' fire, gated on their sighting of the player (none computed yet: refused)
            // (lane aibody3) wired to the AIs' computed sightings of the player (`tlist::Live::seen`: its CTarget's 0x200)
            let me = self.mz.as_ref().and_then(|m| m.free.as_ref()).and_then(|f| f.seals.iter().position(|s| s.player));
            let live = self.tlive.as_ref();
            cb.ai_attack(&|i| live?.seen(i, me?));
        }
        // (lane combat5's player death and death camera: `combat_land` and `death_cam_step`, lane pplayer14)
        if let (Some(cb), Some(mz)) = (self.combat.as_mut(), self.mz.as_mut()) {
            // (lane loop) the pause menu's abort: its valve written into the mission's (the scripts and the exit screen
            // read it), `nofade` read; CCoreState's EndMission once its fade is out -- CExitState::Init on the mission
            // state 4 (MISSION_ABORTED), or with the valve at 2 theGame.Pop(1): no exit screen
            p.nofade = mz.z.valve_by_name(b"nofade").is_some_and(|v| mz.z.valves[v].value == 1);
            // (CMission::Init's Create("mission_abort", VALVE_PERM): made here when the mission's walk has none -- its
            // place in the valve list the only difference)
            if let Some(v) = p.abort_valve {
                let i = mz.z.valve_create(b"mission_abort", 1);
                if mz.z.valves[i].value != v {
                    mz.z.set_valve(i, v as i32);
                    eprintln!("[combat] the pause menu's yes: mission_abort {v}");
                }
            }
            if p.core_end && !p.end_mission {
                p.end_mission = true;
                if p.abort_valve == Some(2) {
                    eprintln!("[combat] EndMission (the restart, valve 2): CExitState::Init's theGame.Pop(1) -- no exit screen, the mission again");
                    p.exit_popped = true;
                } else {
                    eprintln!("[combat] EndMission (aborted): the exit screen");
                    // (lane loop) the mission's db name (computed_start's: `--mission` leaves a path in self.maps)
                    let db = self.hud.db.clone().unwrap_or_else(|| self.maps[self.map].clone());
                    match exit_numbers(&mut self.files, &db, cb, mz, p.mission_state) {
                        Ok(e) => p.exit = Some(e),
                        Err(e) => eprintln!("[combat] the exit screen's numbers refused: {e}"),
                    }
                }
            }
            // (lane ai31) the "MissionFadeToEnd" task (CMission::FadeToEndMissionTick: the scheduler's, each frame, ahead of
            // the death camera: its first pass the frame after the camera's FadeToEndMission -- cb-die-1's EndMission frame,
            // hud_death)
            match p.end_fade.tick(dt) {
                Some(sim::endfade::Ev::Flash { a, out, faded, fade_in }) => {
                    eprintln!("[combat] the end fade: CHUD::Flash({a}, black, {out}, {faded}, {fade_in})");
                    p.hud_flashes.push([a, out, faded, fade_in]);
                }
                Some(sim::endfade::Ev::EndMission) => {
                    eprintln!(
                        "[combat] the end fade: EndMission -- the exit screen (CExitState: dlgExitState.rdr under run/extzanim.zar)"
                    );
                    p.end_mission = true;
                    // (lane pplayer16) EndMission's _OnMissionComplete: the player controller's OnMissionEnd (its input
                    // off) and ResetDeathCam (the camera's death state and saved tether; the state machine's words)
                    p.player.player_controls(true);
                    if let Some(d) = cb.death_cam.as_mut() {
                        d.reset_death_cam();
                    }
                    if let Some(c) = p.cam.as_mut() {
                        c.0.reset_death_cam();
                    }
                    // (lane ai31) CExitState::Init: the objectives counted, func_001F21B0 over the SEALs' counters
                    // (lane loop) the mission's db name (computed_start's: `--mission` leaves a path in self.maps)
                    let db = self.hud.db.clone().unwrap_or_else(|| self.maps[self.map].clone());
                    match exit_numbers(&mut self.files, &db, cb, mz, 3) {
                        Ok(e) => p.exit = Some(e),
                        Err(e) => eprintln!("[combat] the exit screen's numbers refused: {e}"),
                    }
                }
                None => {}
            }

        }
        // (lane n36) the kit drop the player's tick ran (a LAN round's): the pickups back, its answers told
        if let Some(k) = p.player.kit_drop.take()
            && let Some(cb) = self.combat.as_mut()
        {
            cb.pickups = k.pickups;
            for r in k.done {
                // (lane n40) DropAmmo's and DropItem's drop_item on each pickup's node
                if let (Ok(made), Some(mz)) = (&r, self.mz.as_mut().filter(|m| m.free.is_some())) {
                    for m in made {
                        if let sim::pickup::Made::Ammo { pickup } | sim::pickup::Made::Weapon { pickup, .. } = m {
                            combat::pickup_anim(pickup, mz, &|i| pickup_box(&self.engine.assets, self.chars.as_ref().map(|c| &c.cast.weapons[..]), i));
                        }
                    }
                }
                match r {
                    Ok(made) => eprintln!("[combat] the player's kit dropped (in its tick): {made:?}"),
                    Err(e) => eprintln!("[combat] the player's kit drop refused: {e}"),
                }
            }
        }
        // (lane ai29) the player's death's kit drop: func_005A2680's callback crossed in the body's tick (the parts count
        // it), func_005A0040 here with the kit, the team and the place (sim::pickup::death_drop)
        if p.player.ps.parts.kit_drops.0 > 0
            && let Some(cb) = self.combat.as_mut()
        {
            p.player.ps.parts.kit_drops = Default::default();
            let team = self.mz.as_ref().and_then(|m| m.free.as_ref()).and_then(|f| f.seals.iter().find(|s| s.player)).map_or(1, |s| s.team);
            // (lane n36) a LAN round: online, this console a player (no spectator), the network Hit's death a bullet's (no
            // ghost), the game's respawns the net game's (`mp_allow_respawn`, carried from the front end)
            let online = self.lanr.is_some();
            let respawns = self.mz.as_ref().and_then(|m| netgame::valve(&m.z, b"mp_allow_respawn"));
            let (pos, quat) = (p.player.pos, p.player.quat.0);
            let (parts, vu0) = (&mut p.player.ps.parts, &mut p.vu0);
            let mut place = |n: &'static str| sim::pickup::part_place(parts, vu0, n, pos, quat);
            let r = match (online, respawns) {
                (true, None) => Err("the death's kit drop online: the game's respawns (mp_allow_respawn) not known"),
                _ => {
                    let s = sim::pickup::Dying {
                        id: 2,
                        team,
                        remote: false,
                        online,
                        spectator: false,
                        ghost: false,
                        respawns: respawns.is_some_and(|v| v != 0),
                        pos,
                        quat,
                        place: &mut place,
                    };
                    sim::pickup::death_drop(&mut cb.pickups, &mut p.player.body.kit, s)
                }
            };
            // (lane n40) DropAmmo's and DropItem's drop_item on each pickup's node
            if let (Ok(made), Some(mz)) = (&r, self.mz.as_mut().filter(|m| m.free.is_some())) {
                for m in made {
                    if let sim::pickup::Made::Ammo { pickup } | sim::pickup::Made::Weapon { pickup, .. } = m {
                        combat::pickup_anim(pickup, mz, &|i| pickup_box(&self.engine.assets, self.chars.as_ref().map(|c| &c.cast.weapons[..]), i));
                    }
                }
            }
            match r {
                Ok(made) => eprintln!("[combat] the player's kit dropped: {made:?}"),
                Err(e) => eprintln!("[combat] the player's kit drop refused: {e}"),
            }
        }
        if let Some(b) = self.ai_bodies.as_mut() {
            for n in b.take_kit_drops() {
                let why = "an AI's death's kit drop (func_005A0040): the AI body's kit and the mission's own pickups (ftsFixupAiMap) not here";
                eprintln!("[combat] {n}: refused: {why}");
                if let Some(cb) = self.combat.as_mut() {
                    *cb.refused.entry(why.to_string()).or_insert(0) += 1;
                }
            }
        }
        // (lane hud) the HUD computed on the player's state (CHUD::Tick, after the world's tick)
        if std::env::var("MSTART_HUD").map_or(true, |v| v != "0") {
            let msgs = self.mz.as_ref().and_then(|m| m.lens.as_ref()).map_or(&[][..], |l| &l.messages[..]);
            // (lane hud3) the HUD off while a mission camera plays (CZHudMissionCams' m_animhandle) or
            // the pause menu is open
            let menu_up = self.mz.as_ref().is_some_and(|m| m.hud_cam.is_some()) || p.pause.open;
            let ticks = std::mem::take(&mut p.hud_ticks);
            let kit = p.player.body.kit.clone();
            let lims = std::mem::take(&mut p.hud_lims);
            let ret = client::hud::RetFrame { ticks: &ticks, kit: &kit, zoom_state: p.player.zoom.state, lims: &lims };
            // (lane hud6) the compass's and the team panel's reads: the player's node, the AI maps, the teammates'
            // SEALs as the world holds them
            let w = self.world.as_ref().unwrap();
            let mates = self
                .mz
                .as_ref()
                .and_then(|m| m.free.as_ref())
                .map(|f| {
                    f.seals
                        .iter()
                        .filter(|s| !s.player && client::hudcompass::teammate_type(&s.name).is_some())
                        .map(|s| {
                            // the SEAL's node as the world holds it (its placement when it has none)
                            let pos = s.child.and_then(|c| w.tree.children.get(c)).map(|n| n.matrix()).map_or(s.pos, |m| [m[12], m[13], m[14]]);
                            (s.name.clone(), pos)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let maps = self.aimaps.as_ref().or_else(|| self.mz.as_ref().and_then(|m| m.aimaps.as_ref()));
            let live = hud::Live { node: p.player.node_matrix(), maps, mates, popups: p.popups.as_ref(), pause: Some((&p.pause, &p.pause_draw, p.opts)) };
            // (lane ai31) the player dead: the killer's display name (its free-walk SEAL's vehicles.rdr entry), the HUD's
            // owner (the death camera's followed SEAL: the killer while followed) and its life, the flashes since the last
            let flashes = std::mem::take(&mut p.hud_flashes);
            let cb = self.combat.as_ref();
            let killer_name = cb
                .and_then(|c| c.killer_idx)
                .and_then(|i| self.mz.as_ref().and_then(|m| m.free.as_ref()).and_then(|f| f.seals.get(i)))
                .and_then(|s| self.displays.get(&s.name));
            // (the player's death is the combat step's: UpdateHealth's m_isAlive -- the play's body keeps its own flag)
            let dead = (!p.player.body.alive || cb.is_some_and(|c| c.player_dead)).then(|| {
                let follow = cb.and_then(|c| c.dc_follow);
                hud::Dead {
                    name: killer_name.map(|n| n.as_slice()),
                    owner_is_player: follow.is_none(),
                    owner_alive: follow.and_then(|i| cb.and_then(|c| c.health_of(i))).is_some_and(|h| h.1),
                    flashes: &flashes,
                }
            });
            self.hud_leaves = self.hud.play_leaves(&mut p.player.body, Some(ret), dt, &mut self.files, &self.engine.assets, msgs, menu_up, Some(&live), dead);
        }
        let w = self.world.as_mut().unwrap();
        if let Some(ch) = self.chars.as_mut()
            && let Some(s) = ch.seals.iter_mut().find(|s| s.0.child == p.child)
        {
            p.pose(&mut s.0.seal);
            w.tree.children[p.child] = s.0.seal.node.clone();
            for (k, m) in s.0.seal.palette().into_iter().enumerate() {
                self.pipe.chars.palettes.insert((p.child, k as u32), m);
            }
        }
        // lane pworld3: the mission's walk with no record (the scheduler's anims before the camera), from the last
        // frame's camera (camera_jiggle's effects are not yet handed to play.rs's camera: `Mission::camera_effects`)
        // (lane pworld10) CHUD::PauseGame (the pause menu or a pop-up: menu state 3): the scheduler -- the walk -- stops
        // (lane pplayer20) read where CCoreState::Tick reads it: before zTaskScheduler.Tick, the frame's start. A pop-up
        // closed by this frame's HUD tick (CHUD::Tick, after the scheduler) frees the NEXT frame's walk, and one opened by
        // this frame's walk leaves the rest of this frame's scheduler running: the frame's end state let the walk run on
        // the closing frame (cb-shoot-3: camera_jiggle a frame ahead 905-1168, the 1379 pop-up a frame early).
        let sched_paused = paused0;
        if self.mz.as_ref().is_some_and(|m| m.free.is_some()) && !sched_paused {
            if !walked {
                self.walk_run(p, pad, dt, cross);
            }
            // (lane n50) each body's place before its Tick moves it: CZKit's fire frame (PreTick's m_kit.PreTick) adds
            // m_curr_firepos to it -- cb-shoot-5's bravo1 at 1576 fires from its 1575 end place, 0.39 off moving
            let pos0: Vec<(usize, [f32; 3])> = self.followers.iter().map(|x| (x.idx, x.play.player.pos)).collect();
            // lane ai9: the followers' bodies on their controllers' throttles
            self.followers_tick();
            // (lane n50) the player's PrePostTick's HandleBloodDrip: every body's Tick ran first (entity_tick), so its draws
            // follow theirs (p14-lift-2 1517: SEAL 23's ScanTick draw, then the drip's three)
            // (lane n50, WIP 53) PostTickAll's PrePostTick pass: every entity's in the list's order (the census's) -- the
            // player's drip, each follower's pulls' aim draws and drip ([`sim::play::Player::pre_post_later`]): cb-die-1
            // 1595, the player's drip (entity 2) before Road1's pull (entity 6)
            let me = self.mz.as_ref().and_then(|m| m.free.as_ref()?.seals.iter().position(|x| x.player));
            let mut order: Vec<usize> = self.followers.iter().map(|x| x.idx).collect();
            order.extend(me);
            order.sort_unstable();
            for j in order {
                if Some(j) == me {
                    // (lane n50) m_kit.Tick before HandleBloodDrip
                    if let (Some(acc), Some(cb), Some(mz)) = (fire_later.take(), self.combat.as_mut(), self.mz.as_mut()) {
                        cb.fire(p, mz, acc);
                    }
                    if p.player.blood_due.is_some() {
                        let h = self.combat.as_ref().and_then(|c| c.player_health());
                        rand_in(p, &self.mz);
                        if let Err(e) = p.player.blood_drip_later(h) {
                            p.refused.get_or_insert(e);
                        }
                        rand_out(p, &mut self.mz, "PrePostTick");
                    }
                    continue;
                }
                let h = self.combat.as_ref().and_then(|c| c.victim_health(j));
                let Some(x) = self.followers.iter_mut().find(|x| x.idx == j) else { continue };
                if x.play.player.aim_due.is_empty() && x.play.player.blood_due.is_none() {
                    continue;
                }
                follow::shared_rand_in(&self.mz, &mut x.play);
                if let Err(e) = x.play.player.pre_post_later(h) {
                    eprintln!("[ab] {}: its PrePostTick refused: {e}", x.name);
                    x.refused.get_or_insert(e.to_string());
                }
                follow::shared_rand_out(&mut self.mz, &x.play);
            }
            self.ai_kit_drops();
            // (lane n50) each AI body's archive callbacks (CZBodyAnimBlend::CallbackTick in its Tick_0: cold_breath, a death
            // anim's vomit_blood, seal_thud, toss_radio), queued for the next walk as the player's are (`body_zcalls`): every
            // body's blend runs them, not only the player's. cb-shoot-5: SEAL 7's death anim 7 calls vomit_blood at 1531, its
            // `IF RANDOM_WEIGHT 0.3` the record's 1532 draw (82556cf, 1536206949)
            for x in self.followers.iter_mut() {
                Self::body_zcalls(self.mz.as_mut(), &format!("#seal_ai{}", x.idx), &mut x.play.player, Some(&mut x.play.vu0));
            }
            // (lane ai7) HandleWater's ripple anims, where each follower's Tick asked them
            if let Some(m) = self.mz.as_mut().filter(|m| m.free.is_some()) {
                for x in self.followers.iter_mut() {
                    let ev = std::mem::take(&mut x.play.player.water);
                    m.seal_water(x.idx, &ev);
                }
            }
            self.followers_rounds(&pos0);
            // (lane ai14) the down probes asked with bodies near, asked again on the frame's end bodies
            self.probe_recheck(p);
            // lane ai8: the player's PostTick (UpdateAiMapLoc: its cell, the snake path its followers lay their goals
            // beside) after the AIs' Ticks
            if let Some(m) = self.mz.as_mut()
                && let (Some(maps), Some(f)) = (m.aimaps.as_ref(), m.free.as_mut())
            {
                f.player_moved(maps, p.player.pos);
            }
        }
        // (lane pplayer13) the frame's rounds landed after the SEALs' Tick (the projectile's PostTick: round_frame_record),
        // then what their hits started, before the next frame's ticks: the flinches, the player's OnDeath and fall, the
        // AI deaths' falls
        // (lane n26) a LAN round's remote SEAL ticked after the frame's SEALs (made after the local one), before the camera
        // casts its reticle (CAppCamera's CheckDIShoot meets its body)
        self.lan_frame(p, local_pos);
        // (lane n50) no PrePostTick pass this frame (the walk paused, no free walk): the shots here
        if let (Some(acc), Some(cb), Some(mz)) = (fire_later.take(), self.combat.as_mut(), self.mz.as_mut()) {
            cb.fire(p, mz, acc);
        }
        self.combat_land(p, dt);
        // (lane n33) the Hits this frame's rounds reported on the remote SEAL: to the live harness (sent in the update
        // after the frame's last tick), else dropped
        let hits = self.combat.as_mut().map(|c| std::mem::take(&mut c.net_hits)).unwrap_or_default();
        if let Some(tx) = play::VLAN_HITS.get() {
            let bytes = hits.iter().map(|h| { let mut b = vec![]; net::wire::Wire::put(h, &mut b); b }).collect();
            if !hits.is_empty() {
                eprintln!("[n34] frame {}: {} Hit(s) to the harness numbered {}", play::PADREC_FRAME.load(std::sync::atomic::Ordering::Relaxed), hits.len(), p.ticks.saturating_sub(1));
            }
            let _ = tx.lock().unwrap().send((p.ticks.saturating_sub(1) as usize, bytes));
        }
        self.death_cam_step(p, dt);
        // (lane pworld9) the frame's last camera tick, deferred past the walk (`Play::defer_camera`)
        {
            // (lane pplayer19) camera_jiggle's node as THIS frame's walk left it (the scheduler's CZAnim 3.0 before the
            // camera's 12.0) -- the frame start's was the last walk's: the camera's sway a frame behind the record's Ac
            // matrix
            let effects = self.mz.as_ref().filter(|m| m.free.is_some()).and_then(|m| m.camera_effects());
            // (lane n49) the aim assist's targets and camera (CheckDIShoot after the frame's SEALs), its PerturbAim draws on
            // the mission's stream
            p.assist_in = self.assist_in(&p.player);
            let w = self.world.as_ref().unwrap();
            let mz = &mut self.mz;
            let mut draw = || mz.as_mut().filter(|m| m.free.is_some()).map(|m| m.draw());
            p.finish(w, &self.engine.assets, effects, &mut draw);
        }
        // (lane ai2) the scheduler's sound_post_tick (CSnd::PostTick, 11.0): the jukebox's tick, before RenderWorld
        if !paused0
            && let Some(m) = self.mz.as_mut()
            && m.free.is_some()
        {
            m.jukebox_free_tick(dt);
        }
        // (lane n37) appCamera_tick (12.0): CAppCamera::Tick's TickCameraWiggle -- the shots' shake decayed, StopShake's
        // draws at its end (ckl1 1124: after the impact's decal draws, before flash_fire_hider's)
        if !paused0
            && let (Some(cb), Some(m)) = (self.combat.as_mut(), self.mz.as_mut())
            && m.free.is_some()
        {
            cb.camera_tick(m, dt);
        }
        // (lane n37) the scheduler's tasks from entity_tick (4.6) on -- the priority-15 anims (the shots' flash_fire_*)
        // after the entities' post ticks, the impacts (8.0), the jukebox (11.0) and the camera (12.0)
        if !paused0
            && let (Some(m), Some(w)) = (self.mz.as_mut(), self.world.as_mut())
            && m.free.is_some()
        {
            m.tick_late(&mut w.tree, &mut self.engine.assets, dt);
        }
        // (lane ai4) RenderWorld's CWorld::Update: the wind's draws after the jukebox, before the overlay
        if let Some(m) = self.mz.as_mut()
            && m.free.is_some()
        {
            // (lane ai6) CWorld::Update's m_Wind.Tick(zVid.frameTime) runs in every RenderWorld, the pause's too (the
            // records' 3 draws a frame over corpseC 852-904): with no walk this frame, the frame's time
            if paused0 && m.wind_free.is_empty() {
                m.wind_free.push(dt);
            }
            m.wind_free_tick();
        }
        // (lane rand1) CCoreState::Tick after RenderWorld: `if (running && !m_hud->PauseGame())` RandomizeOverlay -- a
        // draw a pixel of noise50.tif on the game's one stream, after the frame's scheduler and render (the wind's), before
        // CHUD::Tick (CleanupCamera's SetAiEnabled draws come after it: cb-die-1 frame 33)
        // (lane ai6) PauseGame as the overlay reads it: the frame's start, or a pop-up / the fade the walk opened this
        // frame -- not what this frame's HUD tick (CHUD::Tick, after the overlay in CCoreState::Tick) did: the pop-up it
        // closes still holds the overlay (corpseC 904: the record's 3 draws), the pause menu it opens does not yet
        let paused_overlay = paused0 || p.popups.as_ref().is_some_and(|q| q.open.is_some()) || p.mission_state != 1;
        if !paused_overlay
            && let Some(m) = self.mz.as_mut()
            && m.free.is_some()
            && let Some(n) = m.noise_pixels
        {
            m.ps.rand.state = client::tick::lcg_jump(m.ps.rand.state, n);
            m.ps.rand.draws += n;
        }
        // (lane ai5) the player's menu state as RenderWorld reads it -- CHUD::Tick (below: CleanupCamera's menu state back)
        // comes after RenderWorld in CCoreState::Tick
        let menu_at_render = p.player.gate.menustate;
        // (lane ai5) CAiSSuspended::Tick's node->SetActive(false) (flag 1, a film's SetAiEnabled(false)) and SetSleeping's:
        // those SEALs out of RenderWorld until their controllers put the node back (OnSignal(1) at CleanupCamera: CHUD::Tick, after RenderWorld, so taken here before it) --
        // corpseC's nearest teammate not drawn before frame 34's render (the record's `[sn] D`), its blink clock held
        let hide_off = match self.mz.as_ref().and_then(|m| m.free.as_ref()) {
            Some(f) => f
                .ctls
                .iter()
                .enumerate()
                .filter(|(_, c)| c.as_ref().is_some_and(|c| !(c.node_active && c.entity_on)))
                .filter_map(|(j, _)| f.seals.get(j).and_then(|s| s.child).or_else(|| self.followers.iter().find(|x| x.idx == j).map(|x| x.play.child)))
                .collect(),
            None => vec![],
        };
        // (lane pplayer18) CHUD::Tick after the frame's scheduler: the film's HudTick (CZHudMissionCams: the cross's skip,
        // CleanupCamera) on this frame's cross, so the next frame's PreTick reads what it left (`Mission::film_hud_tick`;
        // before lane pplayer18 it ran inside the next walk)
        if !p.paused() {
            let ran = self.mz.as_mut().is_some_and(|m| {
                if let Some(f) = m.film.as_mut() {
                    f.cross_rising = p.cross_rising;
                    f.input_enabled = p.player.gate.input_enabled;
                    f.menu = p.player.gate.menustate;
                }
                m.film_hud_tick()
            });
            if ran {
                self.film_back(p, pad);
                // (lane aifirst) CleanupCamera's SetAiEnabled(true) at once (CHUD::Tick, the frame's end): each suspended
                // SEAL's pop -- CAiSSuspended::OnSignal(1)'s TeleportTo(&m_matrix) -- on its body this frame (cb-shoot-3:
                // every asleep SEAL's m_quat ToQuat's at frame 33, w >= 0)
                if let Some(m) = self.mz.as_mut() {
                    m.film_ai_enabled();
                }
                self.followers_teleports();
            }
        }
        // the game's tether camera on the player (lane pworld's sim::camera), else the stand-in
        let cam = p.game_camera().unwrap_or_else(|| p.camera().matrix());
        // (lane pworld8) while a film holds the camera (the dynamics released) the view is the world camera node as
        // the walk's anim placed it (m51bs's OBJECT_MOTION_FROM_TO on `camera`), and the next walk reads it so
        if std::env::var_os("PW_FILM_DBG").is_some()
            && let Some(m) = self.mz.as_ref()
        {
            eprintln!("[pw] film: dynamics {:?}, the walk's camera {:?}", m.film.as_ref().map(|f| f.dynamics), m.walk_camera().map(|c| [c[12], c[13], c[14]]));
            for a in m.z.task_anims("m51bs") {
                eprintln!("[pw] film: m51bs copy {a}: seq 0 running {} pc {:?}, seq 1 running {} pc {:?}", m.z.seq_running(a, 0), m.z.seq_pc(a, 0), m.z.seq_running(a, 1), m.z.seq_pc(a, 1));
            }
        }
        let cam = match self.mz.as_ref().filter(|m| m.film.as_ref().is_some_and(|f| !f.dynamics)).and_then(|m| m.walk_camera()) {
            Some(c) => c,
            None => cam,
        };
        // (the camera the next walk reads: this frame's)
        if let Some(m) = self.mz.as_mut().filter(|m| m.free.is_some()) {
            m.last_cam = Some(cam);
            // (lane n48) Particle::Render's referencePositionW is RenderWorld's camera, THIS frame's (CCoreState::Tick:
            // the scheduler -- the sources' ticks against the last render's reference --, CameraTick, then RenderWorld):
            // the walk's `particle_free` renders before this frame's camera is made, with the last one, so the sources
            // ticked against the camera two frames back (cb-shoot-3's 1117: SEAL 5's ripple 4 bursts past its range,
            // the stream 52 draws long)
            m.ps.ref_pos = [cam[12], cam[13], cam[14]];
        }
        // (lane snd6) the mission's sound for the frame: the cameras' PlayCamera, CSnd::PostTick (the listener this
        // frame's world camera), the walk's late calls, CleanupCamera's, a film's
        // (lane snd7) the frame's footfalls (each SEAL's HandleSealStep, in census order), drained
        let falls = msound::falls(&mut p.player, self.followers.iter_mut().map(|x| (x.idx, &mut x.play.player)));
        if walked
            && let (Some(ms), Some(mz)) = (self.msound.as_mut(), self.mz.as_mut())
        {
            ms.after_walk(mz, cam, p.cam.as_ref().map(|c| &c.0), dt, &falls, self.sight_mats.as_ref(), p.popups.as_ref());
        }
        // (lane snd7) the frame's HUD tick (CHUD::Tick after the scheduler, paused frames too): a pop-up's closing sound
        if let (Some(ms), Some(mz)) = (self.msound.as_mut(), self.mz.as_mut()) {
            ms.after_hud(mz, p.popups.as_ref());
        }
        // (lane ai12) AI12_CAM=1: a DEBUG view, not the game's -- from above and behind the player, looking at the
        // middle of the player and the followers (the walk still reads the game's camera, above); AI12_CAM_UP and
        // AI12_CAM_BACK the eye's height and distance (default 120, 160 units)
        if std::env::var_os("AI12_CAM").is_some() && !self.followers.is_empty() {
            let pos: Vec<[f32; 3]> = std::iter::once(p.player.pos).chain(self.followers.iter().map(|f| f.play.player.pos)).collect();
            let n = pos.len() as f32;
            let c = pos.iter().fold([0.0f32; 3], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n, a[2] + q[2] / n]);
            let env = |k: &str, d: f32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
            let (up, back) = (env("AI12_CAM_UP", 120.0), env("AI12_CAM_BACK", 160.0));
            // behind the centre along the player's facing (the node's row 2 points backward for a SEAL)
            let r = self.world.as_ref().and_then(|w| w.tree.children.get(p.child)).map(|n| n.matrix());
            let f = r.map_or([0.0, 0.0, 1.0], |m| [m[8], 0.0, m[10]]);
            let l = (f[0] * f[0] + f[2] * f[2]).sqrt().max(1e-6);
            let eye = [c[0] + f[0] / l * back, c[1] + up, c[2] + f[2] / l * back];
            if p.ticks % 60 == 0 {
                eprintln!("[ai12] cam: centre {c:?} eye {eye:?} followers {:?}", self.followers.iter().map(|f| f.play.player.pos).collect::<Vec<_>>());
            }
            return client::camera::Fly::looking(eye, [c[0], c[1] + 10.0, c[2]]).matrix();
        }
        // (lane loop2) CCoreState::Tick's `hide = appCamera->m_camera_mode == 3`: the followed entity (the player's
        // body) out of this frame's RenderWorld; (lane ai5) or the player's controller's m_menustate (0x221) 5, a film's
        // (stateFullScreenMapAnim: PlayCamera to CleanupCamera, the HUD's tick after the render) -- corpseC's player not
        // drawn to frame 33's render with the tether camera already up at 31 (the record's `[sn] D` rend 1 from 35)
        self.hide_child = (p.cam.as_ref().is_some_and(|c| c.0.mode == 3) || menu_at_render == 5).then_some(p.child);
        self.hide_off = hide_off;
        // (lane aibody3) AB_CAM=NAME: a camera on the census SEAL of that name (its driven body's place), from the
        // player's side -- AB_CAM_UP above the player, looking at the SEAL's chest
        if let Ok(name) = std::env::var("AB_CAM") {
            let at = self.mz.as_ref().and_then(|m| m.free.as_ref()).and_then(|f| {
                let j = f.seals.iter().position(|s| s.name.eq_ignore_ascii_case(name.as_bytes()))?;
                Some(self.followers.iter().find(|x| x.idx == j).map_or(f.seals[j].pos, |x| x.play.player.pos))
            });
            if let Some(t) = at {
                let up = std::env::var("AB_CAM_UP").ok().and_then(|v| v.parse().ok()).unwrap_or(60.0f32);
                // AB_CAM_NEAR=D: from D units off the SEAL (diagonally, AB_CAM_UP above it) instead of the player's side
                let e = match std::env::var("AB_CAM_NEAR").ok().and_then(|v| v.parse::<f32>().ok()) {
                    Some(d) => [t[0] + d, t[1], t[2] + d],
                    None => p.player.pos,
                };
                return client::camera::Fly::looking([e[0], e[1] + up, e[2]], [t[0], t[1] + 12.0, t[2]]).matrix();
            }
        }
        cam
    }

    fn frame_only(&mut self, cam: &Fly, t: &mut Times) -> FrameStats {
        self.frame_only_m(&cam.matrix(), t)
    }

    /// (lane pplayer20) CCoreState::Tick's post effect with no record, after RenderWorld: `m_effect.Tick()` and
    /// func_0033B5B0 / func_0033B570 (the pipe's 0x6D0 and 0x6E0 colours, each its packet n times: the frame buffer
    /// drawn onto itself -- m51's IRIS_EFFECT mode 2, ALPHA 0x69, Cd * (1 + FIX/128) twice -- the picture's
    /// brightness). Before this the play drew none: its world a third of the port's (lane pplayer19's grey sky).
    /// The level the tick follows is the video thread's (func_003B1DD0, zvid_init.cpp): woken by the FIFO_Flush the
    /// tick queues, it reads single pixels of the render buffer back through the store image (TRXPOS SSAX/SSAY, 11
    /// bits each) on a 40-pixel grid over zVid's screen window (1728..2368 x 1824..2272: GS coordinates, so the
    /// reads wrap in the 640-wide buffer's memory, as the GS does), its phase stepped each pass -- or along a cone
    /// (m_32) -- and rings 0.4901 R + 0.4657 G + 0.0441 B over 256 a pixel. The thread runs after the EE's tick, so
    /// the tick reads the samples to the last frame, and this frame's sample is the world as RenderWorld left it
    /// (the flush precedes the post kicks). The colours kicked are the last tick's (lane M13: rec21v's 6792).
    /// NOT bit-held: no record carries a live ring next to this side's frame.
    fn live_post(&mut self) {
        // (the GPU back end draws the passes too: its frame buffer as a texture, `tex_from_buffers`)
        // the last frame's sample into its slot, before anything reads the ring
        if let Some((slot, rx)) = self.post_pending.take() {
            let t0 = std::time::Instant::now();
            let br = rx.recv().expect("the GS thread's post sample").value();
            client::pipeline::ptimes::add_named("live_post: last sample's recv", t0);
            if std::env::var("PP20_POST_LOG").is_ok_and(|v| v == "1") {
                eprintln!("[pp20] post: last frame's sample {br}");
            }
            self.post_ring.0[slot as usize] = br;
        }
        let Some(m) = self.mz.as_mut().filter(|m| m.free.is_some()) else { return };
        if !m.effect.on {
            m.effect.out[0] = 0;
            return;
        }
        // the video thread's sample of this frame's world: the grid's (or the cone's) pixels, chosen here, read
        // on the GS thread after the frame's RenderWorld (`after_gs`, the stream's place a settle() reached) and
        // collected at the next live_post, before its tick -- the first ring read that needs it. (lane vu1native:
        // a settle() here restarted both pipeline threads every --play frame, serialising the simulation with
        // the GS again, as CLAUDE.md warns, and VU1_REPORT saw only each frame's last VU1 thread.)
        let mut pts: Vec<(i32, i32)> = Vec::new();
        let (_, idx, ph_x, ph_y) = &mut self.post_ring;
        if m.effect.m_32 == 0 {
            let mut y = 1824 + *ph_y;
            while y < 2272 {
                let mut x = 1728 + *ph_x;
                while x < 2368 {
                    pts.push((x, y));
                    x += 40;
                }
                y += 40;
            }
            *ph_x += 10;
            if *ph_x == 40 {
                *ph_x = 0;
                *ph_y += 7;
                if *ph_y == 28 {
                    *ph_y = 0;
                }
            }
        } else {
            const ANGLE: f32 = 1.492_256_5;
            let (hw, hh) = (320.0f32, 224.0f32);
            let (sx, sy) = (59.690_26f32 / hw, 41.783_184f32 / hh);
            let mut ay = -ANGLE;
            while ay < ANGLE {
                let y = if ay < 0.0 { (hh * ay.cos()) as i32 } else { (448.0 - hh * ay.cos()) as i32 };
                let lim = ANGLE * ay.cos();
                let mut ax = -lim;
                while ax < lim {
                    let x = if ax < 0.0 { (hw * ax.cos()) as i32 } else { (640.0 - hw * ax.cos()) as i32 };
                    pts.push((x, y));
                    ax += sx;
                }
                ay += sy;
            }
        }
        let slot = *idx;
        // m_effect.Tick on the ring to the last frame (the target unset -- the level at or past m_4 with m_24 clear:
        // the stack's word in both builds -- refused: the colour's alpha held)
        let before = m.effect.out;
        let c0 = m.effect.color0;
        let dt = self.sn4_dt;
        let (ring, idx, _, _) = &mut self.post_ring;
        if m.effect.tick_with(ring, *idx, dt, None, None).is_none() {
            m.effect.out = before;
        }
        *idx += 1;
        if *idx >= 16 {
            *idx = 0;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (gpu, bp) = (self.gpu.clone(), self.pipe.zvid.render_buf << 5);
        let verify = std::env::var("PP20_POST_VERIFY").is_ok_and(|v| v == "1");
        let pts_v = if verify { pts.clone() } else { Vec::new() };
        // (lane gpuperf) the samples peeked off the GPU (`peek_ct32`: what sync + read_pixel would answer, no
        // write-back -- the full sync here was 26 ms of every --play frame); the sync when it refuses.
        // SOCOM_GPU_VERIFY=1 peeks, then syncs and asserts the same pixels.
        let peek_verify = std::env::var_os("SOCOM_GPU_VERIFY").is_some_and(|v| v != "0");
        self.pipe.after_gs(Box::new(move |gs: &mut gs::Gs| {
            let mut g = gpu.lock().unwrap();
            let masked: Vec<(i32, i32)> =
                pts.iter().map(|&(x, y)| (x & 0x7FF, y & 0x7FF)).collect();
            // (lane peek) begun here, at the stream's place; finished at the next live_post (the GPU done by then),
            // not waited for on the GS thread -- under SOCOM_GPU_VERIFY at once, against the synced read
            let peeked = g.peek_ct32_begin(&gs.mem, bp, 10, &masked);
            if !peek_verify && let Some(p) = peeked {
                let _ = tx.send(PostSample::Pending(p));
                return;
            }
            let peeked = peeked.map(render::Peek::finish);
            let px = match peeked {
                Some(px) => {
                    if peek_verify {
                        g.sync(&mut gs.mem);
                        let want: Vec<u32> = masked
                            .iter()
                            .map(|&(x, y)| gs.mem.read_pixel(0, bp, 10, x, y))
                            .collect();
                        assert_eq!(
                            px, want,
                            "SOCOM_GPU_VERIFY: the peeked samples differ from the synced read"
                        );
                    }
                    px
                }
                None => {
                    g.sync(&mut gs.mem);
                    masked
                        .iter()
                        .map(|&(x, y)| gs.mem.read_pixel(0, bp, 10, x, y))
                        .collect()
                }
            };
            let _ = tx.send(PostSample::Ready(post_sample_of(&px)));
        }));
        if verify {
            // (lane vu1native) PP20_POST_VERIFY=1, the hold on the deferral: the old way -- settle, sync, read on this
            // thread -- beside the GS thread's answer, at the same place in the stream; they must be equal
            self.pipe.settle();
            let got = rx.recv().expect("the GS thread's post sample").value();
            self.gpu.lock().unwrap().sync(&mut self.pipe.gs.mem);
            let want = post_sample(&self.pipe.gs.mem, bp, &pts_v);
            assert_eq!(got.to_bits(), want.to_bits(), "PP20_POST_VERIFY: the deferred sample differs from the settled one");
            self.post_verified += 1;
            if self.post_verified % 100 == 0 {
                eprintln!("[pp20] PP20_POST_VERIFY: {} samples equal to the settled read", self.post_verified);
            }
            let (tx, rx2) = std::sync::mpsc::channel();
            let _ = tx.send(PostSample::Ready(got));
            self.post_pending = Some((slot, rx2));
        } else {
            self.post_pending = Some((slot, rx));
        }
        let br = f32::NAN; // this frame's sample arrives with the next frame (PP20_POST_LOG prints it there)
        if std::env::var("PP20_POST_LOG").is_ok_and(|v| v == "1") {
            eprintln!("[pp20] post: sample {br} kicked {before:08x?} next {:08x?} color0 {} {:08x} {:x}", m.effect.out, c0.m_0, c0.rgba, c0.reg);
        }
        for (n, rgba, reg) in [(before[0], before[1], before[2] as u64 | (before[3] as u64) << 32), (c0.m_0 as u32, c0.rgba, c0.reg)] {
            let w = self.pipe.zvid.post_effect(n, rgba, reg);
            if !w.is_empty() {
                self.pipe.feed_vif(&w);
            }
        }
    }

    /// The HUD's leaves drawn as CCoreState::Tick draws after RenderWorld (lane M6; lane hud moved it
    /// out of `mission_frame` for `--play`): AlphaEnable, each phase's FIFO commands, the leaves.
    fn draw_hud(&mut self, leaves: &[mission::HudLeaf], par: usize) {
        self.pipe.ztest_on_write(false); // AlphaEnable(true): the z write off
        // the leaves of each part: before phase 13's mark, before 14's, the rest
        let at = |p: i32| leaves.iter().position(|l| matches!(l, mission::HudLeaf::Phase(q) if *q == p));
        let (i13, i14) = (at(13).unwrap_or(leaves.len()), at(14).unwrap_or(leaves.len()));
        let parts = [&leaves[..i13.min(i14)], &leaves[i13.min(i14)..i14.max(i13.min(i14))], &leaves[i14.max(i13.min(i14))..]];
        let mut refused: Vec<String> = vec![];
        let (mut nl, mut nk) = (0, 0);
        for (k, part) in parts.iter().enumerate() {
            let a = &self.engine.assets;
            match k {
                0 => {
                    self.pipe.fifo_phase(a, 13, par, true);
                    self.pipe.fifo_phase(a, 12, par ^ 1, false);
                }
                1 => {
                    self.pipe.fifo_phase(a, 14, 0, true);
                    self.pipe.fifo_phase(a, 13, par, false);
                }
                _ => {
                    self.pipe.fifo_load_phase0(a);
                    self.pipe.fifo_phase(a, 14, 0, false);
                }
            }
            let mut words: Vec<Vec<u32>> = vec![];
            let d = {
                let tm = self.pipe.textures.texmgr().expect("the mission's texture manager");
                self.hud.draw(part, &mut self.files, &self.engine.assets, tm, &mut |w| words.push(w))
            };
            for w in words {
                self.pipe.feed_vif(&w);
            }
            nl += d.leaves;
            nk += d.kicks;
            refused.extend(d.refused);
        }
        self.pipe.ztest_on_write(true); // AlphaEnable(false)
        if !refused.is_empty() || std::env::var_os("MSTART_HUD_VERBOSE").is_some() {
            let n = refused.len();
            refused.dedup();
            eprintln!("[hud] {nl} leaves, {nk} kicks; refused {n}: {:?}", &refused[..refused.len().min(8)]);
        }
    }

    fn frame_only_m(&mut self, m: &[f32; 16], t: &mut Times) -> FrameStats {
        // (lane hud) `--play`'s computed HUD: RenderWorld, the HUD, the swap (on this thread)
        if let Some(leaves) = self.hud_leaves.take() {
            let was = self.hide_camera_entity(None);
            let off = self.hide_ai_nodes(None);
            let t0 = std::time::Instant::now();
            let st = self.pipe.render_world(self.world.as_ref().unwrap(), &self.engine.assets, m, 0.0, self.regions);
            self.hide_ai_nodes(Some(off));
            client::pipeline::ptimes::add_named("render_world (+wait_gs)", t0);
            if was.is_some() {
                self.hide_camera_entity(was);
            }
            let t0 = std::time::Instant::now();
            self.live_post();
            client::pipeline::ptimes::add_named("live_post", t0);
            let t0 = std::time::Instant::now();
            self.draw_hud(&leaves, (st.world_result & 1) as usize);
            client::pipeline::ptimes::add_named("draw_hud", t0);
            let t0 = std::time::Instant::now();
            self.pipe.swap(true, true);
            client::pipeline::ptimes::add_named("swap", t0);
            t.pkt += st.t_pkt;
            return st;
        }
        let st = if std::env::var_os("VIEW_OP15").is_some() {
            self.pipe
                .frame(self.world.as_ref().unwrap(), &self.engine.assets, m, 0.0, self.regions)
        } else {
            self.pipe
                .world_frame(self.world.as_ref().unwrap(), &self.engine.assets, m, 0.0, self.regions)
        };
        if let Some(why) = &st.refused {
            eprintln!("the frame stopped: {why}");
        }
        t.pkt += st.t_pkt;
        t.vu += st.t_vu;
        t.gs += st.t_gs;
        st
    }

    /// One frame; the displayed picture as RGBA (frames.c's read-out of GS memory).
    fn frame(&mut self, cam: &Fly, t: &mut Times) -> (FrameStats, u32, u32, Vec<u8>) {
        self.frame_m(&cam.matrix(), t)
    }

    /// The kit's weapons (zweapon.rdr: CZWeapon::Init's list) and who crews the mission's vehicle
    /// entries (`mission::crew`: the custom types from DEPLOY's loadout).
    fn crew(&mut self, db: &str, loadout: &[ui::fe::Loadout]) -> std::collections::HashMap<Vec<u8>, usize> {
        let Some(ch) = self.chars.as_mut() else { return Default::default() };
        let w = self
            .files
            .disc_file("run/zweapon.zar")
            .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
            .and_then(|z| z.root.find(b"zweapon.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create))
            .map(|r| ui::equip::Weapons::read(&r));
        match w {
            Some(w) => ch.cast.weapons = w.list.iter().map(|x| (x.name.clone(), x.id, x.model.clone())).collect(),
            None => eprintln!("[ms] no zweapon.rdr: the kit's models not made"),
        }
        mission::crew(&mut self.files, db, loadout, &mut ch.cast)
    }

    /// The mission's start as CCoreState::Init leaves the renderer (GetLandmarkFarPlane), then
    /// the record's camera (its parameters as the mission's ZAnim left them) and SEALs: each made
    /// as LoadVehicles does (the first the player's: its shadow), posed by the record's nodes.
    /// The camera matrix to draw from.
    /// Lane ai5: `--play`'s AI SEALs -- every entry after the player's made as LoadVehicles does (`spawn_at` with an AI
    /// control at the start's matrix, the kit's first frame), for `ai_bodies_start` to pose.
    fn make_ai_seals(&mut self, seals: &[mission::Seal], crew: &std::collections::HashMap<Vec<u8>, usize>) {
        let (Some(world), Some(ch)) = (self.world.as_mut(), self.chars.as_mut()) else { return };
        let mut made = 0;
        for r in seals.iter().skip(1) {
            let Some(ty) = crew.get(r.name.as_bytes()).copied().or_else(|| ch.type_by_model(&r.model)).or_else(|| ch.cast.chars.find(r.model.as_bytes())) else {
                eprintln!("[pw] {}: no type of model {}", r.name, r.model);
                continue;
            };
            self.pipe.settle();
            match ch.spawn_at(&mut self.engine.assets, world, &mut self.pipe, ty, &r.name, gamez::chars::Control::Ai, &r.matrix) {
                Ok(child) => {
                    let p = ch.seals.last_mut().unwrap();
                    let gear = sim::pose::gear_of(&ch.cast.chars);
                    if let Err(e) = p.0.seal.kit_first_frame(gear) {
                        eprintln!("[pw] {}: the kit's first frame: {e}", r.name);
                    }
                    world.tree.children[child] = p.0.seal.node.clone();
                    for (k, m) in p.0.seal.palette().into_iter().enumerate() {
                        self.pipe.chars.palettes.insert((child, k as u32), m);
                    }
                    made += 1;
                }
                Err(e) => eprintln!("[pw] {}: not made: {e}", r.name),
            }
        }
        self.pipe.settle();
        eprintln!("[pw] --play: {made} AI SEALs made at the mission's start");
    }

    fn mission_start(&mut self, params: Option<&[u8; 0x90]>, seals: &[mission::Seal], sets: &[mission::SetTest], crew: &std::collections::HashMap<Vec<u8>, usize>) {
        let world = self.world.as_mut().unwrap();
        match client::front::landmark_far_plane(world) {
            Ok(v) => self.pipe.landmark_far = Some(v),
            Err(e) => eprintln!("[ms] GetLandmarkFarPlane: {e}"),
        }
        if let Some(p) = params {
            world.camera = Some(Ok(*p));
        }
        for e in &world.texfx.effects {
            eprintln!("[ms] texture effect {}: u {} v {} type {} stopped {} view {}", e.id, e.u, e.v, e.ty, e.stopped, e.view);
        }
        // LoadWorld's AddChild: the world's common characters on the common set
        if let Some(tm) = self.pipe.textures.texmgr() {
            match tm.add_common_children(&self.engine.assets, world) {
                Ok(k) => eprintln!("[ms] the common set: {} world children", k.len()),
                Err(e) => eprintln!("[ms] the common set: {}", e.0),
            }
        }
        // CMission::Open's CZWeapon::OpenDecals and the mark list's Init (before LoadVehicles): the
        // PERSON decal's texture with every character's, the others' and the blood decals' with
        // the decals
        let decals = gamez::chars::read_rdr(&mut self.files, b"decals.rdr");
        if let (Some(d), Some(tm)) = (decals.as_ref(), self.pipe.textures.texmgr())
            && let Err(e) = tm.open_decals(d).and_then(|_| tm.blood_decals(d))
        {
            eprintln!("[ms] OpenDecals / the mark list's decals: {}", e.0);
        }
        // the mark list's Init: 40 instances of bullet_mark made the world's children (not written)
        if self.engine.assets.find_model(b"bullet_mark").is_some() {
            eprintln!("[ms] CZMarkList::Init: the world has a bullet_mark model -- its 40 world children are not made here");
        }
        let Some(ch) = self.chars.as_mut() else {
            eprintln!("[ms] no characters in this world");
            return;
        };
        for (i, r) in seals.iter().enumerate() {
            // the entry's crew (custom types from DEPLOY's loadout), else the first type of the model
            let Some(ty) = crew.get(r.name.as_bytes()).copied().or_else(|| ch.type_by_model(&r.model)).or_else(|| ch.cast.chars.find(r.model.as_bytes())) else {
                eprintln!("[ms] {}: no type of model {}", r.name, r.model);
                continue;
            };
            let ctl = if i == 0 { gamez::chars::Control::Player } else { gamez::chars::Control::Ai };
            self.pipe.settle();
            match ch.spawn_at(&mut self.engine.assets, world, &mut self.pipe, ty, &r.name, ctl, &r.matrix) {
                Ok(child) => {
                    let p = ch.seals.last_mut().unwrap();
                    let kit = p.0.seal.kit.clone();
                    let (hung, unhung) = mission::hang_kit(&mut p.0.seal.node, &kit, &r.tree);
                    // lane pworld3: no record -- the kit hung as its first frame does (CZKit::FirstFrame's
                    // ChangeItemModel(now): the rifle in the right hand, the pistol holstered as gear)
                    if r.tree.is_empty() {
                        let gear = sim::pose::gear_of(&ch.cast.chars);
                        if let Err(e) = p.0.seal.kit_first_frame(gear) {
                            eprintln!("[pw] {}: the kit's first frame: {e}", r.name);
                        }
                    }
                    match mission::apply_tree(&mut p.0.seal.node, &r.tree) {
                        Ok((n, mine_only, rec_only)) => {
                            world.tree.children[child] = p.0.seal.node.clone();
                            for (k, m) in p.0.seal.palette().into_iter().enumerate() {
                                self.pipe.chars.palettes.insert((child, k as u32), m);
                            }
                            eprintln!(
                                "[ms] {} ({}, {}, {:?}): kit {} items, {hung} hung where the record has them ({unhung} not); {n} nodes posed by the record; {mine_only} not in it, {rec_only} of its not made here",
                                r.name,
                                r.model,
                                String::from_utf8_lossy(&ch.cast.chars.types[ty].name),
                                ctl,
                                kit.iter().flatten().count()
                            );
                        }
                        Err(e) => eprintln!("[ms] {} ({}): its pose not taken: {e}", r.name, r.model),
                    }
                }
                Err(e) => eprintln!("[ms] {}: not made: {e}", r.name),
            }
        }
        // CMission::Open after LoadVehicles and CZWeapon::Open: the world's custom characters
        self.pipe.settle();
        if let Some(tm) = self.pipe.textures.texmgr() {
            match tm.add_custom_characters(&self.engine.assets, world) {
                Ok(n) => eprintln!("[ms] AddCustomCharacters: {}", n.join(" ")),
                Err(e) => eprintln!("[ms] AddCustomCharacters: {}", e.0),
            }
        }
        // CMission::Open's last step, ftsFixupAiMap (single player): each AI map reader's PICKUP --
        // a WEAPON's model instanced (CreateInstance, no world child) and an AMMO stash's
        // `fiftycal_box` (AddChild) -- set down by aiMapPlaceItem (the ground under the cell's
        // centre: ftsGetAltitudeApprox, a collision query; the place is taken from the record's
        // [ms] V, the common set's nodes as its first TestFOV read them), lit (SetDynamicLight),
        // marked a common character (bit 2) and bump-mapped, given the common set
        // (AddTextureAssetCharacter(CHARSETCOMMON, node)). Here every one is a world child (the
        // sets hold world children); a weapon's is kept out of the grid, as the game's is no child.
        if let Some(common) = sets.iter().find(|s| s.buffer == "-") {
            let mut made = vec![];
            for (name, active, _b, m) in &common.nodes {
                let Some(at) = self.engine.assets.find_model(name.as_bytes()) else {
                    eprintln!("[ms] ftsFixupAiMap: no model {name}");
                    continue;
                };
                let Some(mut n) = self.engine.assets.instance_of(at) else {
                    eprintln!("[ms] ftsFixupAiMap: {name}: CreateInstance refused");
                    continue;
                };
                n.set_matrix(m);
                n.walk_mut(&mut |x| x.set_flags(x.flags() | gamez::node::F_DYNAMIC_LIGHT));
                n.character = true;
                n.set_flags(n.flags() | gamez::node::F_BUMPMAP);
                if !active {
                    n.set_flags(n.flags() & !gamez::node::F_ACTIVE);
                }
                let i = world.tree.children.len();
                let (mm, bb) = (n.matrix(), n.bbox());
                world.tree.children.push(n);
                if name == "fiftycal_box" {
                    world.cells.remove(i);
                    world.cells.insert(i, &mm, &bb);
                }
                self.pipe.settle();
                if let Some(tm) = self.pipe.textures.texmgr()
                    && let Some(lib) = self.engine.assets.find_lib_phase(gamez::world::CHARSETCOMMON)
                    && let Err(e) = tm.add_texture_asset_character(&self.engine.assets, world, lib, i, &[], None)
                {
                    eprintln!("[ms] ftsFixupAiMap: {name}: AddTextureAssetCharacter: {}", e.0);
                }
                made.push(name.clone());
            }
            eprintln!("[ms] ftsFixupAiMap: {} on the common set: {}", made.len(), made.join(" "));
        }
    }

    /// (lane loop2) The mission ended, to be played again (CCoreState::OnPop(1) after CExitState::Init's
    /// ReOpen_Unload1/2): the rand stream where the mission left it, and CMission::ReOpen_Load's valves -- CValve::Reset
    /// drops the TEMP ones (type 2: the scripts' own, made again by their walk), the PERM and PERSIST ones keep their
    /// values, then the Creates: mission_complete/failure/abort/timeout 0, **mission_replay 1**, nofade 0 (PERM).
    /// The stream's draws between EndMission and the replay (the exit screen's: its host has no rand and refuses one)
    /// are none here. None while no mission ran.
    fn replay_state(&self) -> Option<Replay> {
        let m = self.mz.as_ref()?;
        let mut valves: Vec<ui::exec::Valve> = m.z.valves.iter().filter(|v| v.ty != 2).cloned().collect();
        for (n, v) in [(&b"mission_complete"[..], 0), (b"mission_failure", 0), (b"mission_abort", 0), (b"mission_timeout", 0), (b"mission_replay", 1), (b"nofade", 0)] {
            match valves.iter_mut().find(|x| x.name == n) {
                Some(x) => {
                    x.value = v;
                    if x.ty != 3 {
                        x.ty = 1;
                    }
                }
                None => valves.push(ui::exec::Valve { name: n.to_vec(), value: v, ty: 1 }),
            }
        }
        Some(Replay { rand: m.ps.rand.state, valves })
    }

    /// Lane pworld: the mission's start without a record -- CMission::LoadVehicles (`sim::mstart`: vehicles.rdr,
    /// Randomize on newlib's LCG, the AI map's start cells, GetDirQuat) -- as the SEALs `mission_start` makes.
    /// The stream: srand(seed), then srand(rand()) (zsys_init's); the front end's draws before LoadVehicles
    /// are not made (a stand-in: a real run's start depends on them). The SEALs stand in their bind pose
    /// (the first tick's pose is not computed: a stand-in, flagged).
    #[allow(clippy::type_complexity)]
    fn computed_start(&mut self, db: &str, seed: u32) -> Result<(Vec<mission::Seal>, f32, Option<([f32; 3], [f32; 4], Option<f32>)>, Vec<(u32, bool)>, u64), String> {
        self.hud.db = Some(db.to_string());
        let dir = if db.starts_with("mp") { "run/mp" } else { "run/sp" };
        let z = self.files.open(&format!("{dir}/{db}/readerm.zar")).and_then(|f| gamez::zar::Zar::open(&f, 0, 1)).ok_or("no readerm.zar")?;
        let read = |n: &[u8]| z.root.find(n).and_then(|k| z.fetch(k)).and_then(gamez::rdr::create);
        let v = read(b"vehicles.rdr").ok_or("no vehicles.rdr")?;
        // CMission::Read's init_aim_pitch (degrees; the player's m_aimPitch at LoadVehicle)
        let mut aim = [0f32];
        if let Some(m) = read(b"mission.rdr") {
            gamez::rdr::find_real(&m, b"init_aim_pitch", &mut aim);
            // (lane pworld10) CMission::Read's weapon_overrides (theMission+0x194 / +0x19C: a primary / secondary read)
            let w = gamez::rdr::findtag(&m, b"weapon_overrides").and_then(|f| f.value());
            self.weapon_overrides = w.is_some_and(|w| gamez::rdr::find_int(w, b"primary", &mut [0]) || gamez::rdr::find_int(w, b"secondary", &mut [0]));
        }
        let maps = self.aimaps.as_ref().ok_or("no AI maps")?;
        let entries = sim::mstart::read_vehicles(&v);
        // (lane loop2) a replay's start (CMission::ReOpen_Load's LoadVehicles): the stream goes on as the mission left
        // it -- nothing seeds it again (zsys_init's srand runs once, at boot)
        let mut lcg = match self.replay.as_ref() {
            Some(r) => sim::ai::Lcg(r.rand),
            None => {
                let mut lcg = sim::ai::Lcg::srand(seed);
                let s2 = lcg.rand() as u32;
                let mut lcg = sim::ai::Lcg::srand(s2);
                // (lane aifirst) a record's front end drew from the stream before LoadVehicles (cb-shoot-3: 8,046 draws, the
                // menus' and the load screen's -- wall-clock paced, not the pad's): its start taken where the record's is
                if self.seed_skip.is_none()
                    && let Some(pre) = self.pre_draws.as_ref()
                {
                    let n = mstart_offset(&entries, maps, sim::ai::Lcg::srand(s2), pre);
                    match n {
                        Some(n) => eprintln!("[pw] the record's draws before LoadVehicles: {n} (the front end's; {} before the mission)", pre.len()),
                        None => eprintln!("[pw] the record's draws before the mission ({}): LoadVehicles' not found in them -- the stream taken from the seed", pre.len()),
                    }
                    self.seed_skip = Some(n.unwrap_or(0));
                }
                for _ in 0..self.seed_skip.unwrap_or(0) {
                    lcg.rand();
                }
                lcg
            }
        };
        let out = sim::mstart::load_vehicles(&entries, maps, 0, &mut lcg, &|_| true);
        let mut seals = vec![];
        let mut teams = vec![];
        let mut player = None;
        let lk = sim::goal::LookConsts::new(&self.ovl.zsealetc);
        for o in &out {
            if let sim::mstart::Outcome::Placed(p) = o {
                teams.push((p.teams, p.player));
                self.census_quat.insert(p.name.clone(), p.quat);
                // (lane ai4) CBlink's first wait, every SEAL's (the player's too)
                if let Some(Ok(m)) = lk.as_ref().map(|k| sim::mstart::made(p, k, None)) {
                    self.blink_made.insert(String::from_utf8_lossy(&p.name).into_owned(), m.blink);
                }
                // (lane ai18) SEAL_AI_PARAMS' CAiTrigger, rolled at the making (mstart_made's draws)
                if !p.player {
                    let made = match lk.as_ref() {
                        Some(k) => sim::mstart::made(p, k, None).map_err(str::to_string),
                        None => Err("the look's constants (zsealetc)".to_string()),
                    };
                    let t = made.clone().and_then(|m| m.trigger.ok_or_else(|| "no trigger".to_string()));
                    self.ai_trig.insert(p.name.clone(), t);
                    self.ai_brain.insert(p.name.clone(), made.and_then(|m| m.brain.ok_or_else(|| "no brain look".to_string())));
                }
            }
            match o {
                sim::mstart::Outcome::Placed(p) if p.player && player.is_none() => {
                    player = Some((p.pos, p.quat, seals.len()));
                    seals.push(mission::Seal {
                        name: String::from_utf8_lossy(&p.name).into_owned(),
                        model: String::from_utf8_lossy(&p.character).into_owned(),
                        matrix: sim::throw::node_matrix(&p.quat, p.pos),
                        tree: vec![],
                        shade: None,
                    })
                }
                sim::mstart::Outcome::Placed(p) => seals.push(mission::Seal {
                    name: String::from_utf8_lossy(&p.name).into_owned(),
                    model: String::from_utf8_lossy(&p.character).into_owned(),
                    matrix: sim::throw::node_matrix(&p.quat, p.pos),
                    tree: vec![],
                    shade: None,
                }),
                other => eprintln!("[pw] LoadVehicles: {other:?}"),
            }
        }
        // lane pworld2: each SEAL's height after its first tick (sim::world::first_tick_y: the ground probe off the
        // root part's node as made -- the model's skel_root -- and its answer; all 37 of rec25a's bit for bit)
        // (lane ai18) DEBUG harness switch, not game logic: `AB_PLACE=NAME:DIST` puts the player's start DIST units in
        // front of the census SEAL NAME (along its facing, -row 2), turned to face it -- the moved-start path (the place
        // differs from the template's: Player::start moves it rigidly) with the first tick's height as for any SEAL
        let mut player = player;
        if let Ok(v) = std::env::var("AB_PLACE")
            && let Some((name, rest)) = v.split_once(':')
            && let Some((dist, dir)) = Some(rest.split_once(':').map_or((rest, None), |(a, b)| (a, Some(b))))
            && let Ok(dist) = dist.parse::<f32>()
            && let Some((pos, quat, k)) = player
        {
            // (lane aibody22) `AB_PLACE=NAME:DIST:DX,DZ`: the facing given in world x, z instead of the SEAL's spawn facing
            // (Road3's frame-1 glance turns it to (0, 0, -1), away from the spawn-facing place)
            let dir: Option<[f32; 2]> = dir.and_then(|d| d.split_once(',')).and_then(|(x, z)| Some([x.parse().ok()?, z.parse().ok()?]));
            let target = out.iter().find_map(|o| match o {
                sim::mstart::Outcome::Placed(t) if t.name == name.as_bytes() => Some((t.pos, t.quat)),
                _ => None,
            });
            match target {
                Some((tp, tq)) => {
                    let m = sim::throw::node_matrix(&tq, tp);
                    let (fx, fz) = match dir {
                        Some([x, z]) => {
                            let n = (x * x + z * z).sqrt();
                            (x / n, z / n)
                        }
                        None => (-m[8], -m[10]),
                    };
                    let p = [tp[0] + fx * dist, tp[1], tp[2] + fz * dist];
                    let (dx, dz) = (tp[0] - p[0], tp[2] - p[2]);
                    let base = dx.atan2(dz);
                    let q = [0.0, std::f32::consts::PI]
                        .iter()
                        .flat_map(|o| [base + o, -base + o])
                        .map(|t| [0.0, (t * 0.5).sin(), 0.0, (t * 0.5).cos()])
                        .max_by(|a, b| {
                            let f = |q: &[f32; 4]| {
                                let n = sim::throw::node_matrix(q, p);
                                -n[8] * dx - n[10] * dz
                            };
                            f(a).total_cmp(&f(b))
                        })
                        .unwrap();
                    eprintln!("[ai18] DEBUG AB_PLACE (a harness switch, not the game's start): the player at {p:?} facing {name} ({dist} units), was {pos:?} {quat:?}");
                    seals[k].matrix = sim::throw::node_matrix(&q, p);
                    player = Some((p, q, k));
                }
                None => eprintln!("[ai18] DEBUG AB_PLACE: no SEAL {name} placed"),
            }
        }
        let pinned = self.first_tick_heights(db, &mut seals);
        // (lane pplayer2) the player's place as TeleportTo left it (Player::start's test against its template) and
        // its first tick's height when computed (None: refused or not found -- the template's offset kept)
        let player = player.map(|(pos, quat, k)| {
            let y = seals[k].matrix[13];
            (pos, quat, (y.to_bits() != pos[1].to_bits()).then_some(y))
        });
        eprintln!("[pw] the mission's start computed (seed {seed}): {} SEALs placed ({pinned} given their first tick's height), {} entries", seals.len(), entries.len());
        Ok((seals, 0.017453292 * aim[0], player, teams, lcg.0))
    }

    /// Lane pworld2: the SEALs' heights after the first tick (`sim::world::first_tick_y`), from the place LoadVehicle
    /// gave them (the cell's centre); a SEAL whose type, model or ground is not found, or that the rule refuses (in
    /// the air), keeps its place and is said. Returns how many were set.
    fn first_tick_heights(&mut self, db: &str, seals: &mut [mission::Seal]) -> usize {
        let (Some(world), Some(ch)) = (self.world.as_ref(), self.chars.as_ref()) else { return 0 };
        let Some(mats) = sim::material::Materials::load(&mut self.files, db, world.default_material.as_deref()) else { return 0 };
        let Some(dy) = sim::step::dynamics(&mut self.files) else { return 0 };
        let Some(mut vu0) = sim::body::Vu0::new(&self.ovl.ftscore) else { return 0 };
        let mut col = sim::collide::Collide::new(world, &self.engine.assets);
        col.materials = Some(&mats);
        let mut n = 0;
        for r in seals.iter_mut() {
            let root = ch
                .type_by_model(&r.model)
                .or_else(|| ch.cast.chars.find(r.model.as_bytes()))
                .and_then(|ty| ch.cast.chars.types[ty].model_name.clone())
                .and_then(|m| self.engine.assets.find_model(&m))
                .and_then(|(l, k)| sim::world::root_of(&self.engine.assets.libs[l].models[k].node));
            let m = r.matrix;
            let rot = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
            match root.ok_or("no model").and_then(|root| sim::world::first_tick_y(&mut col, &mut vu0, &mats, dy.ground_touch, [m[12], m[13], m[14]], rot, root, 0)) {
                Ok(Some(y)) => {
                    r.matrix[13] = y;
                    n += 1;
                }
                Ok(None) => eprintln!("[pw] {}: no ground under the first tick's probe (its place kept)", r.name),
                Err(e) => eprintln!("[pw] {}: the first tick's height refused: {e}", r.name),
            }
        }
        n
    }

    /// Lane pworld: the game's camera on the player's SEAL (`sim::camera`: CAppCamera::Tick's tether) over the
    /// world's collision. Stand-ins, flagged: the SEAL's root the bind pose's skel_root (no first tick), no
    /// characters in the camera's probes, no camera_effects (camera_jiggle is the mission's ZAnim), the peek
    /// none.
    fn camera_tick(&mut self, cam: &mut sim::camera::Camera, vu0: &mut sim::body::Vu0, col_vu0: &mut sim::body::Vu0, aim_pitch: f32, dt: f32, effects: Option<[f32; 16]>) -> Option<[f32; 16]> {
        let ch = self.chars.as_ref()?;
        let (p, _, _) = ch.seals.first()?;
        let world = self.world.as_ref()?;
        let node = world.tree.children.get(p.child)?.matrix();
        let mut root = [0.0f32; 3];
        p.seal.node.walk(&mut |n| {
            if n.name == b"skel_root" {
                let m = n.matrix();
                root = [m[12], m[13], m[14]];
            }
        });
        let f = sim::camera::Followed {
            node,
            pos_w: [node[12], node[13], node[14]],
            root,
            aim_pitch,
            head_pitch: None,
            state: 0,
            top_state: 0,
            desired_peek: 2,
            is_player: true,
            alive: true,
            inwater: false,
            mounted_or_ladder: false,
            m_1344: [0.0, 1.0, 0.0],
            aim_point: [0.0; 3],
            fp_no_pullback: None,
        };
        let mut col = sim::collide::Collide::new(world, &self.engine.assets);
        let mut w = sim::camera::CollideWorld { col: &mut col, vu0: col_vu0 };
        let mut tr = sim::camera::Trace::default();
        match cam.tick(vu0, &f, &mut w, effects.as_ref(), dt, dt, &mut tr) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("[pw] the camera: {e}");
                None
            }
        }
    }

    /// A recorded mission frame's poses on the SEALs made at the start (by name): each tree
    /// applied, its world child replaced, the pipeline's palette for it seeded again.
    /// The world's ZAnim instances (`[ms] I`, lane M8: CZAnim::CreateInstanceNode's
    /// `<model>:zanim_instance`, a CreateInstance copy of the model renamed, or a CreateXRef -- a new
    /// node with the model its child -- by the tree's size; added to the world): made here when the record first shows one (its model instanced under a node of
    /// that name, a world child placed in the grid), then every frame each node of its tree posed,
    /// switched and faded as the record has it (the ZAnim's tick: its sequence is not run here); a
    /// root the frame does not list is switched off. MSTART_ZINST=0: none made.
    fn zanim_instances(&mut self, f: &mission::Frame) {
        if std::env::var("MSTART_ZINST").is_ok_and(|v| v == "0") {
            return;
        }
        let world = self.world.as_mut().unwrap();
        let roots: Vec<usize> = (0..f.zinst.len()).filter(|&i| f.zinst[i].depth == 0).collect();
        let mut seen = vec![];
        for (k, &r) in roots.iter().enumerate() {
            let end = roots.get(k + 1).copied().unwrap_or(f.zinst.len());
            let tree = &f.zinst[r..end];
            let name = tree[0].name.as_bytes();
            let at = match world.tree.children.iter().position(|c| c.name == name) {
                Some(i) => i,
                None => {
                    let model = name.strip_suffix(b":zanim_instance").unwrap_or(name);
                    let Some(m) = self.engine.assets.find_model(model) else {
                        eprintln!("[ms] {}: no model {}", tree[0].name, String::from_utf8_lossy(model));
                        continue;
                    };
                    let Some(inst) = self.engine.assets.instance_of(m) else {
                        eprintln!("[ms] {}: CreateInstance refused", tree[0].name);
                        continue;
                    };
                    let mut count = 0;
                    inst.walk(&mut |_| count += 1);
                    let n = if count == tree.len() {
                        // m_copy_instance: CreateInstance's copy of the model, renamed (M51's arrow:
                        // the copy over drop_arrow)
                        let mut n = inst;
                        n.name = name.to_vec();
                        n
                    } else {
                        // CreateXRef: a type-3 node with the model its child
                        let mut n = gamez::node::Node::new(gamez::node::Kind::Node, name.to_vec(), [0; gamez::node::PARAMS]);
                        n.set_ty(3);
                        n.children.push(inst);
                        n
                    };
                    world.tree.children.push(n);
                    eprintln!("[ms] frame {}: {} made (the port's child {} of {})", f.frame_number, tree[0].name, tree[0].index, tree[0].count);
                    world.tree.children.len() - 1
                }
            };
            seen.push(at);
            let node = &mut world.tree.children[at];
            let old = node.matrix();
            let mut nodes: Vec<&mut gamez::node::Node> = vec![];
            fn pre<'n>(n: &'n mut gamez::node::Node, out: &mut Vec<&'n mut gamez::node::Node>) {
                let p: *mut gamez::node::Node = n;
                // SAFETY: each node is pushed once and its children are distinct nodes
                out.push(unsafe { &mut *p });
                for c in &mut n.children {
                    pre(c, out);
                }
            }
            pre(node, &mut nodes);
            if nodes.len() != tree.len() {
                eprintln!("[ms] frame {}: {}: {} nodes here, the record's {}", f.frame_number, tree[0].name, nodes.len(), tree.len());
            }
            for (n, z) in nodes.into_iter().zip(tree) {
                if n.name != z.name.as_bytes() && z.depth > 0 {
                    eprintln!("[ms] {}: node {} here, {} in the record", tree[0].name, String::from_utf8_lossy(&n.name), z.name);
                }
                n.set_matrix(&z.matrix);
                let mut fl = n.flags() & !(gamez::node::F_ACTIVE | gamez::node::F_HAS_VISUALS | gamez::node::F_HAS_MESH);
                fl |= if z.active { gamez::node::F_ACTIVE } else { 0 };
                fl |= if z.has_visuals { gamez::node::F_HAS_VISUALS } else { 0 };
                fl |= if z.has_mesh { gamez::node::F_HAS_MESH } else { 0 };
                n.set_flags(fl);
                n.opacity = z.opacity;
            }
            let node = &world.tree.children[at];
            let bb = if node.ty() == 3 { node.children.first().map(|c| c.bbox()).unwrap_or([0.0; 6]) } else { node.bbox() };
            let mm = node.matrix();
            if old != mm || !world.cells.cells.iter().any(|c| c.atoms.contains(&at)) {
                world.cells.remove(at);
                world.cells.insert(at, &mm, &bb);
            }
        }
        for (i, c) in world.tree.children.iter_mut().enumerate() {
            if c.name.ends_with(b":zanim_instance") && !seen.contains(&i) {
                c.set_flags(c.flags() & !gamez::node::F_ACTIVE);
            }
        }
    }

    /// The mission's ZAnim made (lane M9): the map's mzanim.zar and czanim.zar, the front end's
    /// valves and the record's walks (`SOCOM_MSTART_REC`'s run.log); `MSTART_ZANIM=rec` none (the
    /// instances from the record, lane M8's).
    fn mz_start(&mut self, db: &str) {
        if std::env::var("MSTART_ZANIM").is_ok_and(|v| v == "rec") {
            return;
        }
        let Some(log) = std::env::var_os("SOCOM_MSTART_REC") else { return };
        let log = std::path::PathBuf::from(log);
        let (Some(mz), Some(cz)) = (
            ui::zanim::load(&mut self.files, &format!("/run/{}/{db}/mzanim.zar", run_dir(&db))),
            ui::zanim::load(&mut self.files, "/run/czanim.zar"),
        ) else {
            eprintln!("[mz] no mzanim.zar / czanim.zar");
            return;
        };
        let valves = client::mzanim::read_fe_valves(&log).unwrap_or_default();
        let world = self.world.as_mut().unwrap();
        let mut m = client::mzanim::Mission::new(&mz, &cz, &valves, &mut world.tree, &mut self.engine.assets);
        m.set_image(&self.ovl.ftscore);
        if let Some(a) = &self.aimaps {
            // ai::INREGION's regions and GetLocation (lane M11)
            m.set_aimaps(a.clone());
        }
        // the jukebox's playlists (lane M12)
        if let Ok(p) = client::jukebox::load(&mut self.files, db) {
            m.set_playlists(p);
        }
        match client::mzanim::read_record(&log, &m.names) {
            Ok(r) => {
                eprintln!("[mz] the mission's ZAnim: {} walks in the record", r.len());
                // lane M12: the particles held up to the record's first shot (the weapons' sources are
                // not modelled: past it the record's particles are drawn)
                m.hold_until = client::mzanim::hold_from(&r);
                self.mz_rec = r;
            }
            Err(e) => {
                eprintln!("[mz] {}: {e}", log.display());
                return;
            }
        }
        m.feed_types = std::env::var("MZ_FEED")
            .map(|v| v.split(',').filter_map(|x| u16::from_str_radix(x, 16).ok()).collect())
            .unwrap_or_default();
        self.mz = Some(m);
        self.mz_at = 0;
    }

    /// The mission's ZAnim run to the frame (lane M9): each record walk up to it ticked (the
    /// arrow's instance made, moved and faded by draw_arrow's commands), its post effect ticked
    /// on the ring the record read; the instances' grid places kept. At a divergence the run stops
    /// being computed: the record's instances from then on.
    fn zanim_compute(&mut self, f: &mission::Frame) {
        let world = self.world.as_mut().unwrap();
        let Some(m) = self.mz.as_mut() else { return };
        let before = world.tree.children.len();
        let olds: Vec<[f32; 16]> = world.tree.children.iter().map(|c| c.matrix()).collect();
        while self.mz_at < self.mz_rec.len() && self.mz_rec[self.mz_at].frame <= f.frame_number {
            let r = &self.mz_rec[self.mz_at];
            if let Err(e) = m.tick(&mut world.tree, &mut self.engine.assets, r) {
                eprintln!("[mz] frame {}: {e} -- the record's instances from here", r.frame);
                self.mz = None;
                self.mz_post = None;
                self.zanim_instances(f);
                return;
            }
            // CCoreState::Tick's m_effect.Tick after the frame: the ring as the record read it
            // (where the tick reads its target unset -- the level at or past m_4, m_24 clear --
            // m_34 is the record's, [ms] Ep's after; without Ep the frame's colour is refused)
            let ring = r.ep.as_ref().map(|e| (e.ring, e.ring_index, e.frame_time)).or(r.e.map(|e| (e.2, e.1, r.dt)));
            if let Some((ring, idx, ft)) = ring {
                // lane M13: the frame's overlay kicks the colour the last tick left (the tick runs
                // after the world's frame: rec21v's 6792 kicks 0x4c, its tick leaves 0x4d for 6793)
                let before = m.effect.out;
                let had = self.mz_post.is_some();
                let fed = r.ep.as_ref().map(|e| f32::from_bits(e.after[13]));
                let ok = m.effect.tick_with(&ring, idx, ft, None, fed).is_some() || fed.is_some();
                let late = std::env::var("MSTART_POST").is_ok_and(|v| v == "after");
                self.mz_post = if late { ok.then_some((r.frame, m.effect.out)) } else { (ok && had).then_some((r.frame, before)) };
            }
            if !r.zinst.is_empty() {
                let (eq, bad) = client::mzanim::compare_instances_in(&world.tree, &m.nodes.detached, r);
                if !bad.is_empty() {
                    eprintln!("[mz] frame {}: instances {eq} nodes equal, differ: {}", r.frame, bad.join("; "));
                }
            }
            self.mz_at += 1;
        }
        for i in 0..world.tree.children.len() {
            let c = &world.tree.children[i];
            if !c.name.ends_with(b":zanim_instance") {
                continue;
            }
            // lane M13: an instance its anim took out of the world again: off the grid
            if m.nodes.detached.contains(&i) {
                world.cells.remove(i);
                continue;
            }
            let (mm, bb) = (c.matrix(), if c.ty() == 3 { c.children.first().map(|x| x.bbox()).unwrap_or([0.0; 6]) } else { c.bbox() });
            if i >= before || olds.get(i) != Some(&mm) || !world.cells.cells.iter().any(|x| x.atoms.contains(&i)) {
                world.cells.remove(i);
                world.cells.insert(i, &mm, &bb);
            }
        }
    }

    fn mission_pose(&mut self, f: &mission::Frame) {
        if self.mz.is_some() {
            self.zanim_compute(f);
        } else {
            self.zanim_instances(f);
        }
        let world = self.world.as_mut().unwrap();
        world.camera = Some(Ok(f.params));
        // the character sets' other nodes as the frame's TestFOV found them (`[ms] V`: tick
        // state -- the sky follows the camera, the doors swing): each node's matrix and active
        // bit onto the world child of its name (the k-th of a repeated name), the SEALs left to
        // their trees below (MSTART_SETPOSE=0: not applied)
        if std::env::var_os("MSTART_SKY_TRACE").is_some()
            && let Some(sky) = world.tree.children.iter().find(|c| c.name == b"sky")
        {
            for c in &sky.children {
                let m: Vec<String> = c.matrix().iter().map(|x| format!("{:08x}", x.to_bits())).collect();
                eprintln!("[sky] {} {} {}", f.frame_number, String::from_utf8_lossy(&c.name), m.join(" "));
            }
        }
        // (lane M10) the sky placed by translate_sky's OBJECT_TRANSLATE_STATE on the camera node
        // (its matrix the record's [ms] W): computed while the ZAnim runs, held to [ms] V's
        let sky_computed = self.mz.is_some() && std::env::var("MSTART_SKY").map_or(true, |v| v != "rec");
        if std::env::var("MSTART_SETPOSE").map_or(true, |v| v != "0") {
            let mut seen: std::collections::HashMap<&str, usize> = Default::default();
            for set in &f.sets {
                for (name, active, _bbox, m) in &set.nodes {
                    if f.seals.iter().any(|s| &s.name == name) {
                        continue;
                    }
                    if sky_computed && name == "sky" {
                        if let Some(n) = world.tree.children.iter().find(|c| c.name == b"sky") {
                            if n.matrix().map(f32::to_bits) == m.map(f32::to_bits) {
                                self.sky_check.0 += 1;
                            } else {
                                self.sky_check.1 += 1;
                                if self.sky_check.1 <= 5 {
                                    eprintln!("[mz] frame {}: the sky at {:?}, the record's {:?}", f.frame_number, &n.matrix()[12..15], &m[12..15]);
                                }
                            }
                        }
                        continue;
                    }
                    let k = seen.entry(name.as_str()).or_insert(0);
                    let kth = *k;
                    *k += 1;
                    if let Some(n) = world.tree.children.iter_mut().filter(|c| c.name == name.as_bytes()).nth(kth) {
                        n.set_matrix(m);
                        let fl = n.flags() & !gamez::node::F_ACTIVE;
                        n.set_flags(fl | if *active { gamez::node::F_ACTIVE } else { 0 });
                    }
                }
            }
        }
        let Some(ch) = self.chars.as_mut() else { return };
        for r in &f.seals {
            let Some(p) = ch.seals.iter_mut().find(|p| p.0.seal.node.name == r.name.as_bytes()) else { continue };
            if r.tree.is_empty() {
                continue;
            }
            if let Err(e) = mission::apply_tree(&mut p.0.seal.node, &r.tree) {
                eprintln!("[ms] frame {}: {}: {e}", f.frame_number, r.name);
                continue;
            }
            // the shade the tick's ground test left: computed (client::tick::seal_shade, the AI
            // map's GetInterpolatedShadow at the node's place on the frame before) on a frame the
            // record says the SEAL's ground test has run (a0 not -1: which entities tick is the
            // simulation's, not this side's); MSTART_A0=rec the record's value; MSTART_SHADE=name:v
            // overrides one SEAL's
            let pos = [r.matrix[12], r.matrix[13], r.matrix[14]];
            let prev = self.seal_prev.insert(r.name.clone(), pos).unwrap_or(pos);
            let fed = std::env::var("MSTART_A0").is_ok_and(|v| v == "rec");
            p.0.seal.node.shade = match (r.shade, self.aimaps.as_ref()) {
                (Some(a0), Some(maps)) if a0 != -1 && !fed => client::tick::seal_shade(&maps.first, prev, false).unwrap_or(0),
                (s, _) => s.unwrap_or(-1),
            };
            if let Ok(o) = std::env::var("MSTART_SHADE")
                && let Some((n, v)) = o.split_once(':')
                && n == r.name
                && let Ok(v) = v.parse::<i8>()
            {
                p.0.seal.node.shade = v;
            }
            let child = p.0.child;
            world.tree.children[child] = p.0.seal.node.clone();
            for (k, m) in p.0.seal.palette().into_iter().enumerate() {
                self.pipe.chars.palettes.insert((child, k as u32), m);
            }
        }
    }

    /// CCoreState::Tick's frame as far as this side draws it: zVid_Swap(true, true), the camera's
    /// RenderWorld, then (no HUD) `FIFO_Load(TexPhase[0])`.
    fn mission_frame(&mut self, m: &[f32; 16], see: Option<u32>) -> client::pipeline::FrameStats {
        // the double buffer's parity: the record's [ms] E has zVid's buffers after this swap
        // (the load's frames swap a number of times the record does not hold)
        if let Some((rb, db, _)) = self.rec_frame.as_ref().and_then(|f| f.post) {
            let z = &mut self.pipe.zvid;
            if z.display_buf != rb {
                z.render_buf = db;
                z.display_buf = rb;
            }
        }
        self.pipe.swap(true, true);
        if std::env::var_os("MSTART_SETS").is_some()
            && let Some(f) = self.rec_frame.as_ref()
        {
            eprintln!("[sets] frame {}", f.frame_number);
        }
        // the frame's tick state the alpha buffer takes: the overlay and the particles' textures
        if let (Some(f), Some(tm)) = (self.rec_frame.as_ref(), self.pipe.textures.texmgr()) {
            tm.overlay = f.overlay.as_deref().and_then(|n| tm.handle(n.as_bytes()));
            tm.particles = f.particles.iter().filter_map(|n| tm.handle(n.as_bytes())).collect();
            // the particle buffer Particle::Render filled (tick state: the record's [ms] Pe), each
            // texture by its name in the manager's table
            let mut missing = 0;
            let mut tex_id = |n: &[u8]| {
                let id = tm.handle(n).and_then(|h| tm.tex[h].lib).map(|(l, i)| (l as u32) << 16 | i as u32);
                if id.is_none() {
                    missing += 1;
                }
                id
            };
            // (lane M10) computed: the mission's particle system's own Particle::Render of this
            // frame (client::particles); MSTART_PARTICLES=rec, or a run not computed, the record's
            let computed = self
                .mz
                .as_ref()
                .and_then(|m| m.drawn.as_ref())
                .filter(|d| d.0 == f.frame_number && std::env::var("MSTART_PARTICLES").map_or(true, |v| v != "rec"));
            let elems: Vec<pkt::frame::PElem> = match computed {
                Some((_, d)) => d
                    .iter()
                    .map(|e| pkt::frame::PElem {
                        draw_type: e.draw_type,
                        tint: e.tint,
                        tex: e.tex.as_deref().and_then(&mut tex_id),
                        color: e.color,
                        scale: e.scale,
                        depth: e.depth,
                        m10: e.m10,
                        pos: e.pos,
                        streak: Some(e.streak),
                    })
                    .collect(),
                None => f
                    .pbuf
                    .iter()
                    .flatten()
                    .map(|e| pkt::frame::PElem {
                        draw_type: e.draw_type,
                        tint: e.tint,
                        tex: e.texture.as_ref().and_then(|n| tex_id(n.as_bytes())),
                        color: e.color,
                        scale: e.scale,
                        depth: e.depth,
                        m10: e.m10,
                        pos: e.pos,
                        streak: e.streak,
                    })
                    .collect(),
            };
            if missing > 0 {
                eprintln!("[ms] frame {}: {missing} particles' textures not in the manager's table", f.frame_number);
            }
            // (lane pworld12) MSTART_PARTICLES=none: the negative control -- no particle drawn, so a field whose
            // particles are in view differs from the port's
            self.pipe.particles = if std::env::var("MSTART_PARTICLES").is_ok_and(|v| v == "none") { vec![] } else { elems };
            // the sets' visible counts (the port's TestFOV: MSTART_VISIBLE=0 computes them here)
            self.pipe.set_visible = (!f.sets.is_empty() && std::env::var("MSTART_VISIBLE").map_or(true, |v| v != "0"))
                .then(|| f.sets.iter().map(|s| s.visible).collect());
            // the overlay's pixels as RandomizeOverlay left them (the record's)
            // (lane M7: computed, the pixels this side's RandomizeOverlay left last frame, where
            // the record carries the stream's place -- [ms] Zr; MSTART_NOISE=rec the record's)
            let px_before = if std::env::var("MSTART_NOISE").is_ok_and(|v| v == "rec") { None } else { self.noise_prev.clone() };
            if let (Some(px), Some(o)) = (px_before.as_ref().or(f.noise.as_ref()), tm.overlay)
                && let Some((l, i)) = tm.tex[o].lib
                && let Some(t) = self.engine.assets.libs.get_mut(l).and_then(|lib| lib.texdata.get_mut(i))
            {
                let n = px.len().min(t.pixels.len());
                t.pixels[..n].copy_from_slice(&px[..n]);
            }
        }
        // the camera's m_SeeRegions as the record has it (MSTART_REGIONS overrides; else all)
        let regions = std::env::var("MSTART_REGIONS").ok().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()).or(see).unwrap_or(self.regions);
        let st = self.pipe.render_world(self.world.as_ref().unwrap(), &self.engine.assets, m, -1.0, regions);
        // CCoreState::Tick after RenderWorld: m_effect.Tick (the colour at 0x6D0 from the
        // brightness the video thread read back: tick state, the record's [ms] E), then
        // func_0033B5B0 (0x6D0) and func_0033B570 (0x6E0, m_color0): each its packet n times
        // (only where the GS draws: its passes sample the frame buffer, which costs the GPU
        // presenter a read-back per draw, and a field starts from the recording's memory)
        if self.pipe.gs.rasterize
            && let Some((rb, _db, p)) = self.rec_frame.as_ref().and_then(|f| f.post)
        {
            if rb != self.pipe.zvid.render_buf {
                eprintln!("[ms] the post effect: the port's renderBuf {rb}, this side's {}", self.pipe.zvid.render_buf);
            }
            // lane M9: the effect's colour computed (CPipeEffect::Tick over IRIS_EFFECT's settings
            // and the record's ring) where the mission's ZAnim runs; m_color0 (0x6E0) still fed
            let mut p = p;
            if let Some((fr, out)) = self.mz_post
                && Some(fr) == self.rec_frame.as_ref().map(|f| f.frame_number)
            {
                if out[..] != p[..4] {
                    eprintln!("[mz] frame {fr}: the post effect computed {out:08x?}, the record's {:08x?}", &p[..4]);
                }
                p[..4].copy_from_slice(&out);
            }
            for k in [0usize, 4] {
                let (n, rgba, reg) = (p[k], p[k + 1], p[k + 2] as u64 | (p[k + 3] as u64) << 32);
                let w = self.pipe.zvid.post_effect(n, rgba, reg);
                if !w.is_empty() {
                    self.pipe.feed_vif(&w);
                }
            }
        }
        // the HUD (gopt[0]), CCoreState::Tick's order: AlphaEnable(true) (the z-write packet);
        // TexPhase[13][RenderWorld's parity] loaded, TexPhase[12][parity ^ 1] (loaded inside
        // RenderWorld) signalled, DrawPhase(12); TexHUDSmall (TexPhase[14][0]) loaded, the second
        // signalled, DrawPhase(13); the world's buffer loaded, TexHUDSmall signalled,
        // DrawPhase(14), the compass, the flashes, the pause test, the score pop-up;
        // AlphaEnable(false). The leaves are the record's (`[hd]`: lane M6), split at its phase
        // marks -- else the letterbox alone (CLetterBox::Draw, its slide the record's) after the
        // phases' loads
        // RandomizeOverlay (after RenderWorld, the tick running): the overlay's pixels the loads
        // queued after it send are the next frame's record (`noise_after`)
        // (lane M7: computed from the rand stream's place, [ms] Zr: the state from zSysInit's seed
        // -- PLAT_CLOCK's BCD clock -- jumped the draws on; MSTART_NOISE=rec the record's pixels)
        let computed = self.rec_frame.as_ref().and_then(|f| f.rand_at).filter(|_| !std::env::var("MSTART_NOISE").is_ok_and(|v| v == "rec")).map(|(draws, st, n)| {
            let s0 = client::tick::lcg_jump(client::tick::rand_seeded(client::tick::bcd_clock(self.rand_clock)), draws - 1);
            if s0 != st {
                eprintln!("[ms] noise: the stream's state from the seed {s0:016x}, the record's {st:016x}");
            }
            client::tick::overlay_noise(s0, n).0
        });
        if let (Some(c), Some(r)) = (computed.as_ref(), self.rec_frame.as_ref().and_then(|f| f.noise_after.as_ref())) {
            let n = r.len().min(c.len());
            self.noise_check.0 += (c[..n] == r[..n]) as usize;
            self.noise_check.1 += 1;
        }
        if computed.is_some() {
            self.noise_prev = computed.clone();
        }
        if let (Some(px), Some(tm)) = (computed.or_else(|| self.rec_frame.as_ref().and_then(|f| f.noise_after.clone())), self.pipe.textures.texmgr())
            && let Some(o) = tm.overlay
            && let Some((l, i)) = tm.tex[o].lib
            && let Some(t) = self.engine.assets.libs.get_mut(l).and_then(|lib| lib.texdata.get_mut(i))
            && std::env::var("MSTART_NOISE_AFTER").map_or(true, |v| v != "0")
        {
            let n = px.len().min(t.pixels.len());
            t.pixels[..n].copy_from_slice(&px[..n]);
        }
        let par = (st.world_result & 1) as usize;
        let leaves = self.rec_frame.as_ref().and_then(|f| f.hud.clone()).or_else(|| self.hud_leaves.take()).filter(|_| std::env::var("MSTART_HUD").map_or(true, |v| v != "0"));
        if let Some(leaves) = leaves {
            self.draw_hud(&leaves, par);
            return st;
        }
        let a = &self.engine.assets;
        self.pipe.fifo_phase(a, 13, par, true);
        self.pipe.fifo_phase(a, 12, par ^ 1, false);
        self.pipe.fifo_phase(a, 14, 0, true);
        self.pipe.fifo_phase(a, 13, par, false);
        self.pipe.fifo_load_phase0(&self.engine.assets);
        self.pipe.fifo_phase(&self.engine.assets, 14, 0, false);
        if let Some((_, pos, on0, on1)) = self.rec_frame.as_ref().and_then(|f| f.letterbox) {
            let mut spr = pkt::spr::Spr::new();
            for (k, on) in [(0, on0), (1, on1)] {
                if !on {
                    continue;
                }
                let mut b = ui::bitmap::Bitmap::default();
                b.prim &= !0x10; // SetHasTexture(false)
                b.set_color(0.0, 0.0, 0.0);
                b.set_trans(127.0);
                if k == 0 {
                    b.load(0.0, 0.0, 640.0, pos, None);
                } else {
                    b.load(0.0, 448.0, 640.0, 448.0 - pos, None);
                }
                b.make_packet(&mut spr, &client::front::SCREEN, ui::menu::MAX_Z, None);
            }
            for k in spr.take() {
                match ui::draw::kick_words(&k, &|_| None) {
                    Ok(w) => {
                        self.pipe.feed_vif(&w);
                    }
                    Err(e) => eprintln!("[ms] the letterbox: {e}"),
                }
            }
        }
        st
    }

    /// A world node by name (CWorld::FindChild(name, true): preorder), with its world matrix
    /// (BuildMTW: its own matrix times its parents' up to the world's node).
    fn find_surface(&self, name: &[u8]) -> Option<(gamez::node::Node, [f32; 16])> {
        fn walk(n: &gamez::node::Node, name: &[u8], m: [f32; 16], top: bool) -> Option<(gamez::node::Node, [f32; 16])> {
            let mm = if top { m } else { pkt::vu0::mul(&n.matrix(), &m) };
            if !top && n.name == name {
                return Some((n.clone(), mm));
            }
            n.children.iter().find_map(|c| walk(c, name, mm, false))
        }
        let w = self.world.as_ref()?;
        walk(&w.tree, name, pkt::vu0::unit(), true)
    }

    /// The ripples made from the mission's MZANIM (`ui::zanim`), their rest heights read from the
    /// surfaces as loaded.
    fn ripples_start(&mut self, db: &str) {
        let Some(sets) = ui::zanim::load(&mut self.files, &format!("/run/{}/{db}/mzanim.zar", run_dir(&db))) else {
            eprintln!("[ms] ripples: no mzanim.zar");
            return;
        };
        let (mut r, refused) = client::tick::Ripples::from_zanim(&sets);
        for x in &refused {
            eprintln!("[ms] ripples: refused {x}");
        }
        let firsts: Vec<(Vec<u8>, Option<(usize, usize, usize)>)> = r
            .list
            .iter()
            .filter_map(|x| x.nodes.first().cloned())
            .map(|n| {
                let v = self.find_surface(&n).and_then(|(node, _)| {
                    let w = self.world.as_ref()?;
                    let (zi, st) = gamez::texfx::mesh_strips(&w.mdls, node.visuals.first()?, 0)?;
                    st.first().map(|&(o, v, _)| (zi, o, v))
                });
                (n, v)
            })
            .collect();
        let w = self.world.as_ref().unwrap();
        r.set_rest(&w.mdls, &|n| firsts.iter().find(|x| x.0 == n).and_then(|x| x.1));
        for x in &r.list {
            eprintln!(
                "[ms] ripple {:?} over {} surfaces at {:?}: speed {} amp {} freq {} level {} rest {} radius {}/{}",
                x.name.as_ref().map(|n| String::from_utf8_lossy(n).into_owned()),
                x.nodes.len(),
                x.pos,
                x.speed,
                x.amp,
                x.freq,
                x.height,
                x.rest_y,
                x.radius,
                x.radius_max
            );
        }
        self.ripples = Some(r);
    }

    /// CWaterRippleManager::Tick(dt) before this frame's RenderWorld (dt None: not ticked).
    fn ripple_frame(&mut self, frame: u32, dt: Option<f32>) {
        let Some(dt) = dt else { return };
        let Some(mut r) = self.ripples.take() else { return };
        let drawn: std::collections::HashSet<Vec<u8>> =
            if self.last_render == Some(frame.wrapping_sub(1)) { self.pipe.rendered.iter().cloned().collect() } else { Default::default() };
        let nodes = r.update(dt, &|n| drawn.contains(n));
        if std::env::var_os("MSTART_RIPPLE_TRACE").is_some() {
            eprintln!("[rip] frame {frame} dt {dt} drawn {} last {:?} nodes {:?} vis {:?}", drawn.len(), self.last_render, nodes.iter().map(|n| String::from_utf8_lossy(n).into_owned()).collect::<Vec<_>>(), r.list.iter().map(|x| (x.visible, x.phase, x.radius)).collect::<Vec<_>>());
        }
        for n in nodes {
            let Some((node, mtw)) = self.find_surface(&n) else { continue };
            let w = self.world.as_mut().unwrap();
            let strips = node.visuals.iter().filter_map(|v| gamez::texfx::mesh_strips(&w.mdls, v, 0)).collect();
            let s = client::tick::Surface { name: &n, mtw, bbox: node.bbox(), strips };
            r.ripple(&s, &mut w.mdls);
        }
        self.ripples = Some(r);
    }

    /// The record's [ms] Wv arrays against this side's: the meshes that differ, printed.
    fn ripple_check(&self, f: &mission::Frame) {
        let w = self.world.as_ref().unwrap();
        let (mut eq, mut ne) = (0, 0);
        for (name, vi, k, bytes) in &f.ripples {
            let Some((node, _)) = self.find_surface(name.as_bytes()) else { continue };
            let Some((zi, st)) = node.visuals.get(*vi).and_then(|v| gamez::texfx::mesh_strips(&w.mdls, v, 0)) else { continue };
            let Some(&(_, at, nv)) = st.get(*k) else { continue };
            let mine = &w.mdls[zi].data[at..at + 16 * nv];
            if mine == bytes.as_slice() {
                eq += 1;
            } else {
                ne += 1;
                let i = mine.iter().zip(bytes).position(|(a, b)| a != b).unwrap_or(0);
                if ne <= 4 {
                    eprintln!(
                        "[ms] frame {}: ripple {name} vis {vi} mesh {k}: first difference at vertex {} byte {}: port {:02x?} here {:02x?}",
                        f.frame_number,
                        i / 16,
                        i % 16,
                        &bytes[i / 16 * 16..i / 16 * 16 + 16],
                        &mine[i / 16 * 16..i / 16 * 16 + 16]
                    );
                }
            }
        }
        eprintln!("[ms] frame {}: rippled meshes {eq} equal, {ne} differ", f.frame_number);
    }

    /// The clutter's animations after this side's RenderWorld against the record's `[ms] Ca`
    /// (each prop by its translation: its rotation row, lean and timers word for word).
    fn clutter_check(&mut self, f: &mission::Frame) {
        let Some(want) = &f.clutter_anims else { return };
        let world = self.world.as_ref().unwrap();
        let m = &self.pipe.clutter;
        let (mut eq, mut ne, mut missing) = (0, 0, 0);
        for w in want {
            let Some(a) = m.anims.iter().find(|a| {
                let t = world.cells.clutter[a.clutter].translate();
                t[0].to_bits() == w[8].to_bits() && t[1].to_bits() == w[9].to_bits() && t[2].to_bits() == w[10].to_bits()
            }) else {
                missing += 1;
                continue;
            };
            let p = &world.cells.clutter[a.clutter];
            let r1 = m.row1(a.clutter, p);
            let mine = [r1[0], r1[1], r1[2], r1[3], a.lean[0], a.lean[1], a.lean[2], a.m14, a.m18, a.m1c, a.m20];
            let theirs = [w[4], w[5], w[6], w[7], w[12], w[13], w[14], w[15], w[16], w[17], w[18]];
            if mine.iter().zip(&theirs).all(|(x, y)| x.to_bits() == y.to_bits()) {
                eq += 1;
            } else {
                ne += 1;
                if ne <= 3 {
                    eprintln!("[ms] frame {}: clutter anim at {:?}: here {:?} port {:?}", f.frame_number, &w[8..11], mine, theirs);
                }
            }
        }
        if !want.is_empty() || !m.anims.is_empty() {
            eprintln!(
                "[ms] frame {}: clutter anims port {} here {}: {eq} equal, {ne} differ, {missing} not here",
                f.frame_number,
                want.len(),
                m.anims.len()
            );
        }
    }

    /// The mission's recorded fields (`MSTART_FIELDS`: socom-port's tools/mstart_record.sh's
    /// directory, whose run.log `rec` is): every record frame from the first drawn here in turn
    /// (its camera and poses), the GS not rasterising, and at each recorded field (the frame's
    /// number + `MSTART_SHIFT`) the GS set to the recording's state before it, the field replayed
    /// on the port's side and this side's frame on the other: GS memory, the displayed frame,
    /// the streams (`FE_VERBOSE`). PNGs port | rust | diff x4 into `out`.
    fn mission_fields(&mut self, rec: &[mission::Frame], dir: &std::path::Path, out: &std::path::Path) {
        use gs::record::{Field, Priv, Recording, State, replay};
        let shift: i64 = std::env::var("MSTART_SHIFT").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
        let only: Option<u32> = std::env::var("MSTART_ONLY").ok().and_then(|s| s.parse().ok());
        let verbose = std::env::var_os("FE_VERBOSE").is_some();
        let recd = Recording::new(dir.to_str().unwrap_or("."));
        let fields: std::collections::BTreeSet<u32> = recd.fields().into_iter().collect();
        let Some(&last) = fields.iter().next_back() else {
            eprintln!("[ms] no recorded field in {}", dir.display());
            return;
        };
        self.pipe.settle();
        // this side's texture buffers, as the port's [ms] B lines list its own
        if std::env::var_os("MSTART_BUFFERS").is_some()
            && let Some(tm) = self.pipe.textures.texmgr()
        {
            for (i, b) in tm.buffers.iter().enumerate() {
                println!("[ms] B {i} {} {:x} {:x} {:x} {:x}", b.name, b.start, b.next, b.end, b.texs.len());
            }
        }
        let (mut drawn, mut exact) = (0, 0);
        self.rec_has_wt = rec.iter().any(|f| f.ripple_dt.is_some());
        let db = map_name(&self.maps[self.map]).to_ascii_lowercase();
        self.ripples_start(&db);
        self.mz_start(&db);
        for (k, f) in rec.iter().enumerate() {
            // the field the frame went out in (the record's [frame] lines), else its number + shift
            let at = f.field.map_or((f.frame_number as i64 + shift) as u32, |x| (x as i64 + shift) as u32);
            if f.field.is_some() && (at > last || only.is_some_and(|o| at > o)) {
                break;
            }
            if k > 0 {
                self.mission_pose(f);
                // a frame number the record skips: a frame that swapped without RenderWorld
                // (zVid.frameNumber counts zVid_Swap's flips: CCoreState::Init's own frame)
                for _ in rec[k - 1].frame_number + 1..f.frame_number {
                    self.pipe.gs.rasterize = false;
                    self.pipe.swap(true, true);
                }
            }
            self.rec_frame = Some(f.clone());

            // the texture effects' ticks since the last frame (the record's dt)
            if !f.ticks.is_empty() {
                let w = self.world.as_mut().unwrap();
                for &(n, dt) in &f.ticks {
                    let (_, refused) = w.texfx.tick(&mut w.mdls, dt, n);
                    if refused > 0 {
                        eprintln!("[ms] frame {}: {refused} texture effects refused", f.frame_number);
                    }
                }
                self.pipe.settle();
                self.pipe.forget_reads();
            }
            // the water ripples (lane M7: client::tick::Ripples) -- CWaterRippleManager::Tick on
            // the frames the record's [ms] Wt says it ran (else, a record before the line, on every
            // frame with the texture effects' dt), the surfaces drawn by the last frame's
            // RenderWorld; each recorded [ms] Wv array compared with this side's. MSTART_RIPPLES=rec
            // writes the record's arrays instead, =0 neither
            // (rec15v, without [ms] Wt: every frame from the first, the texture effects' dt -- its
            // 15 surfaces' arrays equal to the record's at every [ms] Wv frame)
            let rmode = std::env::var("MSTART_RIPPLES").unwrap_or_else(|_| "compute".into());
            if rmode == "compute" {
                let has_wt = self.rec_has_wt;
                let dt = if has_wt { f.ripple_dt } else { f.ticks.last().map(|t| t.1) };
                self.ripple_frame(f.frame_number, dt);
                if !f.ripples.is_empty() {
                    self.ripple_check(f);
                }
                self.pipe.settle();
                self.pipe.forget_reads();
            }
            if !f.ripples.is_empty() && rmode == "rec" {
                let world = self.world.as_mut().unwrap();
                fn find<'n>(n: &'n gamez::node::Node, name: &[u8]) -> Option<&'n gamez::node::Node> {
                    if n.name == name {
                        return Some(n);
                    }
                    n.children.iter().find_map(|c| find(c, name))
                }
                let mut refused = 0;
                for (name, vi, k, bytes) in &f.ripples {
                    let vis = world.tree.children.iter().find_map(|c| find(c, name.as_bytes())).and_then(|n| n.visuals.get(*vi).cloned());
                    let ok = vis.and_then(|v| gamez::texfx::write_mesh_vertices(&mut world.mdls, &v, 0, *k, bytes));
                    refused += ok.is_none() as usize;
                }
                if refused > 0 {
                    eprintln!("[ms] frame {}: {refused} of {} rippled meshes not written", f.frame_number, f.ripples.len());
                }
                self.pipe.settle();
                self.pipe.forget_reads();
            }
            // the clutter's animation (lane M8: pkt::frame::clutter) -- l_Tick on each `[ms] Ct`
            // since the last frame, the effectors (the SEALs' places and velocities, tick state)
            // and zVid.frameTime from `[ms] Ce`; MSTART_CLUTTER=0 leaves every prop at rest
            if std::env::var("MSTART_CLUTTER").map_or(true, |v| v != "0") {
                let world = self.world.as_ref().unwrap();
                for &dt in &f.clutter_dt {
                    self.pipe.clutter.tick(dt, &world.cells);
                }
                if let Some((ft, fx)) = &f.clutter_fx {
                    self.pipe.clutter.frame_time = *ft;
                    self.pipe.clutter.effectors = fx.clone();
                }
            }
            let want = f.field.is_some() && fields.contains(&at) && only.is_none_or(|o| o == at);
            // the state before the field, and the recorded fields between it and this one
            let start = want.then(|| (1..=3).map(|d| at - d).find_map(|g| State::read(&recd.state_path(g)).ok().map(|s| (g, s)))).flatten();
            let Some((from, st)) = start else {
                self.pipe.gs.rasterize = false;
                self.mission_frame(&f.matrix, f.see_regions);
                self.last_render = Some(f.frame_number);
                self.pipe.settle();
                self.clutter_check(f);
                continue;
            };
            let mut port = gs::Gs::new();
            st.apply(&mut port);
            self.pipe.settle();
            self.pipe.gs = gs::Gs::new();
            st.apply(&mut self.pipe.gs);
            let mut pr = Priv::default();
            for g in from + 1..at {
                let Ok(fl) = Field::read(&recd.field_path(g)) else { continue };
                replay(&mut port, &fl, &mut pr);
                replay(&mut self.pipe.gs, &fl, &mut pr);
            }
            let Ok(field) = Field::read(&recd.field_path(at)) else { continue };
            port.rasterize = true;
            self.pipe.gs.rasterize = true;
            port.feed_log = Some(vec![]);
            self.pipe.gs.feed_log = Some(vec![]);
            replay(&mut port, &field, &mut pr);
            if let Some(fbp) = client::gsdiff::restore_fbp(&field)
                && self.pipe.zvid.display_buf != fbp
            {
                println!("field {at}: parity: this side displays {} before the swap, the port {fbp}", self.pipe.zvid.display_buf);
                // the double buffer's parity: the load's frames (the menu world's, before the
                // first mission frame) swap a number of times the record does not hold, so the
                // first field drawn takes it from its restore; later ones are only checked
                // (MSTART_PARITY=record: every field's taken)
                if drawn == 0 || std::env::var("MSTART_PARITY").is_ok_and(|v| v == "record") {
                    let z = &mut self.pipe.zvid;
                    std::mem::swap(&mut z.render_buf, &mut z.display_buf);
                }
            }
            // MSTART_LINE=N: which kick (and by op 17's trace which node) this side's PATH1 line N
            // is in
            let probe_line: Option<usize> = std::env::var("MSTART_LINE").ok().and_then(|s| s.parse().ok());
            self.pipe.keep_kicks = probe_line.is_some();
            self.pipe.kicks.clear();
            let ws = self.mission_frame(&f.matrix, f.see_regions);
            self.last_render = Some(f.frame_number);
            self.pipe.settle();
            self.clutter_check(f);
            if let Some(n) = probe_line {
                let mut lines = 0usize;
                let mut xg = None;
                for (j, (_, q)) in self.pipe.kicks.iter().enumerate() {
                    let w: Vec<u32> = q.iter().flatten().copied().collect();
                    lines += client::gsdiff::gif_lines(&w).len();
                    if lines > n {
                        xg = Some(j);
                        break;
                    }
                }
                if let Some(j) = xg {
                    let k = self.pipe.kick_marks.iter().rposition(|&m| m <= j).unwrap_or(0);
                    println!("    line {n}: XGKICK {j}, RenderWorld kick {k}");
                    for e in self.pipe.last_trace.iter().filter(|e| e.1 + 40 >= k && e.1 <= k + 2) {
                        println!("      trace kind {} kick {} {}", e.0, e.1, e.2.as_ref().map_or(String::new(), |n| String::from_utf8_lossy(n).into_owned()));
                    }
                }
            }
            // the alpha buffer's list against the record's
            if let (Some((name, want)), Some(tm)) = (f.alpha.as_ref(), self.pipe.textures.texmgr())
                && let Some(b) = tm.buffers.iter().position(|x| &x.name == name)
            {
                let mine: Vec<String> = tm.buffers[b].texs.iter().map(|&t| String::from_utf8_lossy(&tm.tex[t].name).into_owned()).collect();
                if &mine != want {
                    let k = mine.iter().zip(want).take_while(|(a, b)| a == b).count();
                    println!("    alpha list: port {} textures, this side {}; first difference {k}: {:?} | {:?}", want.len(), mine.len(), want.get(k), mine.get(k));
                } else {
                    println!("    alpha list: {} textures, the port's", mine.len());
                }
            }
            let (pl, ml) = (port.feed_log.take().unwrap(), self.pipe.gs.feed_log.take().unwrap());
            for l in client::gsdiff::divergence(&pl, &ml) {
                println!("    {l}");
            }
            if verbose {
                client::gsdiff::stream_diff(pl, ml);
            }
            self.pipe.gs.feed_log = None;
            let (diff, close, (img, w, h)) = client::gsdiff::compare(&port, &self.pipe.gs, &self.pipe.zvid);
            drawn += 1;
            exact += (diff == 0) as usize;
            let png = out.join(format!("mfield_{at:06}.png"));
            let rgba: Vec<u8> = img.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect();
            let _ = save_png(&png, w, h, &rgba);
            println!(
                "field {at} (frame {}): GS memory {diff} bytes differ; display {:.3}% within 8; world {} XGKICKs{} -> {}",
                f.frame_number,
                100.0 * close,
                ws.xgkicks,
                ws.refused.as_ref().map_or(String::new(), |r| format!(" (stopped: {r})")),
                png.display()
            );
        }
        if self.noise_check.1 > 0 {
            println!("[ms] noise: {} of {} computed overlays equal to the record's", self.noise_check.0, self.noise_check.1);
        }
        if let Some(m) = self.mz.as_ref() {
            let p = &m.pstats;
            println!(
                "[ms] particles computed (lane M10): {} frames' buffers equal to the record's, {} differ ({} elements equal, {} differ); the sky {} frames equal, {} differ",
                p.frames.0, p.frames.1, p.elems.0, p.elems.1, self.sky_check.0, self.sky_check.1
            );
            let (r, z) = (&m.rstats, &m.zstats);
            println!(
                "[ms] lane M11: INREGION ticks {:?}, m_mapLoc {}/{}; ripple places {}; rand at the particle tick {}/{}, set from the record {}; jukebox ticks {}/{}",
                r.ticks, r.locs.0, r.locs.0 + r.locs.1, p.seals_bound, z.zp.0, z.zp.0 + z.zp.1, p.rand_fed, z.jb.0, z.jb.0 + z.jb.1
            );
            for l in p.first.iter().chain(&z.first).take(8) {
                println!("[ms]   {l}");
            }
        }
        println!("[ms] fields: {drawn} drawn, {exact} with GS memory equal");
    }

    /// One frame from a camera matrix.
    fn frame_m(&mut self, m: &[f32; 16], t: &mut Times) -> (FrameStats, u32, u32, Vec<u8>) {
        let st = if self.hud_leaves.is_some() {
            self.frame_only_m(m, t) // (lane hud) the play's HUD drawn with the frame
        } else if std::env::var_os("VIEW_OP15").is_some() {
            self.pipe
                .frame(self.world.as_ref().unwrap(), &self.engine.assets, m, 0.0, self.regions)
        } else {
            self.pipe
                .world_frame(self.world.as_ref().unwrap(), &self.engine.assets, m, 0.0, self.regions)
        };
        if let Some(why) = &st.refused {
            eprintln!("the frame stopped: {why}");
        }
        t.pkt += st.t_pkt;
        t.vu += st.t_vu;
        let t0 = std::time::Instant::now();
        self.pipe.settle();
        t.gs += st.t_gs.max(t0.elapsed().as_secs_f64());
        let t0 = std::time::Instant::now();
        self.gpu.lock().unwrap().sync(&mut self.pipe.gs.mem);
        t.sync += t0.elapsed().as_secs_f64();
        let t1 = std::time::Instant::now();
        let Some(r) = self.pipe.display() else {
            return (st, 0, 0, vec![]);
        };
        let rgb = gs::display::read_rgb(&self.pipe.gs.mem, &r);
        let rgba: Vec<u8> = rgb.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect();
        t.readout += t1.elapsed().as_secs_f64();
        t.n += 1;
        (st, r.w, r.h, rgba)
    }
}

fn save_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let mut wr = e.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(rgba).map_err(|e| e.to_string())
}

/// The numbers after `"key":` in a small JSON object (enough for cam.json).
fn json_nums(s: &str, key: &str) -> Option<Vec<f32>> {
    let at = s.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = s[at..].trim_start().strip_prefix(':')?.trim_start();
    let body = if let Some(r) = rest.strip_prefix('[') {
        &r[..r.find(']')?]
    } else {
        &rest[..rest.find([',', '}']).unwrap_or(rest.len())]
    };
    body.split(',').map(|x| x.trim().parse::<f32>().ok()).collect()
}

fn cam_json(c: &Fly, regions: u32) -> String {
    format!(
        "{{\"eye\": [{:.3}, {:.3}, {:.3}], \"yaw\": {:.3}, \"pitch\": {:.3}, \"regions\": {}}}",
        c.eye[0], c.eye[1], c.eye[2], c.yaw, c.pitch, regions
    )
}

fn shots_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/socom-view")
}

/// (lane r0) `VU1_TAGS=1`: the run's VU1 commands per frame by tag, and the GPU back end's buffers and texture
/// counts (`[census]` lines: the native renderer's census, docs/native-render-scope.md R0).
fn census_print(g: &render::GpuGs, frames: u64) {
    if !std::env::var_os("VU1_TAGS").is_some_and(|v| v != "0") {
        return;
    }
    let n = frames.max(1) as f64;
    let tags = client::vu1_tag_census();
    let line: Vec<String> = (0..128)
        .filter(|&k| tags[k] != 0)
        .map(|k| format!("{k}:{:.1}", tags[k] as f64 / n))
        .collect();
    eprintln!("[census] VU1 tags a frame {}", line.join(" "));
    for b in g.census() {
        eprintln!("[census] buffer {b}");
    }
    let st = &g.stats;
    eprintln!(
        "[census] a frame: gpu decodes {:.1}, textures from buffers (CPU) {:.1}, alias copies {:.1}, write-backs {:.1}, merges {:.1}",
        st.gpu_decodes as f64 / n,
        st.tex_from_buffers as f64 / n,
        st.alias_copies as f64 / n,
        st.writebacks as f64 / n,
        st.merges as f64 / n
    );
}

fn print_times(t: &Times, wall: f64) {
    let n = t.n.max(1) as f64;
    let hook = HOOK_NS.swap(0, Ordering::Relaxed) as f64 * 1e-9;
    let sync = t.sync + SYNC_NS.swap(0, Ordering::Relaxed) as f64 * 1e-9;
    let present = t.present + PRESENT_NS.swap(0, Ordering::Relaxed) as f64 * 1e-9;
    eprintln!(
        "{} frames, {:.1} frames/s over {:.2} s; per frame: packets {:.2} ms, VIF1+VU1 {:.2} ms, GS {:.2} ms (of it the GPU back end's kicks {:.2} ms), GPU sync {:.2} ms, read-out {:.2} ms, present {:.2} ms",
        t.n,
        n / wall,
        wall,
        t.pkt * 1e3 / n,
        t.vu * 1e3 / n,
        t.gs * 1e3 / n,
        hook * 1e3 / n,
        sync * 1e3 / n,
        t.readout * 1e3 / n,
        present * 1e3 / n
    );
    render::prof_report(t.n as u64);
    client::pipeline::ptimes::report(t.n as u64);
    client::native::mesh::check::check_report();
    client::native::state::report();
    client::native::vertex::check::report();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let iso_path = std::env::var_os("SOCOM_ISO")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("run/socom.iso"));
    let grey = args.iter().any(|a| a == "--untextured");
    let texmgr = !args.iter().any(|a| a == "--no-texmgr");
    if args.iter().any(|a| a == "--list") {
        let disc = iso::Iso::open(&iso_path).unwrap_or_else(|e| panic!("the disc at {}: {e}", iso_path.display()));
        let mut v: Vec<String> = disc
            .entries()
            .iter()
            .map(|e| e.path.to_ascii_lowercase())
            .filter(|p| p.ends_with(".zdb") && !p.ends_with("apache00.zdb"))
            .map(|p| map_name(&p))
            .collect();
        v.sort();
        println!("{}", v.join(" "));
        return;
    }
    let pos = |k: &str| args.iter().position(|a| a == k);
    // lane pplayer2: `--mission DB --play` plays the player from the mission's computed start (the window's
    // or --bench's loop), not the headless DEPLOY frames
    // (lane pplayer8) `--fe-script SCRIPT --play [--bench N]`: the front end run headless to its DEPLOY, then
    // the record-free --play in DEPLOY's mission with DEPLOY's loadout (the player's: UiVehicles[0])
    // (lane pplayer11) the menus' valves as the headless DEPLOY left them: the exit screen's after the mission
    let deploy_valves: std::cell::RefCell<Vec<ui::exec::Valve>> = Default::default();
    let fe_deploy: Option<(String, Vec<ui::fe::Loadout>)> = (pos("--fe-script").is_some() && args.iter().any(|a| a == "--play")).then(|| {
        let out = pos("--out")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".cache/socom-fe/rust"));
        let script = args.get(pos("--fe-script").unwrap() + 1).expect("--fe-script SCRIPT");
        match fe::script_valves(&iso_path, script, &out).map(|(o, v)| {
            *deploy_valves.borrow_mut() = v;
            o
        }) {
            Ok(ui::fe::Outcome::Deploy { mission: Some(m), loadout }) => {
                let map = String::from_utf8_lossy(&m).to_ascii_uppercase();
                eprintln!("[fe] DEPLOY {map}: {} loadouts {:?}", loadout.len(), loadout.iter().map(|l| (l.index, l.weapons.iter().map(|w| w.0).collect::<Vec<_>>())).collect::<Vec<_>>());
                (map, loadout)
            }
            Ok(o) => panic!("[fe] the script ended without a mission's DEPLOY: {o:?}"),
            Err(e) => panic!("{e}"),
        }
    });
    let play_mission: Option<u32> = ((pos("--mission").is_some() || fe_deploy.is_some()) && args.iter().any(|a| a == "--play")).then(|| {
        std::env::var("SOCOM_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0)
        })
    });
    if (pos("--fe-script").is_some() && fe_deploy.is_none()) || pos("--mission-from").is_some() || (pos("--mission").is_some() && play_mission.is_none()) {
        let out = pos("--out")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".cache/socom-fe/rust"));
        // --mission-from RUN_LOG: DEPLOY's outcome out of the port's run (its [fe] D / L lines), the
        // front end skipped; its [ms] lines the record unless SOCOM_MSTART_REC names another
        let outcome = if let Some(i) = pos("--mission") {
            // lane pworld: `--mission <db>` -- DEPLOY straight into a mission's map with no record (the mission's
            // start computed, the camera the game's); no loadout (the entries' own types)
            let db = args.get(i + 1).expect("--mission DB (e.g. m51)");
            ui::fe::Outcome::Deploy { mission: Some(db.to_ascii_lowercase().into_bytes()), loadout: vec![] }
        } else if let Some(i) = pos("--mission-from") {
            let log = args.get(i + 1).expect("--mission-from RUN_LOG");
            if std::env::var_os("SOCOM_MSTART_REC").is_none() {
                // SAFETY: set before any thread of this process reads the environment
                unsafe { std::env::set_var("SOCOM_MSTART_REC", log) };
            }
            let text = String::from_utf8_lossy(&gamez::runlog::read(log).expect("the run log")).into_owned();
            let mut files = gamez::files::Files::new(iso::Iso::open(&iso_path).expect("the disc"));
            let w = files
                .disc_file("run/zweapon.zar")
                .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
                .and_then(|z| z.root.find(b"zweapon.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create))
                .map(|r| ui::equip::Weapons::read(&r))
                .expect("zweapon.rdr");
            let (mission, loadout) = mission::deploy_from_log(&text, &w).expect("no [fe] D line in the run log");
            ui::fe::Outcome::Deploy { mission: Some(mission), loadout }
        } else {
            let script = args.get(pos("--fe-script").unwrap() + 1).expect("--fe-script SCRIPT");
            fe::script(&iso_path, script, &out).unwrap_or_else(|e| {
                eprintln!("{e}");
                std::process::exit(1);
            })
        };
        // DEPLOY: the hand-off to the mission's map (LoadState's world, as the window does), its
        // first frames drawn from the map's default camera -- the mission's own opening camera
        // (its insertion cutscene) is not modelled. Two frames, as `--shot`: the first on the
        // start-up's black clear, the second on the fog colour's
        if let ui::fe::Outcome::Deploy { mission, loadout } = outcome {
            let map = mission.map(|m| String::from_utf8_lossy(&m).to_ascii_uppercase()).unwrap_or_else(|| "MP1".into());
            eprintln!("[fe] DEPLOY {map}: {} loadouts; loading the map", loadout.len());
            let gpu = render::GpuGs::new().unwrap_or_else(|e| panic!("no GPU: {e}"));
            let mut s = Scene::new(&iso_path, gpu, grey, texmgr).unwrap_or_else(|e| panic!("{e}"));
            s.from_menus = true;
            let cam = s.load(&map).unwrap_or_else(|e| panic!("{map}: {e}"));
            // SOCOM_MSTART_REC: the port's run.log of the same pad (`[ms]` lines): the mission's
            // camera and SEALs from its first world frames (mission.rs)
            let rec = std::env::var_os("SOCOM_MSTART_REC")
                .and_then(|p| gamez::runlog::read(p).ok())
                .map(|t| mission::read(&String::from_utf8_lossy(&t)))
                .unwrap_or_default();
            let mut m = cam.matrix();
            let mut live: Option<(sim::camera::Camera, sim::body::Vu0, sim::body::Vu0, f32)> = None;
            if let Some(f) = rec.first() {
                let crew = s.crew(&map.to_ascii_lowercase(), &loadout);
                s.mission_start(Some(&f.params), &f.seals, &f.sets, &crew);
                m = f.matrix;
                eprintln!("[ms] the record's first mission frame {} ({} SEALs)", f.frame_number, f.seals.len());
            } else {
                // lane pworld: no record -- the mission's start computed (LoadVehicles), the game's camera on the
                // player's SEAL (sim::camera); SOCOM_SEED the RTC seed's stand-in (default the clock's seconds)
                let seed: u32 = std::env::var("SOCOM_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| {
                    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0)
                });
                let db = map.to_ascii_lowercase();
                let crew = s.crew(&db, &loadout);
                // (lane aifirst) `--pad-rec`: the record's draws before its mission, for where its LoadVehicles began
                if let Some(d) = pos("--pad-rec").and_then(|i| args.get(i + 1)) {
                    match padrec::pre_draws(std::path::Path::new(d)) {
                        Ok(v) => s.pre_draws = Some(v),
                        Err(e) => eprintln!("[pw] the record's draws before the mission not read: {e}"),
                    }
                    s.pre_zr = padrec::pre_zr(std::path::Path::new(d)).ok().flatten();
                }
                match s.computed_start(&db, seed) {
                    Ok((seals, aim, _, teams, rand)) => {
                        s.mission_start(None, &seals, &[], &crew);
                        // lane pworld5: each AI SEAL's first frame computed from its creation and posed
                        s.ai_bodies_start(1.0 / 60.0);
                        // lane pworld3: the mission's ZAnim with no record (PW_WORLD=0: not run)
                        if std::env::var("PW_WORLD").map_or(true, |v| v != "0") {
                            s.world_start(&db, &seals, &teams, rand);
                        }
                        let peek = sim::camera::Camera::peek_decay_rate(&mut s.files).unwrap_or(0.0);
                        let presets = sim::camera::Camera::view_presets(&mut s.files);
                        let ftscore = &s.ovl.ftscore;
                        match (sim::body::Vu0::new(ftscore), sim::body::Vu0::new(ftscore)) {
                            (Some(a), Some(b)) => live = Some((sim::camera::Camera::new(peek, sim::camera::KindRule::Ps2).with_presets(presets), a, b, aim)),
                            _ => eprintln!("[pw] no VU0 microcode: the camera not computed"),
                        }
                    }
                    Err(e) => eprintln!("[pw] the mission's start: {e}"),
                }
            }
            if let Some(d) = std::env::var_os("MSTART_FIELDS") {
                s.mission_fields(&rec, std::path::Path::new(&d), &out);
                return;
            }
            let mut t = Times::default();
            let nframes: usize = std::env::var("MSTART_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
            for k in 0..nframes {
                if let Some(f) = rec.get(k) {
                    m = f.matrix;
                } else if let Some((c, a, b, aim)) = live.as_mut() {
                    // lane pworld3: the walk first (the scheduler's anims tick before the camera), from the last
                    // frame's camera; then the camera with the walk's camera_effects (camera_jiggle's node)
                    s.world_tick(1.0 / 60.0, m);
                    let fx = s.mz.as_ref().and_then(|z| z.camera_effects());
                    // the camera ticked from its state (the frame's dT 1/60: the viewer's frames are not timed)
                    if let Some(mm) = s.camera_tick(c, a, b, *aim, 1.0 / 60.0, fx) {
                        m = mm;
                    }
                }
                let (st, w, h, rgba) = s.frame_m(&m, &mut t);
                let p = out.join(format!("mission_{map}_{k}.png"));
                save_png(&p, w, h, &rgba).unwrap_or_else(|e| panic!("{e}"));
                eprintln!("[fe] {map} frame {k}: {} visuals, {} XGKICKs, refused {:?} -> {}", st.visuals, st.xgkicks, st.refused, p.display());
            }
            s.world_report();
            eprintln!("[fe] camera {}", cam_json(&cam, s.regions));
        }
        return;
    }
    let named = args
        .iter()
        .enumerate()
        .find(|(i, a)| {
            !a.starts_with("--")
                && !a.ends_with(".json")
                && !a.starts_with('-')
                && !a.ends_with(".png")
                && a.parse::<u32>().is_err()
                && !(*i > 0 && matches!(args[i - 1].as_str(), "--seal" | "--out"))
        })
        .map(|(_, a)| a.clone());
    let front_end = args.iter().any(|a| a == "--fe") || (named.is_none() && pos("--shot").is_none() && pos("--bench").is_none());
    let map = match (pos("--mission").filter(|_| play_mission.is_some()), &fe_deploy) {
        (_, Some((m, _))) => m.clone(),
        (Some(i), None) => args.get(i + 1).expect("--mission DB").to_ascii_uppercase(),
        (None, None) => named.unwrap_or("MP1".into()),
    };
    if let Some(i) = pos("--shot") {
        let (cj, out) = (
            args.get(i + 1).expect("--shot cam.json out.png"),
            args.get(i + 2).expect("--shot cam.json out.png"),
        );
        let gpu = render::GpuGs::new().unwrap_or_else(|e| panic!("no GPU: {e}"));
        let mut s = Scene::new(&iso_path, gpu, grey, texmgr).unwrap_or_else(|e| panic!("{e}"));
        let mut cam = s.load(&map).unwrap_or_else(|e| panic!("{e}"));
        let text = std::fs::read_to_string(cj).unwrap_or_else(|e| panic!("{cj}: {e}"));
        if let Some(e) = json_nums(&text, "eye").filter(|e| e.len() == 3) {
            cam.eye = [e[0], e[1], e[2]];
        }
        if let Some(y) = json_nums(&text, "yaw").and_then(|v| v.first().copied()) {
            cam.yaw = y;
        }
        if let Some(p) = json_nums(&text, "pitch").and_then(|v| v.first().copied()) {
            cam.pitch = p;
        }
        if let Some(r) = json_nums(&text, "regions").and_then(|v| v.first().copied()) {
            s.regions = r as u32;
        }
        // `--seal TYPE[:ANIM[:T]]` (repeatable): SEALs spawned ahead of the camera before the frames
        for (i, a) in args.iter().enumerate() {
            if a == "--seal"
                && let Some(spec) = args.get(i + 1)
            {
                let s = &mut s;
                if let (Some(c), Some(w)) = (s.chars.as_mut(), s.world.as_mut()) {
                    c.spawn_named(spec, &mut s.engine.assets, w, &mut s.pipe, &cam);
                }
            }
        }
        // two frames: the first is drawn on the start-up's black clear, the second on the
        // clear in the fog colour RenderWorld set during the first (zVid_Swap's restore)
        let mut t = Times::default();
        let w0 = std::time::Instant::now();
        // `--seq N`: N frames, the camera turned `--spin` degrees and moved `--step` units along
        // its view each frame; every frame's PNG written (out_K.png) and GS memory's FNV-1a hash
        // after each read-out (out.txt) -- the identity check across builds. `--nosync`: only
        // the last frame is synced and read out (the window's path: the GPU keeps the frames).
        let seq: Option<u32> = pos("--seq").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok());
        if let Some(n) = seq {
            let spin: f32 = pos("--spin")
                .and_then(|i| args.get(i + 1))
                .and_then(|s| s.parse().ok())
                .unwrap_or(3.0);
            let step: f32 = pos("--step")
                .and_then(|i| args.get(i + 1))
                .and_then(|s| s.parse().ok())
                .unwrap_or(2.0);
            let nosync = args.iter().any(|a| a == "--nosync");
            let stem = out.trim_end_matches(".png");
            let mut log = String::new();
            for k in 0..n {
                if k > 0 {
                    cam.yaw += spin;
                    let f = cam.forward();
                    for (e, d) in cam.eye.iter_mut().zip(f) {
                        *e += d * step;
                    }
                }
                if nosync && k + 1 < n {
                    s.frame_only(&cam, &mut t);
                    continue;
                }
                let (_, w, h, rgba) = s.frame(&cam, &mut t);
                let hash = s
                    .pipe
                    .gs
                    .mem
                    .bytes
                    .iter()
                    .fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
                let p = format!("{stem}_{k}.png");
                save_png(std::path::Path::new(&p), w, h, &rgba).unwrap_or_else(|e| panic!("{e}"));
                log += &format!("{k} {hash:016x}\n");
            }
            std::fs::write(format!("{stem}.txt"), &log).unwrap_or_else(|e| panic!("{e}"));
            print_times(&t, w0.elapsed().as_secs_f64());
            eprint!("{log}");
            return;
        }
        let _ = s.frame(&cam, &mut t);
        let (st, w, h, rgba) = s.frame(&cam, &mut t);
        print_times(&t, w0.elapsed().as_secs_f64());
        eprintln!(
            "{map}: {} visuals, {} translucent, {} XGKICKs ({} qw), {} VU1 pairs, unknown words {}, refused {:?}; camera {}",
            st.visuals,
            st.alpha,
            st.xgkicks,
            st.gif_qw,
            st.vu_pairs,
            st.unknown_words,
            st.refused,
            cam_json(&cam, s.regions)
        );
        {
            let g = s.gpu.lock().unwrap();
            let gs = &s.pipe.gs.stats;
            eprintln!(
                "GPU: {:?}; GS: {} kicks, {} texture decodes; PATH3 texture loads {} qw",
                g.stats, gs.kicks, gs.decodes, st.tex_qw
            );
        }
        save_png(std::path::Path::new(out), w, h, &rgba).unwrap_or_else(|e| panic!("{e}"));
        eprintln!("wrote {out} ({w}x{h})");
        return;
    }
    if let Some(i) = pos("--bench")
        && args.iter().any(|a| a == "--play")
    {
        // (lane pplayer) headless --play: a scripted pad -- forward a second, forward and turning,
        // crouched (the stance button lightly), forward again -- the SEAL's frames timed, a PNG of
        // the last at --out
        let n: u32 = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(240);
        let seed = pos("--seed")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .unwrap_or_else(|| if play_mission.is_some() { PathBuf::new() } else { play::default_seed() });
        let gpu = render::GpuGs::new().unwrap_or_else(|e| panic!("no GPU: {e}"));
        let mut s = Scene::new(&iso_path, gpu, grey, texmgr).unwrap_or_else(|e| panic!("{e}"));
        // (lane aifirst) `--pad-rec`: the record's draws before its mission, for where its LoadVehicles began
        if let Some(d) = pos("--pad-rec").and_then(|i| args.get(i + 1)) {
            match padrec::pre_draws(std::path::Path::new(d)) {
                Ok(v) => s.pre_draws = Some(v),
                Err(e) => eprintln!("[pw] the record's draws before the mission not read: {e}"),
            }
            s.pre_zr = padrec::pre_zr(std::path::Path::new(d)).ok().flatten();
        }
        if let Some((_, l)) = &fe_deploy {
            // as the headless DEPLOY: LoadThreadEntry's doSetupBuffers reads no dyntex.rdr
            s.from_menus = true;
            s.deploy_loadout = l.clone();
        }
        // (lane loop2) the mission played again: the exit screen's ReplayMission (its script's cross) or the pause menu's
        // restart (PLAY_ABORT=F:1) -- CCoreState::OnPop(1) on the stream and valves the mission left (`Scene::replay_state`);
        // PLAY_REPLAYS (1) rounds at most, each of --bench's frames
        let max_replays: u32 = std::env::var("PLAY_REPLAYS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
        let mut round = 0u32;
        loop {
            s.load(&map).unwrap_or_else(|e| panic!("{e}"));
            // (lane n29) a LAN round: the online game's valves as its mission starts (the record's front end's,
            // then OnMissionStart's)
            if std::env::var("PADREC_REMOTE").is_ok()
                && let Some(d) = pos("--pad-rec").and_then(|i| args.get(i + 1))
            {
                let read = |va: u32, n: usize| s.ovl.zsealetc.at(va, n).map(|b| b.to_vec());
                let r = gamez::runlog::read(format!("{d}/run.log"))
                    .map_err(|e| e.to_string())
                    .and_then(|b| lanremote::online_valves(&String::from_utf8_lossy(&b), net::crypt::KeyPair::software(read).ok_or("OVL2's software key pair")?));
                match r {
                    Ok((v, client)) => {
                        eprintln!(
                            "[n29] the online game's valves at the mission's start{}: {}",
                            if client { " (this side the round's client)" } else { "" },
                            v.iter().map(|x| format!("{}={}", String::from_utf8_lossy(&x.name), x.value)).collect::<Vec<_>>().join(" ")
                        );
                        let count = |n: &str| v.iter().find(|x| x.name == n.as_bytes()).map_or(0, |x| x.value as u8);
                        s.net_game = Some(netgame::NetGame::new(!client, count("mp_round_count"), [count("mp_score00"), count("mp_score08")]));
                        s.lan_valves = v;
                        s.lan_client = client;
                    }
                    Err(e) => eprintln!("[n29] the online game's valves not read ({e}): the mission's script starts without them"),
                }
            }
            let mut p = s.start_play(&seed, play_mission).unwrap_or_else(|e| panic!("[play] {e}"));
            let mut t = Times::default();
            let (mut sim_s, w0) = (0.0f64, std::time::Instant::now());
            let mut last = None;
            let sync_all = args.iter().any(|a| a == "--sync-all");
            // (lane pplayer8) `--full-pad`: a 25-second cycle of everything -- walk, turn, crouch (the stance
            // button lightly), prone (hard), up (hard), a jump, fire, prone, first person and the zoom stepped
            // in and out (slots 4/5), up, a hot swap and back -- repeated to n
            let full = args.iter().any(|a| a == "--full-pad");
            // (lane hud6) `--skip-cam`: cross tapped half a second into each mission camera -- the player skipping
            // the objective cameras (CHUD is off while one plays; the record hd6's pad skips the opening one so)
            let skip_cam = args.iter().any(|a| a == "--skip-cam");
            let shoot_pad = args.iter().any(|a| a == "--shoot-pad");
            // (lane aibody10) `--hold-pad`: the player stands where it starts -- no stick, no button but the camera skip and
            // the pop-ups' cross -- so an enemy in view may fire on it; every 300 frames the rounds, hits, its health
            let hold = args.iter().any(|a| a == "--hold-pad");
            let seek = pos("--seek-pad").and_then(|i| args.get(i + 1)).cloned();
            let seek_near: f32 = std::env::var("AI18_SEEK_NEAR").ok().and_then(|v| v.parse().ok()).unwrap_or(250.0);
            let mut shoot_frames = 0u32;
            let mut cam_frames = 0u32;
            // (lane pplayer11) `PLAY_SHOT_EVERY=N`: a PNG every N frames into --out's directory; EndMission ends the run
            // and the exit screen follows (`--exit-script`, the front end's script words; then the menus it switches to)
            let shot_every: Option<u32> = std::env::var("PLAY_SHOT_EVERY").ok().and_then(|v| v.parse().ok()).filter(|&e| e > 0);
            let shot_dir: Option<PathBuf> = pos("--out").and_then(|i| args.get(i + 1)).map(PathBuf::from).filter(|p| p.is_dir());
            let mut exit_out = None;
            let (mut cycle, mut pop_frames) = (0u32, 0u32);
            // (lane aibody17) `PLAY_STATE_DUMP=path`: each tick's simulation state, a line a frame (`Scene::state_dump`)
            let mut dump = StateDump::open();
            // (lane pplayer17) `--pad-rec DIR`: the port record's own pad and dT frame by frame (`padrec.rs`), the hits
            // compared at the end
            let padrec = pos("--pad-rec").and_then(|i| args.get(i + 1)).map(|d| padrec::PadRec::read(std::path::Path::new(d)).unwrap_or_else(|e| panic!("[padrec] {e}")));
            // (lane n24) PADREC_REMOTE: a LAN round -- the two SEALs' teams are their personas' (the record's own [net] lines)
            // (lane n25) and its remote SEAL's body (`lanremote`): the record's objects (else the live harness's)
            if std::env::var("PADREC_REMOTE").is_ok()
                && let Some(d) = pos("--pad-rec").and_then(|i| args.get(i + 1))
            {
                let read = |va: u32, n: usize| s.ovl.zsealetc.at(va, n).map(|b| b.to_vec());
                let r = gamez::runlog::read(format!("{d}/run.log"))
                    .map_err(|e| e.to_string())
                    .and_then(|b| follow::lan_teams(&String::from_utf8_lossy(&b), net::crypt::KeyPair::software(read).ok_or("OVL2's software key pair")?));
                // (lane n25) the remote SEAL object's state each frame, off the record's own [net] lines
                if let (Ok(b), Some(k), Some(idx)) = (
                    gamez::runlog::read(format!("{d}/run.log")),
                    net::crypt::KeyPair::software(read),
                    std::env::var("PADREC_REMOTE").ok().and_then(|v| v.parse::<u16>().ok()),
                ) {
                    // (lane n27) the record's callers.txt (each [rand] ra0 named), for the remote's PickVariant draws
                    let callers: std::collections::HashMap<String, String> = std::fs::read_to_string(format!("{d}/callers.txt"))
                        .unwrap_or_default()
                        .lines()
                        .filter_map(|l| l.split_once(' ').map(|(a, f)| (a.to_string(), f.to_string())))
                        .collect();
                    let (objs, gone, game, hits) = lanremote::record_objects(&String::from_utf8_lossy(&b), k, idx, &callers);
                    eprintln!("[n41] the record's game object: {} updates received; {} Hits in {} updates", game.len(), hits.iter().map(|h| h.1.len()).sum::<usize>(), hits.len());
                    s.rec_game = game.into();
                    // (lane n41) the record's Hits held for `lan_hits` (the live path's arrive by its channel: replaced there)
                    s.lan_hits = Some((std::sync::mpsc::channel().1, hits));
                    eprintln!("[n25] the remote SEAL {idx}'s object on {} of {} frames of the record", objs.iter().filter(|o| o.is_some()).count(), objs.len());
                    let pid = std::env::var("PADREC_PLAYER_ID").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                    s.lanr = Some(lanremote::Live { body: lanremote::Body::default(), objs, gone, vlan: None, idx, pid, off: vec![], respawned: false, off_at: vec![], off_skipped: vec![], died: None });
                }
                match r {
                    Ok((my_team, its_team)) => {
                        eprintln!("[n24] the LAN round's teams (the personas'): this side {my_team:08x}, the remote SEAL {its_team:08x}");
                        s.collide.lan = Some(follow::LanSight { my_team, its_team, now: None, parts: None, destroyed: false });
                        // (lane n29) RefreshTeamValves over the round: the player on its persona's team, the remote SEAL
                        // counted (made before the round's first frame: ctc4/1's 11382, frame 0 at 11399)
                        if let Some(m) = s.mz.as_mut() {
                            m.set_lan_teams(my_team, Some(its_team));
                            eprintln!(
                                "[n29] the LAN round's team valves: {}",
                                m.z.valves.iter().filter(|v| v.name.starts_with(b"aiteam") && v.value != 0).map(|v| format!("{}={}", String::from_utf8_lossy(&v.name), v.value)).collect::<Vec<_>>().join(" ")
                            );
                        }
                    }
                    Err(e) => eprintln!("[n24] the LAN round's teams not read ({e}): the remote SEAL not in the target lists"),
                }
            }
            // (lane n23) `--vlan DIR` (with `--pad-rec RECDIR`): the live harness (vlan_join, dme) on a thread of this
            // process, its play feed this player's object streamed tick by tick -- the SEAL ticked here, not read from a file
            // (lane n23) the remote SEAL as the harness's receiving half holds it, by the tick the harness asks for next
            // (`vlan_join::RemoteSink`)
            let mut vlan_remote: Option<VlanRemote> = None;
            let vlan = pos("--vlan").and_then(|i| args.get(i + 1)).map(|dir| {
                let rec = pos("--pad-rec").and_then(|i| args.get(i + 1)).expect("--vlan needs --pad-rec RECDIR");
                let (tx, rx) = std::sync::mpsc::channel::<(usize, Vec<u8>)>();
                let _ = play::VLAN_FEED.set(std::sync::Mutex::new(tx));
                let mut got: Vec<Vec<u8>> = vec![];
                // (lane n33) once over, over: the sender (a static) is never dropped, so a second wait would never end
                let mut over = false;
                let src: vlan_join::SealSrc = Box::new(move |k: usize| {
                    while got.len() <= k {
                        if over {
                            return None;
                        }
                        match rx.recv() {
                            Ok((t, obj)) if t != usize::MAX => {
                                if t == got.len() {
                                    got.push(obj);
                                }
                            }
                            // the player's ticks over (the end marker) or the sender gone: none past them
                            _ => {
                                over = true;
                                return None;
                            }
                        }
                    }
                    got.get(k).cloned()
                });
                let a = vec!["vlan_join".to_string(), dir.clone(), format!("{rec}/run.log"), "dme".to_string()];
                let (rtx, rrx) = std::sync::mpsc::channel::<VlanState>();
                vlan_remote = Some(VlanRemote { rx: rrx, last: None, next: None, fields: vec![], done: false, seen: false, closed: 0 });
                // (lane n26) the remote SEAL's source by tick (`lanremote::Live`)
                let sink: vlan_join::RemoteSink = Box::new(move |k: usize, obj: Option<Vec<u8>>, now: u32, fields: Vec<i32>| {
                    let _ = rtx.send((k, obj, now, fields));
                });
                // (lane n29) the play's mp_winner as each frame starts (`vlan_join::GameSrc`: the new session master's game object)
                let (gtx, grx) = std::sync::mpsc::channel::<(usize, vlan_join::GameState)>();
                let _ = play::VLAN_GAME.set(std::sync::Mutex::new(gtx));
                let mut won: Vec<vlan_join::GameState> = vec![];
                let mut game_over = false;
                let game: vlan_join::GameSrc = Box::new(move |k: usize| {
                    while won.len() <= k {
                        if game_over {
                            return None;
                        }
                        match grx.recv() {
                            Ok((usize::MAX, _)) | Err(_) => game_over = true,
                            Ok((t, w)) if t == won.len() => won.push(w),
                            Ok(_) => {}
                        }
                    }
                    won.get(k).copied()
                });
                // (lane n35) the play's pause between rounds by its tick (`vlan_join::PauseSrc`)
                let (ptx, prx) = std::sync::mpsc::channel::<(usize, Option<vlan_join::Pause>)>();
                let _ = play::VLAN_PAUSE.set(std::sync::Mutex::new(ptx));
                let mut pauses: std::collections::BTreeMap<usize, Option<vlan_join::Pause>> = Default::default();
                let mut pause_upto: Option<usize> = None;
                let mut pause_over = false;
                let pause_src: vlan_join::PauseSrc = Box::new(move |k: usize| {
                    while !pause_over && pause_upto.is_none_or(|u| u < k) {
                        match prx.recv() {
                            Ok((t, x)) if t != usize::MAX => {
                                pause_upto = Some(pause_upto.map_or(t, |u| u.max(t)));
                                pauses.insert(t, x);
                            }
                            _ => pause_over = true,
                        }
                    }
                    pauses.get(&k).cloned().flatten()
                });
                // (lane n35) the game object the harness received, by the frame that reads it (`vlan_join::GameSink`)
                let (otx, orx) = std::sync::mpsc::channel::<(usize, Vec<u8>)>();
                s.lan_game = Some(orx);
                let game_sink: vlan_join::GameSink = Box::new(move |k: usize, d: Vec<u8>| {
                    let _ = otx.send((k, d));
                });
                // (lane n33) the port's Hits by the frame that sees them (`vlan_join::HitSink`)
                let (itx, irx) = std::sync::mpsc::channel::<(usize, Vec<net::app::Msg>)>();
                s.lan_hits = Some((irx, vec![]));
                let hit_sink: vlan_join::HitSink = Box::new(move |k: usize, h: Vec<net::app::Msg>| {
                    if !h.is_empty() {
                        let _ = itx.send((k, h));
                    }
                });
                // (lane n35) the other side's Push Blends by the frame that sees them (`vlan_join::BlendSink`)
                let (btx, brx) = std::sync::mpsc::channel::<(usize, Vec<net::app::PushBlend>)>();
                s.lan_blends = Some((brx, vec![]));
                let blend_sink: vlan_join::BlendSink = Box::new(move |k: usize, b: Vec<net::app::PushBlend>| {
                    if !b.is_empty() {
                        let _ = btx.send((k, b));
                    }
                });
                // (lane n33) the play's Hits by tick (`vlan_join::HitSrc`): every frame's, up to the tick asked for
                let (htx, hrx) = std::sync::mpsc::channel::<(usize, Vec<Vec<u8>>)>();
                let _ = play::VLAN_HITS.set(std::sync::Mutex::new(htx));
                let mut hits_upto: Option<usize> = None;
                let mut hits_held: Vec<(usize, Vec<Vec<u8>>)> = vec![];
                let mut hits_over = false;
                let hit_src: vlan_join::HitSrc = Box::new(move |k: usize| {
                    while hits_upto.is_none_or(|u| u < k) {
                        if hits_over {
                            return None;
                        }
                        match hrx.recv() {
                            Ok((t, h)) if t != usize::MAX => {
                                hits_upto = Some(hits_upto.map_or(t, |u| u.max(t)));
                                hits_held.push((t, h));
                            }
                            _ => {
                                hits_over = true;
                                return None;
                            }
                        }
                    }
                    let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut hits_held).into_iter().partition(|(t, _)| *t <= k);
                    hits_held = later;
                    Some(now.into_iter().flat_map(|(_, h)| h).collect())
                });
                eprintln!("[vlan] the live harness on {dir} (the record {rec}), its play feed this process's player, the remote SEAL the network's");
                std::thread::spawn(move || vlan_join::run(a, Some(src), Some(sink), Some(game), Some(hit_src), Some(hit_sink), Some(game_sink), Some(blend_sink), Some(pause_src)))
            });
            // (lane n26) the remote SEAL's object by tick from the live harness (`lanremote::Live::vlan`)
            if let (Some(mut v), Some(l)) = (vlan_remote.take(), s.lanr.as_mut()) {
                l.vlan = Some(Box::new(move |k, past| {
                    // (lane n35) the fields go to the caller that applies them (`past`): the frame's start only asks if gone
                    let o = v.obj(k, past).map(|(obj, now)| (obj, now, if past { std::mem::take(&mut v.fields) } else { vec![] }));
                    (o, v.gone())
                }));
            }
            let mut rec_hits: Vec<padrec::Hit> = vec![];
            let mut rec_cast_parted = 0u32;
            // (lane n37) the mission walk's commands against the record's `[fe] C` lines, frame by frame: frames compared,
            // equal, the first that differs (its frame and what each side ran there)
            // (frame 0 is not compared: the record's holds the mission start's walk, run before the first play frame)
            let mut walk_cmp: (usize, usize, Vec<String>) = (0, 0, vec![]);
            let mut rec_parted = 0u32;
            let mut rec_ran = 0u32;
            let mut ms_agreed = true;
            let mut pos_parted = false;
            // (the recording suite) every SEAL, the draws, the menu state and the hits against the record (`diverge.rs`)
            let mut dv = diverge::Diverge::default();
            let mut draws_before = s.mz.as_ref().map_or(0, |m| m.ps.rand.draws);
            if padrec.is_some() && s.tlive.as_ref().is_some_and(|l| l.seal_id(0) != 2) {
                eprintln!("[padrec] the player's entity id is not 2: the place comparison reads the wrong SEAL");
            }
            if let Some(r) = padrec.as_ref() {
                s.replay_dt = true;
                p.frame0 = r.frame0;
                s.hear.frame0 = Some(r.frame0);
                eprintln!("[padrec] {} frames, zVid.frameNumber {} at the first; {} hits in the record", r.frames.len(), r.frame0, r.hits.len());
            }
            for k in 0..n {
                // (lane n33) a refused play under the live harness ends here: its ticks stop, and the next frame would
                // wait on the harness for a state that needs them (rk01 hung an hour after the host's refusal)
                if vlan.is_some() && p.refused.is_some() {
                    eprintln!("[vlan] the play refused at frame {k}: its ticks over");
                    break;
                }
                let mut pad = play::Pad { down: [false; 16], raw: [128; 4], pressure: 0.2 };
                if skip_cam {
                    cam_frames = if s.mz.as_ref().is_some_and(|m| m.hud_cam.is_some()) { cam_frames + 1 } else { 0 };
                    if (30..33).contains(&cam_frames) {
                        pad.down[9] = true;
                    }
                }
                // (lane pworld11) a pop-up up (the world paused): cross tapped every half second (hudTickScorePopup closes it
                // on cross rising past ForceOpenTime), the cycle held until it closes
                let popup_up = (full || shoot_pad || hold) && p.popups.as_ref().is_some_and(|x| x.shown().is_some());
                pop_frames = if popup_up { pop_frames + 1 } else { 0 };
                if popup_up && pop_frames % 30 < 3 && pop_frames >= 30 {
                    pad.down[9] = true;
                }
                // (lane ai18) `--seek-pad NAME`: the player walks toward the census SEAL of that name (turning as the shoot
                // pad does) until within AI18_SEEK_NEAR (250) units, and stands -- into an enemy's view; no fire
                if let Some(name) = seek.as_deref()
                    && !popup_up
                    && let (Some(f), Some(w)) = (s.mz.as_ref().and_then(|m| m.free.as_ref()), s.world.as_ref())
                    && let Some(t) = f.seals.iter().find(|x| x.name == name.as_bytes())
                {
                    let _ = w;
                    let n = { let mut n = [0f32; 16]; n[12] = t.pos[0]; n[14] = t.pos[2]; n };
                    let m = p.player.node_matrix();
                    let (fx, fz) = (-m[8], -m[10]);
                    let (tx, tz) = (n[12] - m[12], n[14] - m[14]);
                    let wrap = |a: f32| (a + std::f32::consts::PI).rem_euclid(2.0 * std::f32::consts::PI) - std::f32::consts::PI;
                    let err = wrap(tx.atan2(tz) - fx.atan2(fz)).to_degrees();
                    let dev = if err.abs() < 0.7 { 0.0 } else { (err.abs() * 12.0).clamp(50.0, 118.0) * err.signum() };
                    pad.raw[2] = (128.0 - dev) as u8;
                    if (tx * tx + tz * tz).sqrt() > seek_near && err.abs() < 20.0 {
                        pad.raw[1] = 0;
                    }
                    if k % 300 == 0 {
                        eprintln!("[ai18] seek frame {k}: {name} at {:.0} units, bearing off {err:.1} deg", (tx * tx + tz * tz).sqrt());
                    }
                }
                // (lane combat) `--shoot-pad`: the right stick turns the player onto the nearest living enemy (a free-walk
                // SEAL not of the navy SEALs' team) -- the body's facing (the node's -row 2) against the bearing -- the left
                // stick walks on while it is farther than 150 units and in front, R1 held in bursts while within 3 degrees
                if shoot_pad
                    && !popup_up
                    && let (Some(cb), Some(f), Some(w)) = (s.combat.as_ref(), s.mz.as_ref().and_then(|m| m.free.as_ref()), s.world.as_ref())
                {
                    let m = p.player.node_matrix();
                    let (fx, fz) = (-m[8], -m[10]);
                    let from = [m[12], m[13], m[14]];
                    // (lane aibody5) `AB_PAD_LIST=1`: every living enemy's census place, name, distance and sleep, once
                    if std::env::var("AB_PAD_LIST").is_ok() && shoot_frames == 0 {
                        for (i, c) in cb.alive().filter(|(i, _)| f.seals[*i].team & 2 == 0) {
                            if let Some(n) = w.tree.children.get(c).map(|n| n.matrix()) {
                                let asleep = f.ctls.get(i).and_then(|k| k.as_ref()).map(|k| (k.asleep, k.snoozing));
                                eprintln!("[ab5] enemy census {i} {}: at ({:.0}, {:.0}, {:.0}), {:.0} away, asleep/dozing {asleep:?}", String::from_utf8_lossy(&f.seals[i].name), n[12], n[13], n[14], ((n[12] - from[0]).powi(2) + (n[14] - from[2]).powi(2)).sqrt());
                            }
                        }
                    }
                    let near = cb
                        .alive()
                        .filter(|(i, _)| f.seals[*i].team & 2 == 0)
                        // (lane aibody4) `AB_PAD_TARGET=NAME`: that census SEAL only (an awake enemy: the nearest may be asleep)
                        .filter(|(i, _)| std::env::var("AB_PAD_TARGET").map_or(true, |n| f.seals[*i].name == n.as_bytes()))
                        .filter_map(|(_, c)| w.tree.children.get(c).map(|n| n.matrix()))
                        .map(|n| (n[12] - from[0], n[14] - from[2], n[13]))
                        .min_by(|a, b| (a.0 * a.0 + a.1 * a.1).total_cmp(&(b.0 * b.0 + b.1 * b.1)));
                    if let Some((tx, tz, ty)) = near {
                        // (lane aibody13) `AB_PAD_PITCH=H`: the right stick's y steers the camera's look onto the target's node
                        // plus H units up (a debug harness switch: the yaw alone sent every cover round into the rise in front)
                        if let (Ok(h), Some(c)) = (std::env::var("AB_PAD_PITCH").map(|v| v.parse::<f32>().unwrap_or(15.0)), p.cam.as_ref()) {
                            let cm = c.0.matrix;
                            let (dx, dy, dz) = (tx + from[0] - cm[12], ty + h - cm[13], tz + from[2] - cm[14]);
                            let want = dy.atan2((dx * dx + dz * dz).sqrt()).to_degrees();
                            let have = (-cm[9]).atan2((cm[8] * cm[8] + cm[10] * cm[10]).sqrt()).to_degrees();
                            let perr = want - have;
                            let pdev = if perr.abs() < 0.5 { 0.0 } else { (perr.abs() * 12.0).clamp(40.0, 110.0) * perr.signum() };
                            let sign: f32 = std::env::var("AB_PAD_PITCH_SIGN").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
                            pad.raw[3] = (128.0 - sign * pdev) as u8;
                            if shoot_frames % 60 == 0 {
                                eprintln!("[ab13] pad pitch: want {want:.1} have {have:.1} (target y {ty:.0}, the camera's y {:.0})", cm[13]);
                            }
                        }
                        let wrap = |a: f32| (a + std::f32::consts::PI).rem_euclid(2.0 * std::f32::consts::PI) - std::f32::consts::PI;
                        let err = wrap(tx.atan2(tz) - fx.atan2(fz)).to_degrees();
                        // (past the stick's dead zone: cb-shoot-1's 25% did not turn; 50 at least while 0.7 degrees off)
                        let dev = if err.abs() < 0.7 { 0.0 } else { (err.abs() * 12.0).clamp(50.0, 118.0) * err.signum() };
                        pad.raw[2] = (128.0 - dev) as u8;
                        // (lane aibody12) `AB_PAD_STAND=1`: the player fires from where it stands (behind its cover), never walks
                        if (tx * tx + tz * tz).sqrt() > 150.0 && err.abs() < 20.0 && std::env::var("AB_PAD_STAND").is_err() {
                            pad.raw[1] = 0;
                        }
                        shoot_frames += 1;
                        // R1 held 8 frames of 20 (the weapon raised by the first press, the round once the aim is within
                        // func_005DEE90's 0.9)
                        if err.abs() < 3.0 && shoot_frames % 20 < 8 {
                            pad.down[10] = true;
                        }
                        if shoot_frames % 120 == 0 {
                            eprintln!("[combat] pad: the nearest enemy at {:.0} units, {err:.1} degrees off", (tx * tx + tz * tz).sqrt());
                        }
                    }
                }
                if (hold || shoot_pad) && k % 300 == 0 {
                    let (pl, cb) = (s.combat.as_ref().and_then(|c| c.player), s.combat.as_ref());
                    eprintln!(
                        "[ab10] hold frame {k}: rounds {} hits {} deaths {} the player's health {:?} hud_cam {} refused {:?}",
                        cb.map_or(0, |c| c.rounds),
                        cb.map_or(0, |c| c.hits),
                        cb.map_or(0, |c| c.deaths.len()),
                        pl.and_then(|i| cb?.health_of(i)),
                        s.mz.as_ref().is_some_and(|m| m.hud_cam.is_some()),
                        p.refused
                    );
                }
                if (hold || shoot_pad) && k % 300 == 0 {
                    eprintln!(
                        "[ab12] hold frame {k}: the AIs' reloads begun {} (the kit refused {}), reload states done {}; the AI bodies' reloads made {} (aibody13: with CZKit::Tick's own on the empty click, seal_kit.cpp's Reload under a held trigger); SHOTAT pushed {} refused {}",
                        s.ab.reloads,
                        s.ab.reloads_not,
                        s.mz.as_ref().and_then(|m| m.free.as_ref()).map_or(0, |f| f.reloads_done),
                        s.followers.iter().map(|x| x.play.player.body.kit.reloads_made).sum::<u32>(),
                        s.mz.as_ref().and_then(|m| m.free.as_ref()).map_or(0, |f| f.shotat_pushes),
                        s.mz.as_ref().and_then(|m| m.free.as_ref()).map_or(0, |f| f.shotat_refused)
                    );
                }
                if k % 300 == 0 {
                    let (pu, same) = s.followers.iter().fold((0, 0), |a, x| (a.0 + x.play.player.body.walk_pushed.0, a.1 + x.play.player.body.walk_pushed.1));
                    eprintln!("[ab19] frame {k}: ai::ANIMATE's pushes on the bodies {pu} (the anim already on top {same})");
                }
                if full && !popup_up {
                    let c = cycle % 1600;
                    cycle += 1;
                    let tap = |at: u32| c >= at && c < at + 3;
                    match c {
                        0..=179 => pad.raw[1] = 0,
                        180..=299 => {
                            pad.raw[1] = 0;
                            pad.raw[0] = 40;
                        }
                        _ => {}
                    }
                    // crouch (light), prone (hard), up (hard twice)
                    if tap(320) {
                        pad.down[6] = true;
                    }
                    if tap(420) {
                        pad.down[6] = true;
                        pad.pressure = 1.0;
                    }
                    if (520..600).contains(&c) {
                        pad.raw[1] = 60;
                    }
                    // (lane pplayer9) one hard press stands a prone SEAL (stance.rs: prone -> stand): the
                    // second press pplayer8 had here put it prone again; prone again for the zoom (prone
                    // first person) and up before the swap
                    if tap(620) || tap(940) || tap(1310) {
                        pad.down[6] = true;
                        pad.pressure = 1.0;
                    }
                    // a jump (X) while walking
                    if (800..880).contains(&c) {
                        pad.raw[1] = 0;
                    }
                    if tap(830) {
                        pad.down[9] = true;
                    }
                    // fire (R1) held, then first person, the zoom in twice, out three times
                    if (900..920).contains(&c) {
                        pad.down[10] = true;
                    }
                    if tap(960) || tap(1040) || tap(1100) {
                        pad.down[4] = true;
                    }
                    if (980..1020).contains(&c) {
                        pad.raw[2] = 170;
                    }
                    if tap(1160) || tap(1220) || tap(1280) {
                        pad.down[5] = true;
                    }
                    // the hot swap to the pistol (L2) and back (L1)
                    if tap(1340) {
                        pad.down[13] = true;
                    }
                    if tap(1420) {
                        pad.down[12] = true;
                    }
                    // (lane pplayer10) the pause menu: START opens it (the world stops), down three lines to
                    // the look's inversion, X twice (inverted and back), START closes it. (lane pplayer11) up three
                    // lines before the close: the menu keeps its line between opens (m_sel), so the next cycle's
                    // downs went on to the abort line (v2's frame 5078)
                    if tap(1500) || tap(1597) {
                        pad.down[0] = true;
                    }
                    if tap(1514) || tap(1527) || tap(1540) {
                        pad.down[5] = true;
                    }
                    if tap(1550) || tap(1558) {
                        pad.down[9] = true;
                    }
                    if tap(1563) || tap(1576) || tap(1589) {
                        pad.down[4] = true;
                    }
                    let t0 = std::time::Instant::now();
                    let m = s.play_frame(&mut p, &pad, 1.0 / 60.0);
                    sim_s += t0.elapsed().as_secs_f64();
                    s.state_dump(&p, k, &mut dump);
                    // (lane pplayer11) EndMission: the run's last frame, the exit screen after the loop
                    if let Some(e) = p.exit.take() {
                        eprintln!("[play] EndMission at frame {k}: the exit screen");
                        exit_out = Some(e);
                        last = Some(s.frame_m(&m, &mut t));
                        break;
                    }
                    if shot_every.is_some_and(|e| k % e == 0) {
                        let (_, w, h, rgba) = s.frame_m(&m, &mut t);
                        if let Some(d) = shot_dir.as_ref() {
                            let f = d.join(format!("play_{k:05}.png"));
                            save_png(&f, w, h, &rgba).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
                        }
                        continue;
                    }
                    if k + 1 == n {
                        last = Some(s.frame_m(&m, &mut t));
                    } else {
                        s.frame_only_m(&m, &mut t);
                        t.n += 1;
                    }
                    if k % 60 == 0 {
                        eprintln!("[play] frame {k}: pos {:?} state {} item {} zoom {} view {:?} menu {} pitch {} refused {:?}", p.player.pos, p.player.body.stack.state, p.player.body.item, p.player.zoom.state, p.cam_mode(), p.player.gate.menustate, p.opts.pitch_factor, p.refused);
                    }
                    if p.refused.is_some() {
                        eprintln!("[play] refused at frame {k}: {:?}", p.refused);
                        break;
                    }
                    continue;
                }
                if !shoot_pad && seek.is_none() && !hold {
                let ph = k * 4 / n.max(1);
                pad.raw[1] = 0;
                if ph == 1 {
                    pad.raw[0] = 40;
                }
                if ph == 2 && k % (n / 4).max(1) < 3 {
                    pad.down[6] = true;
                }
                // (lane pplayer2) the hot swap to the pistol (L2) and back (L1) in the last quarter
                if ph == 3 && k % (n / 4).max(1) < 3 {
                    pad.down[13] = true;
                }
                if ph == 3 && (k % (n / 4).max(1)).wrapping_sub(40) < 3 {
                    pad.down[12] = true;
                }
                // (lane pplayer5) the fire button (R1) held a third of a second in the first quarter (the
                // weapon raised, then the shot once the aim is within func_005DEE90's 0.9), tapped after
                if ph == 0 && (k % (n / 4).max(1) * 12 / (n / 4).max(1) == 2 || k % (n / 4).max(1) * 12 / (n / 4).max(1) == 9) {
                    pad.down[10] = true;
                }
                }
                // (lane loop) PLAY_ZOOM=FRAME: UP tapped at FRAME (the zoom in: first person) -- a death zoomed
                if std::env::var("PLAY_ZOOM").ok().and_then(|v| v.parse::<u32>().ok()).is_some_and(|f| (f..f + 2).contains(&k)) {
                    pad.down[4] = true;
                }
                // (lane loop) PLAY_ABORT=FRAME[:LINE]: the pause menu's abort route -- START at FRAME, DOWN to LINE (2 by
                // default, the abort: its question sets mission_abort 1, the exit screen; 1 the restart: 2, the mission again), CROSS, LEFT to
                // yes, CROSS (each a 2-frame tap)
                if let Some((f0, line)) = std::env::var("PLAY_ABORT").ok().and_then(|v| {
                    let mut it = v.split(':');
                    Some((it.next()?.parse::<u32>().ok()?, it.next().map_or(Some(2), |l| l.parse::<u32>().ok())?))
                }) && k >= f0
                {
                    let c = k - f0;
                    let tap = |at: u32| (at..at + 2).contains(&c);
                    if tap(0) {
                        pad.down[0] = true;
                    }
                    for i in 0..line {
                        if tap(30 + 20 * i) {
                            pad.down[5] = true;
                        }
                    }
                    let after = 30 + 20 * line + 20;
                    if tap(after) || tap(after + 40) {
                        pad.down[9] = true;
                    }
                    if tap(after + 20) {
                        pad.down[3] = true;
                    }
                }
                let mut frame_dt = 1.0 / 60.0;
                if let Some(r) = padrec.as_ref() {
                    let Some(rp) = r.pad(k as usize) else { break };
                    pad = rp;
                    frame_dt = r.frames[k as usize].dt;
                    p.tick_dt = Some(frame_dt);
                    // (lane pplayer19) the record's CheckDIShoot camera this frame: compared, or fed (PADREC_AIM=1)
                    p.rec_cam = match r.frames[k as usize].cam {
                        Some(sim::record::ShootLine::Enter { from, mat, mid, auto_aim, reticule, .. }) => Some((from, mat, mid, auto_aim, reticule)),
                        _ => None,
                    };
                    p.rec_feed = std::env::var("PADREC_AIM").is_ok_and(|v| v == "1");
                    p.cast_seen = None;
                    // (lane n21) PADREC_DRAWS=0: the live stream's (a record without PLAT_RAND_TRACE: the LAN pairs)
                    p.rec_draws = if std::env::var("PADREC_DRAWS").is_ok_and(|v| v == "0") {
                        None
                    } else {
                        let v = &r.frames[k as usize].variants;
                        // (lane pdive) HandleLanding's plain rand() draws, the record's (play_record's rule)
                        let mut tick = sim::machine::Draws::of(v, 1);
                        tick.raw = r.frames[k as usize].landing_rand.iter().copied().collect();
                        Some([sim::machine::Draws::of(v, 0), tick])
                    };
                    play::PADREC_FRAME.store(k as u64, std::sync::atomic::Ordering::Relaxed);
                    // (lane n22) PADREC_REMOTE=ID: the LAN record's remote SEAL in the player's online target list
                    // (ComputeNextPosition's CollidePlayers, func_0054F7E0): where the frame before left it -- the
                    // target list's m_distSq is UpdateTargetList's at the frame's start -- its state the record's, its
                    // weapon weight 0 (the record carries none: lane n6's default)
                    // (lane n23) `--vlan`: where the network puts it -- the harness's remote SealState once every update of the
                    // ticks before this one took its datagrams in, eased by CRemoteCtrl::PreTick (lan::remote; no body
                    // velocity: a stand-in), its state the object's desired state (a stand-in: the body's own lags it)
                    // (lane n25) the remote SEAL's body where the last frame left it (`lanremote`: made and ticked here);
                    // the record's S line before it is made or once refused (said there)
                    // (lane n29) its object freed by the update before this frame: destroyed before the frame reads it
                    s.lan_gone(k as usize, p.ticks as usize);
                    let t = p.ticks as usize;
                    s.lan_hits(&mut p, t);
                    // (lane n29) the live harness's game object: mp_winner as this frame begins (CMission::Tick's
                    // UpdateLocalGame runs before the frame's objectives)
                    // (lane n35) the session master's CMission::Tick: its timer and the outcome valves (OnMissionComplete's
                    // network arm), then UpdateLocalGame's round fields
                    if let (Some(g), Some(m)) = (s.net_game.as_mut(), s.mz.as_ref())
                        && g.master
                    {
                        // (lane n36) OnMissionComplete's OnMissionEnd walk: the player's input off for the frame's tick
                        if g.master_tick(&m.z, k as usize, frame_dt) {
                            p.player.player_controls(true);
                            // (lane n39) _OnMissionComplete before this frame's scripts
                            if let Some(f) = s.mz.as_mut().and_then(|m| m.free.as_mut()) {
                                f.round_over = true;
                            }
                        }
                    }
                    if let Some(tx) = play::VLAN_GAME.get() {
                        let st = match (s.net_game.as_ref(), s.mz.as_ref()) {
                            (Some(g), Some(m)) => g.state(&m.z),
                            (None, Some(m)) => vlan_join::GameState { winner: netgame::valve(&m.z, b"mp_winner").unwrap_or(0) as u8, ..Default::default() },
                            _ => Default::default(),
                        };
                        let _ = tx.lock().unwrap().send((p.ticks as usize, st));
                    }
                    if let Some(g) = s.net_game.as_mut() {
                        g.ticked();
                    }
                    let rec_remote = k.checked_sub(1).and_then(|j| r.frames[j as usize].remote).or(r.frames[k as usize].remote);
                    let body_now = s.lanr.as_ref().and_then(|l| l.body.now());
                    if let Some(l) = s.lanr.as_mut()
                        && std::mem::take(&mut l.respawned)
                    {
                        l.off_skipped.push(k as usize);
                    } else if let (Some((np, ..)), Some((rp, ..)), Some(l)) = (body_now, rec_remote, s.lanr.as_mut()) {
                        l.off.push(((np[0] - rp[0]).powi(2) + (np[2] - rp[2]).powi(2)).sqrt());
                        l.off_at.push(k as usize);
                    }
                    let remote_now = body_now.or(rec_remote);
                    // (lane n24) the same SEAL for the target lists and the player's sightings (`CollideState::lan`)
                    let parts = s.lanr.as_ref().and_then(|l| l.body.parts().cloned());
                    if let Some(l) = s.collide.lan.as_mut() {
                        l.now = remote_now;
                        l.parts = parts;
                    }
                    if let Ok(rid) = std::env::var("PADREC_REMOTE")
                        && let Some((pos, st, ..)) = remote_now
                    {
                        let me = p.player.pos;
                        let d = [pos[0] - me[0], pos[1] - me[1], pos[2] - me[2]];
                        // (lane n25) its weapon weight its body's (0 before it is made: lane n6's default)
                        let other = sim::players::Other { active: true, state: st, weight: s.lanr.as_mut().and_then(|l| l.body.weight()).unwrap_or(0.0), pos, ai: false, carries_me: false, carried_by_me: false };
                        p.player.online = Some(sim::play::OnlineTargets {
                            targets: vec![sim::players::Target { id: rid.parse().unwrap_or(0), ty: 2, dist_sq: d[0] * d[0] + d[1] * d[1] + d[2] * d[2], seal: Some(other) }],
                            check: true,
                            meet: 0.65,
                        });
                    }
                    if let (Some(ms), Some(mz)) = (s.msound.as_mut(), s.mz.as_mut()) {
                        ms.begin(k as usize, mz);
                    }
                    // the record's harness lift at this frame's start (the port's PLAT_SIM_LIFT, NOT the game)
                    if let Some(&h) = r.lifts.get(&k) {
                        let mut q = p.player.pos;
                        q[1] += h;
                        p.player.teleport_pos(q);
                        eprintln!("[padrec] frame {k}: the record's lift (NOT the game): the player lifted {h} to {q:?}");
                    }
                }
                // (lane ai9) AI9_TURN=N: the last N frames the player stops and turns (the followers behind into view)
                if let Some(t) = std::env::var("AI9_TURN").ok().and_then(|v| v.parse::<u32>().ok())
                    && k + t >= n
                {
                    pad = play::Pad { down: [false; 16], raw: [128; 4], pressure: 0.2 };
                    pad.raw[2] = std::env::var("AI9_TURN_RAW").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
                }
                if padrec.is_some()
                    && let Some(m) = s.mz.as_mut()
                    && m.walk_lines.is_none()
                {
                    m.walk_lines = Some(vec![]);
                }
                let t0 = std::time::Instant::now();
                let m = s.play_frame(&mut p, &pad, frame_dt);
                sim_s += t0.elapsed().as_secs_f64();
                client::pipeline::ptimes::add_named("play_frame (the tick)", t0);
                s.state_dump(&p, k, &mut dump);
                if let Some(r) = padrec.as_ref() {
                    rec_ran = k + 1;
                    // (lane n37) the walk's commands this frame against the record's, the mission's anims only (the
                    // record's trace holds the HUD's and menus' sets too)
                    if let Some(m) = s.mz.as_mut()
                        && let Some(w) = m.walk_lines.as_mut()
                    {
                        // the walk's, then what ran after it this frame (the game's code activating anims)
                        let mut ours = std::mem::take(w);
                        ours.extend(m.z.trace.as_mut().map(std::mem::take).unwrap_or_default());
                        let known: std::collections::HashSet<String> =
                            (0..m.z.anims.len()).filter_map(|a| m.z.anim_name(a).map(|n| String::from_utf8_lossy(n).into_owned())).collect();
                        let rec: Vec<&String> = r.frames[k as usize].cmds.iter().filter(|c| c.split(' ').next().is_some_and(|a| known.contains(a))).collect();
                        if k == 0 {
                        } else if ours.len() == rec.len() && ours.iter().zip(&rec).all(|(a, b)| a == *b) {
                            walk_cmp.0 += 1;
                            walk_cmp.1 += 1;
                        } else if { walk_cmp.0 += 1; walk_cmp.2.len() < 4 } {
                            let i = ours.iter().zip(&rec).position(|(a, b)| a != *b).unwrap_or(ours.len().min(rec.len()));
                            let lo = i.saturating_sub(2);
                            walk_cmp.2.push(format!(
                                "frame {k}: command {i} of ours {} / the record's {}; ours {:?}, the record's {:?}",
                                ours.len(),
                                rec.len(),
                                &ours[lo.min(ours.len())..(i + 3).min(ours.len())],
                                &rec[lo.min(rec.len())..(i + 3).min(rec.len())]
                            ));
                        }
                    }
                    if let (Some(ms), Some(mz)) = (s.msound.as_mut(), s.mz.as_ref())
                        && let Some(t) = ms.report(mz, k as usize + 1, false)
                    {
                        eprint!("{t}");
                    }
                    {
                        let id = |c: usize| s.tlive.as_ref().map_or(c as u32 + 2, |l| l.seal_id(c));
                        // (lane n22) PADREC_PLAYER_ID: a LAN record's player id (the host's 3), not M51's 2
                        let pid = std::env::var("PADREC_PLAYER_ID").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(id(0));
                        let mut ours = vec![diverge::Seal::of(pid, &p.player)];
                        ours.extend(s.followers.iter().map(|x| diverge::Seal::of(id(x.idx), &x.play.player)));
                        // (lane n25) the LAN round's remote SEAL, its record id (its object's index)
                        if let Some(l) = s.lanr.as_ref()
                            && let Some(rp) = l.body.remote.as_ref().filter(|_| l.body.refused.is_none())
                        {
                            // (lane n29) destroyed: CEntity::invalidId
                            ours.push(diverge::Seal::of(rp.id(l.idx), &rp.player));
                        }
                        dv.frame(k, &r.frames[k as usize].seals, &ours);
                        let (n, last) = s.mz.as_ref().map_or((0, None), |m| {
                            let rd = m.ps.rand;
                            let n = rd.draws - draws_before;
                            draws_before = rd.draws;
                            (n as u32, (n > 0).then_some(((rd.state >> 32) & 0x7FFF_FFFF) as i32))
                        });
                        if let Some(rr) = r.rand.get(k as usize) {
                            dv.rand(k, *rr, (n, last));
                        }
                        client::particles::DT_FRAME.store(k as i64 + 1, std::sync::atomic::Ordering::Relaxed);
                    }
                    // (lane pplayer19) the cast's camera and its SetAimPointW points against the record's Ac / Ap lines
                    {
                        let f = &r.frames[k as usize];
                        let ours = p.cast_seen.take();
                        let b3 = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
                        let (rc, oc) = (p.rec_cam, ours.as_ref());
                        let rpts: Vec<Option<[f32; 3]>> = f.aps.iter().map(|a| a.0).collect();
                        let parts: [(&str, bool); 4] = [
                            ("cast made", rc.is_some() != oc.is_some()),
                            ("eye", matches!((rc, oc), (Some(a), Some(b)) if b3(&a.0) != b3(&b.0))),
                            ("matrix", matches!((rc, oc), (Some(a), Some(b)) if b3(&a.1) != b3(&b.1))),
                            ("points", oc.is_some_and(|o| o.3.iter().map(|x| x.map(|v| b3(&v))).ne(rpts.iter().map(|x| x.map(|v| b3(&v)))))),
                        ];
                        let log = std::env::var("PADREC_CAST_LOG").is_ok_and(|v| v == "1");
                        for (i, (n, d)) in parts.iter().enumerate() {
                            if *d && (log || rec_cast_parted & (1 << i) == 0) {
                                rec_cast_parted |= 1 << i;
                                eprintln!("[padrec] frame {k}: the cast's {n} parts from the record's: ours {:?} rec cam {:?} pts {:?}", oc.map(|o| (o.0, o.1, o.2, &o.3)), rc.map(|c| (c.0, c.1, c.2)), rpts);
                            }
                        }
                    }
                    // (lane pplayer18) its velW, quat and PreTick throttles the same, each part's first frame said
                    {
                        let f = &r.frames[k as usize];
                        let ours_thr = p.player.ctrl.throttle.map(f32::to_bits);
                        let our_top = p.player.body.stack.top().map(|t| (t.anim_type as i32, t.tfrac.to_bits()));
                        if std::env::var("PADREC_TOP_LOG").is_ok_and(|v| v == "1") {
                            eprintln!("[padrec] frame {k}: top ours {:?} rec {:?} blends {:?}", our_top.map(|t| (t.0, f32::from_bits(t.1))), f.top.map(|t| (t.0, f32::from_bits(t.1))), p.player.body.stack.blends.iter().map(|b| (b.anim_type, b.tfrac, b.m_20)).collect::<Vec<_>>());
                        }
                        let parts: [(&str, bool); 4] = [
                            ("top blend", f.top.is_some_and(|t| Some(t) != our_top)),
                            ("velW", f.vel.is_some_and(|v| v != p.player.vel_w.map(f32::to_bits))),
                            ("quat", f.quat.is_some_and(|q| q != p.player.quat.0.map(f32::to_bits))),
                            ("thr", f.thr.is_some_and(|t| t != ours_thr)),
                        ];
                        for (i, (n, d)) in parts.iter().enumerate() {
                            if *d && rec_parted & (1 << i) == 0 {
                                rec_parted |= 1 << i;
                                eprintln!("[padrec] frame {k}: the player's {n} parts from the record's (thr ours {:?} rec {:?}; velW ours {:?}; top ours {:?} rec {:?})", p.player.ctrl.throttle, f.thr.map(|t| t.map(f32::from_bits)), p.player.vel_w, our_top.map(|t| (t.0, f32::from_bits(t.1))), f.top.map(|t| (t.0, f32::from_bits(t.1))));
                            }
                        }
                    }
                    // (lane pplayer18) PADREC_SEAL=ID: that SEAL's (census ID - 2, the driven follower's body) place and quat
                    // against the record's S line; the first frame each parts said, with both
                    if let (Some((rp, rq)), Ok(id)) = (r.frames[k as usize].other, std::env::var("PADREC_SEAL").map(|v| v.parse::<usize>().unwrap_or(0))) {
                        let ours = s.followers.iter().find(|x| x.idx + 2 == id).map(|x| (x.play.player.pos, x.play.player.quat.0));
                        let f32s = |v: &[u32]| v.iter().map(|b| f32::from_bits(*b)).collect::<Vec<_>>();
                        match ours {
                            None if rec_parted & 8 == 0 => {
                                rec_parted |= 8;
                                eprintln!("[padrec] frame {k}: SEAL {id} not a driven follower here");
                            }
                            Some((op, oq)) => {
                                // (lane aibody26) PADREC_EVERY=N: every Nth frame (50)
                                let every = std::env::var("PADREC_EVERY").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(50).max(1);
                                if k % every == 0 || k < 4 {
                                    let rp = f32s(&rp);
                                    let d = ((op[0] - rp[0]).powi(2) + (op[1] - rp[1]).powi(2) + (op[2] - rp[2]).powi(2)).sqrt();
                                    eprintln!("[padrec] frame {k}: SEAL {id} off the record's place by {d} (ours {op:?} rec {rp:?}; quat ours {oq:?} rec {:?})", f32s(&rq));
                                }
                                if rec_parted & 16 == 0 && op.map(f32::to_bits) != rp {
                                    rec_parted |= 16;
                                    eprintln!("[padrec] frame {k}: SEAL {id}'s place parts: ours {op:?} rec {:?}", f32s(&rp));
                                }
                                if rec_parted & 32 == 0 && oq.map(f32::to_bits) != rq {
                                    rec_parted |= 32;
                                    eprintln!("[padrec] frame {k}: SEAL {id}'s quat parts: ours {oq:?} rec {:?}", f32s(&rq));
                                }
                            }
                            _ => {}
                        }
                    }
                    // the player's place against the record's (its bits): the first frame they part said
                    if !pos_parted
                        && let Some(rp) = r.frames[k as usize].pos
                        && rp != p.player.pos.map(f32::to_bits)
                    {
                        pos_parted = true;
                        eprintln!("[padrec] frame {k}: the player's place parts from the record's: {:?} / {:?}", p.player.pos, rp.map(f32::from_bits));
                    }
                    // the menu state against the record's (the mission cameras', the pop-ups'): each change of agreement said
                    let agree = r.frames[k as usize].ms == Some(p.player.gate.menustate);
                    if agree != ms_agreed {
                        ms_agreed = agree;
                        if !agree {
                            dv.other(k, "menu state", p.player.gate.menustate.to_string(), format!("{:?}", r.frames[k as usize].ms));
                        }
                        eprintln!("[padrec] frame {k}: the menu state {} the record's ({} / {:?})", if agree { "agrees with" } else { "differs from" }, p.player.gate.menustate, r.frames[k as usize].ms);
                    }
                    // the victim's entity id (the census place after the turrets: `tlist::Live::seal_id`)
                    let turrets = s.tlive.as_ref().map(|l| l.seal_id(0));
                    if let Some(cb) = s.combat.as_mut() {
                        let hl: Vec<_> = cb.hit_log.drain(..).collect();
                        for (v, sh, alive) in hl {
                            eprintln!("[padrec] frame {k}: the victim's health after the hit {:?}; the player's {:?}", cb.health_of(v as usize), cb.player_health());
                            let v = v + turrets.unwrap_or_else(|| panic!("[padrec] a hit with no target lists (the entity ids)"));
                            eprintln!("[padrec] frame {k}: hit {v} by {sh} alive {}", alive as u8);
                            rec_hits.push((k, v, sh, alive));
                        }
                    }
                }
                // (lane n35) the pause between rounds after the frame the round ended in (CMPExitState: no tick runs it), after
                // the frame's comparisons with the record
                s.round_pause(&mut p);
                // (lane pplayer11) EndMission: as the full pad's
                if let Some(e) = p.exit.take() {
                    eprintln!("[play] EndMission at frame {k}: the exit screen");
                    exit_out = Some(e);
                    last = Some(s.frame_m(&m, &mut t));
                    break;
                }
                if p.exit_popped {
                    eprintln!("[play] EndMission at frame {k}: the restart's valve 2 -- CExitState::Init's theGame.Pop(1) (OnReplayMission's: the mission again)");
                    last = Some(s.frame_m(&m, &mut t));
                    break;
                }
                if shot_every.is_some_and(|e| k % e == 0 && k + 1 != n) {
                    let (_, w, h, rgba) = s.frame_m(&m, &mut t);
                    if let Some(d) = shot_dir.as_ref() {
                        let f = d.join(format!("play_{k:05}.png"));
                        save_png(&f, w, h, &rgba).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
                    }
                    continue;
                }
                // the window's path (no write-back or read-out, the GS thread waits for the GPU one frame
                // behind) on every frame but the last, whose picture is read out for --out;
                // `--sync-all` the old checking path on every frame
                if k + 1 == n || sync_all {
                    last = Some(s.frame_m(&m, &mut t));
                    // (lane vujit3) PLAY_MEM_HASH=1: GS memory's FNV-1a hash after each synced frame (`--sync-all`: the
                    // GPU-side copies and decodes held to SOCOM_GPU_WRITEBACK=1's write-backs frame by frame)
                    if std::env::var_os("PLAY_MEM_HASH").is_some() {
                        let h = s.pipe.gs.mem.bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
                        eprintln!("[play] mem {k} {h:016x}");
                    }
                } else {
                    s.frame_only_m(&m, &mut t);
                    let g = s.gpu.clone();
                    s.pipe.after_gs(Box::new(move |_| {
                        let t0 = std::time::Instant::now();
                        let mut g = g.lock().unwrap();
                        g.flush();
                        let _ = g.device.poll(wgpu::PollType::wait_indefinitely());
                        SYNC_NS.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                    }));
                    t.n += 1;
                }
                if std::env::var("PLAY_KIT_DBG").is_ok() {
                    let kit = &p.player.body.kit;
                    let (d, g) = (p.player.aim.dir, p.player.aim.goal);
                    eprintln!(
                        "[play] kit {k}: fire btn {} trigger {} waiting {} delay {} shots {} aim valid {} dot {} m258 {} ws {:?}",
                        kit.fire, kit.trigger, kit.waiting_to_fire, kit.fire_delay, kit.shots, p.player.aim.point_valid,
                        d[0] * g[0] + d[1] * g[1] + d[2] * g[2], p.player.m258, kit.wep.as_ref().map(|w| w.state)
                    );
                }
                if k % 60 == 0 || k % 60 == 30 {
                    eprintln!("[play] frame {k}: pos {:?} state {} item {} menu {} controllers {} camera held {} refused {:?}", p.player.pos, p.player.body.stack.state, p.player.body.item, p.player.gate.menustate, p.ctrl_switch, p.cam_controlled, p.refused);
                }
            }
            s.pipe.settle();
            let wall = w0.elapsed().as_secs_f64();
            eprintln!(
                "[play] {n} frames in {wall:.2} s ({:.1} fps); the simulation {:.2} ms a frame; {} ticks; at {:?}; refused {:?}",
                n as f64 / wall,
                1000.0 * sim_s / n as f64,
                p.ticks,
                p.player.pos,
                p.refused
            );
            {
                let kit = &p.player.body.kit;
                eprintln!(
                    "[play] the kit: {} shots fired (rounds {:?} in the current magazine), the recoil {:?}; STAND-IN: the player's targets none seen (m_targetSum 0, the assist none: the AI's sense not computed)",
                    kit.shots,
                    kit.reloads.get(kit.selected.max(0) as usize).and_then(|r| r.get(kit.cur_mag.get(kit.selected.max(0) as usize).copied().unwrap_or(0).max(0) as usize)),
                    kit.recoil
                );
            }
            eprintln!("[play] m_inside (PLAYER_INDOORS) {:?}, m_1344 {:?}", p.player.inside, p.player.m_1344);
            eprintln!("[play] the reticle cast: {} SetAimPointW calls, the last point {:?}, refused {:?}; the aim's point {:?}", p.casts, p.reticle, p.cast_refused, p.player.aim.point);
            s.world_report();
            print_times(&t, wall);
            eprintln!("[play] GPU: {:?}; GS: {:?}", s.gpu.lock().unwrap().stats, s.pipe.gs.stats);
            census_print(&s.gpu.lock().unwrap(), t.n as u64);
            if let Some(r) = padrec.as_ref() {
                if let (Some(ms), Some(mz)) = (s.msound.as_mut(), s.mz.as_ref())
                    && let Some(t) = ms.report(mz, rec_ran as usize, true)
                {
                    eprint!("{t}");
                }
                if let Some((frame, ours, rec)) = r.first_hit_difference(&rec_hits, rec_ran) {
                    dv.other(frame, "hits", ours, rec);
                }
                let dir = pos("--pad-rec").and_then(|i| args.get(i + 1)).map(PathBuf::from).unwrap_or_default();
                let name = dir.file_name().map_or("record".into(), |n| n.to_string_lossy().into_owned());
                dv.report(&name, std::env::var("PADREC_PLAYER_ID").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(s.tlive.as_ref().map_or(2, |l| l.seal_id(0))), pos("--diverge-out").and_then(|i| args.get(i + 1)).map(std::path::Path::new));
            }
            // (lane n23) the player's ticks are over: the harness takes no more of them and runs the round to the port's end
            if let Some(h) = vlan {
                if let Some(tx) = play::VLAN_FEED.get() {
                    let _ = tx.lock().unwrap().send((usize::MAX, vec![]));
                }
                if let Some(tx) = play::VLAN_HITS.get() {
                    let _ = tx.lock().unwrap().send((usize::MAX, vec![]));
                }
                if let Some(tx) = play::VLAN_GAME.get() {
                    let _ = tx.lock().unwrap().send((usize::MAX, Default::default()));
                }
                if let Some(tx) = play::VLAN_PAUSE.get() {
                    let _ = tx.lock().unwrap().send((usize::MAX, None));
                }
                if let Some(l) = s.lanr.as_mut() {
                    l.vlan = None;
                }
                eprintln!("[vlan] the player's ticks done; waiting for the harness");
                let _ = h.join();
                eprintln!("[vlan] the harness ended");
            }
            if walk_cmp.0 > 0 {
                eprintln!(
                    "[n37] the mission walk's commands against the record's [fe] C lines (frames 1 on): {} of {} frames equal; the first differences:{}",
                    walk_cmp.1,
                    walk_cmp.0,
                    walk_cmp.2.iter().map(|d| format!("\n  {d}")).collect::<String>()
                );
            }
            // (lane n25) the remote SEAL's body against the record's S line (where each frame started)
            if let Some(l) = s.lanr.as_mut()
                && !l.off.is_empty()
            {
                let (lan_off, lan_body) = (&mut l.off, &l.body);
                // (lane n28) the first frame its place parts from the record's (over 0.01)
                if let Some(k) = lan_off.iter().position(|&d| d > 0.01) {
                    eprintln!("[n28] the remote SEAL's place first parts from the record's S line at frame {} ({:.3})", l.off_at[k], lan_off[k]);
                } else {
                    eprintln!("[n28] the remote SEAL's place never parts from the record's S line (over 0.01; frames not measured, a respawn's: {:?})", l.off_skipped);
                }
                lan_off.sort_by(|a, b| a.total_cmp(b));
                let n = lan_off.len();
                eprintln!(
                    "[n25] the remote SEAL's body ({} frames ticked{}; its draws (PickVariant, the blink) {} made, {} equal{}) against the record's S lines (x z): {n} frames, median {:.3} p90 {:.3} max {:.3}",
                    lan_body.frames,
                    lan_body.refused.as_ref().map_or(String::new(), |e| format!(", refused: {e}")),
                    lan_body.draws.0,
                    lan_body.draws.1,
                    lan_body.draws.2.as_ref().map_or(String::new(), |d| format!(", first difference {d}")),
                    lan_off[n / 2],
                    lan_off[n * 9 / 10],
                    lan_off[n - 1]
                );
                eprintln!(
                    "[n27] the remote SEAL's UpdateLODFlags: {} frames given, {} not (refused or not listed); against the record's {} of {} equal, first {:?}",
                    lan_body.lod_frames.0, lan_body.lod_frames.1, lan_body.lod_rec.1, lan_body.lod_rec.0, lan_body.lod_rec.2
                );
                if lan_body.pose.0 > 0 {
                    eprintln!(
                        "[n27] the remote SEAL's parts against the record's pose lines: {} of {} frames whole; first {:?}; by part {:?}",
                        lan_body.pose.1,
                        lan_body.pose.0,
                        lan_body.pose.3,
                        lan_body.pose.2.iter().take(12).collect::<Vec<_>>()
                    );
                }
            }
            if let Some(r) = padrec.as_ref() {
                match r.compare(&rec_hits, rec_ran) {
                    Ok(said) => eprintln!("[padrec] HELD over {rec_ran} frames: {said}"),
                    Err(said) => {
                        eprintln!("[padrec] DIFFER over {rec_ran} frames: {said}");
                        std::process::exit(3);
                    }
                }
            }
            if let (Some(out), Some((_, w, h, rgba))) = (pos("--out").and_then(|i| args.get(i + 1)), last) {
                // --out FILE.png, or a directory: play_<map>.png in it
                let mut p = PathBuf::from(out);
                if p.is_dir() {
                    p = p.join(format!("play_{map}.png"));
                }
                save_png(&p, w, h, &rgba).unwrap_or_else(|e| panic!("--out {}: {e}", p.display()));
                eprintln!("[play] {}", p.display());
            }
            // (lane pplayer11) the exit screen headless: CExitState on the mission's numbers, its script, then the menus
            // CloseAndSwitch names (the valves carried), a few seconds of them
            let mut again = p.exit_popped;
            if let Some((stats, career, success)) = exit_out {
                let out = shot_dir.clone().unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".cache/socom-fe/rust"));
                let script = pos("--exit-script").and_then(|i| args.get(i + 1)).map_or("wait 4 shot tap cross wait 4", |v| v.as_str());
                let r = fe::FrontEnd::exit(&iso_path, &deploy_valves.borrow(), &stats, &career, success).and_then(|mut f| {
                    let o = fe::run_script(&mut f, script, &out, &format!("_exit{round}"))?;
                    eprintln!("[fe] the exit screen ended: {o:?}");
                    again = o == ui::fe::Outcome::Replay;
                    if let ui::fe::Outcome::CloseAndSwitch(screen) = o {
                        let valves = f.fe.z.valves.clone();
                        let start = String::from_utf8_lossy(&screen).into_owned();
                        let mut m = fe::FrontEnd::new_with(&iso_path, false, &start, &mut |x| fe::carry_valves(x, &valves))?;
                        let o = fe::run_script(&mut m, "wait 3", &out, "_menu")?;
                        eprintln!("[fe] the menus again on {start}: {o:?}, screen {}", m.screen_name());
                    }
                    Ok(())
                });
                if let Err(e) = r {
                    eprintln!("[fe] the exit screen: {e}");
                }
            }
            if !again || round >= max_replays {
                break;
            }
            round += 1;
            s.pipe.settle();
            s = s.renewed(&iso_path, s.replay_state()).unwrap_or_else(|e| panic!("[play] the mission again: {e}"));
            if let Some((_, l)) = &fe_deploy {
                s.from_menus = true;
                s.deploy_loadout = l.clone();
            }
            eprintln!("[play] round {round}: the mission again (CCoreState::OnPop(1)), the stream at {:?}", s.replay.as_ref().map(|r| r.rand));
            if let Some(r) = s.replay.as_ref() {
                let v: Vec<String> = r.valves.iter().map(|v| format!("{}={}:{}", String::from_utf8_lossy(&v.name), v.value, v.ty)).collect();
                eprintln!("[play] round {round}: the valves carried {}", v.join(" "));
            }
        }
        return;
    }
    if let Some(i) = pos("--bench") {
        let n: u32 = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(60);
        let gpu = render::GpuGs::new().unwrap_or_else(|e| panic!("no GPU: {e}"));
        let mut s = Scene::new(&iso_path, gpu, grey, texmgr).unwrap_or_else(|e| panic!("{e}"));
        let mut cam = s.load(&map).unwrap_or_else(|e| panic!("{e}"));
        // (lane r1) NATIVE_MESH_CHECK=1: the load-time decode the live batches are looked for in
        client::native::mesh::check::set_loaded(s.world.as_ref().unwrap(), &s.engine.assets);
        // `--cam cam.json`: the camera to start from (the map's default otherwise)
        if let Some(cj) = pos("--cam").and_then(|i| args.get(i + 1)) {
            let text = std::fs::read_to_string(cj).unwrap_or_else(|e| panic!("{cj}: {e}"));
            if let Some(e) = json_nums(&text, "eye").filter(|e| e.len() == 3) {
                cam.eye = [e[0], e[1], e[2]];
            }
            if let Some(y) = json_nums(&text, "yaw").and_then(|v| v.first().copied()) {
                cam.yaw = y;
            }
            if let Some(p) = json_nums(&text, "pitch").and_then(|v| v.first().copied()) {
                cam.pitch = p;
            }
        }
        let mut t = Times::default();
        let w0 = std::time::Instant::now();
        // `--nosync`: the window's path -- no write-back or read-out, the GPU waited for at each
        // frame's end (its time is "GPU sync")
        let nosync = args.iter().any(|a| a == "--nosync");
        for _ in 0..n {
            cam.yaw += 360.0 / n as f32;
            if nosync {
                s.frame_only(&cam, &mut t);
                let g = s.gpu.clone();
                s.pipe.after_gs(Box::new(move |_| {
                    let t0 = std::time::Instant::now();
                    let mut g = g.lock().unwrap();
                    g.flush();
                    let _ = g.device.poll(wgpu::PollType::wait_indefinitely());
                    SYNC_NS.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }));
                t.n += 1;
            } else {
                s.frame(&cam, &mut t);
            }
        }
        s.pipe.settle();
        print_times(&t, w0.elapsed().as_secs_f64());
        let g = &s.pipe.gs;
        eprintln!(
            "GS: transfers skipped (memory already as they leave it) {} ({} bytes)",
            g.xfers_skipped, g.xfers_skipped_bytes
        );
        census_print(&s.gpu.lock().unwrap(), t.n as u64);
        return;
    }
    // --play [--seed DIR] (lane pplayer): the player SEAL on a live pad
    let play = args.iter().any(|a| a == "--play").then(|| {
        pos("--seed")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            // (lane pplayer7) `--mission` with no `--seed`: no record (an empty path)
            .unwrap_or_else(|| if play_mission.is_some() { PathBuf::new() } else { play::default_seed() })
    });
    // (lane pplayer8) `--fe --play`: the front end first, its DEPLOY starts the record-free --play with
    // DEPLOY's loadout (the seed SOCOM_SEED's, else the clock's)
    let fe_play = args.iter().any(|a| a == "--fe") && args.iter().any(|a| a == "--play") && pos("--seed").is_none();
    let play_mission = play_mission.or_else(|| fe_play.then(|| {
        std::env::var("SOCOM_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0)
        })
    }));
    let play = if fe_play { Some(PathBuf::new()) } else { play };
    window::run(iso_path, map, grey, texmgr, (front_end && play.is_none()) || fe_play, play, play_mission);
}

/// (lane loop2) What a replay's start carries over (`Scene::replay_state`).
#[derive(Clone)]
struct Replay {
    rand: u64,
    valves: Vec<ui::exec::Valve>,
}

/// (lane ai31) CExitState::Init's numbers: hudobjectives.rdr's HUD_OBJECTIVES (CMission's LoadObjectiveCams) (each NAMEd one: VALVE, DISPLAY_VALVE,
/// ISSECONDARY, ISBONUS) counted on the mission's valves (func_001F38F0: a valve not made reads 0, as Set's Create
/// makes it), then func_001F21B0 on the live counters (`Combat::stats`), the mission's clock (m_timer), a single-player
/// game (m_18: 3 at the exit offline -- record ai31-die-1's `[st] X`: so the career is not taken up and the overall
/// rating not raised to 60) and the scoring_alarm valve; the career a new game's (zero: the front end's own is not carried).
/// Success: `mission_complete` set.
fn exit_numbers(
    files: &mut gamez::files::Files,
    db: &str,
    cb: &combat::Combat,
    mz: &client::mzanim::Mission,
    m18: u8,
) -> Result<(sim::sealstats::ExitOut, sim::sealstats::Career, bool), String> {
    use gamez::rdr;
    let db = db.to_ascii_lowercase();
    let dir = if db.starts_with("mp") { "run/mp" } else { "run/sp" };
    let z = files
        .open(&format!("{dir}/{db}/readerm.zar"))
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .ok_or_else(|| format!("the mission's readerm.zar ({dir}/{db})"))?;
    // (ZAnimLoad's neighbour in CMission's open: zrdr_read("hudobjectives.rdr") -> LoadObjectiveCams)
    let mission = z.root.find(b"hudobjectives.rdr").and_then(|k| z.fetch(k)).and_then(rdr::create).ok_or("hudobjectives.rdr")?;
    let valve = |n: Option<&[u8]>| n.map(|n| mz.z.valve_by_name(n).map_or(0, |v| mz.z.valves[v].value));
    let mut objs = vec![];
    if let Some(list) = rdr::findtag(&mission, b"HUD_OBJECTIVES").and_then(|f| f.value()) {
        for it in list.items() {
            if rdr::find_string(it, b"NAME").flatten().is_none() {
                continue;
            }
            let s = |t: &[u8]| rdr::find_string(it, t).flatten();
            objs.push(sim::sealstats::Objective {
                complete: valve(s(b"VALVE")).is_some_and(|v| v != 0),
                display_on: valve(s(b"DISPLAY_VALVE")).is_none_or(|v| v != 0),
                secondary: rdr::findtag(it, b"ISSECONDARY").is_some(),
                bonus: rdr::findtag(it, b"ISBONUS").is_some(),
            });
        }
    }
    let clock = mz.free.as_ref().map(|f| f.follow.clock).ok_or("the mission's clock (the free walk)")?;
    let alarm = mz.z.valve_by_name(b"scoring_alarm").map(|v| mz.z.valves[v].value);
    let mut career = sim::sealstats::Career::default();
    let out = sim::sealstats::exit_stats(
        &sim::sealstats::ExitIn { stats: &cb.stats, counts: sim::sealstats::count_objectives(&objs), timer: clock, m18, alarm },
        &mut career,
    );
    let success = mz.z.valve_by_name(b"mission_complete").is_some_and(|v| mz.z.valves[v].value != 0);
    eprintln!("[combat] the exit screen's numbers: {} objectives, {:?}; the career {:?}", objs.len(), out.vars, career.words());
    Ok((out, career, success))
}

/// (lane pplayer2) The kit's weapons: zweapon.rdr's list, the max range by WorldScaled (OVL1 0x3DFE10).
fn kit_weapons(ovl: &overlay::Overlays, wl: &ui::equip::Weapons) -> Vec<sim::kit::KitWeapon> {
    let scale = ovl.ftscore.at(0x3DFE10, 4).map_or(1.0, |b| f32::from_le_bytes(b.try_into().unwrap()));
            wl
            .list
            .iter()
            .map(|w| sim::kit::KitWeapon {
                id: w.id,
                id_type: ui::equip::id_type(w.id),
                reload_time: w.reload_time,
                reload_delay: w.reload_delay,
                reload_delay_after_shot: w.reload_delay_after_shot,
                fire_wait: w.fire_wait,
                reload_after_shot: w.reload_after_shot,
                projectiles: w.default_ammo.as_ref().and_then(|n| wl.ammo.iter().position(|(a, _)| a == n)).map_or(1, |i| wl.ammo_projectiles[i]),
                max_fire_mode: w.max_fire_mode,
                has_fire_modes: w.has_fire_modes,
                known: true,
                recoil_pct: w.recoil_pct,
                max_range: w.max_range * scale,
                ai_range: w.ai_range,
                sound_radius: w.sound_radius * scale,
                zoom_modes: sim::kit::KitWeapon::zoom_from(&w.zoom_modes).map(|z| z.0).unwrap_or_default(),
                num_zoom: sim::kit::KitWeapon::zoom_from(&w.zoom_modes).map(|z| z.1).unwrap_or(0),
            })
            .collect()
}

/// (lane aibody17) `PLAY_STATE_DUMP=path` (`PLAY_STATE_FULL=1`: every controller's words written out, not hashed).
struct StateDump {
    out: Option<std::io::BufWriter<std::fs::File>>,
    full: bool,
}

impl StateDump {
    fn open() -> StateDump {
        let out = std::env::var_os("PLAY_STATE_DUMP").map(|p| std::io::BufWriter::new(std::fs::File::create(&p).unwrap_or_else(|e| panic!("PLAY_STATE_DUMP: {e}"))));
        StateDump { out, full: std::env::var_os("PLAY_STATE_FULL").is_some() }
    }
}

/// (lane pplayer7) The record-free `--play`'s loadout: M51's as a new game's DEPLOY leaves it (the rifle 62,
/// the pistol 16, 152, 254, 123: s20-weapon-4's kit line) -- the front end's choice, a STAND-IN here.
const PLAY_LOADOUT: [u8; 5] = [62, 16, 152, 254, 123];

mod window {
    use super::*;
    use winit::application::ApplicationHandler;
    use winit::event::{ElementState, MouseButton, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::keyboard::{KeyCode, PhysicalKey};
    use winit::window::{Window, WindowId};

    /// The displayed rectangle of a colour buffer as the GPU back end holds it (Rgba32Float,
    /// colour 0-255): each window pixel takes the GS pixel under it (nearest), rounded as a
    /// write-back rounds it (floor(+1e-3), clamped) -- the picture `sync` + read-out would give.
    const BLIT: &str = r#"
@group(0) @binding(0) var img: texture_2d<f32>;
struct R { r: vec4<u32>, fade: vec4<u32> };
@group(0) @binding(1) var<uniform> u: R;
struct V { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: V;
    o.p = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> {
    let rect = u.r;
    let p = vec2<u32>(min(v.uv * vec2<f32>(rect.zw), vec2<f32>(rect.zw) - 1.0)) + rect.xy;
    let c = textureLoad(img, vec2<i32>(p), 0);
    let px = clamp(floor(c.rgb + 0.001), vec3<f32>(0.0), vec3<f32>(255.0));
    // the CRTC's merge (zVid_Swap with zvid_fade's alpha under 255: PMODE ALP << 8 | 0xE1 -- circuit 1 blended with
    // BGCOLOR by ALP); 255: the picture alone
    let a = f32(u.fade.x) / 255.0;
    let bg = vec3<f32>(f32(u.fade.y), f32(u.fade.z), f32(u.fade.w));
    return vec4<f32>(floor(px * a + bg * (1.0 - a)) / 255.0, 1.0);
}
"#;

    struct Gfx {
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
        pipe: wgpu::RenderPipeline,
        layout: wgpu::BindGroupLayout,
        rect: wgpu::Buffer,
        /// the read-out's texture, when memory (not the GPU) holds the displayed picture
        fallback: Option<(u32, u32, wgpu::Texture)>,
    }

    struct App {
        iso: PathBuf,
        map: String,
        grey: bool,
        texmgr: bool,
        /// What the present needs, shared with the GS thread that presents.
        gfx: Option<Arc<Mutex<Gfx>>>,
        window: Option<Arc<Window>>,
        scene: Option<Scene>,
        cam: Fly,
        held: std::collections::HashSet<KeyCode>,
        drag: bool,
        last_mouse: Option<(f64, f64)>,
        last: std::time::Instant,
        times: Times,
        since: std::time::Instant,
        frames: u32,
        /// The front end, while it runs (DEPLOY ends it).
        fe: Option<fe::FrontEnd>,
        gamepad: pad::Gamepad,
        /// `--play`'s seed record, and the run once the map is loaded.
        play_seed: Option<PathBuf>,
        /// `--mission DB --play`'s seed: the player at the mission's computed start.
        play_mission: Option<u32>,
        play: Option<play::Play>,
        /// The window's title as last set (the play's line changes it: lane pplayer5).
        last_title: String,
        /// (lane ai31) The menus' valves at DEPLOY (theGame's valves outlive the front end: the exit screen reads
        /// CurrentMission ...), and DEPLOY's map and loadout (ReplayMission's)
        fe_valves: Vec<ui::exec::Valve>,
        deployed: Option<(String, Vec<ui::fe::Loadout>)>,
    }

    impl App {
        fn title(&self) -> String {
            if let Some(f) = &self.fe {
                return format!("SOCOM II -- the front end: {}", f.screen_name());
            }
            let s = self.scene.as_ref().unwrap();
            format!(
                "SOCOM II {} -- {}{}",
                map_name(&s.maps[s.map]),
                if self.grey {
                    "untextured (TME off)"
                } else if self.texmgr {
                    "textured (texmgr)"
                } else {
                    "no texture manager: GS memory as it stands"
                },
                self.play.as_ref().map_or(String::new(), |p| p.status()) + &s.combat.as_ref().map_or(String::new(), |c| c.status())
            )
        }

        fn switch(&mut self, d: i32) {
            let s = self.scene.as_mut().unwrap();
            let n = s.maps.len() as i32;
            let i = ((s.map as i32 + d) % n + n) % n;
            let name = map_name(&s.maps[i as usize]);
            match s.load(&name) {
                Ok(c) => {
                    self.cam = c;
                    eprintln!("{name}");
                }
                Err(e) => eprintln!("{name}: {e}"),
            }
            let t = self.title();
            self.window.as_ref().unwrap().set_title(&t);
        }

        fn step(&mut self, dt: f32) {
            let fast = if self.held.contains(&KeyCode::ShiftLeft) || self.held.contains(&KeyCode::ShiftRight) {
                4.0
            } else {
                1.0
            };
            let v = 60.0 * fast * dt;
            let f = self.cam.forward();
            let h = (f[0] * f[0] + f[2] * f[2]).sqrt().max(1e-6);
            let right = [f[2] / h, 0.0, -f[0] / h];
            let mut m = |k: KeyCode, d: [f32; 3], s: f32| {
                if self.held.contains(&k) {
                    for i in 0..3 {
                        self.cam.eye[i] += d[i] * s * v;
                    }
                }
            };
            m(KeyCode::KeyW, f, 1.0);
            m(KeyCode::KeyS, f, -1.0);
            m(KeyCode::KeyD, right, -1.0);
            m(KeyCode::KeyA, right, 1.0);
            m(KeyCode::Space, [0.0, 1.0, 0.0], 1.0);
            m(KeyCode::KeyC, [0.0, 1.0, 0.0], -1.0);
            let turn = 90.0 * dt;
            if self.held.contains(&KeyCode::ArrowLeft) {
                self.cam.yaw += turn;
            }
            if self.held.contains(&KeyCode::ArrowRight) {
                self.cam.yaw -= turn;
            }
            if self.held.contains(&KeyCode::ArrowUp) {
                self.cam.pitch = (self.cam.pitch + turn).min(89.0);
            }
            if self.held.contains(&KeyCode::ArrowDown) {
                self.cam.pitch = (self.cam.pitch - turn).max(-89.0);
            }
        }

        /// The pad the menus read: the keys held and the gamepad's buttons.
        fn pad_down(&self) -> [bool; 16] {
            use ui::fe::pad;
            let mut d = self.gamepad.down();
            let k = |c: KeyCode| self.held.contains(&c);
            d[pad::UP] |= k(KeyCode::ArrowUp);
            d[pad::DOWN] |= k(KeyCode::ArrowDown);
            d[pad::LEFT] |= k(KeyCode::ArrowLeft);
            d[pad::RIGHT] |= k(KeyCode::ArrowRight);
            d[pad::CROSS] |= k(KeyCode::Enter) || k(KeyCode::KeyX) || k(KeyCode::NumpadEnter);
            d[pad::TRIANGLE] |= k(KeyCode::Backspace) || k(KeyCode::KeyT);
            d[pad::CIRCLE] |= k(KeyCode::KeyC);
            d[pad::SQUARE] |= k(KeyCode::KeyS);
            d[pad::START] |= k(KeyCode::F1);
            d
        }

        /// A front-end frame: the menu ticked on the pad, drawn, shown; DEPLOY loads its map.
        fn redraw_fe(&mut self, dt: f32) {
            let down = self.pad_down();
            let f = self.fe.as_mut().unwrap();
            let screens = f.fe.screens.len();
            let out = f.step(dt.min(0.05), down).clone();
            let changed = f.fe.screens.len() != screens;
            if let Some((r, _)) = f.picture() {
                let scene = self.scene.as_ref().unwrap();
                present(&mut self.gfx.as_ref().unwrap().lock().unwrap(), &mut scene.gpu.lock().unwrap(), &f.pipe.gs.mem, r, NO_FADE);
            }
            match out {
                ui::fe::Outcome::Continue => {}
                ui::fe::Outcome::Deploy { mission, loadout } => {
                    let map = mission.map(|m| String::from_utf8_lossy(&m).into_owned()).unwrap_or_else(|| self.map.clone());
                    eprintln!("[fe] DEPLOY: {map}");
                    self.fe_valves = self.fe.as_ref().unwrap().fe.z.valves.clone();
                    self.deployed = Some((map.clone(), loadout.clone()));
                    self.fe = None;
                    let s = self.scene.as_mut().unwrap();
                    // as the headless DEPLOY: LoadThreadEntry's doSetupBuffers reads no dyntex.rdr
                    s.from_menus = true;
                    match s.load(&map) {
                        Ok(c) => self.cam = c,
                        Err(e) => eprintln!("{map}: {e}"),
                    }
                    // (lane pplayer8) `--fe --play`: the record-free play with DEPLOY's loadout
                    if let Some(seed) = self.play_seed.clone() {
                        s.deploy_loadout = loadout;
                        match s.start_play(&seed, self.play_mission) {
                            Ok(p) => self.play = Some(p),
                            Err(e) => eprintln!("[play] not started: {e}"),
                        }
                    }
                    // (a map picked later is loaded as a mission's own)
                    s.from_menus = false;
                    let t = self.title();
                    self.window.as_ref().unwrap().set_title(&t);
                }
                // (lane ai31) the exit screen's ways out: the menus again on CloseAndSwitch's screen (the valves carried),
                // or ReplayMission's mission again with DEPLOY's loadout
                ui::fe::Outcome::CloseAndSwitch(screen) => {
                    let valves = self.fe.as_ref().unwrap().fe.z.valves.clone();
                    let start = String::from_utf8_lossy(&screen).into_owned();
                    eprintln!("[fe] CloseAndSwitch: the menus on {start}");
                    match fe::FrontEnd::new_with(&self.iso, false, &start, &mut |f| fe::carry_valves(f, &valves)) {
                        Ok(mut f) => {
                            on_gpu(&mut f, &self.scene.as_ref().unwrap().gpu);
                            self.fe = Some(f);
                        }
                        Err(e) => {
                            eprintln!("[fe] the menus: {e}");
                            self.fe = None;
                        }
                    }
                }
                ui::fe::Outcome::Replay if self.deployed.is_some() && self.play_seed.is_some() => {
                    self.fe_valves = self.fe.as_ref().unwrap().fe.z.valves.clone();
                    self.fe = None;
                    eprintln!("[fe] ReplayMission: theGame.Pop(1) -- CCoreState::OnPop(1)");
                    self.replay();
                }
                o => {
                    eprintln!("[fe] the front end ended: {o:?}");
                    self.fe = None;
                    let s = self.scene.as_mut().unwrap();
                    let map = self.map.clone();
                    if let Ok(c) = s.load(&map) {
                        self.cam = c;
                    }
                }
            }
            if changed && self.fe.is_some() {
                let t = self.title();
                self.window.as_ref().unwrap().set_title(&t);
            }
            self.window.as_ref().unwrap().request_redraw();
        }

        /// (lane loop2) The mission played again (CCoreState::OnPop(1): ReOpen_Load, OnMissionStart, the camera on the
        /// player, the HUD again): DEPLOY's map and loadout, the stream and the valves where the mission left them
        /// (`Scene::replay_state`). The world is loaded again from the disc where the game keeps it (its load is
        /// the same each time: said, not held to a record).
        fn replay(&mut self) {
            let (map, loadout) = self.deployed.clone().unwrap();
            let old = self.scene.as_mut().unwrap();
            old.pipe.settle();
            match old.renewed(&self.iso, old.replay_state()) {
                Ok(n) => self.scene = Some(n),
                Err(e) => {
                    eprintln!("[play] the mission again: {e}");
                    return;
                }
            }
            let s = self.scene.as_mut().unwrap();
            eprintln!("[play] the mission again: {map}, the stream at {:?}", s.replay.as_ref().map(|r| r.rand));
            s.from_menus = true;
            match s.load(&map) {
                Ok(c) => self.cam = c,
                Err(e) => eprintln!("{map}: {e}"),
            }
            s.deploy_loadout = loadout;
            match s.start_play(self.play_seed.as_ref().unwrap(), self.play_mission) {
                Ok(p) => self.play = Some(p),
                Err(e) => eprintln!("[play] not started: {e}"),
            }
            s.from_menus = false;
            s.replay = None;
            let t = self.title();
            self.window.as_ref().unwrap().set_title(&t);
        }

        fn redraw(&mut self) {
            let now = std::time::Instant::now();
            let dt = (now - self.last).as_secs_f32().min(0.25);
            self.last = now;
            if self.fe.is_some() {
                return self.redraw_fe(dt);
            }
            let scene = self.scene.as_mut().unwrap();
            if let Some(mut p) = self.play.take() {
                let held = &self.held;
                let pad = play::Pad::from_keys(&|k| held.contains(&k), &self.gamepad);
                let m = scene.play_frame(&mut p, &pad, dt);
                // (lane ai31) EndMission: CExitState -- the stats screen on the mission's numbers
                if let Some((stats, career, success)) = p.exit.take() {
                    eprintln!("[play] EndMission: the exit screen");
                    match fe::FrontEnd::exit(&self.iso, &self.fe_valves, &stats, &career, success) {
                        Ok(mut f) => {
                            // (the mission's frames in flight on the GS thread first: their present would follow)
                            scene.pipe.settle();
                            on_gpu(&mut f, &scene.gpu);
                            self.fe = Some(f);
                            self.window.as_ref().unwrap().request_redraw();
                            return;
                        }
                        Err(e) => eprintln!("[play] the exit screen: {e}"),
                    }
                }
                // (lane loop2) the pause menu's restart: CExitState::Init's Pop(1) on the valve 2 -- no exit screen
                if p.exit_popped && self.deployed.is_some() && self.play_seed.is_some() {
                    scene.pipe.settle();
                    self.replay();
                    self.window.as_ref().unwrap().request_redraw();
                    return;
                }
                self.play = Some(p);
                scene.frame_only_m(&m, &mut self.times);
                let t = self.title();
                if t != self.last_title {
                    self.window.as_ref().unwrap().set_title(&t);
                    self.last_title = t;
                }
            } else {
                self.step(dt);
                let cam = self.cam;
                self.scene.as_mut().unwrap().frame_only(&cam, &mut self.times);
            }
            let scene = self.scene.as_mut().unwrap();
            if let (Some(c), Some(w)) = (scene.chars.as_mut(), scene.world.as_mut())
                && c.playing
            {
                c.scrub(30.0 * dt, w, &mut scene.pipe);
            }
            let window = self.window.clone().unwrap();
            if let Some(r) = scene.pipe.display() {
                // shown from the GS thread once it has drawn the frame (this thread goes on to
                // the next frame's packets meanwhile)
                let (gfx, gpu) = (self.gfx.clone().unwrap(), scene.gpu.clone());
                // (lane loop2) CCoreState::Tick's CVideo::Fade(m_c8 * m_c4, 0, 0, 0) while the mission is not running
                // (the abort's second): zvid_fade's alpha (unsigned)(255 t)
                let fade = self.play.as_ref().filter(|p| p.mission_state != 1).map_or(NO_FADE, |p| [0, 0, 0, (255.0 * p.core_fade.max(0.0)) as u32]);
                scene.pipe.after_gs(Box::new(move |gs| {
                    let t0 = std::time::Instant::now();
                    present(&mut gfx.lock().unwrap(), &mut gpu.lock().unwrap(), &gs.mem, r, fade);
                    PRESENT_NS.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }));
            }
            self.times.n += 1;
            self.frames += 1;
            let el = self.since.elapsed().as_secs_f64();
            if el > 5.0 {
                print_times(&self.times, el);
                self.times = Times::default();
                self.since = std::time::Instant::now();
            }
            window.request_redraw();
        }
    }

    /// The front end's GS drawn on the GPU back end, as the map's is (the present shows the GPU's buffer; memory's
    /// read-out where it holds none). (lane loop2) EVERY front end the window makes -- the first, the exit screen's
    /// and the menus CloseAndSwitch opens: the later two drew into their own memory (the soft rasteriser) while the
    /// present took the GPU's buffer at the same FBP -- the mission's last frame, shown on after EndMission.
    fn on_gpu(f: &mut fe::FrontEnd, gpu: &Arc<Mutex<render::GpuGs>>) {
        let g = gpu.clone();
        f.pipe.gs.rasterize = false;
        f.pipe.gs.kick_hook = Some(Box::new(move |_n, kind, ctx, v, mem, clut| {
            g.lock().unwrap().kick(mem, clut, kind, ctx, v);
        }));
    }

    /// The displayed buffer `r` into the window: the GPU's buffer when it holds the picture, else
    /// memory's read-out (the same values).
    /// `fade`: zvid_fade (CVideo::Fade's r, g, b and 255 t), [0, 0, 0, 255] for none.
    fn present(gfx: &mut Gfx, gpu: &mut render::GpuGs, mem: &gs::mem::LocalMem, r: gs::display::DisplayRect, fade: [u32; 4]) {
        let direct = gpu.drawn_color(r.fbp, r.fbw, r.psm).map(|(t, _)| t.create_view(&Default::default()));
        let view = match direct {
            Some(v) => {
                gpu.queue.write_buffer(&gfx.rect, 0, bytemuck_u32(&[r.dbx, r.dby, r.w, r.h, fade[3], fade[0], fade[1], fade[2]]));
                v
            }
            None => {
                let rgb = gs::display::read_rgb(mem, &r);
                let f: Vec<f32> = rgb.chunks(3).flat_map(|c| [c[0] as f32, c[1] as f32, c[2] as f32, 1.0]).collect();
                if gfx.fallback.as_ref().is_none_or(|t| (t.0, t.1) != (r.w, r.h)) {
                    let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("display"),
                        size: wgpu::Extent3d {
                            width: r.w,
                            height: r.h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba32Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    gfx.fallback = Some((r.w, r.h, tex));
                }
                let tex = &gfx.fallback.as_ref().unwrap().2;
                gpu.queue.write_texture(
                    tex.as_image_copy(),
                    bytemuck_f32(&f),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(r.w * 16),
                        rows_per_image: Some(r.h),
                    },
                    wgpu::Extent3d {
                        width: r.w,
                        height: r.h,
                        depth_or_array_layers: 1,
                    },
                );
                gpu.queue.write_buffer(&gfx.rect, 0, bytemuck_u32(&[0, 0, r.w, r.h, fade[3], fade[0], fade[1], fade[2]]));
                tex.create_view(&Default::default())
            }
        };
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &gfx.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: gfx.rect.as_entire_binding(),
                },
            ],
        });
        let frame = match gfx.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                gfx.surface.configure(&gpu.device, &gfx.config);
                return;
            }
        };
        let out = frame.texture.create_view(&Default::default());
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &out,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&gfx.pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([enc.finish()]);
        if GRAB.swap(false, Ordering::Relaxed) && gfx.config.usage.contains(wgpu::TextureUsages::COPY_SRC) {
            let (w, h) = (gfx.config.width, gfx.config.height);
            let px = gpu.readback(&frame.texture, wgpu::TextureAspect::All, w, 4, 0, h);
            let bgra = matches!(gfx.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
            let rgba: Vec<u8> = px.chunks(4).flat_map(|c| if bgra { [c[2], c[1], c[0], 255] } else { [c[0], c[1], c[2], 255] }).collect();
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
            let p = shots_dir().join(format!("window_{}_{:03}.png", t.as_secs(), t.subsec_millis()));
            match save_png(&p, w, h, &rgba) {
                Ok(()) => eprintln!("[window] wrote {} (the surface as presented)", p.display()),
                Err(e) => eprintln!("[window] {e}"),
            }
        }
        gpu.queue.present(frame);
    }

    fn bytemuck_u32(v: &[u32]) -> &[u8] {
        // SAFETY: u32 has no padding and any byte pattern is a valid u8
        unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 4) }
    }
    fn bytemuck_f32(v: &[f32]) -> &[u8] {
        // SAFETY: as above
        unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 4) }
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            if self.gfx.is_some() {
                return;
            }
            eprintln!("[viewer] resumed: opening a window");
            let window = Arc::new(
                el.create_window(
                    Window::default_attributes()
                        .with_title("SOCOM II")
                        .with_inner_size(winit::dpi::LogicalSize::new(1280, 896)),
                )
                .expect("a window"),
            );
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(
                el.owned_display_handle(),
            )));
            let surface = instance.create_surface(window.clone()).expect("a surface");
            let gpu = render::GpuGs::with_instance(&instance, Some(&surface)).unwrap_or_else(|e| panic!("no GPU: {e}"));
            let size = window.inner_size();
            let caps = surface.get_capabilities(&gpu.adapter);
            let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | (caps.usages & wgpu::TextureUsages::COPY_SRC),
                format,
                width: size.width.max(1),
                height: size.height.max(1),
                present_mode: wgpu::PresentMode::AutoNoVsync,
                desired_maximum_frame_latency: 2,
                alpha_mode: caps.alpha_modes[0],
                view_formats: vec![],
                color_space: Default::default(),
            };
            surface.configure(&gpu.device, &config);
            let module = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("blit"),
                source: wgpu::ShaderSource::Wgsl(BLIT.into()),
            });
            let layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
            let pl = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipe = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("blit"),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            });
            let rect = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rect"),
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut scene = Scene::new(&self.iso, gpu, self.grey, self.texmgr).unwrap_or_else(|e| panic!("{e}"));
            if self.fe.is_none() {
                self.cam = scene.load(&self.map).unwrap_or_else(|e| panic!("{e}"));
            }
            if let Some(seed) = self.play_seed.as_ref().filter(|_| self.fe.is_none()) {
                match scene.start_play(seed, self.play_mission) {
                    Ok(p) => self.play = Some(p),
                    Err(e) => eprintln!("[play] not started: {e}"),
                }
            }
            if let Some(f) = self.fe.as_mut() {
                on_gpu(f, &scene.gpu);
            }
            eprintln!("{} on {}", self.map, scene.gpu.lock().unwrap().adapter_name);
            self.scene = Some(scene);
            self.window = Some(window.clone());
            self.gfx = Some(Arc::new(Mutex::new(Gfx {
                surface,
                config,
                pipe,
                layout,
                rect,
                fallback: None,
            })));
            let t = self.title();
            window.set_title(&t);
            window.request_redraw();
        }

        fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
            match ev {
                WindowEvent::CloseRequested => el.exit(),
                WindowEvent::Resized(sz) => {
                    if let (Some(g), Some(s)) = (self.gfx.as_ref(), self.scene.as_ref()) {
                        let mut g = g.lock().unwrap();
                        g.config.width = sz.width.max(1);
                        g.config.height = sz.height.max(1);
                        g.surface.configure(&s.gpu.lock().unwrap().device, &g.config);
                    }
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    let PhysicalKey::Code(k) = event.physical_key else { return };
                    if event.state == ElementState::Pressed {
                        if !event.repeat {
                            match k {
                                KeyCode::Escape => el.exit(),
                                KeyCode::F11 => GRAB.store(true, Ordering::Relaxed),
                                _ if self.fe.is_some() => {}
                                KeyCode::BracketLeft => self.switch(-1),
                                KeyCode::BracketRight => self.switch(1),
                                KeyCode::KeyP => println!("{}", cam_json(&self.cam, self.scene.as_ref().unwrap().regions)),
                                KeyCode::KeyN | KeyCode::KeyT | KeyCode::KeyM | KeyCode::KeyK | KeyCode::Comma | KeyCode::Period => {
                                    let back = self.held.contains(&KeyCode::ShiftLeft) || self.held.contains(&KeyCode::ShiftRight);
                                    let d = if back { -1 } else { 1 };
                                    let s = self.scene.as_mut().unwrap();
                                    if let (Some(c), Some(w)) = (s.chars.as_mut(), s.world.as_mut()) {
                                        match k {
                                            KeyCode::KeyN => c.spawn(&mut s.engine.assets, w, &mut s.pipe, &self.cam),
                                            KeyCode::KeyT => c.cycle_type(d),
                                            KeyCode::KeyM => c.cycle_anim(d, w, &mut s.pipe),
                                            KeyCode::KeyK => c.playing = !c.playing,
                                            KeyCode::Comma => c.scrub(-1.0, w, &mut s.pipe),
                                            _ => c.scrub(1.0, w, &mut s.pipe),
                                        }
                                    }
                                }
                                KeyCode::F12 => {
                                    let s = self.scene.as_mut().unwrap();
                                    s.pipe.settle();
                                    s.gpu.lock().unwrap().sync(&mut s.pipe.gs.mem);
                                    if let Some(r) = s.pipe.display() {
                                        let rgba: Vec<u8> = gs::display::read_rgb(&s.pipe.gs.mem, &r)
                                            .chunks(3)
                                            .flat_map(|c| [c[0], c[1], c[2], 255])
                                            .collect();
                                        let (w, h, rgba) = (&r.w, &r.h, &rgba);
                                        let p = shots_dir().join(format!(
                                            "{}_{}.png",
                                            map_name(&s.maps[s.map]),
                                            std::time::SystemTime::now()
                                                .duration_since(std::time::UNIX_EPOCH)
                                                .unwrap()
                                                .as_secs()
                                        ));
                                        match save_png(&p, *w, *h, rgba) {
                                            Ok(()) => eprintln!("wrote {} ({})", p.display(), cam_json(&self.cam, s.regions)),
                                            Err(e) => eprintln!("{e}"),
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                        self.held.insert(k);
                    } else {
                        self.held.remove(&k);
                    }
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => {
                    self.drag = state == ElementState::Pressed;
                    self.last_mouse = None;
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if self.drag {
                        if let Some((x, y)) = self.last_mouse {
                            self.cam.yaw -= (position.x - x) as f32 * 0.2;
                            self.cam.pitch = (self.cam.pitch - (position.y - y) as f32 * 0.2).clamp(-89.0, 89.0);
                        }
                        self.last_mouse = Some((position.x, position.y));
                    }
                }
                WindowEvent::RedrawRequested => self.redraw(),
                _ => {}
            }
        }
    }

    pub fn run(iso: PathBuf, map: String, grey: bool, texmgr: bool, front_end: bool, play_seed: Option<PathBuf>, play_mission: Option<u32>) {
        let fe = front_end.then(|| fe::FrontEnd::new(&iso).unwrap_or_else(|e| panic!("the front end: {e}")));
        eprintln!("[viewer] connecting to the display");
        let el = EventLoop::new().expect("an event loop");
        el.set_control_flow(ControlFlow::Poll);
        let mut app = App {
            iso,
            map,
            grey,
            texmgr,
            gfx: None,
            window: None,
            scene: None,
            cam: Fly {
                eye: [0.0; 3],
                yaw: 0.0,
                pitch: 0.0,
            },
            held: Default::default(),
            drag: false,
            last_mouse: None,
            last: std::time::Instant::now(),
            times: Times::default(),
            since: std::time::Instant::now(),
            frames: 0,
            fe,
            gamepad: pad::Gamepad::open(),
            play_seed,
            play_mission,
            play: None,
            last_title: String::new(),
            fe_valves: vec![],
            deployed: None,
        };
        el.run_app(&mut app).expect("the event loop");
    }
}

/// (lane pplayer20, moved by lane vu1native) The video thread's brightness sample: the render buffer's pixels at
/// `pts` (PSMCT32, width 640: coordinates wrapped at 11 bits as the GS's), 0.4901 R + 0.4657 G + 0.0441 B over
/// 256 a pixel.
fn post_sample(mem: &gs::mem::LocalMem, bp: u32, pts: &[(i32, i32)]) -> f32 {
    let px: Vec<u32> = pts
        .iter()
        .map(|&(x, y)| mem.read_pixel(0, bp, 10, x & 0x7FF, y & 0x7FF))
        .collect();
    post_sample_of(&px)
}

/// [`post_sample`] of the pixels read (CT32, as `read_pixel` answers them).
/// (lane peek) A frame's brightness sample as the GS thread hands it over: computed, or its GPU pixels still being
/// read back (`render::Peek`, finished where the sample is first needed).
enum PostSample {
    Ready(f32),
    Pending(render::Peek),
}

impl PostSample {
    fn value(self) -> f32 {
        match self {
            PostSample::Ready(v) => v,
            PostSample::Pending(p) => post_sample_of(&p.finish()),
        }
    }
}

fn post_sample_of(px: &[u32]) -> f32 {
    let (mut sum, mut weight) = ([0u32; 3], 0.0f32);
    for &c in px {
        weight += 256.0;
        sum[0] += c & 0xFF;
        sum[1] += (c >> 8) & 0xFF;
        sum[2] += (c >> 16) & 0xFF;
    }
    (0.4901f32 * sum[0] as f32 + 0.4657f32 * sum[1] as f32 + 0.0441f32 * sum[2] as f32) / weight
}

/// (lane aifirst) Where LoadVehicles' draws begin in a record's draws before the mission (`pre`: (caller, value) after
/// the last seed): the first offset at which every draw the computed start makes lands on one call site per role --
/// RandomIndex's draws on one, each k-th draw of an AI's making on one, each of the player's on one -- and its values
/// are the stream's from `lcg` (`None`: no offset fits).
/// (lane n40) A LAN round's remote SEAL's CBlink first wait: its making's draw is in the record's pre-mission draws (a
/// LAN round's stream before the mission is the record's, lane n37) -- the next draw by the caller of the player's own
/// CBlink draw (the one whose wait is the player's made blink): the remote is made after the player (ckl1's joiner: the
/// player's at 11377, the remote's later in the load).
fn remote_blink_wait(pre: Option<&[(u32, i32)]>, made: &std::collections::HashMap<String, f32>, mz: Option<&client::mzanim::Mission>) -> Option<f32> {
    let f = |v: i32| 2.0f32 + 6.0f32 * (4.656_613e-10f32 * v as f32);
    let name = mz?.free.as_ref()?.seals.iter().find(|s| s.player)?.name.clone();
    let own = *made.get(String::from_utf8_lossy(&name).as_ref())?;
    let pre = pre?;
    let i = pre.iter().position(|&(_, v)| f(v) == own)?;
    let c = pre[i].0;
    pre[i + 1..].iter().find(|x| x.0 == c).map(|x| f(x.1))
}

fn mstart_offset(entries: &[sim::mstart::Entry], maps: &sim::aimap::AiMaps, lcg: sim::ai::Lcg, pre: &[(u32, i32)]) -> Option<usize> {
    struct Roles {
        g: sim::ai::Lcg,
        next_randomize: bool,
        roles: Vec<u32>,
    }
    impl sim::mstart::Rand for Roles {
        fn rand(&mut self) -> i32 {
            self.roles.push(if std::mem::take(&mut self.next_randomize) { u32::MAX } else { 0 });
            self.g.rand()
        }
        fn randomize(&mut self) {
            self.next_randomize = true;
        }
    }
    let mut r = Roles { g: sim::ai::Lcg(0), next_randomize: false, roles: vec![] };
    let out = sim::mstart::load_vehicles(entries, maps, 0, &mut r, &|_| true);
    // the making's draws by entry: each placed SEAL's in order after its Randomize draws
    let mut roles = r.roles;
    let mut at = 0;
    for o in &out {
        let sim::mstart::Outcome::Placed(p) = o else {
            while at < roles.len() && roles[at] == u32::MAX {
                at += 1;
            }
            continue;
        };
        while at < roles.len() && roles[at] == u32::MAX {
            at += 1;
        }
        for k in 0..p.draws.len() {
            if let Some(x) = roles.get_mut(at + k) {
                *x = if p.player { 0x100 + k as u32 } else { 0x200 + k as u32 };
            }
        }
        at += p.draws.len();
    }
    let n = roles.len();
    let mut g = lcg;
    let stream: Vec<i32> = (0..pre.len()).map(|_| g.rand()).collect();
    'off: for off in 0..=pre.len().checked_sub(n)? {
        if pre[off..off + n].iter().zip(&stream[off..off + n]).any(|(a, b)| a.1 != *b) {
            continue;
        }
        let mut site: std::collections::HashMap<u32, u32> = Default::default();
        for (role, (caller, _)) in roles.iter().zip(&pre[off..off + n]) {
            if *site.entry(*role).or_insert(*caller) != *caller {
                continue 'off;
            }
        }
        // and the sites told apart: RandomIndex's none of the making's, a making's first two draws two sites (a run of
        // one site's draws -- the menus' 8,037 -- fits every role at once)
        let r = site.get(&u32::MAX);
        if r.is_some_and(|r| site.iter().any(|(k, c)| *k != u32::MAX && c == r)) {
            continue;
        }
        if site.get(&0x200).is_some_and(|a| Some(a) == site.get(&0x201)) || site.get(&0x100).is_some_and(|a| Some(a) == site.get(&0x101)) {
            continue;
        }
        // (lane n37) no AI role (an MP map's LAN round: the player's making alone, three draws): any three distinct sites
        // fit it (ckl1's CAppCamera StopShake pair after a CPad draw, offset 3). The round's other SEAL is made at once
        // after with the same three sites (ckl1 17066-17068 the host's, 17069-17071 the joiner's: the first's CBlink, 2 +
        // 6 x 0.6054 s, is the record's first blink at frame 223) -- the match must be followed by its repeat
        if !site.contains_key(&0x200)
            && (pre.len() < off + 2 * n || pre[off..off + n].iter().zip(&pre[off + n..off + 2 * n]).any(|(a, b)| a.0 != b.0))
        {
            continue;
        }
        return Some(off);
    }
    None
}

/// (lane n23) `--vlan`'s remote SEAL: the harness's receiving half's SealState by tick, the body PreTick eases toward it.
type VlanState = (usize, Option<Vec<u8>>, u32, Vec<i32>);

struct VlanRemote {
    rx: std::sync::mpsc::Receiver<VlanState>,
    last: Option<VlanState>,
    /// (lane n28) a state already taken numbered past the frame asked
    next: Option<VlanState>,
    /// (lane n35) the field ids the states taken carried, not yet handed out (`obj`'s caller applies them once)
    fields: Vec<i32>,
    done: bool,
    /// (lane n29) a state with the remote SEAL taken: None after it is the object freed (its client left)
    seen: bool,
    /// (lane n33) the harness's close: no state numbered below it comes any more
    closed: usize,
}

impl VlanRemote {
    /// Frame `k`'s remote SEAL object and net time: the harness's last state numbered k (`vlan_join::RemoteSink`: frame
    /// k's own update, its reads taken), known once one numbered past k arrives -- which the harness sends at frame k + 1's
    /// update before it waits for this side's tick k. None before the remote SEAL is made. (lane n28: n23-n27 took the
    /// update AFTER frame k's, its reads included: the joiner's remote a tick ahead after each read.)
    ///
    /// (lane n29) `past` false: stop at the first state numbered k (the frame's START, before its tick: the state
    /// numbered k + 1 needs this side's tick k, so waiting past k there waits on itself -- jvn4/jvn5 hung at frame 1).
    /// A later call with `past` goes on reading from there.
    fn obj(&mut self, k: usize, past: bool) -> Option<(Vec<u8>, u32)> {
        loop {
            if !past && self.last.as_ref().is_some_and(|m| m.0 == k) {
                break;
            }
            if self.closed > k && self.next.is_none() {
                break;
            }
            if let Some(n) = &self.next {
                if n.0 > k {
                    break;
                }
                self.seen |= n.1.is_some();
                let mut n = self.next.take().unwrap();
                self.fields.append(&mut n.3);
                self.last = Some(n);
                continue;
            }
            if self.done {
                break;
            }
            match self.rx.recv() {
                // (lane n33) the harness closed the states numbered below m.0 (`vlan_join::HitSrc`): not a state
                Ok(m) if m.2 == u32::MAX && m.1.is_none() => {
                    if m.0 > k {
                        self.closed = self.closed.max(m.0);
                        break;
                    }
                }
                Ok(mut m) if m.0 <= k => {
                    self.seen |= m.1.is_some();
                    self.fields.append(&mut m.3);
                    self.last = Some(m);
                }
                Ok(m) => self.next = Some(m),
                Err(_) => self.done = true,
            }
        }
        let (_, obj, now, _) = self.last.as_ref()?;
        Some((obj.clone()?, *now))
    }

    /// (lane n29) The last state taken has no remote SEAL after one had it: the object freed (NetClientLeaves).
    fn gone(&self) -> bool {
        self.seen && self.last.as_ref().is_some_and(|m| m.1.is_none())
    }
}

/// (lane n37) A network pickup's instance box: CreateNetWeaponPickup's weapon model (zweapon.rdr's ModelName for the item)
/// or CreateNetAmmoPickup's `fiftycal_box` (`None`), the model's node box as CreateInstance copies it.
/// (lane n50) ftsFixupAiMap (fts_mission.cpp, offline) on every AI map in the set's order: each reader whose script has
/// a PICKUP and whose cell has a centre -- its WEAPON (the item by its name, CZWeapon::GetWeaponId; made only when the
/// weapon is listed and its model loaded) a weapon pickup, then its AMMO (a count above 0) a `fiftycal_box` pickup;
/// CPickup::Create's ids from 1, the owner the player's id. NOT the game's height: aiMapPlaceItem sets each down on the
/// ground under the cell (a collision query, not run here); the place is the cell's centre (plus the weapon's `pos`
/// offset, unrotated) -- read only by IsWeaponNear's 50-unit test at a death. The stash's contents are not kept.
fn mission_pickups(am: &sim::aimap::AiMaps, weapons: &[(Vec<u8>, u8, Vec<u8>)], has_model: &dyn Fn(&[u8]) -> bool, owner: u32) -> sim::pickup::Pickups {
    use gamez::rdr;
    let mut pk = sim::pickup::Pickups::default();
    for m in std::iter::once(&am.first).chain(am.rest.iter()) {
        for r in &m.readers {
            let Some(pickup) = r.script.as_ref().and_then(|s| rdr::findtag(s, b"PICKUP")).and_then(|f| f.value()) else { continue };
            let Some(pos) = m.cell_center(r.loc, am.action_offset) else { continue };
            if let Some(weap) = rdr::findtag(pickup, b"WEAPON").and_then(|f| f.value()) {
                let name = weap.item(0).and_then(|v| v.string());
                let mut off = [0f32; 3];
                rdr::find_real(weap, b"pos", &mut off);
                if let Some(w) = name.and_then(|n| weapons.iter().find(|w| w.0.eq_ignore_ascii_case(n)))
                    && has_model(&w.2)
                {
                    let p = [pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]];
                    pk.create(sim::pickup::Pickup { owner, kind: sim::pickup::PU_WEAPON, id: 0, item: w.1 as i32, pos: p, quat: [0.0, 0.0, 0.0, 1.0], secondary: false, stash: vec![] });
                }
            }
            if rdr::findtag(pickup, b"AMMO").and_then(|f| f.value()).is_some_and(|a| a.count() > 0) && has_model(b"fiftycal_box") {
                pk.create(sim::pickup::Pickup { owner, kind: sim::pickup::PU_AMMO, id: 0, item: -1, pos, quat: [0.0, 0.0, 0.0, 1.0], secondary: false, stash: vec![] });
            }
        }
    }
    pk.start_made = true;
    pk
}

fn pickup_box(assets: &gamez::world::Assets, weapons: Option<&[(Vec<u8>, u8, Vec<u8>)]>, item: Option<u8>) -> Option<[f32; 6]> {
    let name: Vec<u8> = match item {
        None => b"fiftycal_box".to_vec(),
        Some(i) => weapons?.iter().find(|w| w.1 == i)?.2.clone(),
    };
    let (l, m) = assets.find_model(&name)?;
    Some(assets.libs[l].models[m].node.bbox())
}

