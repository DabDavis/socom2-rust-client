//! gs.c's software rasteriser and pixel pipeline, ported operation for operation (the same float
//! and double expressions in the same order, so the same pixels): the reference the GPU renderer
//! is compared with, and what makes a replayed field's local memory comparable with gs.c's.
//!
//! What gs.c itself approximates (and so this does too): pixel centres at integer coordinates
//! with a top-left rule, not the GS's 12.4 edge stepping; level 0 only (no MIPs, no MMIN);
//! bilinear in 8-bit fixed point; Z interpolated in double; no anti-aliasing, no SCANMSK; dither
//! only on 16-bit frame buffers.

use crate::gs::{DrawCtx, Kind, Stats, Vtx};
use crate::mem::{LocalMem, psm};
use crate::tex::sample;

#[inline]
fn clamp8(v: i32) -> u32 {
    v.clamp(0, 255) as u32
}

/// One pixel: colour (0..255 a lane, alpha 0x80 = 1), z, fog, texture coordinates (gs.c's pixel).
#[allow(clippy::too_many_arguments)]
pub fn pixel(mem: &mut LocalMem, st: &mut Stats, p: &DrawCtx, x: i32, y: i32, rgba: [u32; 4], mut z: u32, f: u32, u: f32, v: f32) {
    let [mut r, mut g, mut b, mut a] = rgba;
    let (mut wfb, mut wz, mut wa) = (true, !p.zmsk, true);
    st.pixels = st.pixels.wrapping_add(1);
    if x < p.scx0 || x > p.scx1 || y < p.scy0 || y > p.scy1 {
        return;
    }
    if p.tme
        && let Some(tex) = &p.texture
    {
        let t = sample(&p.tex, &tex.px, u, v);
        let (tr, tg, tb, ta) = (t & 255, (t >> 8) & 255, (t >> 16) & 255, t >> 24);
        match p.tex.tfx {
            0 => {
                r = clamp8(((tr * r) >> 7) as i32);
                g = clamp8(((tg * g) >> 7) as i32);
                b = clamp8(((tb * b) >> 7) as i32);
                if p.tex.tcc != 0 {
                    a = clamp8(((ta * a) >> 7) as i32);
                }
            }
            1 => {
                r = tr;
                g = tg;
                b = tb;
                if p.tex.tcc != 0 {
                    a = ta;
                }
            }
            2 => {
                r = clamp8((((tr * r) >> 7) + a) as i32);
                g = clamp8((((tg * g) >> 7) + a) as i32);
                b = clamp8((((tb * b) >> 7) + a) as i32);
                if p.tex.tcc != 0 {
                    a = clamp8((ta + a) as i32);
                }
            }
            _ => {
                r = clamp8((((tr * r) >> 7) + a) as i32);
                g = clamp8((((tg * g) >> 7) + a) as i32);
                b = clamp8((((tb * b) >> 7) + a) as i32);
                if p.tex.tcc != 0 {
                    a = ta;
                }
            }
        }
    }
    if p.fge {
        r = (f * r + (255 - f) * p.fogr) >> 8;
        g = (f * g + (255 - f) * p.fogg) >> 8;
        b = (f * b + (255 - f) * p.fogb) >> 8;
    }
    if p.ate {
        let ai = a as i32;
        let aref = p.aref as i32;
        let pass = match p.atst {
            0 => false,
            1 => true,
            2 => ai < aref,
            3 => ai <= aref,
            4 => ai == aref,
            5 => ai >= aref,
            6 => ai > aref,
            _ => ai != aref,
        };
        if !pass {
            match p.afail {
                0 => return,
                1 => wz = false,
                2 => wfb = false,
                _ => {
                    wz = false;
                    wa = false;
                }
            }
        }
    }
    let fb32 = matches!(p.fpsm, psm::CT32 | psm::CT24 | psm::Z32 | psm::Z24);
    let dst = mem.rd(p.fpsm, p.fbp, p.fbw, x, y);
    let (dr, dg, db, da) = if fb32 {
        (
            dst & 255,
            (dst >> 8) & 255,
            (dst >> 16) & 255,
            if p.fpsm == psm::CT24 { 0x80 } else { dst >> 24 },
        )
    } else {
        (
            (dst & 0x1F) << 3,
            ((dst >> 5) & 0x1F) << 3,
            ((dst >> 10) & 0x1F) << 3,
            if dst & 0x8000 != 0 { 0x80 } else { 0 },
        )
    };
    if p.date {
        let bit = if fb32 { (dst >> 31) & 1 } else { (dst >> 15) & 1 };
        if p.fpsm != psm::CT24 && bit != p.datm {
            return;
        }
    }
    if p.zte {
        let zz = z.min(p.zmax);
        let za = mem.rd(p.zpsm, p.zbp, p.fbw, x, y);
        match p.ztst {
            0 => return,
            1 => {}
            2 => {
                if zz < za {
                    return;
                }
            }
            _ => {
                if zz <= za {
                    return;
                }
            }
        }
        z = zz;
    } else {
        wz = false;
    }
    if p.abe && !(p.pabe && a & 0x80 == 0) {
        let cs = [r as i32, g as i32, b as i32];
        let cd = [dr as i32, dg as i32, db as i32];
        let cc = match p.a_c {
            0 => a as i32,
            1 => da as i32,
            _ => p.fix as i32,
        };
        let mut res = [0i32; 3];
        for k in 0..3 {
            let sel = |s: u32| match s {
                0 => cs[k],
                1 => cd[k],
                _ => 0,
            };
            let (sa, sb) = if crate::planted(2) { (p.a_b, p.a_a) } else { (p.a_a, p.a_b) };
            res[k] = (((sel(sa) - sel(sb)) * cc) >> 7) + sel(p.a_d);
        }
        if !fb32 && p.dthe {
            let d = p.dimx[(y & 3) as usize][(x & 3) as usize];
            for c in res.iter_mut() {
                *c += d;
            }
        }
        if p.colclamp {
            r = clamp8(res[0]);
            g = clamp8(res[1]);
            b = clamp8(res[2]);
        } else {
            r = (res[0] & 255) as u32;
            g = (res[1] & 255) as u32;
            b = (res[2] & 255) as u32;
        }
    } else if !fb32 && p.dthe {
        let d = p.dimx[(y & 3) as usize][(x & 3) as usize];
        r = clamp8(r as i32 + d);
        g = clamp8(g as i32 + d);
        b = clamp8(b as i32 + d);
    }
    if wfb {
        let out = if fb32 {
            let fa = if p.fba { a | 0x80 } else { a };
            let mut out = r | g << 8 | b << 16 | (fa & 255) << 24;
            if !wa {
                out = (out & 0xFF_FFFF) | (dst & 0xFF00_0000);
            }
            out = (out & !p.fbmsk) | (dst & p.fbmsk);
            if p.fpsm == psm::CT24 {
                out &= 0xFF_FFFF;
            }
            out
        } else {
            let ab = if p.fba || a & 0x80 != 0 { 1 } else { 0 };
            let mut out = (r >> 3) | (g >> 3) << 5 | (b >> 3) << 10 | ab << 15;
            if !wa {
                out = (out & 0x7FFF) | (dst & 0x8000);
            }
            let m = p.fbmsk;
            let m16 = ((m >> 3) & 0x1F) | ((m >> 11) & 0x1F) << 5 | ((m >> 19) & 0x1F) << 10 | ((m >> 31) & 1) << 15;
            (out & !m16) | (dst & m16)
        };
        mem.wr(p.fpsm, p.fbp, p.fbw, x, y, out);
        st.written = st.written.wrapping_add(1);
    }
    if wz {
        mem.wr(p.zpsm, p.zbp, p.fbw, x, y, z);
    }
}

