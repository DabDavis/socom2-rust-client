//! The particle buffer's pass (zparticle_buf.cpp, SOCOM 1's names): `DrawPrep`, `DrawRange`,
//! `DrawFlush` and `Draw` -- CAlpha::Render draws the translucent objects in their depth order
//! between ranges of the buffered particles -- and `BufferElement::Draw`, a billboard's sprite.
//!
//! What `Particle::Render` buffers (each live instance's colour, size, texture and distance) is
//! tick state: the sources' emitters, their RNG and ages. The frame takes it from the port's
//! record (`[ms] Pe`, socom-port's port_trace_mstart.cpp), element by element in buffer order;
//! everything after it -- the sort, the projection, the tint, the altitude fog, the packets -- is
//! computed here. Refused: a source drawn rotated, streaked or flat on XZ (none in M51's record).

use super::*;

/// One element of `Particle::buffer` (zparticle.h's BufferElement) with what its draw reads of
/// its instance and source.
#[derive(Clone, Debug)]
pub struct PElem {
    /// The source's `m_drawType` (PARTICLE_TYPE: 0 billboard, 1 rotated, 2 XZ, 3 streaked).
    pub draw_type: i32,
    /// The source's `m_tint` (`CVisual::m_lightTint`'s index).
    pub tint: i32,
    /// The element's texture (a world texture id: library << 16 | index), none for an untextured one.
    pub tex: Option<u32>,
    pub color: [f32; 4],
    pub scale: f32,
    /// `m_depth`: the distance squared from the camera (the sort's key).
    pub depth: f32,
    /// The instance's m_10 (a streak's start; a rotated one's angle and spin) and m_pos.
    pub m10: [f32; 4],
    pub pos: [f32; 4],
    /// The source's `m_streakLen`, `m_streakFade` (a streaked draw reads them; `None`: not known).
    pub streak: Option<[f32; 2]>,
}

/// VU0's micro program at 0 (the altitude fog of one point, `vcallms 0x0`): vf20 the point (its w
/// the projection's word), vf17/vf18 the camera's `m_vuFogAlt`; the answer vf14's x word. The
/// game's own microcode on an interpreter -- the caller's (pkt has no VU).
pub trait FogProgram {
    fn fog(&mut self, vf20: [u32; 4], vf17: [u32; 4], vf18: [u32; 4]) -> u32;
}

/// libvu0's `ftoi` as the port's vu0.c has it: truncation, saturated, NaN 0.
fn ftoi(f: f32) -> i32 {
    if f >= 2147483648.0 {
        0x7FFF_FFFF
    } else if f <= -2147483648.0 {
        i32::MIN
    } else if f.is_nan() {
        0
    } else {
        f as i32
    }
}

/// `sceVu0RotTransPers(out, m, in, 0)` (the port's vu0.c): ACC lane by lane in x, y, z, w order,
/// divided by w (xyz), each lane times 16 to an integer.
fn rot_trans_pers(m: &[[f32; 4]; 4], v: [f32; 4]) -> [i32; 4] {
    let mut r = [0f32; 4];
    for i in 0..4 {
        let mut acc = m[0][i] * v[0];
        acc += m[1][i] * v[1];
        acc += m[2][i] * v[2];
        r[i] = acc + m[3][i] * v[3];
    }
    let q = 1.0f32 / r[3];
    r[0] *= q;
    r[1] *= q;
    r[2] *= q;
    r.map(|x| ftoi(x * 16.0))
}

