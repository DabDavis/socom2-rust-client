//! socom2-native-port's GS recordings (`PLAT_GS_RECORD`, its platform/gsrec.h has the format): a
//! whole-GS state at a VBlank, and a field's events -- the GIF words per path with the tags its
//! parser took, PATH1 kicks, GIF resets, privileged register writes, the textures gs.c's sampler
//! read, and the field's end with gs.c's counters.

use std::path::{Path, PathBuf};

use crate::gs::{GifPath, Gs, Regs, Trx, Vtx};
use crate::mem::MEM_SIZE;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Format(String),
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Format(s) => write!(f, "{s}"),
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

struct Rd<'a> {
    b: &'a [u8],
    o: usize,
}
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.o + n > self.b.len() {
            return Err(Error::Format(format!("truncated at {} (+{n})", self.o)));
        }
        let s = &self.b[self.o..self.o + n];
        self.o += n;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn u32s(&mut self, n: usize) -> Result<Vec<u32>> {
        Ok(self
            .take(4 * n)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect())
    }
}

/// The privileged registers as the recorder keeps them: PMODE .. BGCOLOR (0x00..0xE0 step 0x10),
/// then CSR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Priv(pub [u64; 16]);
impl Priv {
    pub const PMODE: usize = 0;
    pub const SMODE2: usize = 2;
    pub const DISPFB1: usize = 7;
    pub const DISPLAY1: usize = 8;
    pub const DISPFB2: usize = 9;
    pub const DISPLAY2: usize = 10;
    pub const BGCOLOR: usize = 14;
    /// A write at `off` (the recorder's PRIV event).
    pub fn set(&mut self, off: u32, v: u64) {
        if off < 0xF0 {
            self.0[(off >> 4) as usize] = v;
        } else if off == 0x1000 {
            self.0[15] = v;
        }
    }
}

/// A whole GS at a VBlank (state_<F>.bin).
pub struct State {
    pub field: u32,
    pub regs: Regs,
    pub q: f32,
    pub nv: u32,
    pub vq: [Vtx; 3],
    pub clut32: Vec<u32>,
    pub clut16: Vec<u16>,
    pub trx: Trx,
    pub paths: [GifPath; 4],
    pub privr: Priv,
    pub mem: Vec<u8>,
}

impl State {
    pub fn read(path: &Path) -> Result<State> {
        let b = std::fs::read(path)?;
        let mut r = Rd { b: &b, o: 0 };
        if r.u32()? != 0x5352_5347 || r.u32()? != 2 {
            return Err(Error::Format(format!("{}: not a version 2 GS state", path.display())));
        }
        let field = r.u32()?;
        let n = r.u32()? as usize;
        if n != 40 {
            return Err(Error::Format(format!("{n} registers, not 40")));
        }
        let mut a = [0u64; 40];
        for x in a.iter_mut() {
            *x = r.u64()?;
        }
        let q = f32::from_bits(r.u32()?);
        let nv = r.u32()?;
        let mut vq = [Vtx::default(); 3];
        for v in vq.iter_mut() {
            let w = r.u32s(13)?;
            *v = Vtx {
                x: w[0] as i32,
                y: w[1] as i32,
                z: w[2],
                f: w[3],
                r: w[4],
                g: w[5],
                b: w[6],
                a: w[7],
                s: f32::from_bits(w[8]),
                t: f32::from_bits(w[9]),
                q: f32::from_bits(w[10]),
                u: w[11],
                v: w[12],
            };
        }
        let clut32 = r.u32s(256)?;
        let clut16 = r.take(1024)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        let t = r.u32s(12)?;
        let trx = Trx {
            x: t[0] as i32,
            y: t[1] as i32,
            active: t[2] != 0,
            bits: t[3],
            nbits: t[4] as i32,
            dbp: t[5],
            dbw: t[6],
            dpsm: t[7],
            dx: t[8] as i32,
            dy: t[9] as i32,
            w: t[10] as i32,
            h: t[11] as i32,
        };
        let mut paths = [GifPath::default(); 4];
        for g in paths.iter_mut() {
            let a = r.u32s(5)?;
            let regs = r.u64()?;
            let b = r.u32s(7)?;
            *g = GifPath {
                nloop: a[0],
                nloop0: a[1],
                nreg: a[2],
                flg: a[3],
                eop: a[4],
                regs,
                reg_i: b[0],
                q: [b[1], b[2], b[3], b[4]],
                nq: b[5],
                in_tag: b[6] != 0,
            };
        }
        let mut privr = Priv::default();
        for x in privr.0.iter_mut() {
            *x = r.u64()?;
        }
        let mem = r.take(MEM_SIZE)?.to_vec();
        Ok(State {
            field,
            regs: Regs::from_array(&a),
            q,
            nv,
            vq,
            clut32,
            clut16,
            trx,
            paths,
            privr,
            mem,
        })
    }

