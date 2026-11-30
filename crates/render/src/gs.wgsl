// The GS's pixel pipeline on the GPU, after gs.c's pixel(): colour and fog truncated to integers as
// gs.c interpolates them, the texture sampled texel by texel (gs.c's wrap modes and its 8-bit
// bilinear), the texture function, fog, the alpha test; the blend's source term computed here and
// its destination coefficient handed to the fixed-function blend as the second source (dual-source
// blending), so Cv = ((A - B) * C >> 7) + D holds for every A, B, D and C = As or FIX. Colours are
// kept in the GS's own units (0..255), alpha in units of 0x80 (1.0 = 0x80) so the blend's factors
// are the GS's. Pixel centres: the vertex positions carry +0.5, so the GPU's centre samples gs.c's
// integer coordinates.
enable dual_source_blending;

struct Ctx {
    size: vec2<f32>,
    zmax: f32,
    pass_mode: u32,      // 0 every pixel (failing ones discarded), 1 passing only, 2 failing only
    flags: u32,          // 1 tme, 4 fge, 8 ate, 16 bilinear, 32 abe, 64 pabe, 128 fba, 256 fb16, 512 dthe, 1024 C is Ad
    tfx: u32,
    tcc: u32,
    atst: u32,
    aref: u32,
    fog: u32,            // FOGCOL: r | g << 8 | b << 16
    blend: u32,          // A | B << 2 | C << 4 | D << 6
    fix: u32,
    tw: u32,
    th: u32,
    wms: u32,
    wmt: u32,
    minu: u32,
    maxu: u32,
    minv: u32,
    maxv: u32,
    dimx: array<vec4<i32>, 4>,
};

@group(0) @binding(0) var<uniform> ctx: Ctx;
@group(1) @binding(0) var tex: texture_2d<u32>;

struct VIn {
    @location(0) pos: vec2<f32>,
    @location(1) z: f32,
    @location(2) fog: f32,
    @location(3) color: vec4<f32>,
    @location(4) uvq: vec3<f32>,
};
struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(linear) z: f32,
    @location(1) @interpolate(linear) fog: f32,
    @location(2) @interpolate(linear) color: vec4<f32>,
    @location(3) @interpolate(linear) uvq: vec3<f32>,
};

@vertex
fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    let ndc = v.pos / ctx.size * 2.0 - 1.0;
    o.pos = vec4<f32>(ndc.x, -ndc.y, 0.5, 1.0);
    o.z = v.z;
    o.fog = v.fog;
    o.color = v.color;
    o.uvq = v.uvq;
    return o;
}

fn wrap(x: i32, size: i32, mode: u32, mn: u32, mx: u32) -> i32 {
    switch mode {
        case 0u: { return x & (size - 1); }
        case 1u: { return clamp(x, 0, size - 1); }
        case 2u: {
            var c = x;
            if x < i32(mn) { c = i32(mn); } else if x > i32(mx) { c = i32(mx); }
            return c & (size - 1);
        }
        default: { return i32((u32(x) & mn) | mx) & (size - 1); }
    }
}

fn texel(x: i32, y: i32) -> vec4<u32> {
    let w = 1 << ctx.tw;
    let h = 1 << ctx.th;
    return textureLoad(tex, vec2<i32>(wrap(x, w, ctx.wms, ctx.minu, ctx.maxu), wrap(y, h, ctx.wmt, ctx.minv, ctx.maxv)), 0);
}

fn ffloor(x: f32) -> i32 {
    return i32(floor(x));
}

// gs.c's sample: nearest, or bilinear with 8-bit weights, at texel coordinates (u, v)
fn sample(u: f32, v: f32) -> vec4<u32> {
    if (ctx.flags & 16u) == 0u {
        return texel(ffloor(u), ffloor(v));
    }
    let fu = u - 0.5;
    let fv = v - 0.5;
    let u0 = ffloor(fu);
    let v0 = ffloor(fv);
    let a = i32((fu - f32(u0)) * 256.0);
    let b = i32((fv - f32(v0)) * 256.0);
    let c00 = vec4<i32>(texel(u0, v0));
    let c10 = vec4<i32>(texel(u0 + 1, v0));
    let c01 = vec4<i32>(texel(u0, v0 + 1));
    let c11 = vec4<i32>(texel(u0 + 1, v0 + 1));
    let top = c00 * (256 - a) + c10 * a;
    let bot = c01 * (256 - a) + c11 * a;
    return vec4<u32>(((top * (256 - b) + bot * b) >> vec4<u32>(16u)) & vec4<i32>(255));
}

