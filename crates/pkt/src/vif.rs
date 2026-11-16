//! The kicks walked as VIF1 drains them out of the MFIFO (`platform/dmac.c`'s source
//! chain, TTE on): each tag's upper doubleword, then a `cnt`'s quadwords after it or a
//! `ref`'s at its address -- read here from what the address points at ([`Ptr`]): an
//! archive's data as the hookups left it, a texture's select block, a copied blend list.

use crate::frame::mdl_q;
use crate::spr::{Ptr, Q, Word, q};
use gamez::world::{Assets, World};

/// The VIF1 stream of a group of kicks, its words (a pointer word carried as [`Ptr`]); `Err`
/// at a tag the walk does not take or an address it cannot read (op 15's -1), or a `cnt`
/// past the kicks (-2).
pub fn stream(world: &World, assets: &Assets, kicks: &[Vec<Q>]) -> Result<Vec<Word>, i32> {
    stream_sel(world, assets, kicks, None)
}

/// The engine's image, a quadword at an address (the z-write packets a `ref` names).
pub type Image<'a> = &'a dyn Fn(u32) -> Option<[u32; 4]>;

/// [`stream`] with the texture manager's rewritten selects read for a select block.
pub fn stream_sel(world: &World, assets: &Assets, kicks: &[Vec<Q>], selects: Option<&crate::frame::Selects>) -> Result<Vec<Word>, i32> {
    stream_full(world, assets, kicks, selects, None)
}

/// [`stream_sel`] with the image read for an image address (op 17's frames: `zVid_ZTestOnWriteSet`'s
/// packets); without one such a `ref` is refused (-1).
pub fn stream_full(
    world: &World,
    assets: &Assets,
    kicks: &[Vec<Q>],
    selects: Option<&crate::frame::Selects>,
    image: Option<Image>,
) -> Result<Vec<Word>, i32> {
    walk(world, assets, kicks, selects, image, None, None)
}

/// A frame's palette matrices as its walk left them ([`crate::frame::WorldFrame::palettes`]):
/// `None` for one this side does not know.
pub type Palettes = std::collections::HashMap<(usize, u32), Option<crate::vu0::M44>>;

/// [`stream_full`] with a frame's palette matrices for the `ref`s a mesh's chain makes to them.
pub fn stream_world(
    world: &World,
    assets: &Assets,
    kicks: &[Vec<Q>],
    selects: Option<&crate::frame::Selects>,
    image: Option<Image>,
    palettes: Option<&Palettes>,
) -> Result<Vec<Word>, i32> {
    walk(world, assets, kicks, selects, image, None, palettes)
}

/// A small fast hasher for the read cache's integer keys (FxHash's multiply-rotate).
#[derive(Default, Clone, Copy)]
pub struct FxHasher(u64);
impl std::hash::Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }
    #[inline]
    fn write_u8(&mut self, v: u8) {
        self.write_u64(v as u64);
    }
    #[inline]
    fn write_u16(&mut self, v: u16) {
        self.write_u64(v as u64);
    }
    #[inline]
    fn write_u32(&mut self, v: u32) {
        self.write_u64(v as u64);
    }
    #[inline]
    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }
    #[inline]
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}
pub type FxBuild = std::hash::BuildHasherDefault<FxHasher>;

/// An archive's quadwords as [`stream_full`] reads them for a `ref` (`mdl_q`: the textured
/// selects, relocated words and blend copies resolved), kept across walks: they depend only on the
/// world's archives and textures, which a loaded world does not change. Tied to one world (its
/// address and its archives' list); another world, or [`Reads::clear`], empties it. A caller that
/// changes a world's archives in place must clear it.
#[derive(Default)]
pub struct Reads {
    world: (usize, usize),
    map: std::collections::HashMap<(u16, u32, u32), std::rc::Rc<[Word]>, FxBuild>,
    /// archive id -> index in `world.mdls`
    index: std::collections::HashMap<usize, usize, FxBuild>,
}

impl Reads {
    pub fn clear(&mut self) {
        self.map.clear();
        self.index.clear();
    }
}

/// [`stream_full`] with the archive reads kept in `reads` (the same words).
pub fn stream_cached(
    world: &World,
    assets: &Assets,
    kicks: &[Vec<Q>],
    selects: Option<&crate::frame::Selects>,
    image: Option<Image>,
    reads: &mut Reads,
) -> Result<Vec<Word>, i32> {
    let id = (world as *const World as usize, world.mdls.as_ptr() as usize);
    if reads.world != id {
        reads.clear();
        reads.world = id;
    }
    walk(world, assets, kicks, selects, image, Some(reads), None)
}

/// [`stream_cached`] with a frame's palette matrices.
pub fn stream_cached_pal(
    world: &World,
    assets: &Assets,
    kicks: &[Vec<Q>],
    selects: Option<&crate::frame::Selects>,
    image: Option<Image>,
    reads: &mut Reads,
    palettes: Option<&Palettes>,
) -> Result<Vec<Word>, i32> {
    let id = (world as *const World as usize, world.mdls.as_ptr() as usize);
    if reads.world != id {
        reads.clear();
        reads.world = id;
    }
    walk(world, assets, kicks, selects, image, Some(reads), palettes)
}

