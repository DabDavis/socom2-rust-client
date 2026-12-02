//! SEALs put into a loaded world for the frame: made as a mission makes one (`gamez::chars::Cast::
//! make`, `ftsCreateSeal` and LoadVehicle's TeleportTo), posed, entered into the world and the grid,
//! its character texture set made in the pipeline's texture manager
//! (`CWorld::AddTextureAssetCharacter("clib", n)`), its palette as BuildMatrixPalette left it seeded
//! into the pipeline's state (`Pipeline::chars`).

use crate::pipeline::Pipeline;
use gamez::chars::{Cast, Control, Seal};
use gamez::motion::Common;
use gamez::world::{Assets, World};

/// A SEAL in the world: its world child and what the pose works on.
pub struct Placed {
    pub child: usize,
    pub seal: Seal,
}

/// A motion script by name (the common archive's, else the map's: `FindCommon`).
pub fn script<'a>(cast: &'a Cast, name: &[u8]) -> Option<&'a Common> {
    let m = cast.motion.as_ref()?;
    let (a, c) = m.find(name)?;
    Some(if a == 0 { &m.common.commons[c] } else { &m.map.as_ref()?.commons[c] })
}

/// The type `ty` made at `m`, posed by the script `anim` at `t` or else in its creation pose (OrientParts,
/// the root's x and z zeroed as Tick_0 does), entered into `world` and given its texture set; the pipelines' palettes seeded
/// (each of `pipes`: their texture managers must be in step, as the world's sets name buffers by
/// index). `Err` where the game makes none or this side refuses.
#[allow(clippy::too_many_arguments)]
pub fn spawn(
    cast: &mut Cast,
    assets: &mut Assets,
    world: &mut World,
    pipes: &mut [&mut Pipeline],
    ty: usize,
    name: &[u8],
    control: Control,
    m: &[f32; 16],
    anim: Option<(&[u8], f32)>,
) -> Result<Placed, String> {
    let mut seal = cast.make(assets, world, ty, name, control, m).ok_or("the type makes no SEAL in this world")?;
    match anim {
        // the script looked up after the make: the first body to add a script fixes its slots
        Some((a, t)) => {
            let c = script(cast, a).ok_or("no such script")?;
            seal.pose(c, t, true, true).ok_or("the pose refused")?;
        }
        // the creation pose as a tick draws it (the bind's parts on their nodes)
        None => {
            if let Some(m) = cast.motion.as_ref() {
                seal.orient_bind(m, true);
            }
        }
    }
    place(seal, assets, world, pipes)
}

/// A SEAL already made (and posed) entered into the world: its world child, its character set in each pipeline's
/// texture manager (the first's, the others take its state), its palettes seeded -- `spawn`'s tail. (lane n27) The
/// LAN round's remote SEAL is made by `lan::seal::Remote` and entered here, so the render stamps its node.
pub fn place(seal: Seal, assets: &mut Assets, world: &mut World, pipes: &mut [&mut Pipeline]) -> Result<Placed, String> {
    let tex = seal.mesh_textures(world).ok_or("FindMeshTextures reads a null handle")?;
    let clib = assets.find_lib(b"clib").ok_or("no clib library")?;
    let child = seal.enter_world(world);
    let mesh = seal.mesh.as_ref().map(|m| m.textures.clone());
    let mut first: Option<texmgr::TexManager> = None;
    for (k, p) in pipes.iter_mut().enumerate() {
        let tm = p.textures.texmgr().ok_or("no texture manager")?;
        if k == 0 {
            // the sets go into the world once: the other managers take the first's state
            tm.add_texture_asset_character(assets, world, clib, child, &tex, mesh.as_deref())
                .map_err(|e| e.0.to_string())?;
            first = Some(tm.clone());
        } else if let Some(f) = &first {
            *tm = f.clone();
        }
        reseed(p, child, &seal);
    }
    Ok(Placed { child, seal })
}

/// The engine's anim type names out of the decrypted OVL2 image (`data_00661060`), for
/// `gamez::animset::AnimSets::load`.
pub fn anim_type_names(ovl: &overlay::Overlays) -> Option<Vec<Vec<u8>>> {
    gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec()))
}

/// The SEAL posed again (`anim` at `t`) and its world child replaced (the root's matrix kept: the
/// grid stands), each pipeline's palette for it seeded from BuildMatrixPalette.
pub fn repose(world: &mut World, pipes: &mut [&mut Pipeline], p: &mut Placed, c: &Common, t: f32) -> Result<(), String> {
    p.seal.pose(c, t, true, true).ok_or("the pose refused")?;
    world.tree.children[p.child] = p.seal.node.clone();
    for pipe in pipes.iter_mut() {
        reseed(pipe, p.child, &p.seal);
    }
    Ok(())
}

fn reseed(p: &mut Pipeline, child: usize, seal: &Seal) {
    for (k, m) in seal.palette().into_iter().enumerate() {
        p.chars.palettes.insert((child, k as u32), m);
    }
}