fn trunc8(f: f32) -> u32 {
    if f <= 0.0 { return 0u; }
    if f >= 255.0 { return 255u; }
    return u32(f);
}

struct FOut {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) coef: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_main(i: VOut) -> FOut {
    let x = i32(floor(i.pos.x));
    let y = i32(floor(i.pos.y));
    var r = trunc8(i.color.r);
    var g = trunc8(i.color.g);
    var b = trunc8(i.color.b);
    var a = trunc8(i.color.a);
    if (ctx.flags & 1u) != 0u {
        let t = sample(i.uvq.x / i.uvq.z, i.uvq.y / i.uvq.z);
        switch ctx.tfx {
            case 0u: {
                r = min((t.r * r) >> 7u, 255u);
                g = min((t.g * g) >> 7u, 255u);
                b = min((t.b * b) >> 7u, 255u);
                if ctx.tcc != 0u { a = min((t.a * a) >> 7u, 255u); }
            }
            case 1u: {
                r = t.r; g = t.g; b = t.b;
                if ctx.tcc != 0u { a = t.a; }
            }
            case 2u: {
                r = min(((t.r * r) >> 7u) + a, 255u);
                g = min(((t.g * g) >> 7u) + a, 255u);
                b = min(((t.b * b) >> 7u) + a, 255u);
                if ctx.tcc != 0u { a = min(t.a + a, 255u); }
            }
            default: {
                r = min(((t.r * r) >> 7u) + a, 255u);
                g = min(((t.g * g) >> 7u) + a, 255u);
                b = min(((t.b * b) >> 7u) + a, 255u);
                if ctx.tcc != 0u { a = t.a; }
            }
        }
    }
    if (ctx.flags & 4u) != 0u {
        let f = trunc8(i.fog);
        r = (f * r + (255u - f) * (ctx.fog & 255u)) >> 8u;
        g = (f * g + (255u - f) * ((ctx.fog >> 8u) & 255u)) >> 8u;
        b = (f * b + (255u - f) * ((ctx.fog >> 16u) & 255u)) >> 8u;
    }
    if (ctx.flags & 8u) != 0u {
        let ai = i32(a);
        let ar = i32(ctx.aref);
        var passed = true;
        switch ctx.atst {
            case 0u: { passed = false; }
            case 1u: { passed = true; }
            case 2u: { passed = ai < ar; }
            case 3u: { passed = ai <= ar; }
            case 4u: { passed = ai == ar; }
            case 5u: { passed = ai >= ar; }
            case 6u: { passed = ai > ar; }
            default: { passed = ai != ar; }
        }
        if (ctx.pass_mode != 2u && !passed) || (ctx.pass_mode == 2u && passed) {
            discard;
        }
    }
    var o: FOut;
    // the source term and the destination's coefficient: Cv = Cs * ks + Cd * kd
    var cs = vec3<f32>(f32(r), f32(g), f32(b));
    var kd = 0.0;
    let blending = (ctx.flags & 32u) != 0u && !((ctx.flags & 64u) != 0u && (a & 0x80u) == 0u);
    if blending {
        let sa = ctx.blend & 3u;
        let sb = (ctx.blend >> 2u) & 3u;
        let sc = (ctx.blend >> 4u) & 3u;
        let sd = (ctx.blend >> 6u) & 3u;
        var c = f32(a) / 128.0;
        if sc == 2u { c = f32(ctx.fix) / 128.0; }
        // Cs's coefficient and Cd's: A and B contribute +-C, D one
        let ks = (select(0.0, 1.0, sa == 0u) - select(0.0, 1.0, sb == 0u)) * c + select(0.0, 1.0, sd == 0u);
        kd = (select(0.0, 1.0, sa == 1u) - select(0.0, 1.0, sb == 1u)) * c + select(0.0, 1.0, sd == 1u);
        if sc == 1u {
            // C = Ad: the pipeline's factors are DstAlpha-based; the shader gives Cs alone
            kd = 0.0;
        } else {
            cs = cs * ks;
        }
    }
    if (ctx.flags & 768u) == 768u {
        // a 16-bit frame buffer with dither: DIMX's offset (gs.c dithers after the blend; here the
        // source term takes it)
        let d = f32(ctx.dimx[y & 3][x & 3]);
        cs = cs + vec3<f32>(d);
    }
    var fa = a;
    if (ctx.flags & 128u) != 0u { fa = a | 0x80u; }
    o.color = vec4<f32>(cs, f32(fa & 255u) / 128.0);
    o.coef = vec4<f32>(0.0, 0.0, 0.0, kd);
    let z = min(max(i.z, 0.0), 4294967295.0);
    o.depth = min(floor(z), ctx.zmax) * (1.0 / 4294967296.0);
    return o;
}