    /// A GS set to this state.
    pub fn apply(&self, gs: &mut Gs) {
        gs.mem.load(&self.mem);
        gs.regs = self.regs.clone();
        gs.q = self.q;
        gs.nv = self.nv as usize;
        gs.vq = self.vq;
        gs.clut.c32.copy_from_slice(&self.clut32);
        gs.clut.c16.copy_from_slice(&self.clut16);
        gs.clut_gen += 1;
        gs.trx = self.trx;
        gs.paths = self.paths;
        gs.write(crate::regs::addr::NOP, 0); // the cached context goes
    }
}

/// A texture as gs.c's sampler reads it, at its first use in the recording (the TEX event).
#[derive(Clone)]
pub struct TexDump {
    pub kick: u32,
    /// gs.c's decode number
    pub serial: u32,
    pub ctxt: u32,
    pub tex0: u64,
    pub clamp: u64,
    pub tex1: u64,
    pub texa: u64,
    pub texclut: u64,
    pub w: u32,
    pub h: u32,
    pub px: Vec<u32>,
}

/// A field's end (the VSYNC event).
#[derive(Clone, Copy, Debug)]
pub struct VsyncInfo {
    pub field: u32,
    pub kicks: u32,
    pub pixels: u32,
    pub written: u32,
    pub privr: Priv,
}

pub enum Event {
    Data {
        path: u32,
        words: Vec<u32>,
    },
    Tag {
        path: u32,
        tag: [u32; 4],
    },
    Kick1,
    GifReset,
    Priv {
        off: u32,
        value: u64,
    },
    Tex(TexDump),
    Vsync(VsyncInfo),
    /// from kick `kick` on, textured primitives sample gs.c's decode `serial`
    TexUse {
        kick: u32,
        serial: u32,
    },
}

/// A field's events (field_<F>.bin).
pub struct Field {
    pub field: u32,
    pub events: Vec<Event>,
}

impl Field {
    pub fn read(path: &Path) -> Result<Field> {
        let b = std::fs::read(path)?;
        let mut r = Rd { b: &b, o: 0 };
        if r.u32()? != 0x4652_5347 || r.u32()? != 2 {
            return Err(Error::Format(format!("{}: not a version 2 GS field", path.display())));
        }
        let field = r.u32()?;
        let mut events = Vec::new();
        while r.o < b.len() {
            let ty = r.u32()?;
            let len = r.u32()? as usize;
            let body = r.take(len)?;
            let mut p = Rd { b: body, o: 0 };
            events.push(match ty {
                1 => {
                    let path = p.u32()?;
                    Event::Data {
                        path,
                        words: p.u32s((len - 4) / 4)?,
                    }
                }
                2 => {
                    let path = p.u32()?;
                    let t = p.u32s(4)?;
                    Event::Tag {
                        path,
                        tag: [t[0], t[1], t[2], t[3]],
                    }
                }
                3 => Event::Kick1,
                4 => Event::GifReset,
                5 => {
                    let off = p.u32()?;
                    Event::Priv { off, value: p.u64()? }
                }
                6 => {
                    let kick = p.u32()?;
                    let serial = p.u32()?;
                    let ctxt = p.u32()?;
                    let (tex0, clamp, tex1, texa, texclut) = (p.u64()?, p.u64()?, p.u64()?, p.u64()?, p.u64()?);
                    let w = p.u32()?;
                    let h = p.u32()?;
                    let px = p.u32s((w * h) as usize)?;
                    Event::Tex(TexDump {
                        kick,
                        serial,
                        ctxt,
                        tex0,
                        clamp,
                        tex1,
                        texa,
                        texclut,
                        w,
                        h,
                        px,
                    })
                }
                7 => {
                    let a = p.u32s(4)?;
                    let mut pr = Priv::default();
                    for x in pr.0.iter_mut() {
                        *x = p.u64()?;
                    }
                    Event::Vsync(VsyncInfo {
                        field: a[0],
                        kicks: a[1],
                        pixels: a[2],
                        written: a[3],
                        privr: pr,
                    })
                }
                8 => {
                    let kick = p.u32()?;
                    Event::TexUse { kick, serial: p.u32()? }
                }
                _ => return Err(Error::Format(format!("event type {ty} at {}", r.o))),
            });
        }
        Ok(Field { field, events })
    }
    pub fn vsync(&self) -> Option<VsyncInfo> {
        self.events
            .iter()
            .rev()
            .find_map(|e| if let Event::Vsync(v) = e { Some(*v) } else { None })
    }
}

