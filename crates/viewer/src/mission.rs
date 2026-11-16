//! The mission's first frames as the port's run left them (`tools/fe_record.sh` with
//! `ZANIM_TRACE=4`: socom-port's `modules/port_trace_mstart.cpp`, `[ms]` lines). What this side does
//! not compute yet is taken from that record, and only that:
//!
//! - **the camera** (`[ms] W`): `CAppCamera::Tick`'s tether (APTeatherCam, ClipCameraChord's world
//!   hits, the `camera_effects` node) runs in the first tick's scheduler after every entity task
//!   (appCamera_tick at priority 12.0), so its matrix is the simulation's: its 16 words, and the
//!   camera's `tag_CAMERA_PARAMS` as the mission's ZAnim CAMERA_PARAMS left them;
//! - **the SEALs' poses** (`[ms] N` / `[ms] T`): LoadVehicles' SEALs are placed by the AI map's
//!   start points (Randomize: the run's RNG) and posed by their first tick: every node's matrix.
//!
//! The SEALs themselves are made here (`client::seals::spawn`, the type whose model the record's
//! instance names; the first one the player's, with its shadow), the frame is RenderWorld's own.

/// One world frame's record.
#[derive(Clone, Debug)]
pub struct Frame {
    pub frame_number: u32,
    pub matrix: [f32; 16],
    pub params: [u8; 0x90],
    pub seals: Vec<Seal>,
}

/// A world child with a mesh of its own (a SEAL), its tree in preorder.
#[derive(Clone, Debug)]
pub struct Seal {
    pub name: String,
    pub model: String,
    pub matrix: [f32; 16],
    /// (depth, name, active, matrix) in preorder; empty past the record's first 8 frames.
    pub tree: Vec<(usize, String, bool, [f32; 16])>,
}

fn words(it: &mut dyn Iterator<Item = &str>, n: usize) -> Option<Vec<u32>> {
    (0..n).map(|_| it.next().and_then(|w| u32::from_str_radix(w, 16).ok())).collect()
}

fn m16(w: &[u32]) -> [f32; 16] {
    std::array::from_fn(|i| f32::from_bits(w[i]))
}

/// The mission's world frames recorded after the load (`[fe] D`): those with SEALs, in order.
pub fn read(log: &str) -> Vec<Frame> {
    let mut out: Vec<Frame> = vec![];
    let mut after = false;
    for l in log.lines() {
        if l.starts_with("[fe] D ") {
            after = true;
            continue;
        }
        if !after {
            continue;
        }
        let mut it = l.split_ascii_whitespace();
        match (it.next(), it.next()) {
            (Some("[ms]"), Some("W")) => {
                let Some(n) = it.next().and_then(|s| s.parse().ok()) else { continue };
                let Some(w) = words(&mut it, 16 + 36) else { continue };
                let mut params = [0u8; 0x90];
                for (i, x) in w[16..].iter().enumerate() {
                    params[4 * i..4 * i + 4].copy_from_slice(&x.to_le_bytes());
                }
                out.push(Frame {
                    frame_number: n,
                    matrix: m16(&w),
                    params,
                    seals: vec![],
                });
            }
            (Some("[ms]"), Some("N")) => {
                let (Some(name), Some(model)) = (it.next(), it.next()) else { continue };
                let Some(w) = words(&mut it, 16) else { continue };
                if let Some(f) = out.last_mut() {
                    f.seals.push(Seal {
                        name: name.into(),
                        model: model.into(),
                        matrix: m16(&w),
                        tree: vec![],
                    });
                }
            }
            (Some("[ms]"), Some("T")) => {
                let (Some(d), Some(name), Some(a)) = (it.next(), it.next(), it.next()) else { continue };
                let Some(w) = words(&mut it, 16) else { continue };
                if let Some(s) = out.last_mut().and_then(|f| f.seals.last_mut()) {
                    s.tree.push((d.parse().unwrap_or(0), name.into(), a == "1", m16(&w)));
                }
            }
            _ => {}
        }
    }
    // the load screen's frames (the menu's world, no SEAL) are not the mission's
    out.retain(|f| !f.seals.is_empty());
    out
}

/// The record's tree over a made SEAL's node tree: every node's matrix by its path of names (the
/// record's tree holds what this side does not make -- the weapons LoadVehicle hangs on the hands,
/// `pistol` under a hand -- which are counted, not drawn). (nodes posed, this side's nodes the
/// record lacks, the record's nodes this side lacks).
pub fn apply_tree(node: &mut gamez::node::Node, tree: &[(usize, String, bool, [f32; 16])]) -> Result<(usize, usize, usize), String> {
    use std::collections::HashMap;
    let mut by_path: HashMap<Vec<String>, [f32; 16]> = HashMap::new();
    let mut stack: Vec<String> = vec![];
    for (d, name, _, m) in tree {
        stack.truncate(*d);
        stack.push(name.clone());
        by_path.entry(stack.clone()).or_insert(*m);
    }
    fn walk(n: &mut gamez::node::Node, path: &mut Vec<String>, by: &HashMap<Vec<String>, [f32; 16]>, hit: &mut usize, miss: &mut usize) {
        path.push(String::from_utf8_lossy(&n.name).into_owned());
        match by.get(path) {
            Some(m) => {
                n.set_matrix(m);
                n.unknown = false;
                *hit += 1;
            }
            None => *miss += 1,
        }
        for c in &mut n.children {
            walk(c, path, by, hit, miss);
        }
        path.pop();
    }
    let (mut hit, mut miss) = (0, 0);
    walk(node, &mut vec![], &by_path, &mut hit, &mut miss);
    if hit == 0 {
        return Err("no node of the record's tree".into());
    }
    Ok((hit, miss, tree.len() - hit))
}