/// zparticle_buf.cpp's zqsort over the elements' indices by `bufferPtrCompare` (the depths'
/// difference's bits as an int): the explicit-stack quicksort, median of three, the insertion sort
/// after -- transcribed, ties land where the game's land.
fn zqsort(a: &mut [usize], depth: &[f32]) {
    let cmp = |x: usize, y: usize| (depth[x] - depth[y]).to_bits() as i32;
    let n = a.len() as i32;
    let mut stack: Vec<(i32, i32)> = vec![];
    let (mut lo, mut hi) = (0i32, n - 1);
    let (mut i, mut j);
    loop {
        loop {
            j = hi;
            i = lo;
            if j <= i + 8 {
                break;
            }
            let pm = ((lo + hi) >> 1) as usize;
            let pl = lo as usize;
            if cmp(a[pl], a[pm]) > 0 {
                a.swap(pl, pm);
            }
            let ph = hi as usize;
            if cmp(a[pl], a[ph]) > 0 {
                a.swap(pl, ph);
            }
            if cmp(a[pm], a[ph]) > 0 {
                a.swap(pm, ph);
            }
            let pivot = a[pm];
            i += 1;
            j -= 1;
            loop {
                while cmp(a[i as usize], pivot) < 0 {
                    i += 1;
                }
                while cmp(a[j as usize], pivot) > 0 {
                    j -= 1;
                }
                if i > j {
                    break;
                }
                a.swap(i as usize, j as usize);
                i += 1;
                j -= 1;
                if i > j {
                    break;
                }
            }
            if lo + hi < i + j {
                stack.push((lo, j));
                lo = i;
            } else {
                stack.push((i, hi));
                hi = j;
            }
        }
        match stack.pop() {
            Some((l, h)) => {
                lo = l;
                hi = h;
            }
            None => break,
        }
    }
    for i in 1..n as usize {
        let mut j = i;
        let t = a[j];
        loop {
            let p = a[j - 1];
            if cmp(p, t) <= 0 {
                break;
            }
            a[j] = p;
            j -= 1;
            if j == 0 {
                break;
            }
        }
        a[j] = t;
    }
}

impl<'a> Frame<'a> {
    /// `DrawPrep` / `Draw`'s head: with particles buffered, a packet of ten VIF FLUSHes kicked
    /// (its tag's address word the stale 0x19191919 the original writes), the elements sorted by
    /// depth and the cursor set on the last. The cursor (`pParticleBuf`) as an index + 1 (0 is
    /// "before the first").
    pub(super) fn particles_prep(&mut self) -> Option<f32> {
        if self.particles.is_empty() {
            return None;
        }
        let p = self.spr.get_packet(false);
        self.spr.set(p, q([0x1000_000A, 0x1919_1919, 0, 0]));
        for i in 1..=10 {
            self.spr.set(p + i, q([0x1100_0000, 0, 0, 0]));
        }
        self.spr.fifo_kick(p, 11);
        let depth: Vec<f32> = self.particles.iter().map(|e| e.depth).collect();
        let mut order: Vec<usize> = (0..self.particles.len()).collect();
        zqsort(&mut order, &depth);
        self.porder = order;
        self.pcursor = self.porder.len();
        Some(self.particles[self.porder[self.pcursor - 1]].depth)
    }

    /// `DrawPrep()`: its depth, -1 past the first, 0 with nothing buffered.
    pub(super) fn draw_prep(&mut self) -> f32 {
        self.particles_prep().unwrap_or(0.0)
    }

    /// `DrawRange(depth, end)`: the buffered elements drawn, last first, while the depth stays
    /// beyond `end`; the next element's depth (-1 past the first).
    pub(super) fn draw_range(&mut self, mut depth: f32, end: f32) -> R<f32> {
        self.plast = None;
        while depth > end && self.pcursor > 0 {
            let e = self.porder[self.pcursor - 1];
            self.draw_element(e)?;
            depth = self.particles[e].depth;
            self.pcursor -= 1;
        }
        self.plast = None;
        Ok(depth)
    }

    /// `DrawFlush()`: every buffered element left drawn, last first.
    pub(super) fn draw_flush(&mut self) -> R<()> {
        self.plast = None;
        while self.pcursor > 0 {
            let e = self.porder[self.pcursor - 1];
            self.draw_element(e)?;
            self.pcursor -= 1;
        }
        self.plast = None;
        Ok(())
    }

    /// `Draw()`: DrawPrep's body, then DrawFlush's.
    pub(super) fn draw_all(&mut self) -> R<()> {
        self.particles_prep();
        self.draw_flush()
    }