/// A vertex's texture coordinates as gs.c's vtx_uvf reads them: UV/16, or S*w, T*h with Q.
#[inline]
fn vtx_uvf(p: &DrawCtx, v: &Vtx) -> (f32, f32, f32) {
    if p.fst {
        (v.u as f32 / 16.0f32, v.v as f32 / 16.0f32, 1.0f32)
    } else {
        (v.s * (1i32 << p.tex.tw) as f32, v.t * (1i32 << p.tex.th) as f32, v.q)
    }
}

/// One kicked primitive drawn into local memory.
pub fn draw(mem: &mut LocalMem, st: &mut Stats, p: &DrawCtx, kind: Kind, v: &[Vtx; 3]) {
    match kind {
        Kind::Triangle => triangle(mem, st, p, v),
        Kind::Sprite => sprite(mem, st, p, &v[0], &v[1]),
        Kind::Line => line(mem, st, p, &v[0], &v[1]),
        Kind::Point => {
            let a = &v[0];
            pixel(
                mem,
                st,
                p,
                (a.x - p.ofx) >> 4,
                (a.y - p.ofy) >> 4,
                [a.r, a.g, a.b, a.a],
                a.z,
                a.f,
                a.u as f32 / 16.0f32,
                a.v as f32 / 16.0f32,
            )
        }
    }
}

