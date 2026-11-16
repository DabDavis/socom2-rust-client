//! The front end's 2D frame as the game sends it (`CMenuState::Tick`'s drawing, st_menu.cpp):
//! `RenderUiNode(backplane)` -- each drawn object's packets through `g_relocDblBuf`
//! (CDblBufTextureRelocator: `PreGetSprPacket` loads a texture into its buffer at once, on the GIF
//! channel, before the packet that samples it is built) and kicked through the FIFO
//! (`TakeDrawPacket` = `zSysFifoKick`) -- then `m_buffer[0]->Load(true)` and `ClearSaved`; the
//! world between (not here: `client::front`); `DrawForeplane` the same way, the load and the clear
//! again.
//!
//! What comes out is what the GS's two paths receive, in order: VIF1 words (each kick's DMA tags'
//! upper halves -- FLUSH, DIRECT n -- and the quadwords they carry, a `ref`'s read out of the
//! texture's select as the manager has rewritten it) and the relocator's loads' GIF quadwords
//! (PATH3, `sceDmaSend` on the GIF channel, synced). `CMenuState::Init`'s `zSysFifoSetSync(true)`
//! makes every FIFO kick reach VIF1 before the next is built, so this order is the GS's.
//!
//! Where the menu walk refuses an object ([`crate::menu::Menu::packets`]: a state the walk does not
//! model) nothing is sent for it and the refusal is listed in [`Draw2d::refused`].

use crate::bitmap::Reloc;
use crate::menu::{Menu, Packet, Paint};
use crate::string::{self, Statics};
use gamez::world::Assets;
use pkt::spr::{Ptr, Q, Spr, Word};
use texmgr::{TexId, TexManager};

/// What reaches the GS, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Words into VIF1 (DIRECT: PATH2).
    Vif(Vec<u32>),
    /// A load's GIF quadwords on PATH3.
    Path3(Vec<[u32; 4]>),
}

/// The relocator, the scratchpad the 2D packets are built in and c2dstring.cpp's statics, kept
/// across frames as the game keeps them.
pub struct Draw2d {
    pub reloc: Reloc,
    pub spr: Spr,
    pub st: Statics,
    pub faults: Faults,
}

/// What a frame could not send.
#[derive(Clone, Debug, Default)]
pub struct Faults {
    /// The objects not drawn and why (the walk's refusals), the kicks refused.
    pub refused: Vec<String>,
    /// Loads whose GIF stream the manager cannot give (`TexManager::gif` None: a texture of 512 KB
    /// or more, whose chain reads past its pixels).
    pub bad_loads: u64,
}

/// A kick's DMA chain walked as the DMAC feeds VIF1 (TTE off: each tag's upper half, two VIF
/// codes, then its quadwords): `cnt` (1) carries the quadwords after it, `ref` (3) those at its
/// address -- here a texture's select (`Ptr::TexBlock`, offset 16 past the block's head), read by
/// `select`. Anything else is refused.
pub fn kick_words(k: &[Q], select: &dyn Fn(u32) -> Option<Vec<u8>>) -> Result<Vec<u32>, String> {
    let mut out = vec![];
    let mut i = 0;
    while i < k.len() {
        let t = &k[i];
        let w0 = t[0].bits();
        let (qwc, id) = ((w0 & 0xFFFF) as usize, w0 >> 28 & 7);
        out.push(t[2].bits());
        out.push(t[3].bits());
        i += 1;
        match id {
            1 => {
                let d = k.get(i..i + qwc).ok_or("a cnt tag past its kick")?;
                out.extend(d.iter().flat_map(|q| q.iter().map(|w| w.v().unwrap_or(0))));
                i += qwc;
            }
            3 => {
                let Word::P(Ptr::TexBlock { tex, off: 16 }) = t[1] else {
                    return Err(format!("a ref to {:?}", t[1]));
                };
                let sel = select(tex).ok_or("a ref to a select the manager does not hold")?;
                let b = sel.get(..qwc * 16).ok_or("a ref past its select")?;
                out.extend(b.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())));
            }
            _ => return Err(format!("DMA tag id {id} in a 2D kick")),
        }
    }
    Ok(out)
}