    fn draw_element(&mut self, e: usize) -> R<()> {
        // zparticle.h's PT_BILLBOARD 0, PT_ROTATED 1, PT_XZ 2, PT_STREAKED 3 (lane M8: type 2 was
        // drawn as DrawRotated -- waterspray's second source and wake01 lie in the ground plane)
        match self.particles[e].draw_type {
            0 => self.draw_billboard(e),
            1 => self.draw_rotated(e),
            2 => self.draw_xz(e),
            3 => self.draw_streaked(e),
            t => Err(format!("a particle source drawn as type {t}")),
        }
    }

    /// The camera's world-to-screen (`m_mtx->m`: the frame block's tag_FrameSetup matrix).
    fn w2screen(&self) -> [[f32; 4]; 4] {
        let fw = &self.cam.frame[8..24];
        std::array::from_fn(|r| std::array::from_fn(|c| f32::from_bits(fw[4 * r + c])))
    }

    /// func_003B7590 / func_003B59A0 (the port's C): the colour tinted by the source's light tint
    /// (with the tint switch up: each of x, y, z the tint's lane times the colour's x, y, z and the
    /// tint's z, summed in that order), then the lens scale (xyz times, plus its w); w the colour's.
    fn particle_color(&self, el: &PElem) -> R<[f32; 4]> {
        let tint = *self.st.light_tint.get(el.tint as usize).ok_or("a particle source's tint past the four")?;
        let mut c = el.color;
        if self.st.tint {
            let (x, y, z) = (c[0], c[1], c[2]);
            for k in 0..3 {
                let mut acc = tint[k] * x;
                acc += tint[k] * y;
                acc += tint[k] * z;
                c[k] = acc + tint[k] * tint[2];
            }
        }
        for k in 0..3 {
            c[k] *= self.st.lens[k];
        }
        for k in 0..3 {
            c[k] += self.st.lens[3];
        }
        Ok(c)
    }

