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
        let path = std::env::var("SOCOM_ORACLE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| port().join("build/oracle"));
        if !path.exists() {
            eprintln!("SKIP: no oracle at {} (make oracle in socom2-native-port)", path.display());
            return None;
        }
        let mut child = Command::new(&path)
            .envs(port_env())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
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
        let mut r = Reader { buf: body, at: 0 };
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
    pub fn version(&mut self) -> i32 {
        self.call(9, &[]).1.i()
    }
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

pub struct Reader {
    buf: Vec<u8>,
    at: usize,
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