fn sprite(mem: &mut LocalMem, st: &mut Stats, p: &DrawCtx, a: &Vtx, b: &Vtx) {
    let mut x0 = (a.x - p.ofx) as f32 / 16.0f32;
    let mut y0 = (a.y - p.ofy) as f32 / 16.0f32;
    let mut x1 = (b.x - p.ofx) as f32 / 16.0f32;
    let mut y1 = (b.y - p.ofy) as f32 / 16.0f32;
    let (mut u0, mut v0, q0) = vtx_uvf(p, a);
    let (mut u1, mut v1, q1) = vtx_uvf(p, b);
    if !p.fst {
        u0 /= q0;
        v0 /= q0;
        u1 /= q1;
        v1 /= q1;
    }
    if x1 < x0 {
        std::mem::swap(&mut x0, &mut x1);
        std::mem::swap(&mut u0, &mut u1);
    }
    if y1 < y0 {
        std::mem::swap(&mut y0, &mut y1);
        std::mem::swap(&mut v0, &mut v1);
    }
    let mut ix0 = x0.ceil() as i32;
    let mut iy0 = y0.ceil() as i32;
    let mut ix1 = x1.ceil() as i32;
    let mut iy1 = y1.ceil() as i32;
    ix0 = ix0.max(p.scx0);
    iy0 = iy0.max(p.scy0);
    ix1 = ix1.min(p.scx1 + 1);
    iy1 = iy1.min(p.scy1 + 1);
    for y in iy0..iy1 {
        let tv = if y1 > y0 {
            v0 + (v1 - v0) * ((y as f32 - y0) / (y1 - y0))
        } else {
            v0
        };
        for x in ix0..ix1 {
            let tu = if x1 > x0 {
                u0 + (u1 - u0) * ((x as f32 - x0) / (x1 - x0))
            } else {
                u0
            };
            pixel(mem, st, p, x, y, [b.r, b.g, b.b, b.a], b.z, b.f, tu, tv);
        }
    }
}

/// An attribute as a plane over the screen: v = c + dx*x + dy*y.
#[derive(Clone, Copy, Default)]
struct Plane {
    c: f64,
    dx: f64,
    dy: f64,
}
fn plane_of(x: &[f64; 3], y: &[f64; 3], area: f64, v0: f64, v1: f64, v2: f64) -> Plane {
    let dx = ((v1 - v0) * (y[2] - y[0]) - (v2 - v0) * (y[1] - y[0])) / area;
    let dy = ((v2 - v0) * (x[1] - x[0]) - (v1 - v0) * (x[2] - x[0])) / area;
    Plane {
        c: v0 - dx * x[0] - dy * y[0],
        dx,
        dy,
    }
}

