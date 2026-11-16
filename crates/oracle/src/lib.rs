//! The client side of socom2-native-port's oracle (`build/oracle`, its
//! `modules/oracle.cpp` header documents the ops): the game's own executable,
//! built from the decomp, answering requests with the decomp's functions over a
//! pipe. The tests hold this client's crates to it, value for value.
//!
//! Framed little-endian: a request is u32 op, u32 len, the bytes; a response u32
//! len, the bytes, an i32 status first (1 done, 0 refused, -1 malformed, -2 an
//! unknown op).
//!
//! Where things are (each SKIPs a test when missing, never fails it):
//! - the oracle: `$SOCOM_ORACLE`, else `../socom-port/build/oracle` beside this
//!   repository (`make oracle` there);
//! - the files it needs (`SOCOM_LOADER`, `SOCOM_OVERLAYS`, `SOCOM_ISO`): the
//!   environment, else the port's `build/runs/env.sh`;
//! - the disc for this side: `$SOCOM_ISO`, else `run/socom.iso`.

use gamez::rdr::{Data, Value};
use gamez::zar::Key;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn port() -> PathBuf {
    std::env::var("SOCOM_PORT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo().join("../socom-port"))
}

/// The variables the port's `build/runs/env.sh` exports, for those the
/// environment lacks.
fn port_env() -> Vec<(String, String)> {
    let f = port().join("build/runs/env.sh");
    if !f.exists() {
        return vec![];
    }
    let Ok(out) = Command::new("sh").arg("-c").arg(format!(". '{}' && env -0", f.display())).output() else {
        return vec![];
    };
    out.stdout
        .split(|&b| b == 0)
        .filter_map(|kv| {
            let kv = String::from_utf8_lossy(kv);
            let (k, v) = kv.split_once('=')?;
            (k.starts_with("SOCOM_") && std::env::var_os(k).is_none()).then(|| (k.to_string(), v.to_string()))
        })
        .collect()
}

/// `$name`, else the port's env.sh's value for it.
pub fn var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .or_else(|| port_env().into_iter().find(|(k, _)| k == name).map(|kv| kv.1))
}

/// The disc this side reads: `$SOCOM_ISO`, the port's env.sh's, or `run/socom.iso`.
pub fn disc() -> Option<iso::Iso> {
    let path = std::env::var("SOCOM_ISO")
        .ok()
        .or_else(|| port_env().into_iter().find(|(k, _)| k == "SOCOM_ISO").map(|kv| kv.1))
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join("run/socom.iso"));
    match iso::Iso::open(&path) {
        Ok(d) => Some(d),
        Err(e) => {
            eprintln!("SKIP: no disc at {} ({e})", path.display());
            None
        }
    }
}

pub struct Oracle {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
}

impl Drop for Oracle {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Oracle {
    pub fn open() -> Option<Oracle> {
        Oracle::open_env(&[])
    }

