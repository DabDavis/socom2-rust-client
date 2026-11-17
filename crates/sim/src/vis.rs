//! Lane S11: how well an AI sees a target through its finished sensor ray -- the visibility score
//! (ai_target.cpp's func_0060AA20, OVL2 0x60AA20: SOCOM 1's CSealCtrl::ComputeVisibility), its parts
//! -- what is left of the line of sight past the ray's hits (func_0060B120), the perception's six
//! factors scored per range band (ai_perception.cpp's CAiPerception: SetRange, Compute, the weights
//! every constructor normalises in place) -- and CSealCtrl::SensorTick's blend of the score into the
//! target's visibility by the time the ray waited, seen at the threshold.
//!
//! Held to the port's `[ai] <id> V` lines (socom-port lane S11: one per func_0060AA20 call on a traced
//! AI -- the target's flags and visibility on entry, the ray's age, the answer, the viewer's
//! visual_sens; func_0060B120's answer and the ray's hits with their material, node, SEAL and whether
//! the node is the target's; SetRange's range and the perception's maximum; the band, valid bits,
//! factors, Compute's answer and the band's weights; the light's inputs; the line visibility; the
//! mission's vision words; the fog's visibility).
//!
//! Refused: a volumetric hit (its share is a random draw: Rfloat), the light (EntityLight: the AI
//! map's shadow, the world's lights -- the record's factor 3 is taken), the line visibility (the AI
//! maps' ComputeLineVisibility: the record's factor 5), the fog's visibility (the camera's
//! GetFogVisibility: the record's), the target's stance (factor 4: the record's).
use crate::material::Materials;
use crate::record::hexf;

/// s_curves: per factor and band, the response's value at zero, at full, and the factor's scale.
pub const CURVES: [[[f32; 3]; 4]; 6] = [
    [[6.0, 0.0, 1.0], [0.0, 1.0, 1.0], [0.0, 1.0, 1.0], [0.0, 1.0, 1.0]],
    [[1.0, 3.0, 0.02], [0.0, 5.0, 0.02], [-0.5, 1.5, 0.02], [-0.5, 0.5, 0.02]],
    [[0.5, 1.5, 1.0], [0.0, 1.0, 1.0], [0.0, 1.0, 1.0], [0.0, 1.0, 1.0]],
    [[0.5, 1.0, 1.0], [0.5, 1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]],
    [[0.5, 1.0, 1.0], [0.0, 1.0, 1.0], [-1.0, 0.5, 1.0], [-1.0, 0.5, 1.0]],
    [[-1.5, 1.0, 1.0], [-1.5, 1.0, 1.0], [-1.5, 0.5, 1.0], [-1.5, 0.0, 1.0]],
];

/// s_weights as the image holds them, before any CAiPerception is made.
pub const WEIGHTS0: [[f32; 7]; 4] = [
    [1.0, 1.0, 1.0, 0.1, 0.0, 0.5, 1.1],
    [0.75, 0.75, 0.5, 0.25, 0.1, 0.5, 1.0],
    [0.25, 0.35, 0.25, 0.25, 0.1, 0.75, 1.0],
    [0.25, 0.25, 0.25, 0.25, 0.1, 0.75, 1.0],
];

/// s_bands: the near band's reach, then the far bands' share thresholds.
pub const BANDS: [f32; 3] = [100.0, 0.7, 0.3];

/// CAiPerception::NormalizeWeights: each band's six weights divided by their sum (the seventh, the
/// score's scale, untouched), in place.
pub fn normalize(w: &mut [[f32; 7]; 4]) {
    for row in w.iter_mut() {
        let mut sum = 0.0f32;
        for x in row.iter().take(6) {
            sum += *x;
        }
        let inv = 1.0f32 / sum;
        for x in row.iter_mut().take(6) {
            *x *= inv;
        }
    }
}

/// The weights after `n` constructors (each normalises them once).
pub fn weights_after(n: usize) -> [[f32; 7]; 4] {
    let mut w = WEIGHTS0;
    for _ in 0..n {
        normalize(&mut w);
    }
    w
}