fn triangle(mem: &mut LocalMem, st: &mut Stats, p: &DrawCtx, v: &[Vtx; 3]) {
    let mut xs = [0f64; 3];
    let mut ys = [0f64; 3];
    let mut us = [0f32; 3];
    let mut ws = [0f32; 3];
    let mut qs = [1f32; 3];
    for k in 0..3 {
        xs[k] = (v[k].x - p.ofx) as f64 / 16.0;
        ys[k] = (v[k].y - p.ofy) as f64 / 16.0;
        if p.tme {
            (us[k], ws[k], qs[k]) = vtx_uvf(p, &v[k]);
        }
    }
    let area = (xs[1] - xs[0]) * (ys[2] - ys[0]) - (xs[2] - xs[0]) * (ys[1] - ys[0]);
    if area == 0.0 {
        return;
    }
    let (mut ex, mut ey, mut ec) = ([0f64; 3], [0f64; 3], [0f64; 3]);
    for k in 0..3 {
        let (i, j) = (k, (k + 1) % 3);
        let sg = if area > 0.0 { 1.0 } else { -1.0 };
        ex[k] = -(ys[j] - ys[i]) * sg;
        ey[k] = (xs[j] - xs[i]) * sg;
        ec[k] = (-(xs[j] - xs[i]) * ys[i] + (ys[j] - ys[i]) * xs[i]) * sg;
    }
    let flat = !p.iip;
    let pl = |a: fn(&Vtx) -> u32| plane_of(&xs, &ys, area, a(&v[0]) as f64, a(&v[1]) as f64, a(&v[2]) as f64);
    let (mut pr, mut pg, mut pb, mut pa) = (Plane::default(), Plane::default(), Plane::default(), Plane::default());
    if !flat {
        pr = pl(|v| v.r);
        pg = pl(|v| v.g);
        pb = pl(|v| v.b);
        pa = pl(|v| v.a);
    }
    let pz = pl(|v| v.z);
    let pf = pl(|v| v.f);
    let (mut pu, mut pv, mut pq) = (Plane::default(), Plane::default(), Plane::default());
    if p.tme {
        pu = plane_of(&xs, &ys, area, us[0] as f64, us[1] as f64, us[2] as f64);
        pv = plane_of(&xs, &ys, area, ws[0] as f64, ws[1] as f64, ws[2] as f64);
        if !p.fst {
            pq = plane_of(&xs, &ys, area, qs[0] as f64, qs[1] as f64, qs[2] as f64);
        }
    }
    let mut miny = ys[0].min(ys[1].min(ys[2])).ceil() as i32;
    let mut maxy = ys[0].max(ys[1].max(ys[2])).floor() as i32;
    miny = miny.max(p.scy0);
    maxy = maxy.min(p.scy1);
    for y in miny..=maxy {
        let yf = y as f64;
        let (mut xlo, mut xhi) = (p.scx0 as f64, p.scx1 as f64);
        let mut skip = false;
        for k in 0..3 {
            let e0 = ec[k] + ey[k] * yf;
            if ex[k] > 0.0 {
                let b = -e0 / ex[k];
                if b > xlo {
                    xlo = b;
                }
            } else if ex[k] < 0.0 {
                let b = -e0 / ex[k];
                let c = b.ceil() - 1.0;
                if c < xhi {
                    xhi = c;
                }
            } else if e0 < 0.0 || (e0 == 0.0 && ey[k] < 0.0) {
                skip = true;
                break;
            }
        }
        if skip {
            continue;
        }
        let x0 = xlo.ceil() as i32;
        let x1 = xhi.floor() as i32;
        if x0 > x1 {
            continue;
        }
        let x0f = x0 as f64;
        let mut fz = pz.c + pz.dx * x0f + pz.dy * yf;
        let mut ff = pf.c + pf.dx * x0f + pf.dy * yf;
        let (mut fr, mut fg, mut fb, mut fa, mut fu, mut fv, mut fq) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32, 1f32);
        let (mut dr, mut dg, mut db, mut da, mut du, mut dv, mut dq) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
        if !flat {
            fr = (pr.c + pr.dx * x0f + pr.dy * yf) as f32;
            dr = pr.dx as f32;
            fg = (pg.c + pg.dx * x0f + pg.dy * yf) as f32;
            dg = pg.dx as f32;
            fb = (pb.c + pb.dx * x0f + pb.dy * yf) as f32;
            db = pb.dx as f32;
            fa = (pa.c + pa.dx * x0f + pa.dy * yf) as f32;
            da = pa.dx as f32;
        }
        if p.tme {
            fu = (pu.c + pu.dx * x0f + pu.dy * yf) as f32;
            du = pu.dx as f32;
            fv = (pv.c + pv.dx * x0f + pv.dy * yf) as f32;
            dv = pv.dx as f32;
            if !p.fst {
                fq = (pq.c + pq.dx * x0f + pq.dy * yf) as f32;
                dq = pq.dx as f32;
            }
        }
        let cv = |f: f32| -> u32 {
            if f <= 0.0 {
                0
            } else if f >= 255.0 {
                255
            } else {
                f as u32
            }
        };
        for x in x0..=x1 {
            let rgba = if flat {
                [v[2].r, v[2].g, v[2].b, v[2].a]
            } else {
                [cv(fr), cv(fg), cv(fb), cv(fa)]
            };
            let z = if fz <= 0.0 {
                0
            } else if fz >= 4294967295.0 {
                0xFFFF_FFFF
            } else {
                fz as u32
            };
            let f = if ff <= 0.0 {
                0
            } else if ff >= 255.0 {
                255
            } else {
                ff as u32
            };
            let (mut u, mut vv) = (fu, fv);
            if p.tme && !p.fst {
                u = fu / fq;
                vv = fv / fq;
            }
            pixel(mem, st, p, x, y, rgba, z, f, u, vv);
            fr += dr;
            fg += dg;
            fb += db;
            fa += da;
            fu += du;
            fv += dv;
            fq += dq;
            fz += pz.dx;
            ff += pf.dx;
        }
    }
}

fn line(mem: &mut LocalMem, st: &mut Stats, p: &DrawCtx, a: &Vtx, b: &Vtx) {
    let x0 = (a.x - p.ofx) as f32 / 16.0f32;
    let y0 = (a.y - p.ofy) as f32 / 16.0f32;
    let x1 = (b.x - p.ofx) as f32 / 16.0f32;
    let y1 = (b.y - p.ofy) as f32 / 16.0f32;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let n = dx.abs().max(dy.abs()) as i32;
    for i in 0..=n {
        let t = if n != 0 { i as f32 / n as f32 } else { 0.0 };
        let lerp = |p0: u32, p1: u32| (p0 as f32 + (p1 as f32 - p0 as f32) * t) as u32;
        let rgba = if p.iip {
            [lerp(a.r, b.r), lerp(a.g, b.g), lerp(a.b, b.b), lerp(a.a, b.a)]
        } else {
            [b.r, b.g, b.b, b.a]
        };
        let z = (a.z as f32 + (b.z as f32 - a.z as f32) * t) as u32;
        pixel(
            mem,
            st,
            p,
            (x0 + dx * t + 0.5f32).floor() as i32,
            (y0 + dy * t + 0.5f32).floor() as i32,
            rgba,
            z,
            b.f,
            0.0,
            0.0,
        );
    }
}