impl Draw2d {
    /// `g_relocDblBuf.Init()` on the manager (its three buffers added).
    pub fn new(tm: &mut TexManager) -> Draw2d {
        Draw2d {
            reloc: Reloc::init(tm),
            spr: Spr::new(),
            st: Statics { prim: 0x11E },
            faults: Faults::default(),
        }
    }

fn pre_get(reloc: &mut Reloc, tm: &mut TexManager, assets: &Assets, t: Option<TexId>, out: &mut Vec<Out>, d: &mut Faults) {
        match reloc.pre_get(tm, assets, t) {
            Ok(Some((_, ld))) => match tm.gif(&ld.chain, assets) {
                Some(g) => out.push(Out::Path3(g)),
                None => d.bad_loads += 1,
            },
            Ok(None) => {}
            Err(r) => d.refused.push(format!("PreGetSprPacket: {r:?}")),
        }
    }

    /// The kicks built since the last call, as VIF1 words; `font` names a string's textures.
    fn kicks(spr: &mut Spr, tm: &TexManager, assets: &Assets, font: Option<&crate::font::Font>, out: &mut Vec<Out>, d: &mut Faults) {
        for k in spr.take() {
            let sel = |tex: u32| {
                let t = match font {
                    Some(f) => tm.handle(&f.texture(tex as i32)?.name)?,
                    None => tex as TexId,
                };
                tm.select(assets, t)
            };
            match kick_words(&k, &sel) {
                Ok(w) => out.push(Out::Vif(w)),
                Err(e) => d.refused.push(format!("a kick: {e}")),
            }
        }
    }

    /// `thePipe.RenderUiNode(root)` with `m_renderingUi` on: the walk's draws in order, each
    /// object's packets (a bitmap's texture through the relocator first, a string's font texture at
    /// each packet that begins on a new texture).
    pub fn render_ui_node(&mut self, menu: &Menu, root: usize, paint: &Paint, tm: &mut TexManager, assets: &Assets, out: &mut Vec<Out>) {
        for d in menu.walk(root) {
            let pks = match menu.packets(&d, paint) {
                Ok(p) => p,
                Err(e) => {
                    let name = menu.objs[d.obj]
                        .obj
                        .as_ref()
                        .map_or("-".to_string(), |o| String::from_utf8_lossy(&o.name).to_string());
                    self.faults.refused.push(format!("{name}: {e}"));
                    continue;
                }
            };
            for pk in pks {
                match pk {
                    Packet::Text { mut s, font, depth } => {
                        let (reloc, faults) = (&mut self.reloc, &mut self.faults);
                        let mut pre = |spr: &mut Spr, i: usize| {
                            Self::kicks(spr, tm, assets, Some(&font), out, faults);
                            let t = font.texture(i as i32).and_then(|f| tm.handle(&f.name));
                            Self::pre_get(reloc, tm, assets, t, out, faults);
                        };
                        let r = string::make_packet_reloc(&mut s, &font, &paint.scr, &mut self.st, &mut self.spr, depth, &mut pre);
                        if let Err(e) = r {
                            self.faults.refused.push(format!("a string: {e:?}"));
                        }
                        Self::kicks(&mut self.spr, tm, assets, Some(&font), out, &mut self.faults);
                    }
                    Packet::Bitmap { b, m, texture } => {
                        let t = texture.as_deref().and_then(|n| tm.handle(n));
                        let mut b = b;
                        b.tex = t;
                        Self::pre_get(&mut self.reloc, tm, assets, t, out, &mut self.faults);
                        let qwc = t.and_then(|t| tm.tex[t].lib).map(|(l, i)| assets.libs[l].texdata[i].select_qwc as u32);
                        b.make_packet_m(&mut self.spr, &paint.scr, crate::menu::MAX_Z, Some(&m), qwc);
                        Self::kicks(&mut self.spr, tm, assets, None, out, &mut self.faults);
                    }
                }
            }
        }
    }
}