// a depth target's first contents, out of GS memory: the stored Z values as frag_depth
@group(0) @binding(1) var zsrc: texture_2d<u32>;
struct ZOut {
    @builtin(position) pos: vec4<f32>,
};
@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> ZOut {
    var o: ZOut;
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}
@fragment
fn fs_zinit(i: ZOut) -> @builtin(frag_depth) f32 {
    let z = textureLoad(zsrc, vec2<i32>(i32(i.pos.x), i32(i.pos.y)), 0).r;
    return f32(z) * (1.0 / 4294967296.0);
}

// ---- (lane r1) the native renderer's vertex stage ------------------------------------------------------
// A geometry batch's triangle drawn from its decoded vertices (client::native::vertex::gpu_verts) and the
// header's state (gpu_obj), as VU1's common pipeline computes it (vu::native::vu1::pipe): the projection (tag
// 8), the back-face test (6), the colour fill (84), the local lights (32), the lighting (24), the fog (16) and
// the kick (40: FTOI0 of 0.5 + colour x (lens, opacity) -- the GIF keeps each channel's low 8 bits -- and
// FTOI4 of XYZF, the GIF's X/Y 16 bits, Z bits 4-27, F bits 4-11) -- in f32, so within an ulp of VU1's
// round-toward-zero arithmetic, not bit for bit. Its varyings are the kick vertex's (fs_main is shared).

struct NObj {
    q: array<vec4<u32>, 64>,
};
// (lane nmerge) every native draw's quadwords in one storage array, a draw's by its instance index (so draws that
// share everything else are issued as one indirect multi-draw)
@group(2) @binding(0) var<storage, read> nobjs: array<NObj>;
var<private> OI: u32;

struct NIn {
    @location(0) p: vec4<u32>,
    @location(1) u: vec4<u32>,
    @location(2) c: vec4<u32>,
    @location(3) fnrm: vec4<u32>,
    @location(4) p0: vec4<u32>,
    @location(5) flags: u32,
};

// a * b rounded toward zero (VU1's: the MXCSR's RZ), from the round-to-nearest product and its exact error
// (fma): a product rounded away from zero steps one ulp back. Normal results only (VU1 flushes the rest).
fn mul_rtz(a: f32, b: f32) -> f32 {
    let p = a * b;
    let e = fma(a, b, -p);
    if p != 0.0 && e != 0.0 && (e < 0.0) != (p < 0.0) {
        return bitcast<f32>(bitcast<u32>(p) - 1u);
    }
    return p;
}

fn qf(i: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(nobjs[OI].q[i]);
}