fn walk(
    world: &World,
    assets: &Assets,
    kicks: &[Vec<Q>],
    selects: Option<&crate::frame::Selects>,
    image: Option<Image>,
    mut reads: Option<&mut Reads>,
    palettes: Option<&Palettes>,
) -> Result<Vec<Word>, i32> {
    let all: Vec<Q> = kicks.iter().flatten().copied().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < all.len() {
        let t = all[i];
        let w0 = t[0].v().ok_or(-1)?;
        let (qwc, id) = ((w0 & 0xFFFF) as usize, w0 >> 28 & 7);
        out.push(t[2]);
        out.push(t[3]);
        i += 1;
        match id {
            1 | 7 => {
                if i + qwc > all.len() {
                    return Err(-2);
                }
                out.extend(all[i..i + qwc].iter().flatten());
                i += qwc;
                if id == 7 {
                    break;
                }
            }
            0 | 3 | 4 => {
                if qwc != 0 {
                    if let (Word::P(Ptr::Mdl { mdl, pos }), Some(r)) = (t[1], reads.as_deref_mut()) {
                        let key = (mdl, pos, qwc as u32);
                        if let Some(d) = r.map.get(&key) {
                            out.extend_from_slice(d);
                        } else {
                            if r.index.is_empty() {
                                // the first archive of an id, as `read`'s `find` takes it
                                for (k, m) in world.mdls.iter().enumerate() {
                                    r.index.entry(m.id).or_insert(k);
                                }
                            }
                            let m = r.index.get(&(mdl as usize)).map(|&k| &world.mdls[k]).ok_or(-1)?;
                            let d: Vec<Word> = (0..qwc)
                                .map(|k| crate::frame::mdl_q(world, assets, m, pos as usize + 16 * k))
                                .collect::<Option<Vec<Q>>>()
                                .ok_or(-1)?
                                .into_iter()
                                .flatten()
                                .collect();
                            out.extend_from_slice(&d);
                            r.map.insert(key, d.into());
                        }
                        if id == 0 {
                            break;
                        }
                        continue;
                    }
                    let d = match (t[1], image) {
                        (Word::P(Ptr::Image(a)), Some(img)) => (0..qwc as u32).map(|k| img(a + 16 * k).map(q)).collect::<Option<Vec<Q>>>(),
                        (Word::P(Ptr::RenderMap { map, prim }), Some(img)) if qwc <= 13 => render_map_packet(world, img, map, prim).map(|p| p[..qwc].to_vec()),
                        (Word::P(Ptr::Palette { seal, idx }), _) if qwc <= 4 => {
                            palettes.and_then(|p| p.get(&(seal as usize, idx as u32))).map(|m| {
                                (0..qwc)
                                    .map(|r| match m {
                                        Some(m) => std::array::from_fn(|k| Word::V(m[4 * r + k].to_bits())),
                                        None => [Word::Unknown; 4],
                                    })
                                    .collect()
                            })
                        }
                        _ => read(world, assets, t[1], qwc, selects),
                    };
                    out.extend(d.ok_or(-1)?.iter().flatten());
                }
                if id == 0 {
                    break;
                }
            }
            _ => return Err(-1),
        }
    }
    Ok(out)
}

/// `qwc` quadwords at an address.
fn read(world: &World, assets: &Assets, at: Word, qwc: usize, selects: Option<&crate::frame::Selects>) -> Option<Vec<Q>> {
    match at {
        Word::P(Ptr::Mdl { mdl, pos }) => {
            let m = world.mdls.iter().find(|m| m.id == mdl as usize)?;
            (0..qwc).map(|k| mdl_q(world, assets, m, pos as usize + 16 * k)).collect()
        }
        Word::P(Ptr::TexBlock { tex, off }) => {
            let b = crate::frame::tex_block_pub(assets, world, tex, selects)?;
            if off % 16 != 0 {
                return None;
            }
            b.get(off as usize / 16..off as usize / 16 + qwc).map(|s| s.to_vec())
        }
        Word::P(Ptr::Blend { mdl, pos }) => {
            let m = world.mdls.iter().find(|m| m.id == mdl as usize)?;
            let c = m.blends.get(&(pos as usize))?;
            (0..qwc)
                .map(|k| {
                    let b = c.get(16 * k..16 * k + 16)?;
                    Some(q(std::array::from_fn(|j| {
                        u32::from_le_bytes(b[4 * j..4 * j + 4].try_into().unwrap())
                    })))
                })
                .collect()
        }
        _ => None,
    }
}

/// A render map's GS packet as the DMAC reads it: `data_003DFD40`'s 26 doublewords out of the
/// image, the constructor's patches, the PRIM word Update wrote at doubleword 14.
pub fn render_map_packet(world: &World, img: Image, map: u16, prim: u8) -> Option<Vec<Q>> {
    let rm = world.render_maps.get(map as usize)?;
    let mut d = [0u64; 26];
    for k in 0..13u32 {
        let w = img(crate::frame::shadow::RENDER_MAP_TEMPLATE + 16 * k)?;
        d[2 * k as usize] = w[0] as u64 | (w[1] as u64) << 32;
        d[2 * k as usize + 1] = w[2] as u64 | (w[3] as u64) << 32;
    }
    for &(i, v) in &rm.patch {
        d[i] = v;
    }
    d[14] = prim as u64;
    Some(d.as_chunks::<2>().0.iter().map(|c| q([c[0] as u32, (c[0] >> 32) as u32, c[1] as u32, (c[1] >> 32) as u32])).collect())
}
