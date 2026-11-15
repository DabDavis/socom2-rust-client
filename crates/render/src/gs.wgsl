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