    /// The oracle with variables of its own besides the port's (`PLAT_VU1=1` runs VU1).
    pub fn open_env(extra: &[(&str, &str)]) -> Option<Oracle> {
        let path = std::env::var("SOCOM_ORACLE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| port().join("build/oracle"));
        if !path.exists() {
            eprintln!("SKIP: no oracle at {} (make oracle in socom2-native-port)", path.display());
            return None;
        }
        let mut child = Command::new(&path)
            .envs(port_env())
            .envs(extra.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // ORACLE_STDERR=1: the port's own diagnostics (gs.c's VI_GS_PEEK, traces) on ours
            .stderr(if std::env::var_os("ORACLE_STDERR").is_some() {
                Stdio::inherit()
            } else {
                Stdio::null()
            })
            .spawn()
            .ok()?;
        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        Some(Oracle { child, stdin, stdout })
    }

    /// One request: the status and a reader over the rest.
    pub fn call(&mut self, op: u32, payload: &[u8]) -> (i32, Reader) {
        let mut head = op.to_le_bytes().to_vec();
        head.extend((payload.len() as u32).to_le_bytes());
        self.stdin.write_all(&head).unwrap();
        self.stdin.write_all(payload).unwrap();
        self.stdin.flush().unwrap();
        let mut n = [0u8; 4];
        self.stdout
            .read_exact(&mut n)
            .unwrap_or_else(|e| panic!("op {op}: the oracle died ({e})"));
        let mut body = vec![0u8; u32::from_le_bytes(n) as usize];
        self.stdout.read_exact(&mut body).unwrap();
        let mut r = Reader {
            buf: body,
            at: 0,
            vu: false,
        };
        let st = r.i();
        assert!(st >= 0, "op {op}: status {st}");
        (st, r)
    }

    pub fn crc32(&mut self, text: &[u8]) -> u32 {
        self.call(1, &s(text)).1.u()
    }

    /// op 2: `CRdrFile::Create` on packed bytes.
    pub fn rdr(&mut self, packed: &[u8]) -> Option<Value> {
        let (st, mut r) = self.call(2, packed);
        (st != 0).then(|| r.val())
    }

    /// op 3: `zrdr_findtag` tag by tag.
    pub fn rdr_find(&mut self, packed: &[u8], tags: &[&[u8]]) -> Option<Value> {
        let (st, mut r) = self.call(3, &[s(packed), tags.join(&0u8)].concat());
        (st != 0).then(|| r.val())
    }

    /// op 4: a typed finder (kind 1 int, 2 real, 3 uint, 4 bool, 5 STRING, 6 PNT3D)
    /// after the path's findtags: (ok, the output's raw bytes; a STRING's as
    /// `Some(bytes)` / `None` for a null pointer, behind a u32 n).
    pub fn rdr_get(&mut self, packed: &[u8], kind: u32, count: i32, tags: &[&[u8]]) -> (bool, Vec<u8>) {
        let mut p = s(packed);
        p.extend(kind.to_le_bytes());
        p.extend(count.to_le_bytes());
        p.extend(tags.join(&0u8));
        let (_, mut r) = self.call(4, &p);
        let ok = r.i() != 0;
        (ok, r.rest().to_vec())
    }

    /// op 5: `CZAR::Open`: (m_data_start, the root key).
    pub fn zar(&mut self, path: &str, dir: i32, mode: u32) -> Option<(i32, Key)> {
        let (st, mut r) = self.call(5, &zarargs(path, dir, mode));
        (st != 0).then(|| (r.i(), r.key()))
    }

    /// op 6: `CZAR::Fetch` of the key at the path (exact names).
    pub fn zar_fetch(&mut self, path: &str, dir: i32, mode: u32, keys: &[&[u8]]) -> Option<Vec<u8>> {
        let (st, mut r) = self.call(6, &[zarargs(path, dir, mode), keys.join(&0u8)].concat());
        (st != 0).then(|| r.bytes().unwrap_or_default())
    }

    /// op 7: `CRdrFile::Load` of the key at the path.
    pub fn zar_rdr(&mut self, path: &str, dir: i32, mode: u32, keys: &[&[u8]]) -> Option<Value> {
        let (st, mut r) = self.call(7, &[zarargs(path, dir, mode), keys.join(&0u8)].concat());
        (st != 0).then(|| r.val())
    }

    /// op 8: a .zdb mounted ("" unmounts): its entries (name, offset, size).
    pub fn package(&mut self, path: &str) -> Option<Vec<(Vec<u8>, i32, i32)>> {
        let (st, mut r) = self.call(8, &s(path.as_bytes()));
        if st == 0 {
            return None;
        }
        let n = r.u();
        Some((0..n).map(|_| (r.bytes().unwrap_or_default(), r.i(), r.i())).collect())
    }

    /// op 10: `CTexture::Read` of `textures/<name>` in a .zed (opened at `dir`, mode 1):
    /// None if the key is not there, else (ok, the texture as the oracle reports it).
    pub fn texture(&mut self, path: &str, dir: i32, name: &[u8]) -> Option<(bool, OracleTexture)> {
        // the status is Read's result; a key not found sends nothing after it
        let (st, mut r) = self.call(10, &[zarargs(path, dir, 1), name.to_vec()].concat());
        if r.rest_len() == 0 {
            return None;
        }
        let ok = st != 0;
        let params: [u8; 16] = r.take(16).try_into().unwrap();
        let h: Vec<u16> = (0..4).map(|_| u16::from_le_bytes(r.take(2).try_into().unwrap())).collect();
        let mut reg = || u64::from_le_bytes(r.take(8).try_into().unwrap());
        let (tex0, mip1, mip2) = (reg(), reg(), reg());
        let pixels = r.sized();
        let select = r.sized();
        Some((
            ok,
            OracleTexture {
                params,
                format: h[0],
                pal_id: h[1],
                gs_words: h[2],
                select_qwc: h[3],
                tex0,
                mip1,
                mip2,
                pixels,
                select,
            },
        ))
    }

    /// op 11: `CTexPalette::Read` of `palettes/<name>`: None if the key is not
    /// there, else (ok, params, id, the CLUT -- `None` when not ok).
    pub fn palette(&mut self, path: &str, dir: i32, name: &[u8]) -> Option<OraclePalette> {
        // the status is Read's result; a key not found sends nothing after it
        let (st, mut r) = self.call(11, &[zarargs(path, dir, 1), name.to_vec()].concat());
        if r.rest_len() == 0 {
            return None;
        }
        let ok = st != 0;
        let params: [u8; 8] = r.take(8).try_into().unwrap();
        let id = r.u();
        Some((ok, params, id, r.sized()))
    }

    /// op 12: `CModel::Create` of `models/<name>` (no library: instances skipped).
    pub fn model(&mut self, path: &str, dir: i32, name: &[u8]) -> Option<OracleNode> {
        let (st, mut r) = self.call(12, &[zarargs(path, dir, 1), name.to_vec()].concat());
        if st == 0 {
            return None;
        }
        assert_eq!(r.u(), 0x60, "tag_NODE_PARAMS is not 0x60 bytes on the host");
        Some(r.node())
    }

    /// op 13: every model of a `_GEO.ZED` created, then hooked up out of the
    /// `_MDL.ZED` ("worldmodel" out of `worl`, "" for none): (mdl opened, worl
    /// opened, each model or `None` where Create failed).
    pub fn visuals(&mut self, geo: &str, dir: i32, mdl: &str, worl: &str) -> Option<(bool, bool, Vec<Option<OracleHooked>>)> {
        let p = [zarargs(geo, dir, 1), s(mdl.as_bytes()), s(worl.as_bytes())].concat();
        let (st, mut r) = self.call(13, &p);
        if st == 0 {
            return None;
        }
        let (okm, okw, n) = (r.i() != 0, r.i() != 0, r.u());
        let models = (0..n)
            .map(|_| {
                if r.i() == 0 {
                    return None;
                }
                let (size, mesh) = (r.i(), r.i() != 0);
                let meshrec = mesh.then(|| r.mesh());
                Some(OracleHooked {
                    size,
                    meshrec,
                    node: r.vnode(),
                })
            })
            .collect();
        Some((okm, okw, models))
    }

    /// op 14: `LoadWorld(db)` after the engine's start-up (the map's package mounted
    /// first, op 8; a load unloads the last world first). `""` unloads: `None`.
    /// Otherwise whether it loaded, and if it did what it loaded.
    pub fn world(&mut self, db: &str) -> Option<(bool, Option<OracleWorld>)> {
        let (st, mut r) = self.call(14, &s(db.as_bytes()));
        if db.is_empty() {
            assert_eq!(st, 1, "op 14: unload");
            return None;
        }
        if st == 0 {
            return Some((false, None));
        }
        let libs = (0..r.u())
            .map(|_| {
                let (name, root) = (r.bytes(), r.bytes());
                let (autoload, phase, textures, palettes) = (r.i(), r.i(), r.u(), r.u());
                let models = (0..r.u())
                    .map(|_| {
                        let meshrec = (r.i() != 0).then(|| r.mesh());
                        let force = r.i();
                        let instances = (0..r.u()).map(|_| (r.bytes(), r.i(), r.bytes())).collect();
                        OracleWorldModel {
                            meshrec,
                            force,
                            instances,
                            node: r.vnode(),
                        }
                    })
                    .collect();
                OracleLib {
                    name,
                    root,
                    autoload,
                    phase,
                    textures,
                    palettes,
                    models,
                }
            })
            .collect();
        let tree = r.wnode();
        let landmarks = (0..r.u()).map(|_| r.wnode()).collect();
        assert_eq!(r.rest_len(), 0, "op 14: bytes left over");
        Some((true, Some(OracleWorld { libs, tree, landmarks })))
    }

    /// op 9: `CWorld::GetVersion()`.
    /// Op 15 on the world op 14 loaded: the camera's matrix (rows), its horizontal field of
    /// view in degrees (0: the map's), flags (1 cull as RenderNode does, 2 the landmarks too),
    /// the atoms `first..first + count` (-1 all), the regions the camera may see (0: the
    /// outdoors alone). `None` when refused (no world).
    pub fn render(&mut self, camera: &[f32; 16], hfov: f32, flags: u32, first: i32, count: i32, regions: u32) -> Option<OracleRender> {
        let mut v = flags.to_le_bytes().to_vec();
        for f in camera {
            v.extend(f.to_le_bytes());
        }
        v.extend(hfov.to_le_bytes());
        v.extend(first.to_le_bytes());
        v.extend(count.to_le_bytes());
        v.extend(regions.to_le_bytes());
        let (st, mut r) = self.call(15, &v);
        if st == 0 {
            return None;
        }
        r.vu = flags & 4 != 0;
        let zvid = (r.u(), r.u(), r.fs(4));
        let camera = OracleCamera {
            params: r.take(0x90).to_vec(),
            trig: r.fs(8),
            scrz: r.f(),
            landmark_far: r.f(),
            zoom_scale: r.f(),
            guard_band: r.fs(8),
            mtxset: r.fs(64),
            clipset: r.fs(28),
            screen: r.fs(6),
            clip_volume: r.fs(4),
            fog_alt: r.fs(16),
            vu_fog_alt: r.fs(16),
            fov_mask: r.u(),
            region_test: r.take(1)[0] != 0,
            see_regions: r.u(),
        };
        let lists = [r.u(), r.u(), r.u()];
        let vu = r.vu.then(|| {
            let n = r.u() as usize;
            let vif = (0..n).map(|_| r.u()).collect();
            let regs = (0..157).map(|_| r.u()).collect();
            let mem = (0..4096).map(|_| r.u()).collect();
            let micro = (0..4096).map(|_| r.u()).collect();
            OracleVu { vif, regs, mem, micro }
        });
        let frame = r.kicks();
        let statics = r.take(4 * 4 + 16 * 4 + 2 + 4 * 4 + 12).to_vec();
        let (atoms, world_atoms) = (r.u(), r.u());
        let mut records = vec![];
        loop {
            let k = r.take(1)[0];
            let rec = match k {
                0 => break,
                4 => {
                    let (atom, fog) = (r.i(), r.i());
                    let (fov_mask, status) = if fog >= 0 { (r.u(), r.i()) } else { (0, -1) };
                    Record::Atom {
                        atom,
                        fog,
                        fov_mask,
                        status,
                    }
                }
                1 => {
                    let (atom, depth, name, status) = (r.i(), r.i(), r.bytes().unwrap_or_default(), r.i());
                    let (fov, clip) = if status == 0 || status == 3 { (r.i(), r.u()) } else { (-1, 0) };
                    let (matrix, opacity) = if status == 0 { (r.fs(16), r.f()) } else { (vec![], 0.0) };
                    Record::Node {
                        atom,
                        depth,
                        name,
                        status,
                        fov,
                        clip,
                        matrix,
                        opacity,
                    }
                }
                3 => {
                    let (index, state) = (r.i(), r.u());
                    let mut v = OracleDraw {
                        index,
                        state,
                        ..Default::default()
                    };
                    if state == 1 {
                        v.fog = r.i() != 0;
                        v.range = r.f();
                        v.detail = r.i() != 0;
                        if r.i() != 0 {
                            v.setup = Some(OracleSetup {
                                w2m: r.fs(16),
                                lighting: r.i() != 0,
                                light_scale: r.f(),
                                local_lights: r.i() != 0,
                                nlocal: r.i(),
                                kicks: r.kicks(),
                            });
                        }
                        v.kicks = r.kicks();
                    }
                    Record::Visual(v)
                }
                6 => {
                    let (atom, node, index) = (r.i(), r.bytes().unwrap_or_default(), r.i());
                    let (fog, lighting, vid) = (r.i() != 0, r.i() != 0, r.i());
                    let (matrix, w2m) = (r.fs(16), r.fs(16));
                    let (local_lights, nlocal) = (r.i() != 0, r.i());
                    let setup = r.kicks();
                    let kicks = r.kicks();
                    Record::Alpha {
                        atom,
                        node,
                        index,
                        fog,
                        lighting,
                        vid,
                        matrix,
                        w2m,
                        local_lights,
                        nlocal,
                        setup,
                        kicks,
                    }
                }
                _ => panic!("op 15: record kind {k}"),
            };
            records.push(rec);
        }
        Some(OracleRender {
            vu,
            zvid,
            camera,
            lists,
            frame,
            statics,
            atoms,
            world_atoms,
            records,
        })
    }

    /// Op 17: `CPipe::RenderWorld` itself for a camera (op 15's request less the atom range, plus
    /// zVid's frame number, nonzero in its low 14 bits).
    pub fn render_world(&mut self, camera: &[f32; 16], hfov: f32, flags: u32, regions: u32, frame: u32) -> Option<OracleWorldFrame> {
        let mut v = flags.to_le_bytes().to_vec();
        for f in camera {
            v.extend(f.to_le_bytes());
        }
        v.extend(hfov.to_le_bytes());
        v.extend(regions.to_le_bytes());
        v.extend(frame.to_le_bytes());
        let (st, mut r) = self.call(17, &v);
        if st == 0 {
            return None;
        }
        r.vu = flags & 4 != 0;
        let zvid = (r.u(), r.u(), r.fs(4));
        let camera = r.camera();
        let lists = [r.u(), r.u(), r.u()];
        let (cells, clutter, landmarks, lod_filter) = (r.u(), r.u(), r.u(), r.u());
        let vu = r.vu.then(|| r.vustate());
        let frame_time = r.f();
        let (result, cells_drawn, delayed, clutter_drawn, polys) = (r.i(), r.u(), r.u(), r.u(), r.u());
        let cmds: Vec<(bool, i32, i32)> = (0..r.u()).map(|_| (r.i() != 0, r.i(), r.i())).collect();
        let mut chains = vec![];
        for c in &cmds {
            if c.1 == -1 {
                continue;
            }
            chains.push((r.i() != 0).then(|| r.chain()));
        }
        let light_scale = r.f();
        let add_color = r.fs(3);
        let statics = r.take(4 * 4 + 16 * 4 + 2 + 4 + 4 + 4).to_vec();
        let decals = (0..r.u()).map(|_| (r.i(), r.i())).collect();
        let particle_textures = (0..r.u()).map(|_| (r.i(), r.i())).collect();
        let mut trace = vec![];
        for _ in 0..r.u() {
            let kind = r.take(1)[0];
            let at = r.u();
            let name = if kind <= 5 { r.bytes() } else { None };
            trace.push((kind, at, name));
        }
        let kicks = r.kicks();
        Some(OracleWorldFrame {
            vu,
            zvid,
            camera,
            lists,
            cells,
            clutter,
            landmarks,
            lod_filter,
            frame_time,
            result,
            cells_drawn,
            delayed,
            clutter_drawn,
            polys,
            cmds,
            chains,
            light_scale,
            add_color,
            statics,
            decals,
            particle_textures,
            trace,
            kicks,
        })
    }

    /// Op 18: the world's grid as LoadWorld left it.
    /// Op 19: frames of the loaded world drawn by the port's own GS (open the oracle with
    /// `PLAT_VU1=1` and `PLAT_GS=1`). `prelude`: FIFO_Load of the world buffer and
    /// zVid_Swap(false, true) first (on a freshly loaded world only). Each frame RenderWorld, the
    /// world buffer's FIFO_Load and zVid_Swap(true, true), the kicks fed with the texture
    /// commands' interrupts live. `live`: the port's own MFIFO drained as each kick is made (the GS
    /// as fast as the EE: every select the EE copies is after the signals before it); otherwise the
    /// frame's kicks are fed after it is built (the GS a frame behind). `None` without a world.
    #[allow(clippy::too_many_arguments)]
    pub fn world_image(
        &mut self,
        camera: &[f32; 16],
        hfov: f32,
        regions: u32,
        frame: u32,
        frames: u32,
        prelude: bool,
        live: bool,
    ) -> Option<OracleImage> {
        let mut v = (prelude as u32 | (live as u32) << 1).to_le_bytes().to_vec();
        for f in camera {
            v.extend(f.to_le_bytes());
        }
        v.extend(hfov.to_le_bytes());
        v.extend(regions.to_le_bytes());
        v.extend(frame.to_le_bytes());
        v.extend(frames.to_le_bytes());
        let (st, mut r) = self.call(19, &v);
        if st == 0 {
            return None;
        }
        let walk = r.i();
        let mut privr = [0u64; 7];
        for p in privr.iter_mut() {
            let b = r.take(8);
            *p = u64::from_le_bytes(b.try_into().unwrap());
        }
        let mem = r.take(4 << 20).to_vec();
        Some(OracleImage { walk, privr, mem })
    }

    /// Op 20: the mission's reader archive registered as UpdateMissionArchive registers it
    /// ("run/mp/<db>/readerm.zar"; "" removes it): an op 14 after it reads the map's dyntex.rdr.
    /// Whether the archive was registered.
    pub fn mission_zar(&mut self, db: &str) -> bool {
        let (st, mut r) = self.call(20, &s(db.as_bytes()));
        st == 1 && r.i() != 0
    }

    /// Op 25 with no type: character.rdr's types as CCharacterType::Open read them, each (name,
    /// model, texture asset, whether the loaded world holds the model).
    pub fn character_types(&mut self) -> Option<Vec<OracleCharType>> {
        let mut p = s(b"");
        p.extend(s(b""));
        p.extend(0u32.to_le_bytes());
        for v in IDENTITY {
            p.extend(v.to_le_bytes());
        }
        let (st, mut r) = self.call(25, &p);
        if st != 1 {
            return None;
        }
        Some(
            (0..r.u())
                .map(|_| OracleCharType {
                    name: r.bytes(),
                    model: r.bytes(),
                    texture: r.bytes(),
                    held: r.i() != 0,
                })
                .collect(),
        )
    }

    /// Op 25: `ftsCreateSeal(type, name, control)` in the loaded world, then `TeleportTo(matrix)`.
    /// Op 50: the world's render maps (its shadows) and their light maps, as they stand.
    pub fn render_maps(&mut self) -> Option<OracleRenderMaps> {
        let (st, mut r) = self.call(50, &[]);
        if st != 1 {
            return None;
        }
        let enabled = r.i();
        let per_axis = r.i();
        let vector = [r.f(), r.f(), r.f()];
        let weight = r.f();
        let lights = r.i();
        let n = r.i();
        let mut maps = vec![];
        for _ in 0..n.max(0) {
            let m16 = |r: &mut Reader| -> [f32; 16] { std::array::from_fn(|_| r.f()) };
            let node = r.bytes();
            let light_index = r.i();
            let self_light = r.i() != 0;
            let ty = r.i();
            let tex = [r.i(), r.i(), r.i()];
            let size = r.f();
            let bias = r.f();
            let mtx0 = m16(&mut r);
            let mtx1 = m16(&mut r);
            let mtx2 = m16(&mut r);
            let axis = [r.f(), r.f(), r.f(), r.f()];
            let vif0 = r.take(16).to_vec();
            let vif1 = r.take(16).to_vec();
            let giftag = r.take(16).to_vec();
            let dmaref = r.take(16).to_vec();
            let packet = r.take(208).to_vec();
            let lname = r.bytes();
            let active = r.i();
            let is_shadow = r.i();
            let is_reflection = r.i();
            let matrix = m16(&mut r);
            let bbox: [f32; 6] = std::array::from_fn(|_| r.f());
            let ranges: [f32; 6] = std::array::from_fn(|_| r.f());
            let diffuse = [r.f(), r.f(), r.f()];
            let alpha = u64::from_le_bytes(r.take(8).try_into().unwrap());
            let ptex_same = r.i() != 0;
            let w2uv = m16(&mut r);
            let dir = [r.f(), r.f(), r.f(), r.f()];
            let spec_fade = r.f();
            let instance = r.bytes();
            maps.push(OracleRenderMap {
                node,
                light_index,
                self_light,
                ty,
                tex,
                size,
                bias,
                mtx0,
                mtx1,
                mtx2,
                axis,
                vif0,
                vif1,
                giftag,
                dmaref,
                packet,
                lname,
                active,
                is_shadow,
                is_reflection,
                matrix,
                bbox,
                ranges,
                diffuse,
                alpha,
                ptex_same,
                w2uv,
                dir,
                spec_fade,
                instance,
            });
        }
        Some(OracleRenderMaps { enabled, per_axis, vector, weight, lights, maps })
    }

    pub fn character(&mut self, ty: &[u8], name: &[u8], control: u32, matrix: &[f32; 16]) -> Option<OracleCharacter> {
        let mut p = s(ty);
        p.extend(s(name));
        p.extend(control.to_le_bytes());
        for v in matrix {
            p.extend(v.to_le_bytes());
        }
        let (st, mut r) = self.call(25, &p);
        if st != 1 {
            return None;
        }
        let index = r.i();
        let model = r.bytes();
        let texture = r.bytes();
        let lods = (0..r.u()).map(|_| (r.bytes().unwrap_or_default(), r.f())).collect();
        let anim_sets = (0..r.u()).map(|_| r.bytes().unwrap_or_default()).collect();
        let parent = r.bytes();
        let world_children = r.u();
        let node = r.cnode();
        let (parts, aux) = r.parts();
        let sets = (0..r.u())
            .map(|_| OracleCharSet {
                lib: r.bytes(),
                buffer: r.i() != 0,
                nodes: (0..r.u()).map(|_| r.bytes().unwrap_or_default()).collect(),
            })
            .collect();
        Some(OracleCharacter {
            index,
            model,
            texture,
            lods,
            anim_sets,
            parent,
            world_children,
            node,
            parts,
            aux,
            sets,
        })
    }

    /// Op 26 with SEAL -1: the motion scripts both archives read, each (name, frames, looped,
    /// archive: 1 the common, 2 the map's).
    pub fn anims(&mut self) -> Option<Vec<OracleScript>> {
        let mut p = (-1i32).to_le_bytes().to_vec();
        p.extend(s(b""));
        p.extend(0f32.to_le_bytes());
        p.extend(0u32.to_le_bytes());
        let (st, mut r) = self.call(26, &p);
        if st != 1 {
            return None;
        }
        Some(
            (0..r.u())
                .map(|_| (r.bytes().unwrap_or_default(), r.i(), r.i() != 0, r.i()))
                .collect(),
        )
    }

    /// Op 26: the SEAL op 25 made posed by one motion script at a fraction (`func_00577DF0`;
    /// flag 1 OrientParts after, 2 BuildMatrixPalette).
    pub fn pose(&mut self, index: i32, anim: &[u8], t: f32, flags: u32) -> Option<OraclePose> {
        let mut p = index.to_le_bytes().to_vec();
        p.extend(s(anim));
        p.extend(t.to_le_bytes());
        p.extend(flags.to_le_bytes());
        let (st, mut r) = self.call(26, &p);
        if st != 1 {
            return None;
        }
        let (frame, ffrac, frames) = (r.i(), r.f(), r.i());
        let (parts, aux) = r.parts();
        let matrices = (0..r.u())
            .map(|_| (r.bytes().unwrap_or_default(), r.fs(16).try_into().unwrap()))
            .collect();
        let palette = (r.i() != 0).then(|| (0..r.u()).map(|_| r.fs(16).try_into().unwrap()).collect());
        Some(OraclePose {
            frame,
            ffrac,
            frames,
            parts,
            aux,
            matrices,
            palette,
        })
    }

    pub fn grid(&mut self) -> Option<OracleGrid> {
        let (st, mut r) = self.call(18, &[]);
        if st == 0 {
            return None;
        }
        let origin = [r.f(), r.f(), r.f()];
        let (dim, cx, cy, cell_tol, clutter_tol, no_far) = (r.f(), r.i(), r.i(), r.f(), r.f(), r.u());
        let mut cells = vec![];
        for _ in 0..r.u() {
            let name = r.bytes();
            let atoms = (0..r.u()).map(|_| (r.i(), r.bytes().unwrap_or_default())).collect();
            let mut c = OracleCell {
                name,
                atoms,
                ..Default::default()
            };
            if r.take(1)[0] != 0 {
                c.visuals = r.i();
                c.reflective = r.take(1)[0] != 0;
                for l in 0..2 {
                    let (repel, max_far, front) = (r.take(1)[0] != 0, r.f(), r.i());
                    let ids = (0..r.u()).map(|_| r.u()).collect();
                    c.lists[l] = (repel, max_far, front, ids);
                }
            }
            cells.push(c);
        }
        let clutter = (0..r.u()).map(|_| (r.take(0x64).to_vec(), r.bytes(), r.i())).collect();
        Some(OracleGrid {
            origin,
            dim,
            cx,
            cy,
            cell_tol,
            clutter_tol,
            no_far,
            cells,
            clutter,
        })
    }

    pub fn version(&mut self) -> i32 {
        self.call(9, &[]).1.i()
    }

    /// op 16: the texture manager of the world op 14 loaded, after `cmds` ((cmd, buffer): 1
    /// Load(false), 2 UpdateTextureSelects, 3 Hookup(m_assetLib), 4 RelocateAll) ran in order.
    /// None when no world is loaded.
    pub fn texmgr(&mut self, cmds: &[(u32, i32)]) -> Option<OracleTexMgr> {
        let mut p = (cmds.len() as u32).to_le_bytes().to_vec();
        for (c, b) in cmds {
            p.extend(c.to_le_bytes());
            p.extend(b.to_le_bytes());
        }
        let (st, mut r) = self.call(16, &p);
        if st == 0 {
            return None;
        }
        let mut out = OracleTexMgr::default();
        for _ in 0..r.u() {
            let (cmd, buf, ok) = (r.u(), r.i(), r.i() != 0);
            let mut chain = None;
            if ok && cmd == 1 && r.i() != 0 {
                chain = Some(r.chain());
            }
            out.cmds.push((cmd, buf, ok, chain));
        }
        out.base = r.u();
        out.end = r.u();
        out.params = [r.f(), r.f(), r.f(), r.f()];
        for i in 0..19 {
            for j in 0..3 {
                out.phase[i][j] = r.i();
            }
        }
        for _ in 0..r.u() {
            let mut b = OracleBuffer {
                name: r.bytes().unwrap_or_default(),
                check_overflow: r.take(1)[0] != 0,
                start: r.u(),
                next: r.u(),
                end: r.u(),
                lib: r.i(),
                chain: r.take(1)[0] != 0,
                storage: r.take(1)[0] != 0,
                ..Default::default()
            };
            b.pals = (0..r.u()).map(|_| (r.i(), r.i())).collect();
            b.texs = (0..r.u()).map(|_| ((r.i(), r.i()), r.u())).collect();
            out.buffers.push(b);
        }
        for _ in 0..r.u() {
            let texs = (0..r.u()).map(|_| r.texstate()).collect();
            let pals = (0..r.u()).map(|_| (r.u(), r.u())).collect();
            out.libs.push((texs, pals));
        }
        for _ in 0..r.u() {
            let Some(name) = r.bytes() else {
                out.extra.push(None);
                continue;
            };
            let (w, h, f, size, px) = (r.u(), r.u(), r.u(), r.u(), r.take(1)[0] != 0);
            out.extra.push(Some((name, [w, h, f, size], px, r.texstate())));
        }
        Some(out)
    }
}

/// Op 19's answer: the port's GS after the frames.
#[derive(Clone, Debug)]
pub struct OracleImage {
    /// The last kick walk's status (0; op 15's -1/-2).
    pub walk: i32,
    /// PMODE, SMODE2, DISPFB1, DISPLAY1, DISPFB2, DISPLAY2, BGCOLOR.
    pub privr: [u64; 7],
    /// gs.c's local memory, 4 MiB.
    pub mem: Vec<u8>,
}

/// Op 17's answer: RenderWorld's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct OracleWorldFrame {
    pub vu: Option<OracleVu>,
    pub zvid: (u32, u32, Vec<f32>),
    pub camera: OracleCamera,
    /// The world's light maps, shadow casters, shadow maps.
    pub lists: [u32; 3],
    /// The world's cells, clutter entries (both lists of every cell), landmarks; `m_LODFilter`.
    pub cells: u32,
    pub clutter: u32,
    pub landmarks: u32,
    pub lod_filter: u32,
    /// `data_004A449C`, the frame time UpdateLightTints steps by.
    pub frame_time: f32,
    /// RenderWorld's result (the buffer set), the cells its walks pushed, the delayed nodes, the
    /// clutter entries stamped with the frame, `m_polys`.
    pub result: i32,
    pub cells_drawn: u32,
    pub delayed: u32,
    pub clutter_drawn: u32,
    pub polys: u32,
    /// The texture commands queued: (flush, the buffer loaded, the buffer signalled), -1 none.
    pub cmds: Vec<(bool, i32, i32)>,
    /// Each load's buffer's chain after the frame, in command order.
    pub chains: Vec<Option<OracleChain>>,
    pub light_scale: f32,
    pub add_color: Vec<f32>,
    /// After the frame: m_lensScale (4 f32), m_lightTint (16), the tint switch and fade (u8 each),
    /// the ambient (f32), m_customGlobalLightIdx, 0x4B4EB8 (i32), as sent.
    pub statics: Vec<u8>,
    /// The world's decal textures and the particles' (`Particle::m_dyntexlist`), as (library,
    /// index): the runtime lists RenderWorld adds to the alpha buffer.
    pub decals: Vec<(i32, i32)>,
    pub particle_textures: Vec<(i32, i32)>,
    /// The walk: (kind, the kick it starts at, the node's name): 1 RenderAtom, 2 RenderNode, 3
    /// RenderCell, 4 RenderMesh, 5 CClutter::Render, 6 CVisual::Render, 7 VuUpdate, 8
    /// CAlpha::Render, 9 RenderDelayedNodes.
    pub trace: Vec<(u8, u32, Option<Vec<u8>>)>,
    /// Every kick of the frame, in order.
    pub kicks: Kicks,
}

/// Op 18's grid.
/// A motion script op 26 lists: (name, frames, looped, archive).
pub type OracleScript = (Vec<u8>, i32, bool, i32);
/// Op 25's visual: (type, flags, a sub-mesh's (matrix index, mesh)).
pub type OracleCVisual = (i32, u32, Option<(i32, i32)>);

pub const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

#[derive(Debug, Clone, PartialEq)]
pub struct OracleCharType {
    pub name: Option<Vec<u8>>,
    pub model: Option<Vec<u8>>,
    pub texture: Option<Vec<u8>>,
    pub held: bool,
}

/// Op 25's node.
#[derive(Debug, Clone, PartialEq)]
pub struct OracleCNode {
    pub name: Option<Vec<u8>>,
    pub params: Vec<u8>,
    pub region: u32,
    pub model: Option<Vec<u8>>,
    pub vid: i32,
    /// (type, flags, a sub-mesh's (matrix index, mesh: 0 none, 1 the tree's, 2 another))
    pub visuals: Vec<OracleCVisual>,
    pub mesh: Option<OracleCMesh>,
    pub children: Vec<OracleCNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OracleCMesh {
    /// (m_dist, the head's quadwords made symbolic again: the source model's head as hookupMesh
    /// left it, if the copy is right)
    pub lods: Vec<(f32, Option<Vec<u8>>)>,
    pub palette: u32,
    pub matrices: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OraclePart {
    pub id: i32,
    pub node: Option<Vec<u8>>,
    pub parent: i32,
    pub live: bool,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub struct OracleCharSet {
    pub lib: Option<Vec<u8>>,
    pub buffer: bool,
    pub nodes: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OracleCharacter {
    pub index: i32,
    pub model: Option<Vec<u8>>,
    pub texture: Option<Vec<u8>>,
    pub lods: Vec<(Vec<u8>, f32)>,
    pub anim_sets: Vec<Vec<u8>>,
    pub parent: Option<Vec<u8>>,
    pub world_children: u32,
    pub node: OracleCNode,
    pub parts: Vec<Option<OraclePart>>,
    pub aux: Vec<OraclePart>,
    pub sets: Vec<OracleCharSet>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OraclePose {
    pub frame: i32,
    pub ffrac: f32,
    pub frames: i32,
    pub parts: Vec<Option<OraclePart>>,
    pub aux: Vec<OraclePart>,
    pub matrices: Vec<(Vec<u8>, [f32; 16])>,
    pub palette: Option<Vec<[f32; 16]>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OracleGrid {
    pub origin: [f32; 3],
    pub dim: f32,
    pub cx: i32,
    pub cy: i32,
    pub cell_tol: f32,
    pub clutter_tol: f32,
    pub no_far: u32,
    pub cells: Vec<OracleCell>,
    /// Each prop: its 0x64 bytes (matrix, fades, the flag word with its frame stamp masked, the fade
    /// in, the colour, the inverse scale), its node's name, its holder count.
    pub clutter: Vec<(Vec<u8>, Option<Vec<u8>>, i32)>,
}

/// A cell of op 18's grid: its atoms after its own (the world child's index, -1 none, and name),
/// its visuals, the reflective bit, both clutter lists (repel, farthest fade, the front count, ids).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OracleCell {
    pub name: Option<Vec<u8>>,
    pub atoms: Vec<(i32, Vec<u8>)>,
    pub visuals: i32,
    pub reflective: bool,
    pub lists: [(bool, f32, i32, Vec<u32>); 2],
}

/// op 16: a library's textures' states and its palettes' (gsaddr, id).
pub type OracleTexLib = (Vec<OracleTexState>, Vec<(u32, u32)>);
/// op 16: a handle no library holds -- its texture's name, [width, height, format, m_size], pixels, state.
pub type OracleExtra = (Vec<u8>, [u32; 4], bool, OracleTexState);

/// op 16's response.
#[derive(Debug, Default, PartialEq)]
pub struct OracleTexMgr {
    /// (cmd, buffer, the buffer exists, a Load's chain when it gave one)
    pub cmds: Vec<(u32, i32, bool, Option<OracleChain>)>,
    pub base: u32,
    pub end: u32,
    pub params: [f32; 4],
    pub phase: [[i32; 3]; 19],
    pub buffers: Vec<OracleBuffer>,
    /// per library: each texture's state, each palette's (gsaddr, id)
    pub libs: Vec<OracleTexLib>,
    /// the handles no library holds: name, [width, height, format, m_size], has pixels, state
    pub extra: Vec<Option<OracleExtra>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OracleChain {
    pub status: i32,
    /// the chain's quadwords; a ref tag's word 1 is the host pointer
    pub raw: Vec<[u32; 4]>,
    pub refs: Vec<OracleRef>,
    pub gif: Vec<[u32; 4]>,
}

/// A ref tag: its quadword, qwc, kind (1 texture, 2 palette, 0 unknown), (library, index) -- (-1, k)
/// the k-th extra handle -- and the byte offset into the item's data.
#[derive(Debug, Default, PartialEq, Clone, Copy)]
pub struct OracleRef {
    pub at: u32,
    pub qwc: u32,
    pub kind: i32,
    pub item: (i32, i32),
    pub offset: u32,
}

#[derive(Debug, Default, PartialEq)]
pub struct OracleBuffer {
    pub name: Vec<u8>,
    pub check_overflow: bool,
    pub start: u32,
    pub next: u32,
    pub end: u32,
    /// m_assetLib's index; -2 none
    pub lib: i32,
    pub chain: bool,
    pub storage: bool,
    pub pals: Vec<(i32, i32)>,
    /// each handle and its m_gsAddr (garbage before anything wrote it)
    pub texs: Vec<((i32, i32), u32)>,
}

#[derive(Debug, Default, PartialEq, Clone)]
pub struct OracleTexState {
    pub gsaddr: u32,
    pub gs_words: u32,
    pub has_tex0: bool,
    pub tex0: u64,
    /// 0 where the select has no such register
    pub mip1: u64,
    pub mip2: u64,
    pub palette: (i32, i32),
    pub parents: Vec<(i32, i32)>,
}

/// op 11's palette: (ok, PALETTE_PARAMS, the id, the CLUT -- `None` when not ok).
pub type OraclePalette = (bool, [u8; 8], u32, Option<Vec<u8>>);

/// op 12's node (`put_node`).
#[derive(Debug, PartialEq)]
pub struct OracleNode {
    pub name: Option<Vec<u8>>,
    pub params: Vec<u8>,
    pub region_mask: u32,
    pub model_name: Option<Vec<u8>>,
    pub visuals: u32,
    pub dis: u32,
    pub children: Vec<OracleNode>,
}

/// op 13's model: its key's size in its archive (-1 none), a mesh's record, the tree.
#[derive(Debug)]
pub struct OracleHooked {
    pub size: i32,
    pub meshrec: Option<OracleMesh>,
    pub node: OracleVNode,
}

/// `put_mesh`.
#[derive(Debug, PartialEq, Clone)]
pub struct OracleMesh {
    pub matrices: u32,
    pub lods: u32,
    pub views: u32,
    /// The head's offset in the buffer, -1 none.
    pub head_ofs: i32,
    /// The buffer the key's block (1), not (0), not known (-1).
    pub in_place: i32,
    pub head: Option<Vec<u8>>,
}

/// `put_vnode`.
#[derive(Debug)]
pub struct OracleVNode {
    pub name: Option<Vec<u8>>,
    pub params: Vec<u8>,
    pub vid: i32,
    pub model: Option<Vec<u8>>,
    pub pre: i32,
    pub visuals: Vec<OracleVisual>,
    pub children: Vec<OracleVNode>,
}

#[derive(Debug)]
pub struct OracleVisual {
    pub utype: i32,
    pub flags: u32,
    /// A sub-mesh's (matrix index, mesh: 0 none, 1 the model's, 2 another).
    pub sub: Option<(i32, i32)>,
    /// Each view: (the head's offset in the block, its quadwords), or none.
    pub views: Vec<Option<(i32, Vec<u8>)>>,
}

/// op 14's world: the libraries (`CAssetMgr::m_assets`), the world's tree, its landmarks.
#[derive(Debug)]
pub struct OracleWorld {
    pub libs: Vec<OracleLib>,
    pub tree: OracleWNode,
    pub landmarks: Vec<OracleWNode>,
}

#[derive(Debug)]
pub struct OracleLib {
    pub name: Option<Vec<u8>>,
    pub root: Option<Vec<u8>>,
    pub autoload: i32,
    pub phase: i32,
    pub textures: u32,
    pub palettes: u32,
    pub models: Vec<OracleWorldModel>,
}

/// An instance on a model's `m_list`: its name, `m_vid`, its parent's name.
pub type OracleInstance = (Option<Vec<u8>>, i32, Option<Vec<u8>>);

#[derive(Debug)]
pub struct OracleWorldModel {
    pub meshrec: Option<OracleMesh>,
    pub force: i32,
    /// `m_list`: each instance's name, `m_vid`, its parent's name.
    pub instances: Vec<OracleInstance>,
    pub node: OracleVNode,
}

/// `put_wnode`.
#[derive(Debug)]
pub struct OracleWNode {
    pub name: Option<Vec<u8>>,
    pub params: Vec<u8>,
    pub region_mask: u32,
    /// `m_modelname`.
    pub model_name: Option<Vec<u8>>,
    /// `m_model`'s name.
    pub model: Option<Vec<u8>>,
    pub vid: i32,
    pub children: Vec<OracleWNode>,
}

/// op 10's texture: the registers 0 where the select has none, the buffers
/// `None` where the pointer is null.
#[derive(Debug)]
pub struct OracleTexture {
    pub params: [u8; 16],
    pub format: u16,
    pub pal_id: u16,
    pub gs_words: u16,
    pub select_qwc: u16,
    pub tex0: u64,
    pub mip1: u64,
    pub mip2: u64,
    pub pixels: Option<Vec<u8>>,
    pub select: Option<Vec<u8>>,
}

pub fn s(b: &[u8]) -> Vec<u8> {
    let mut v = (b.len() as u32).to_le_bytes().to_vec();
    v.extend(b);
    v
}

pub fn zarargs(path: &str, dir: i32, mode: u32) -> Vec<u8> {
    let mut v = s(path.as_bytes());
    v.extend(dir.to_le_bytes());
    v.extend(mode.to_le_bytes());
    v.extend(16u32.to_le_bytes());
    v
}

/// Op 15's kicks: each kick's quadwords, the VIF1 stream they make, the walk's status.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kicks {
    pub kicks: Vec<Vec<u8>>,
    pub vif: Vec<u8>,
    pub status: i32,
    /// With flag 4: the XGKICKs the port's VU1 made of the stream (start quadword, quadwords).
    pub gif: Vec<(u32, Vec<u8>)>,
}

/// Op 15's camera, as CCamera::Update left it.
#[derive(Clone, Debug, PartialEq)]
pub struct OracleCamera {
    /// tag_CAMERA_PARAMS' 0x90 bytes.
    pub params: Vec<u8>,
    /// m_sin, m_cos, m_tan, m_cot (two each).
    pub trig: Vec<f32>,
    pub scrz: f32,
    pub landmark_far: f32,
    pub zoom_scale: f32,
    /// m_guardBand_min, m_guardBand_max.
    pub guard_band: Vec<f32>,
    /// m_mtxSet: world-to-view, world-to-clip (the FOV's), view-to-clip, view-to-screen.
    pub mtxset: Vec<f32>,
    pub clipset: Vec<f32>,
    /// m_screenAspect, m_screenCenter, m_screenOffset.
    pub screen: Vec<f32>,
    pub clip_volume: Vec<f32>,
    /// m_fog_alt, m_landmark_fog_alt.
    pub fog_alt: Vec<f32>,
    /// m_vuFogAlt, m_vuLandmarkFogAlt.
    pub vu_fog_alt: Vec<f32>,
    pub fov_mask: u32,
    /// `CCamera::m_do_region_test`, `m_SeeRegions`.
    pub region_test: bool,
    pub see_regions: u32,
}

/// A node's set-up before its first drawn visual (NodeSetup, the lights' packet).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OracleSetup {
    pub w2m: Vec<f32>,
    pub lighting: bool,
    pub light_scale: f32,
    pub local_lights: bool,
    pub nlocal: i32,
    pub kicks: Kicks,
}

/// A visual of the node before it in the walk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OracleDraw {
    pub index: i32,
    /// 0 its LOD band rejects it, 1 drawn, 2 kept for the alpha pass, 3 too faint.
    pub state: u32,
    pub fog: bool,
    pub range: f32,
    pub detail: bool,
    pub setup: Option<OracleSetup>,
    pub kicks: Kicks,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Record {
    Atom {
        atom: i32,
        fog: i32,
        fov_mask: u32,
        status: i32,
    },
    Node {
        atom: i32,
        depth: i32,
        name: Vec<u8>,
        status: i32,
        fov: i32,
        clip: u32,
        matrix: Vec<f32>,
        opacity: f32,
    },
    Visual(OracleDraw),
    Alpha {
        atom: i32,
        node: Vec<u8>,
        index: i32,
        fog: bool,
        lighting: bool,
        vid: i32,
        matrix: Vec<f32>,
        w2m: Vec<f32>,
        local_lights: bool,
        nlocal: i32,
        setup: Kicks,
        kicks: Kicks,
    },
}

/// Op 15's flag 4: VIF1's and VU1's state before the frame's first kick.
#[derive(Clone, Debug, PartialEq)]
pub struct OracleVu {
    /// `vif1_state`'s words.
    pub vif: Vec<u32>,
    /// `struct vu_state`'s 157 words.
    pub regs: Vec<u32>,
    pub mem: Vec<u32>,
    pub micro: Vec<u32>,
}

/// Op 15's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct OracleRender {
    pub vu: Option<OracleVu>,
    /// renderWidth, renderHeight, aspect[2], minZ, maxZ.
    pub zvid: (u32, u32, Vec<f32>),
    pub camera: OracleCamera,
    /// The world's light maps, shadow casters, shadow maps.
    pub lists: [u32; 3],
    /// The camera block's kick.
    pub frame: Kicks,
    /// The statics after the prelude, as sent.
    pub statics: Vec<u8>,
    pub atoms: u32,
    pub world_atoms: u32,
    pub records: Vec<Record>,
}

pub struct Reader {
    buf: Vec<u8>,
    at: usize,
    /// Op 15's flag 4: its kicks carry the XGKICKs too.
    pub vu: bool,
}

impl Reader {
    pub fn take(&mut self, n: usize) -> &[u8] {
        let v = self.buf.get(self.at..self.at + n).expect("a short response");
        self.at += n;
        v
    }
    pub fn rest_len(&self) -> usize {
        self.buf.len() - self.at
    }
    pub fn rest(&mut self) -> &[u8] {
        let n = self.buf.len() - self.at;
        self.take(n)
    }
    pub fn u(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    pub fn i(&mut self) -> i32 {
        self.u() as i32
    }
    /// A string: `None` for the null pointer (n 0xFFFFFFFF).
    pub fn bytes(&mut self) -> Option<Vec<u8>> {
        let n = self.u();
        (n != u32::MAX).then(|| self.take(n as usize).to_vec())
    }
    /// An RDR value (a string sent as a null pointer panics: a resolved tree has none).
    pub fn val(&mut self) -> Value {
        let h = self.take(4).to_vec();
        let (ty, flags, length) = (h[0], h[1], u16::from_le_bytes([h[2], h[3]]));
        let data = match ty {
            3 => Data::Str(self.bytes().expect("a null string pointer in a resolved tree")),
            4 => Data::Array((0..length).map(|_| self.val()).collect()),
            _ => Data::Word(self.u()),
        };
        Value { ty, flags, length, data }
    }
    pub fn f(&mut self) -> f32 {
        f32::from_bits(self.u())
    }
    pub fn fs(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.f()).collect()
    }
    /// Op 21's node tree.
    pub fn cnode(&mut self) -> OracleCNode {
        let name = self.bytes();
        let params = self.take(0x60).to_vec();
        let (region, model, vid) = (self.u(), self.bytes(), self.i());
        let visuals = (0..self.u())
            .map(|_| {
                let (t, f) = (self.i(), self.u());
                (t, f, (t == 2).then(|| (self.i(), self.i())))
            })
            .collect();
        let mesh = (self.i() != 0).then(|| {
            let lods = (0..self.u()).map(|_| (self.f(), self.bytes())).collect();
            OracleCMesh {
                lods,
                palette: self.u(),
                matrices: self.u(),
            }
        });
        let children = (0..self.u()).map(|_| self.cnode()).collect();
        OracleCNode {
            name,
            params,
            region,
            model,
            vid,
            visuals,
            mesh,
            children,
        }
    }
    pub fn part(&mut self) -> OraclePart {
        let (id, node, parent) = (self.i(), self.bytes(), self.i());
        let live = self.take(1)[0] != 0;
        let pos = [self.f(), self.f(), self.f()];
        let rot = [self.f(), self.f(), self.f(), self.f()];
        OraclePart {
            id,
            node,
            parent,
            live,
            pos,
            rot,
        }
    }
    /// Op 21's and 22's `parts`: the body parts by id, then the aux parts.
    pub fn parts(&mut self) -> (Vec<Option<OraclePart>>, Vec<OraclePart>) {
        let parts = (0..self.u()).map(|_| (self.i() != 0).then(|| self.part())).collect();
        let aux = (0..self.u()).map(|_| self.part()).collect();
        (parts, aux)
    }
    /// Op 15's kicks.
    pub fn kicks(&mut self) -> Kicks {
        let n = self.u();
        let kicks = (0..n).map(|_| self.sized().unwrap_or_default()).collect();
        let vif = self.sized().unwrap_or_default();
        let status = self.i();
        let gif = if self.vu {
            (0..self.u()).map(|_| (self.u(), self.sized().unwrap_or_default())).collect()
        } else {
            vec![]
        };
        Kicks { kicks, vif, status, gif }
    }
    /// A chain as op 16's `put_chain` sends it.
    pub fn chain(&mut self) -> OracleChain {
        let status = self.i();
        let nq = self.u() as usize;
        let raw: Vec<[u32; 4]> = (0..nq).map(|_| [self.u(), self.u(), self.u(), self.u()]).collect();
        let refs = (0..self.u())
            .map(|_| OracleRef {
                at: self.u(),
                qwc: self.u(),
                kind: self.i(),
                item: (self.i(), self.i()),
                offset: self.u(),
            })
            .collect();
        let n = self.u() as usize;
        let gif = self
            .take(n)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|w| u32::from_le_bytes(*w))
            .collect::<Vec<_>>();
        let gif = gif.as_chunks::<4>().0.to_vec();
        OracleChain { status, raw, refs, gif }
    }
    /// The camera block ops 15 and 17 send.
    pub fn camera(&mut self) -> OracleCamera {
        OracleCamera {
            params: self.take(0x90).to_vec(),
            trig: self.fs(8),
            scrz: self.f(),
            landmark_far: self.f(),
            zoom_scale: self.f(),
            guard_band: self.fs(8),
            mtxset: self.fs(64),
            clipset: self.fs(28),
            screen: self.fs(6),
            clip_volume: self.fs(4),
            fog_alt: self.fs(16),
            vu_fog_alt: self.fs(16),
            fov_mask: self.u(),
            region_test: self.take(1)[0] != 0,
            see_regions: self.u(),
        }
    }
    /// VIF1's and VU1's state (flag 4).
    pub fn vustate(&mut self) -> OracleVu {
        let n = self.u() as usize;
        let vif = (0..n).map(|_| self.u()).collect();
        let regs = (0..157).map(|_| self.u()).collect();
        let mem = (0..4096).map(|_| self.u()).collect();
        let micro = (0..4096).map(|_| self.u()).collect();
        OracleVu { vif, regs, mem, micro }
    }
    /// op 16's texture state.
    pub fn texstate(&mut self) -> OracleTexState {
        let (gsaddr, gs_words, has_tex0) = (self.u(), self.u(), self.take(1)[0] != 0);
        let mut w = || u64::from_le_bytes(self.take(8).try_into().unwrap());
        let (tex0, mip1, mip2) = (w(), w(), w());
        let palette = (self.i(), self.i());
        let parents = (0..self.u()).map(|_| (self.i(), self.i())).collect();
        OracleTexState {
            gsaddr,
            gs_words,
            has_tex0,
            tex0,
            mip1,
            mip2,
            palette,
            parents,
        }
    }
    /// `put_bytes`: i32 n then n bytes, or -1 for a null pointer.
    pub fn sized(&mut self) -> Option<Vec<u8>> {
        let n = self.i();
        (n >= 0).then(|| self.take(n as usize).to_vec())
    }
    pub fn node(&mut self) -> OracleNode {
        let name = self.bytes();
        let params = self.take(0x60).to_vec();
        let (region_mask, model_name, visuals, dis) = (self.u(), self.bytes(), self.u(), self.u());
        let n = self.u();
        OracleNode {
            name,
            params,
            region_mask,
            model_name,
            visuals,
            dis,
            children: (0..n).map(|_| self.node()).collect(),
        }
    }
    pub fn mesh(&mut self) -> OracleMesh {
        let (matrices, lods, views, head_ofs, in_place) = (self.u(), self.u(), self.u(), self.i(), self.i());
        OracleMesh {
            matrices,
            lods,
            views,
            head_ofs,
            in_place,
            head: self.sized(),
        }
    }
    pub fn vnode(&mut self) -> OracleVNode {
        let name = self.bytes();
        let params = self.take(0x60).to_vec();
        let (vid, model, pre) = (self.i(), self.bytes(), self.i());
        let nv = self.u();
        let visuals = (0..nv)
            .map(|_| {
                let (utype, flags) = (self.i(), self.u());
                let sub = (utype == 2).then(|| (self.i(), self.i()));
                let n = self.u();
                let views = (0..n)
                    .map(|_| {
                        let ofs = self.i();
                        (ofs >= 0).then(|| (ofs, self.sized().unwrap_or_default()))
                    })
                    .collect();
                OracleVisual { utype, flags, sub, views }
            })
            .collect();
        let n = self.u();
        OracleVNode {
            name,
            params,
            vid,
            model,
            pre,
            visuals,
            children: (0..n).map(|_| self.vnode()).collect(),
        }
    }
    pub fn wnode(&mut self) -> OracleWNode {
        let name = self.bytes();
        let params = self.take(0x60).to_vec();
        let (region_mask, model_name, model, vid) = (self.u(), self.bytes(), self.bytes(), self.i());
        let n = self.u();
        OracleWNode {
            name,
            params,
            region_mask,
            model_name,
            model,
            vid,
            children: (0..n).map(|_| self.wnode()).collect(),
        }
    }
    pub fn key(&mut self) -> Key {
        let name = self.bytes();
        let (size, offset, n) = (self.i(), self.i(), self.u());
        Key {
            name,
            size,
            offset,
            children: (0..n).map(|_| self.key()).collect(),
        }
    }
}

/// Op 50's answer.
#[derive(Clone, Debug)]
pub struct OracleRenderMaps {
    /// `data_003DF138` (shadows on) and `data_0045C348` (one scale per axis).
    pub enabled: i32,
    pub per_axis: i32,
    pub vector: [f32; 3],
    pub weight: f32,
    /// `m_lightMaps.size()`.
    pub lights: i32,
    pub maps: Vec<OracleRenderMap>,
}

/// A render map and its light map (op 50).
#[derive(Clone, Debug)]
pub struct OracleRenderMap {
    pub node: Option<Vec<u8>>,
    pub light_index: i32,
    pub self_light: bool,
    pub ty: i32,
    /// The texture's m_gsaddr, m_width, m_format.
    pub tex: [i32; 3],
    pub size: f32,
    pub bias: f32,
    pub mtx0: [f32; 16],
    pub mtx1: [f32; 16],
    pub mtx2: [f32; 16],
    pub axis: [f32; 4],
    pub vif0: Vec<u8>,
    pub vif1: Vec<u8>,
    pub giftag: Vec<u8>,
    pub dmaref: Vec<u8>,
    pub packet: Vec<u8>,
    pub lname: Option<Vec<u8>>,
    pub active: i32,
    pub is_shadow: i32,
    pub is_reflection: i32,
    pub matrix: [f32; 16],
    pub bbox: [f32; 6],
    /// m_maxRangeSq, m_maxRange, m_minRange, m_invMaxRange, m_invDeltaRange, m_opacity.
    pub ranges: [f32; 6],
    pub diffuse: [f32; 3],
    pub alpha: u64,
    pub ptex_same: bool,
    pub w2uv: [f32; 16],
    pub dir: [f32; 4],
    pub spec_fade: f32,
    pub instance: Option<Vec<u8>>,
}