    /// VU0's altitude fog of the point (its w the projection's word).
    fn particle_fog(&mut self, p: [f32; 4], w: i32) -> R<u32> {
        let vf20 = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits(), w as u32];
        let fa = self.cam.vu_fog_alt;
        let prog = self.fog_prog.as_mut().ok_or("the particles' altitude fog: no VU0 to run it on")?;
        Ok(prog.fog(vf20, fa[0].map(f32::to_bits), fa[1].map(f32::to_bits)))
    }

    /// The texture's select referenced at `p` when it is not the last one's: the cursor after.
    fn particle_select(&mut self, p: u32, tex: u32) -> R<u32> {
        if self.plast == Some(tex) {
            return Ok(p);
        }
        self.plast = Some(tex);
        let t = self.world.texture(self.assets, tex).ok_or("a particle's texture not loaded")?;
        let n = t.select_qwc as u32;
        self.spr.set(p, [Word::V(n | 0x3000_0000), Word::P(Ptr::TexBlock { tex, off: 16 }), Word::V(0x1100_0000), Word::V(n | 0x5000_0000)]);
        Ok(p + 1)
    }

    /// `BufferElement::DrawRotated(m)` (lane M7): the centre through the view (z kept to 16 bits,
    /// nothing nearer than 10), the half-size the scale over w times the view-to-screen's first
    /// diagonal word, turned by the instance's angle (m_10's x: cosf, sinf) into two screen offsets;
    /// the four corners the centre plus the offsets a quarter-turn apart, each off the 16000-0xC180
    /// square (or z < 1000) dropping the particle; the altitude fog into each corner's w; two
    /// textured triangles (0, 2, 3) and (0, 1, 2), one colour.
    fn draw_rotated(&mut self, e: usize) -> R<()> {
        let el = self.particles[e].clone();
        let p0 = self.spr.get_packet(true);
        self.spr.packet = p0;
        let m = self.w2screen();
        let mut out = rot_trans_pers(&m, [el.pos[0], el.pos[1], el.pos[2], 1.0]);
        out[2] >>= 4;
        if out[2] < 10 {
            return Ok(());
        }
        let s = 256.0f32 * el.scale / out[3] as f32;
        let r = s * self.cam.v2screen[0];
        let angle = el.m10[0];
        let (cs, sn) = (angle.cos(), angle.sin());
        // (int) of a float as the host's cvttss2si: NaN or out of range the indefinite 0x80000000
        // (an angle word that is NaN puts every corner off the screen: the particle not drawn)
        let cvt = |f: f32| if f.is_nan() || f >= 2147483648.0 || f < -2147483648.0 { i32::MIN } else { f as i32 };
        let dx = cvt(r * cs);
        let dy = cvt(r * sn);
        let fogw = out[3];
        let (ox, oy) = (out[0] as f32, out[1] as f32);
        let (fdx, fdy) = (dx as f32 * 1.0f32, dy as f32 * 1.0f32);
        let z = out[2] << 4;
        let corners = [
            [cvt(ox + fdx), cvt(oy + fdy)],
            [cvt(ox - fdy), cvt(oy + fdx)],
            [cvt(ox - fdx), cvt(oy - fdy)],
            [cvt(ox + fdy), cvt(oy - fdx)],
        ];
        for c in &corners {
            if z < 1000 || c[0] < 16000 || c[0] > 0xC180 || c[1] < 16000 || c[1] > 0xC180 {
                return Ok(());
            }
        }
        let fog = self.particle_fog(el.pos, fogw)?;
        if std::env::var_os("MSTART_PTRACE").is_some() {
            eprintln!("[prot] e {e} out {:x?} corners {:x?} dx {dx} dy {dy} angle {:08x}", out, corners, angle.to_bits());
        }
        let tex = el.tex.ok_or("a rotated particle with no texture")?;
        let mut p = self.particle_select(p0, tex)?;
        let tag = p;
        p += 1;
        self.spr.set(p, q([0x0000_8006, 0x3039_C000, 0x412, 0]));
        p += 1;
        let c = self.particle_color(&el)?;
        let ci = c.map(ftoi).map(|x| x as u32);
        let qf = 1.0f32 / out[2] as f32;
        let qb = qf.to_bits();
        let pt = |k: usize| q([corners[k][0] as u32, corners[k][1] as u32, z as u32, fog]);
        let verts: [(Q, usize); 6] = [
            (q([0, 0, qb, 0]), 0),
            (q([qb, qb, qb, 0]), 2),
            (q([qb, 0, qb, 0]), 3),
            (q([0, 0, qb, 0]), 0),
            (q([0, qb, qb, 0]), 1),
            (q([qb, qb, qb, 0]), 2),
        ];
        for (st, k) in verts {
            self.spr.set(p, st);
            self.spr.set(p + 1, q(ci));
            self.spr.set(p + 2, pt(k));
            p += 3;
        }
        let qwc = p - tag - 1;
        self.spr.set(tag, q([qwc | 0x1000_0000, 0, 0x1100_0000, qwc | 0x5000_0000]));
        self.spr.kick(p, false);
        Ok(())
    }

    /// `BufferElement::DrawXZ(m)`: a particle lying in the ground plane -- its centre through the
    /// view (z kept to 16 bits, nothing nearer than 1000 or near the range's edges), the altitude
    /// fog there; its four corners the scale either way along x and z, each through the view and
    /// tested (OffScreen, on the unshifted z); two textured triangles (0, 2, 3) and (0, 1, 2) at the
    /// tinted colour, the fourth vertex at the element's own colour (`(float *)this`).
    fn draw_xz(&mut self, e: usize) -> R<()> {
        let el = self.particles[e].clone();
        let p0 = self.spr.get_packet(true);
        self.spr.packet = p0;
        let m = self.w2screen();
        let mut out = rot_trans_pers(&m, [el.pos[0], el.pos[1], el.pos[2], 1.0]);
        out[2] >>= 4;
        if out[2] < 1000 || out[0] < 16000 || out[0] > 0xC180 || out[1] < 16000 || out[1] > 0xC180 {
            return Ok(());
        }
        let fogw = out[3];
        let (x, y, z, s) = (el.pos[0], el.pos[1], el.pos[2], el.scale);
        let corners = [[x - s, y, z - s, 1.0], [x + s, y, z - s, 1.0], [x + s, y, z + s, 1.0], [x - s, y, z + s, 1.0]];
        let mut pts = [[0i32; 4]; 4];
        for (k, c) in corners.iter().enumerate() {
            let p = rot_trans_pers(&m, *c);
            if p[2] < 1000 || p[0] < 16000 || p[0] > 0xC180 || p[1] < 16000 || p[1] > 0xC180 {
                return Ok(());
            }
            pts[k] = p;
        }
        let fog = self.particle_fog(el.pos, fogw)?;
        let tex = el.tex.ok_or("an XZ particle with no texture")?;
        let mut p = self.particle_select(p0, tex)?;
        let tag = p;
        p += 1;
        self.spr.set(p, q([0x0000_8006, 0x3039_C000, 0x412, 0]));
        p += 1;
        let c = self.particle_color(&el)?;
        let ci = q(c.map(ftoi).map(|x| x as u32));
        let own = q(el.color.map(ftoi).map(|x| x as u32));
        let qf = 1.0f32 / out[2] as f32;
        let qb = qf.to_bits();
        let pt = |k: usize| q([pts[k][0] as u32, pts[k][1] as u32, pts[k][2] as u32, fog]);
        let verts: [(Q, Q, usize); 6] = [
            (q([0, 0, qb, 0]), ci, 0),
            (q([qb, qb, qb, 0]), ci, 2),
            (q([qb, 0, qb, 0]), ci, 3),
            (q([0, 0, qb, 0]), own, 0),
            (q([0, qb, qb, 0]), ci, 1),
            (q([qb, qb, qb, 0]), ci, 2),
        ];
        for (st, col, k) in verts {
            self.spr.set(p, st);
            self.spr.set(p + 1, col);
            self.spr.set(p + 2, pt(k));
            p += 3;
        }
        let qwc = p - tag - 1;
        self.spr.set(tag, q([qwc | 0x1000_0000, 0, 0x1100_0000, qwc | 0x5000_0000]));
        self.spr.kick(p, false);
        Ok(())
    }

    /// `BufferElement::DrawStreaked(m)`: a streak from the instance's last position (m_10) to
    /// its position -- both through the view (z kept to 16 bits, nothing nearer than 1000), nothing
    /// when they are one point; the screen direction made unit (straight up when too short), the
    /// head pushed out by the size, the tail back by the size times the source's streak length,
    /// the half-width across; nothing near the 16-bit range's edges; z halfway; the altitude fog
    /// at the head; two textured triangles, the tail's colour faded by the source's m_streakFade.
    fn draw_streaked(&mut self, e: usize) -> R<()> {
        let el = self.particles[e].clone();
        let p0 = self.spr.get_packet(true);
        self.spr.packet = p0;
        let (pos, last) = (el.pos, el.m10);
        if pos[0] == last[0] && pos[1] == last[1] && pos[2] == last[2] {
            return Ok(());
        }
        let m = self.w2screen();
        let mut head = rot_trans_pers(&m, [pos[0], pos[1], pos[2], 1.0]);
        head[2] >>= 4;
        if head[2] < 1000 {
            return Ok(());
        }
        let mut tail = rot_trans_pers(&m, [last[0], last[1], last[2], 1.0]);
        tail[2] >>= 4;
        if tail[2] < 1000 {
            return Ok(());
        }
        let [streak, fade] = el.streak.ok_or("a streaked particle's source (m_streakLen, m_streakFade) not in the record")?;
        let mut size = 256.0f32 * el.scale / head[3] as f32;
        size *= self.cam.v2screen[0];
        let mut dx = (head[0] - tail[0]) as f32;
        let mut dy = (head[1] - tail[1]) as f32;
        let mut len = dx * dx + dy * dy;
        if len < 0.00001 {
            dy = -1.0;
        } else {
            len = len.sqrt();
            len = 1.0 / len;
            dx *= len;
            dy *= len;
        }
        head[0] = (head[0] as f32 + dx * size) as i32;
        head[1] = (head[1] as f32 + dy * size) as i32;
        tail[0] = (tail[0] as f32 - dx * (streak * size)) as i32;
        tail[1] = (tail[1] as f32 - dy * (streak * size)) as i32;
        let ex = (dy * size) as i32;
        let ey = (-size * dx) as i32;
        let out = |lo: i32, hi: i32, d: i32| if lo < hi { lo - d <= 16000 || hi + d >= 0xC180 } else { hi - d <= 16000 || lo + d >= 0xC180 };
        if out(tail[0], head[0], ex) || out(tail[1], head[1], ey) {
            return Ok(());
        }
        let mut z = (tail[2] as f32 + 0.5f32 * (head[2] - tail[2]) as f32) as i32;
        let fog = self.particle_fog(pos, head[3])?;
        let tex = el.tex.ok_or("a streaked particle with no texture")?;
        let mut p = self.particle_select(p0, tex)?;
        let tag = p;
        p += 1;
        self.spr.set(p, q([0x0000_8006, 0x3039_C000, 0x412, 0]));
        p += 1;
        let c = self.particle_color(&el)?;
        let mut c2 = c;
        c2[3] *= fade;
        let qf_ = 1.0f32 / z as f32;
        z <<= 4;
        let (ci, c2i) = (c.map(ftoi).map(|x| x as u32), c2.map(ftoi).map(|x| x as u32));
        let qb = qf_.to_bits();
        let z = z as u32;
        let xy = |x: i32, y: i32| q([x as u32, y as u32, z, fog]);
        let verts: [(Q, [u32; 4], Q); 6] = [
            (q([0, 0, qb, 0]), c2i, xy(tail[0] - ex, tail[1] - ey)),
            (q([qb, qb, qb, 0]), ci, xy(head[0] + ex, head[1] + ey)),
            (q([qb, 0, qb, 0]), c2i, xy(tail[0] + ex, tail[1] + ey)),
            (q([0, 0, qb, 0]), c2i, xy(tail[0] - ex, tail[1] - ey)),
            (q([0, qb, qb, 0]), ci, xy(head[0] - ex, head[1] - ey)),
            (q([qb, qb, qb, 0]), ci, xy(head[0] + ex, head[1] + ey)),
        ];
        for (st, col, pt) in verts {
            self.spr.set(p, st);
            self.spr.set(p + 1, q(col));
            self.spr.set(p + 2, pt);
            p += 3;
        }
        let qwc = p - tag - 1;
        self.spr.set(tag, q([qwc | 0x1000_0000, 0, 0x1100_0000, qwc | 0x5000_0000]));
        self.spr.kick(p, false);
        Ok(())
    }

    /// `BufferElement::Draw(m)`: the instance's position through the camera's world-to-screen
    /// (`m_mtx->m`: the frame block's), nearer than z 10 or a sprite off the 16-bit range not
    /// drawn; its half-size the scale over w times the view-to-screen diagonal; the colour tinted
    /// (func_003B7590 / func_003B59A0) and its altitude fog from VU0; a sprite with or without its
    /// texture, the texture's select referenced first when it changes.
    fn draw_billboard(&mut self, e: usize) -> R<()> {
        let el = self.particles[e].clone();
        let p0 = self.spr.get_packet(true);
        self.spr.packet = p0;
        let fw = &self.cam.frame[8..24];
        let m: [[f32; 4]; 4] = std::array::from_fn(|r| std::array::from_fn(|c| f32::from_bits(fw[4 * r + c])));
        let mut out = rot_trans_pers(&m, [el.pos[0], el.pos[1], el.pos[2], 1.0]);
        out[2] >>= 4;
        if out[2] < 10 {
            return Ok(());
        }
        let s = 256.0f32 * el.scale / out[3] as f32;
        let w = (0.5f32 + s * self.cam.v2screen[0]) as i32;
        let h = (0.5f32 + s * self.cam.v2screen[5]) as i32;
        if out[0] - w < 0 || out[0] + w >= 0x10000 || out[1] - h < 0 || out[1] + h >= 0x10000 {
            return Ok(());
        }
        let tint = *self.st.light_tint.get(el.tint as usize).ok_or("a particle source's tint past the four")?;
        // func_003B59A0 (the port's C): with the tint switch up, each of x, y, z the tint's lane
        // times the colour's x, y, z and the tint's z, summed in that order; then the lens scale
        let mut c = el.color;
        if self.st.tint {
            let (x, y, z) = (c[0], c[1], c[2]);
            for k in 0..3 {
                let mut acc = tint[k] * x;
                acc += tint[k] * y;
                acc += tint[k] * z;
                c[k] = acc + tint[k] * tint[2];
            }
        }
        for k in 0..3 {
            c[k] *= self.st.lens[k];
        }
        for k in 0..3 {
            c[k] += self.st.lens[3];
        }
        let vf20 = [el.pos[0].to_bits(), el.pos[1].to_bits(), el.pos[2].to_bits(), out[3] as u32];
        let fa = self.cam.vu_fog_alt;
        let vf17 = fa[0].map(f32::to_bits);
        let vf18 = fa[1].map(f32::to_bits);
        let prog = self.fog_prog.as_mut().ok_or("the particles' altitude fog: no VU0 to run it on")?;
        let fog = prog.fog(vf20, vf17, vf18);
        let ci = c.map(ftoi).map(|x| x as u32);
        let mut p = p0;
        let tag;
        if let Some(tex) = el.tex {
            if self.plast != Some(tex) {
                self.plast = Some(tex);
                let t = self.world.texture(self.assets, tex).ok_or("a particle's texture not loaded")?;
                let n = t.select_qwc as u32;
                self.spr.set(
                    p,
                    [Word::V(n | 0x3000_0000), Word::P(Ptr::TexBlock { tex, off: 16 }), Word::V(0x1100_0000), Word::V(n | 0x5000_0000)],
                );
                p += 1;
            }
            tag = p;
            p += 1;
            self.spr.set(p, q([0x0000_8002, 0x307B_4000, 0x412, 0]));
            p += 1;
            let qf_ = 1.0f32 / out[2] as f32;
            self.spr.set(p, q([0; 4]));
            p += 1;
            self.spr.set(p, q(ci));
            p += 1;
            self.spr.set(p, q([(out[0] - w) as u32, (out[1] - h) as u32, (out[2] << 4) as u32, fog]));
            p += 1;
            self.spr.set(p, q([qf_.to_bits(), qf_.to_bits(), qf_.to_bits(), 0]));
            p += 1;
            self.spr.set(p, q(ci));
            p += 1;
            self.spr.set(p, q([(out[0] + w) as u32, (out[1] + h) as u32, (out[2] << 4) as u32, fog]));
            p += 1;
        } else {
            tag = p;
            p += 1;
            self.spr.set(p, q([0x0000_8002, 0x2073_4000, 0x51, 0]));
            p += 1;
            self.spr.set(p, q(ci));
            p += 1;
            self.spr.set(p, q([(out[0] - w) as u32, (out[1] - h) as u32, (out[2] << 4) as u32, fog]));
            p += 1;
            self.spr.set(p, q(ci));
            p += 1;
            self.spr.set(p, q([(out[0] + w) as u32, (out[1] + h) as u32, (out[2] << 4) as u32, 0]));
            p += 1;
        }
        let qwc = p - tag - 1;
        self.spr.set(tag, q([qwc | 0x1000_0000, 0, 0x1100_0000, qwc | 0x5000_0000]));
        self.spr.kick(p, false);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::zqsort;

    /// zqsort sorts (ascending depth), ties and all, and terminates on repeated keys.
    #[test]
    fn zqsort_sorts() {
        let mut x: u32 = 12345;
        for n in [0usize, 1, 2, 9, 10, 50, 300, 1000] {
            let depth: Vec<f32> = (0..n)
                .map(|_| {
                    x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                    ((x >> 16) % 37) as f32
                })
                .collect();
            let mut a: Vec<usize> = (0..n).collect();
            zqsort(&mut a, &depth);
            assert!(a.windows(2).all(|w| depth[w[0]] <= depth[w[1]]), "n {n}");
        }
    }
}
