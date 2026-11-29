// (lane gpuperf) A buffer's write-back into GS memory and a buffer's merge out of it, on the GPU, over GS memory's
// copy there (`vmem`, alias.wgsl's binding 8). Exactly what `GpuGs::store_rect` / `GpuGs::upload` do on the CPU:
//
// cs_wb_*: each pixel of the drawn rectangle as the write-back stores it -- a colour's value_of (floor(f + 1e-3)
// clamped, alpha floor(a * 128 + 1e-3) clamped, the 16-bit packing for CT16/CT16S), a depth's round(d * 2^32)
// (half away from zero, saturating, as Rust's f64 round and `as u32`) -- into its memory word at the address the
// CPU's pa32/pa16 give (`amap`, made on the CPU): a whole word for 32-bit formats, the low 24 bits for CT24/Z24
// (put keeps the top byte), a halfword for 16-bit ones (atomics: two pixels share a word).
//
// fs_merge_*: each pixel whose block is in `only` takes memory's value (rd), as a colour's color_of or a depth's
// f32(z) / 2^32 (fs_zinit's); the others are discarded (the buffer keeps them).

struct W {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    psm: u32,
    _p0: u32,
    _p1: u32,
    _p2: u32,
};

@group(0) @binding(0) var<uniform> wp: W;
@group(0) @binding(2) var amap: texture_2d<u32>;
@group(0) @binding(3) var<storage, read_write> wmem: array<atomic<u32>>;

fn is16(psm: u32) -> bool {
    return psm == 0x02u || psm == 0x0Au || psm == 0x32u || psm == 0x3Au;
}
fn is24(psm: u32) -> bool {
    return psm == 0x01u || psm == 0x31u;
}

fn store(xy: vec2<i32>, v: u32) {
    let a = textureLoad(amap, xy, 0).r;
    if is16(wp.psm) {
        let w = (a >> 1u) & 0xFFFFFu;
        let s = (a & 1u) * 16u;
        atomicAnd(&wmem[w], ~(0xFFFFu << s));
        atomicOr(&wmem[w], (v & 0xFFFFu) << s);
    } else if is24(wp.psm) {
        let w = a & 0xFFFFFu;
        atomicAnd(&wmem[w], 0xFF000000u);
        atomicOr(&wmem[w], v & 0xFFFFFFu);
    } else {
        atomicStore(&wmem[a & 0xFFFFFu], v);
    }
}

fn q8(f: f32) -> u32 {
    return u32(clamp(floor(f + 1e-3), 0.0, 255.0));
}

@group(0) @binding(1) var csrc: texture_2d<f32>;
@compute @workgroup_size(8, 8)
fn cs_wb_color(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = wp.x0 + id.x;
    let y = wp.y0 + id.y;
    if x > wp.x1 || y > wp.y1 {
        return;
    }
    let xy = vec2<i32>(i32(x), i32(y));
    let f = textureLoad(csrc, xy, 0);
    let r = q8(f.r);
    let g = q8(f.g);
    let b = q8(f.b);
    let a = u32(clamp(floor(f.a * 128.0 + 1e-3), 0.0, 255.0));
    var v = r | (g << 8u) | (b << 16u) | (a << 24u);
    if wp.psm == 0x02u || wp.psm == 0x0Au {
        v = (r >> 3u) | ((g >> 3u) << 5u) | ((b >> 3u) << 10u) | (select(0u, 1u, (a & 0x80u) != 0u) << 15u);
    }
    store(xy, v);
}

@group(0) @binding(7) var dsrc: texture_depth_2d;
@compute @workgroup_size(8, 8)
fn cs_wb_depth(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = wp.x0 + id.x;
    let y = wp.y0 + id.y;
    if x > wp.x1 || y > wp.y1 {
        return;
    }
    let xy = vec2<i32>(i32(x), i32(y));
    // d * 2^32 is exact in f32 (a power of two); its fraction x - floor(x) too
    let z = textureLoad(dsrc, xy, 0) * 4294967296.0;
    var v = 0u;
    if z >= 4294967296.0 {
        v = 0xFFFFFFFFu;
    } else if z > 0.0 {
        let fl = floor(z);
        v = u32(fl) + select(0u, 1u, z - fl >= 0.5);
    }
    store(xy, v);
}

// ---- the merge ----

struct M {
    psm: u32,
    _p0: u32,
    _p1: u32,
    _p2: u32,
};
@group(0) @binding(6) var<uniform> mp: M;
@group(0) @binding(4) var<storage, read> rmem: array<u32>;
@group(0) @binding(5) var<storage, read> only: array<u32>;

@vertex
fn vs_merge(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

// memory's value for the pixel at `pos`, or None (discarded) when its block is not to be taken
fn taken(pos: vec4<f32>) -> u32 {
    let xy = vec2<i32>(i32(floor(pos.x)), i32(floor(pos.y)));
    let a = textureLoad(amap, xy, 0).r;
    var blk: u32;
    var v: u32;
    if is16(mp.psm) {
        blk = (a >> 7u) & 16383u;
        v = (rmem[(a >> 1u) & 0xFFFFFu] >> ((a & 1u) * 16u)) & 0xFFFFu;
    } else {
        blk = (a >> 6u) & 16383u;
        v = rmem[a & 0xFFFFFu];
        if is24(mp.psm) {
            v = v & 0xFFFFFFu;
        }
    }
    if (only[blk >> 5u] & (1u << (blk & 31u))) == 0u {
        discard;
    }
    return v;
}

@fragment
fn fs_merge_color(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let v = taken(pos);
    if mp.psm == 0x02u || mp.psm == 0x0Au {
        return vec4<f32>(f32((v & 0x1Fu) << 3u), f32(((v >> 5u) & 0x1Fu) << 3u), f32(((v >> 10u) & 0x1Fu) << 3u), select(0.0, 1.0, (v & 0x8000u) != 0u));
    }
    if is24(mp.psm) {
        return vec4<f32>(f32(v & 255u), f32((v >> 8u) & 255u), f32((v >> 16u) & 255u), 1.0);
    }
    return vec4<f32>(f32(v & 255u), f32((v >> 8u) & 255u), f32((v >> 16u) & 255u), f32(v >> 24u) / 128.0);
}

@fragment
fn fs_merge_depth(@builtin(position) pos: vec4<f32>) -> @builtin(frag_depth) f32 {
    return f32(taken(pos)) * (1.0 / 4294967296.0);
}