@vertex
fn vs_native(i: NIn, @builtin(instance_index) ii: u32) -> VOut {
    OI = ii;
    var o: VOut;
    let info = nobjs[OI].q[17];
    let tags = info.x;
    let p = bitcast<vec4<f32>>(i.p);
    let u = bitcast<vec4<f32>>(i.u);
    // the record's flags (tag 6's back-face test applied on the CPU)
    let fl = i.flags;
    if (fl & 1u) == 0u || ((fl & 2u) == 0u && info.z == 0u) {
        // not drawn: the triangle's three vertices (the same face words) collapse to one point, clipped
        o.pos = vec4<f32>(0.0, 0.0, 0.0, 0.0);
        return o;
    }
    // tag 8
    let pp = qf(0u) * p.x + qf(1u) * p.y + qf(2u) * p.z + qf(3u);
    let q = 1.0 / pp.w;
    // the projected STQ: the CPU's (VU1's arithmetic), a detail layer's scales applied in order as VU1 scales it
    // in place (qw 51.yzw, 0: none), each product rounded toward zero as VU1's
    var st = bitcast<vec4<f32>>(i.p0).xyz;
    let sc = nobjs[OI].q[51];
    for (var k = 1u; k < 4u; k = k + 1u) {
        if sc[k] != 0u {
            let f = bitcast<f32>(sc[k]);
            st = vec3<f32>(mul_rtz(st.x, f), mul_rtz(st.y, f), st.z);
        }
    }
    // the projected place: the CPU's, in VU1's arithmetic (client::native::vertex::vert_words; later draws
    // depth-test against it, so an f32 ulp here shows)
    let xyz = bitcast<vec4<f32>>(i.fnrm).xyz;
    var fog = 255.0;
    let vcol = bitcast<vec4<f32>>(i.c);
    var col = vcol;
    let n = vec3<f32>(p.w, u.z, u.w);
    // tag 84
    if (tags & 4u) != 0u {
        col = qf(6u);
    }
    // tag 32
    if (tags & 16u) != 0u {
        for (var l = 0u; l < info.y; l = l + 1u) {
            let lp = qf(18u + 2u * l);
            let lc = qf(19u + 2u * l);
            let d = lp.xyz - p.xyz;
            let inv = 1.0 / sqrt((d.y * d.y + d.x * d.x) + d.z * d.z);
            let len2 = (d.x * d.x + d.y * d.y) + d.z * d.z;
            let dt = max((d.x * n.x + d.y * n.y) + d.z * n.z, 0.0);
            let f = clamp((lp.w - len2) * lc.w, 0.0, 1.0);
            let g = min(dt * inv, 1.0);
            col = vec4<f32>(col.xyz + lc.xyz * (g * f), col.w);
        }
    }
    // tag 24
    if (tags & 8u) != 0u {
        let l27 = qf(16u);
        let nn = max(qf(9u) * n.x + qf(10u) * n.y + qf(11u) * n.z, vec4<f32>(0.0));
        let lit = qf(12u) * l27.y * nn.x + qf(13u) * l27.y * nn.y + qf(14u) * l27.y * nn.z + qf(15u) * l27.z;
        col = vcol * (vec4<f32>(lit.xyz, 0.0) + col);
    }
    // tag 16
    if (tags & 2u) != 0u {
        let e = qf(7u);
        let k = qf(8u);
        let t = clamp(pp.w * k.w + e.w, 0.0, 255.0);
        let dd = (p.xyz - e.xyz) * k.xyz;
        // (pos - 28) . 29: tag 16 sums the products through ACC (x, y, z) -- not a squared length
        fog = t * clamp((dd.x + dd.y) + dd.z, 0.0, 1.0);
    }
    // a specular or shadow map's draw (qw 51.x 3): its STQ and colour computed on the CPU, as given
    if nobjs[OI].q[51].x == 3u {
        st = u.xyz;
        col = vcol;
    }
    // tag 40 and the GIF's fields
    let lens = qf(5u);
    let c2 = vec4<f32>(vec3<f32>(lens.w) + col.xyz * lens.xyz, col.w * qf(6u).w);
    o.color = vec4<f32>(bitcast<vec4<u32>>(vec4<i32>(c2)) & vec4<u32>(255u));
    let x12 = f32(u32(i32(xyz.x * 16.0)) & 0xFFFFu);
    let y12 = f32(u32(i32(xyz.y * 16.0)) & 0xFFFFu);
    o.z = f32((bitcast<u32>(i32(clamp(xyz.z * 16.0, -2147483648.0, 2147483520.0))) >> 4u) & 0xFFFFFFu);
    o.fog = f32((u32(i32(fog * 16.0)) >> 4u) & 0xFFu);
    o.uvq = vec3<f32>(st.x * f32(1u << ctx.tw), st.y * f32(1u << ctx.th), st.z);
    // the GS's own place, as a kick's vertex (emit: (x - ofx) / 16 + 0.5); the clip path's polygons are clipped
    // on the CPU first (client::native::vertex::gpu_clip), so every vertex here is in front and in range
    let ofs = nobjs[OI].q[50];
    let px = vec2<f32>((x12 - f32(ofs.x)) / 16.0 + 0.5, (y12 - f32(ofs.y)) / 16.0 + 0.5);
    let ndc = px / ctx.size * 2.0 - 1.0;
    o.pos = vec4<f32>(ndc.x, -ndc.y, 0.5, 1.0);
    return o;
}
