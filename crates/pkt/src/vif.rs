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
                    let d = match (t[1], image) {
                        (Word::P(Ptr::Image(a)), Some(img)) => (0..qwc as u32).map(|k| img(a + 16 * k).map(q)).collect::<Option<Vec<Q>>>(),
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
