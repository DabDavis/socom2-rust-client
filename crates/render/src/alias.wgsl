// (lane vujit3) What a write-back into GS memory and a re-read out of it would have given, kept on the GPU.
//
// zcopy: a depth buffer's blocks into another depth buffer over the same memory in the same format (another
// FBW: the same blocks at other places). The depth a draw writes is an integer no larger than the format's
// maximum over 2^32, so the write-back's round(d * 2^32), the stored bits and the re-read's f32(z) / 2^32
// give d back: the copy is the value itself.
//
// texdec: a texture whose texels lie in colour buffers' drawn pixels (lane gpuperf: up to four): each such
// texel's bits out of the pixel's value as the write-back stores it (value_of: floor(f + 1e-3) clamped, the
// 16-bit packing), every other texel's out of GS memory's copy on the GPU (vmem), then the texel as
// gs::tex::texel forms it (the CLUT, TEXA).

@group(0) @binding(5) var zs: texture_depth_2d;

struct CIn {
    @location(0) pos: vec2<f32>,
    @location(1) off: vec2<i32>,
};
struct COut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) off: vec2<i32>,
};
@vertex
fn vs_copy(v: CIn) -> COut {
    var o: COut;
    o.pos = vec4<f32>(v.pos, 0.0, 1.0);
    o.off = v.off;
    return o;
}
@fragment
fn fs_copy(i: COut) -> @builtin(frag_depth) f32 {
    let p = vec2<i32>(i32(floor(i.pos.x)), i32(floor(i.pos.y))) + i.off;
    return textureLoad(zs, p, 0);
}

struct P {
    tpsm: u32,
    // the source buffers' formats (slot k in bits 8k..8k+7)
    fpsm: u32,
    cpsm: u32,
    ta0: u32,
    ta1: u32,
    aem: u32,
    w: u32,
    h: u32,
};
@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var tmap: texture_2d<u32>;
@group(0) @binding(2) var src0: texture_2d<f32>;
@group(0) @binding(3) var<storage, read> clut: array<u32, 768>;
@group(0) @binding(4) var dst: texture_storage_2d<rgba8uint, write>;
@group(0) @binding(5) var src1: texture_2d<f32>;
@group(0) @binding(6) var src2: texture_2d<f32>;
@group(0) @binding(7) var src3: texture_2d<f32>;
// (lane gpuperf) GS memory as the GPU holds it: every block a decode reads is current here (`vmem_update`)
@group(0) @binding(8) var<storage, read> vmem: array<u32>;

fn q8(f: f32) -> u32 {
    return u32(clamp(floor(f + 1e-3), 0.0, 255.0));
}

fn expand16(c: u32) -> u32 {
    let r = (c & 0x1Fu) << 3u;
    let g = ((c >> 5u) & 0x1Fu) << 3u;
    let b = ((c >> 10u) & 0x1Fu) << 3u;
    var a = p.ta0;
    if (c & 0x8000u) != 0u {
        a = p.ta1;
    } else if p.aem != 0u && (c & 0x7FFFu) == 0u {
        a = 0u;
    }
    return r | (g << 8u) | (b << 16u) | (a << 24u);
}

// the four bytes of memory from byte address a (wrapping at 4 MiB), little-endian
fn mem32(a: u32) -> u32 {
    let w = (a >> 2u) & 0xFFFFFu;
    let s = (a & 3u) * 8u;
    let lo = vmem[w];
    if s == 0u {
        return lo;
    }
    let hi = vmem[(w + 1u) & 0xFFFFFu];
    return (lo >> s) | (hi << (32u - s));
}

// a texel's bits from a descriptor (texel_map's): a source buffer's pixel as its write-back stores it
// (value_of), from `shift`; or memory's (the bytes from byte address a, from bit `sub`)
fn part(d: u32) -> u32 {
    if (d & 0x80000000u) == 0u {
        return mem32(d & 0x3FFFFFu) >> ((d >> 24u) & 7u);
    }
    let xy = vec2<i32>(i32(d & 0xFFFu), i32((d >> 12u) & 0x3FFu));
    let slot = (d >> 27u) & 3u;
    var f: vec4<f32>;
    switch slot {
        case 0u: {
            f = textureLoad(src0, xy, 0);
        }
        case 1u: {
            f = textureLoad(src1, xy, 0);
        }
        case 2u: {
            f = textureLoad(src2, xy, 0);
        }
        default: {
            f = textureLoad(src3, xy, 0);
        }
    }
    let fpsm = (p.fpsm >> (slot * 8u)) & 0xFFu;
    let r = q8(f.r);
    let g = q8(f.g);
    let b = q8(f.b);
    let a = u32(clamp(floor(f.a * 128.0 + 1e-3), 0.0, 255.0));
    var v = r | (g << 8u) | (b << 16u) | (a << 24u);
    if fpsm == 0x02u || fpsm == 0x0Au {
        v = (r >> 3u) | ((g >> 3u) << 5u) | ((b >> 3u) << 10u) | (select(0u, 1u, (a & 0x80u) != 0u) << 15u);
    }
    return v >> ((d >> 22u) & 31u);
}

@compute @workgroup_size(8, 8)
fn cs_texdec(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h {
        return;
    }
    let m = textureLoad(tmap, vec2<i32>(i32(id.x), i32(id.y)), 0);
    var raw = part(m.r);
    if (m.r & 0x40000000u) != 0u {
        // (lane gpuperf) a 32/24-bit texel over 16-bit pixels: its halves from two places
        raw = (raw & 0xFFFFu) | ((part(m.g) & 0xFFFFu) << 16u);
    }
    var px: u32;
    switch p.tpsm {
        case 0x00u, 0x30u: {
            px = raw;
        }
        case 0x01u, 0x31u: {
            raw = raw & 0xFFFFFFu;
            px = raw | select(p.ta0 << 24u, 0u, p.aem != 0u && raw == 0u);
        }
        case 0x02u, 0x0Au, 0x32u, 0x3Au: {
            px = expand16(raw & 0xFFFFu);
        }
        default: {
            var i = raw & 0xFFu;
            if p.tpsm == 0x14u || p.tpsm == 0x24u || p.tpsm == 0x2Cu {
                i = (raw & 15u) + ((p.cpsm >> 8u) & 31u) * 16u;
            }
            if (p.cpsm & 0xFFu) == 0u {
                px = clut[i & 255u];
            } else {
                px = expand16(clut[256u + (i & 511u)]);
            }
        }
    }
    textureStore(dst, vec2<i32>(i32(id.x), i32(id.y)), vec4<u32>(px & 255u, (px >> 8u) & 255u, (px >> 16u) & 255u, px >> 24u));
}