/// The weights' fixed point: in single precision two normalisations reach it, and a mission has made
/// thousands of perceptions before its first sensor ray.
pub fn weights() -> [[f32; 7]; 4] {
    let mut w = WEIGHTS0;
    loop {
        let before = w;
        normalize(&mut w);
        if before == w {
            return w;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Perception {
    pub band: u8,
    pub factor: [f32; 6],
    pub valid: u32,
}

impl Perception {
    /// The constructor's band (2) and no factor valid.
    pub fn new() -> Perception {
        Perception {
            band: 2,
            factor: [0.0; 6],
            valid: 0,
        }
    }

    pub fn set_factor(&mut self, i: usize, v: f32) {
        self.factor[i] = v;
        self.valid |= 1 << i;
    }

    /// CAiPerception::SetRange: the range's share of the maximum (`max`, `inv`: s_maxRange,
    /// s_invMaxRange) -- within the near band's reach the range over it, band 0 -- its band, factor 0.
    pub fn set_range(&mut self, range: f32, max: f32, inv: f32) {
        let mut x = (max - range) * inv;
        let band = if range <= BANDS[0] {
            x = range / BANDS[0];
            0
        } else if !(x < BANDS[1]) {
            1
        } else if !(x < BANDS[2]) {
            2
        } else {
            3
        };
        self.band = band;
        self.set_factor(0, x);
    }

    /// CAiPerception::Compute with the band's weights.
    pub fn compute(&self, w: &[[f32; 7]; 4]) -> f32 {
        let mut m = [1.0f32; 7];
        let f = &self.factor;
        if f[1] <= 0.1 && f[4] < 1.0 && f[5] <= 0.25 && f[2] <= 0.5 {
            m[6] = 0.25;
            m[0] = 0.5;
        } else if !(f[2] < 1.0) {
            m[6] = 2.0 * f[2];
        }
        if self.band == 0 && 1.0 == f[5] {
            m[6] = 1000.0;
        }
        let b = self.band as usize & 3;
        let mut sum = 0.0f32;
        for i in 0..6 {
            if (1 << i) & self.valid != 0 {
                let c = &CURVES[i][b];
                let x = f[i] * c[2];
                let wi = c[0] * (1.0 - x) + c[1] * x;
                sum += m[i] * (wi * w[b][i]);
            }
        }
        let mut r = sum * w[b][6];
        if !(r <= 0.0) {
            r *= m[6];
        }
        r
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hit {
    pub pos: [f32; 3],
    /// the polygon's material byte (-1 none)
    pub material: i32,
    pub node: String,
    /// the SEAL the node is part of (CZSealBody::GetSeal; 0 none)
    pub seal: u32,
    /// the node the target's own or under it (NodeUnder)
    pub under: bool,
}

/// func_0060B120: what is left of the line of sight past the ray's hits (tail first, near to far:
/// SortNearToFar's squared distances) -- the target's own node ends the walk, a SEAL's body passes, an
/// opaque material takes its opacity (held within 0..1) off. A volumetric material's share is a random
/// draw: refused.
pub fn line_left(tail: [f32; 3], hits: &[Hit], mats: &Materials) -> Result<f32, &'static str> {
    let n = hits.len();
    let mut dist = vec![0f32; n];
    for (i, h) in hits.iter().enumerate() {
        let d = [h.pos[0] - tail[0], h.pos[1] - tail[1], h.pos[2] - tail[2]];
        dist[i] = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if n > 1 {
        // qsort is not stable (the host's and MSL's need not order a tie alike): a tie between hits the
        // walk tells apart -- material, SEAL, the target's node -- is refused; alike, either order answers
        idx.sort_by(|&a, &b| dist[a].partial_cmp(&dist[b]).unwrap_or(std::cmp::Ordering::Equal));
        let key = |h: &Hit| (h.material, h.seal, h.under);
        if idx
            .windows(2)
            .any(|p| dist[p[0]] == dist[p[1]] && key(&hits[p[0]]) != key(&hits[p[1]]))
        {
            return Err("two unlike hits at one distance (qsort's order)");
        }
    }
    let mut vis = 1.0f32;
    for &k in &idx {
        if !(vis > 0.0) {
            break;
        }
        let h = &hits[k];
        if h.under {
            break;
        }
        let mi = mats.of_poly(h.material.max(0) as u32);
        let m = mats.ex(mi);
        if h.seal != 0 {
            continue;
        }
        if !m.volumetric {
            let t = m.opacity.clamp(0.0, 1.0);
            vis -= t;
        } else {
            return Err("a volumetric hit (its share a random draw)");
        }
    }
    Ok(vis.clamp(0.0, 1.0))
}

/// CSealCtrl::SensorTick's blend: the score times the ray's age added to the visibility, held within
/// (lo, hi), seen at `seen`. (m_aware, m_visibility, seen).
pub fn blend(x: f32, age: f32, vis: f32, lo: f32, hi: f32, seen: f32) -> (f32, f32, bool) {
    let mut v = x * age + vis;
    if v < lo {
        v = lo;
    }
    if v > hi {
        v = hi;
    }
    (x, v, v >= seen)
}

/// The OVL2 constants SensorTick reads: the visibility's limits (0x650998, 0x65099C), the seen
/// threshold (0x650990), the perception's least maximum range (0x650A48).
#[derive(Clone, Copy, Debug)]
pub struct Consts {
    pub lo: f32,
    pub hi: f32,
    pub seen: f32,
    pub min_range: f32,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let w = |va: u32| zsealetc.at(va, 4).map(|b| f32::from_le_bytes(<[u8; 4]>::try_from(b).unwrap()));
        Some(Consts {
            lo: w(0x0065_0998)?,
            hi: w(0x0065_099C)?,
            seen: w(0x0065_0990)?,
            min_range: w(0x0065_0A48)?,
        })
    }
}

/// One `[ai] <id> V` line.
#[derive(Clone, Debug, Default)]
pub struct VisCall {
    pub frame: usize,
    pub viewer: u32,
    pub target: u32,
    pub flags: u32,
    pub vis: f32,
    pub age: f32,
    pub r: f32,
    pub sens: f32,
    pub b120: f32,
    /// the ray: tail, tip, hits (None: no DiIntersect)
    pub ray: Option<([f32; 3], [f32; 3], Vec<Hit>)>,
    pub range: f32,
    pub max: f32,
    pub inv: f32,
    /// band, valid, factors, Compute's answer, the band's weights (None: not computed)
    pub perc: Option<(Perception, f32, [f32; 7])>,
    pub fog_words: Vec<f32>,
    pub fog_vis: Option<f32>,
}

pub fn calls(log: &str) -> Vec<VisCall> {
    let mut v = Vec::new();
    let mut frame = 0usize;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        if t.get(1) != Some(&"V") {
            continue;
        }
        let p = || -> Option<VisCall> {
            let f = |i: usize| {
                let x = *t.get(i)?;
                match x.trim_start_matches('-') {
                    "inf" => Some(if x.starts_with('-') { f32::NEG_INFINITY } else { f32::INFINITY }),
                    "nan" => Some(f32::NAN),
                    _ => hexf(x),
                }
            };
            let at = |k: &str| t.iter().position(|x| *x == k);
            let mut c = VisCall {
                frame,
                viewer: t.first()?.parse().ok()?,
                target: t.get(2)?.parse().ok()?,
                flags: u32::from_str_radix(t.get(at("fl")? + 1)?, 16).ok()?,
                vis: f(at("vis")? + 1)?,
                age: f(at("age")? + 1)?,
                r: f(at("r")? + 1)?,
                sens: f(at("sens")? + 1)?,
                b120: f(at("b")? + 1)?,
                ..Default::default()
            };
            let d = at("di")?;
            if t.get(d + 1)? != &"-" {
                let n: usize = t.get(d + 1)?.parse().ok()?;
                let tail = [f(d + 2)?, f(d + 3)?, f(d + 4)?];
                let tip = [f(d + 5)?, f(d + 6)?, f(d + 7)?];
                let mut hits = Vec::with_capacity(n);
                let mut k = d + 8;
                for _ in 0..n {
                    if t.get(k)? != &"h" {
                        return None;
                    }
                    hits.push(Hit {
                        pos: [f(k + 1)?, f(k + 2)?, f(k + 3)?],
                        material: t.get(k + 4)?.parse().ok()?,
                        node: t.get(k + 5)?.to_string(),
                        seal: t.get(k + 6)?.parse().ok()?,
                        under: t.get(k + 7)? == &"1",
                    });
                    k += 8;
                }
                c.ray = Some((tail, tip, hits));
            }
            let rg = at("rg")?;
            c.range = f(rg + 1)?;
            c.max = f(rg + 2)?;
            c.inv = f(rg + 3)?;
            let p = rg + 4;
            if t.get(p)? != &"p" {
                return None;
            }
            if t.get(p + 1)? != &"-" {
                let mut q = Perception {
                    band: t.get(p + 1)?.parse().ok()?,
                    valid: u32::from_str_radix(t.get(p + 2)?, 16).ok()?,
                    ..Default::default()
                };
                for i in 0..6 {
                    q.factor[i] = f(p + 3 + i)?;
                }
                let comp = f(p + 9)?;
                let mut w = [0f32; 7];
                for (i, x) in w.iter_mut().enumerate() {
                    *x = f(p + 11 + i)?;
                }
                c.perc = Some((q, comp, w));
            }
            let fg = at("fg")?;
            c.fog_words = (0..12).filter_map(|i| f(fg + 1 + i)).collect();
            let fv = at("fv")?;
            c.fog_vis = f(fv + 1);
            Some(c)
        };
        if let Some(c) = p() {
            v.push(c);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_fixed_after_two() {
        assert_ne!(weights_after(1), weights_after(2));
        assert_eq!(weights_after(2), weights_after(3));
        assert_eq!(weights(), weights_after(2));
    }
}