/// A recording directory.
pub struct Recording {
    pub dir: PathBuf,
}

impl Recording {
    pub fn new(dir: impl Into<PathBuf>) -> Recording {
        Recording { dir: dir.into() }
    }
    pub fn state_path(&self, f: u32) -> PathBuf {
        self.dir.join(format!("state_{f:06}.bin"))
    }
    pub fn field_path(&self, f: u32) -> PathBuf {
        self.dir.join(format!("field_{f:06}.bin"))
    }
    pub fn frame_path(&self, f: u32) -> PathBuf {
        self.dir.join(format!("frame_{f:06}.ppm"))
    }
    /// The fields recorded, in order.
    pub fn fields(&self) -> Vec<u32> {
        let mut v: Vec<u32> = std::fs::read_dir(&self.dir)
            .map(|d| {
                d.filter_map(|e| {
                    let n = e.ok()?.file_name().into_string().ok()?;
                    n.strip_prefix("field_")?.strip_suffix(".bin")?.parse().ok()
                })
                .collect()
            })
            .unwrap_or_default();
        v.sort_unstable();
        v
    }
}

/// Replays one field's events into a GS: the words per path, the PATH1 kicks and resets. The
/// privileged registers are tracked in `privr` (the GS model draws nothing with them).
pub fn replay(gs: &mut Gs, field: &Field, privr: &mut Priv) {
    for e in &field.events {
        match e {
            Event::Data { path, words } => gs.gif_feed(*path as usize & 3, words),
            Event::Kick1 => gs.path1_kick(),
            Event::GifReset => gs.gif_reset(),
            Event::Priv { off, value } => privr.set(*off, *value),
            Event::Vsync(v) => *privr = v.privr,
            Event::Tag { .. } | Event::Tex(_) | Event::TexUse { .. } => {}
        }
    }
}

/// A binary PPM (P6), as frames.c writes the port's frames: (width, height, RGB bytes).
pub fn read_ppm(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let b = std::fs::read(path)?;
    let mut fields = Vec::new();
    let mut o = 0;
    while fields.len() < 4 {
        while o < b.len() && b[o].is_ascii_whitespace() {
            o += 1;
        }
        let s = o;
        while o < b.len() && !b[o].is_ascii_whitespace() {
            o += 1;
        }
        fields.push(String::from_utf8_lossy(&b[s..o]).to_string());
    }
    o += 1;
    if fields[0] != "P6" {
        return Err(Error::Format("not a P6 PPM".into()));
    }
    let w: u32 = fields[1].parse().map_err(|_| Error::Format("PPM width".into()))?;
    let h: u32 = fields[2].parse().map_err(|_| Error::Format("PPM height".into()))?;
    let n = (w * h * 3) as usize;
    if b.len() < o + n {
        return Err(Error::Format("PPM truncated".into()));
    }
    Ok((w, h, b[o..o + n].to_vec()))
}
