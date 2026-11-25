//! (lane vu1rest, N4) The map passes natively: the commands `CVisual::VuMapPasses` (decomp `vis_vu.cpp`)
//! appends after a batch's kick -- the detail layers (48/50), the specular map (52/54), the light maps
//! (56/58), the shadow maps (60/62) and the projected map (118/120) -- each in two flavours two tags apart:
//! the first on the batch's own vertices (vi01 + 4, the count at +2.z, the output at 40) ending in `jr vi06`
//! to 752 (tag 40's body: the triangles kicked again with this pass's texture), the second on the clip
//! path's polygon (vi08, vi10 vertices, the output at 150) ending at 847 (tag 42's: the strip kicked).
//!
//! Each pass's command carries its data in the quadwords after it (the list's cursor vi14 is moved past
//! them): a GIF packet kicked first (the texture select: `xgkick` of qw `340 + vi14`), then the pass's
//! constants, read through vi05. The count at the command's `.z` (`ilw.z vi07, 339(vi14)`) is a loop for
//! the detail and specular passes (VuCommand writes 1), the light map's "first" flag (the select kicked and
//! skipped only for the first light), and unused but decremented in the projected and shadow passes.
//! The start registers (vi03 source, vi04 output, vi09 count) are saved at qw 339 and reloaded per loop.
//!
//! **Timing** (`vu --example plan_dump` on the recordings: tags 48 and 52 ran there, 1,628-2,412 invocations
//! each; the others by the same rules, and held to the interpreter by the fuzz): every pair here sees the
//! newest value of every register but two facts: the specular pass's FMAND (1291) reads the MAC of 1287
//! (the newest FMAC: 1288-1290 make none), and 1260's `addx.w vf27 | mr32.w vf27` writes one lane from both
//! halves -- the upper's result lands after the lower's (`tc`'s deferred write), so vf27.w is the ADD's. The
//! quotients are read 28 (1189 -> 1217), 45 (1269 -> 1314), 8 (1364 -> 1372) and 10 (1431 -> 1441) pairs after
//! their DIVs (latency 7: the new Q); the specular pass's MFP (1287) is 26 pairs after its ERLENG (latency
//! 24: the new P; plan_dump agrees on every recorded invocation) and 1298's follows a WAITP. No branch reads
//! a VI the pair before wrote (1292's is written by a FMAND, which `analyzeBranchVI` never delays), and no
//! DIV or ERLENG is in flight where a pass leaves.
//!
//! **Held**: 48, 50 and 52 by the recordings and live; 54 live; 60/62 (the shadow maps) live on M51 `--play`
//! (a player's SEAL casts one: 4 and 242 invocations in 400 frames); 56/58 and 118/120 are **fuzz-held only**
//! -- no recording or live run met a light-map or projected-map pass (`tests/native_rest.rs`).

#![allow(clippy::needless_range_loop)]

use super::rest::{M, V, W, X, XY, XYW, XYZ, XYZW, Y, YZ, Z, ZW, bc, erleng, mac_of, max4, min4, mr32, outer, plant};
use super::{Cx, Handler, Next, TABLE};
use crate::float::hw;
use crate::native::Refusal;

pub const TAG48: u32 = TABLE + 48;
pub const TAG50: u32 = TABLE + 50;
pub const TAG52: u32 = TABLE + 52;
pub const TAG54: u32 = TABLE + 54;
pub const TAG56: u32 = TABLE + 56;
pub const TAG58: u32 = TABLE + 58;
pub const TAG60: u32 = TABLE + 60;
pub const TAG62: u32 = TABLE + 62;
pub const TAG118: u32 = TABLE + 118;
pub const TAG120: u32 = TABLE + 120;

/// A pass's handler (its body, then its tail through [`super::rest::tail`]) and its body alone (leaving
/// with `Next::End(tail pc)`: the per-handler check's entry).
macro_rules! pass {
    ($tag:ident, $body:ident, $pass:ident, $jr:expr) => {
        pub fn $tag(cx: &mut Cx) -> Result<Next, Refusal> {
            let pc = $pass(cx)?;
            super::rest::tail(cx, $jr, pc)
        }
        fn $body(cx: &mut Cx) -> Result<Next, Refusal> {
            Ok(Next::End($pass(cx)?))
        }
    };
}

pass!(tag48, body48, pass48, 1140);
pass!(tag50, body50, pass50, 1140);
pass!(tag52, body52, pass52, 1321);
pass!(tag54, body54, pass54, 1321);
pass!(tag56, body56, pass56, 1232);
pass!(tag58, body58, pass58, 1232);
pass!(tag60, body60, pass60, 1470);
pass!(tag62, body62, pass62, 1470);
pass!(tag118, body118, pass118, 1385);
pass!(tag120, body120, pass120, 1385);

/// The bodies by jump-table target.
pub(super) fn body(target: u32) -> Option<Handler> {
    Some(match target {
        TAG48 => body48,
        TAG50 => body50,
        TAG52 => body52,
        TAG54 => body54,
        TAG56 => body56,
        TAG58 => body58,
        TAG60 => body60,
        TAG62 => body62,
        TAG118 => body118,
        TAG120 => body120,
        _ => return None,
    })
}

/// The two flavours' openings: (a) the batch's vertices (`iaddiu vi03, vi01, 4` -- 48: `vi00, 40`, the
/// vertices already at 40 --, `iaddiu vi04, vi00, 40`, `iaddiu vi06, vi00, 752`, `ilw.z vi09, 2(vi01)`),
/// four pairs; (b) the clipped polygon (`iadd vi03, vi00, vi08` -- 50: `vi00, 150` --, `iaddiu vi04, vi00,
/// 150`, `iaddiu vi06, vi00, 847`, `b`, `iaddiu vi09, vi10, 0` in its delay slot), five. The jump-table pair
/// before either.
fn open_a(m: &mut M, src: u32) {
    m.svi(3, src);
    m.svi(4, 40);
    m.svi(6, 752);
    let v = m.ilw(1, 2, 2);
    m.svi(9, v);
    m.n(2 + 4);
}

fn open_b(m: &mut M, src: u32) {
    m.svi(3, src);
    m.svi(4, 150);
    m.svi(6, 847);
    m.svi(9, m.vi(10));
    m.n(2 + 5);
}

/// `isw.x vi03 / .y vi04 / .z vi09, 339(vi00)`: the start saved.
fn save(m: &mut M) {
    let (a, b, c) = (m.vi(3), m.vi(4), m.vi(9));
    m.isw(0, 339, 0, a);
    m.isw(0, 339, 1, b);
    m.isw(0, 339, 2, c);
}

/// `ilw.x vi03 / .y vi04 / .z vi09, 339(vi00)`: the start reloaded.
fn reload(m: &mut M) {
    let a = m.ilw(0, 339, 0);
    m.svi(3, a);
    let b = m.ilw(0, 339, 1);
    m.svi(4, b);
    let c = m.ilw(0, 339, 2);
    m.svi(9, c);
}

/// The jump `jr vi06` (and its delay slot): the pc it leaves for, MAC folded in.
fn jr6(mut m: M) -> u32 {
    m.n(2);
    m.done();
    m.vi(6) & 2047
}

/// `mulax.xyzw acc, vf01, v.x` ... `maddw.xyzw vfR, vf04, vf00w`: a vertex through the camera (vf01-04).
#[inline(always)]
fn camera(m: &mut M, v: V, r: usize) {
    let a = hw::mul4(m.vf(1), bc(v, 0));
    m.fa(XYZW, a);
    let a = hw::madd4(m.acc(), m.vf(2), bc(v, 1));
    m.fa(XYZW, a);
    let a = hw::madd4(m.acc(), m.vf(3), bc(v, 2));
    m.fa(XYZW, a);
    let r4 = hw::madd4(m.acc(), m.vf(4), bc(m.vf(0), 3));
    m.fm(r, XYZW, r4);
}

/// `mulax.w acc, vf00, u.x`, `madday.w acc, vf00, u.y`, `maddz.w vfR, vf00, u.z`: a dot product's sum into
/// lane w (u already the products).
#[inline(always)]
fn dot_w(m: &mut M, u: V, r: usize) {
    let v0 = m.vf(0);
    let a = hw::mul4(v0, bc(u, 0));
    m.fa(W, a);
    let a = hw::madd4(m.acc(), v0, bc(u, 1));
    m.fa(W, a);
    let a = hw::madd4(m.acc(), v0, bc(u, 2));
    m.fm(r, W, a);
}

// ---------------------------------------------------------------------------------------------------
// 48 / 50: the detail layers

/// 932 `b 1108`: 1108 `iaddiu vi03, vi00, 40` (the vertices tag 8 left at 40), 1109-1111.
fn pass48(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    open_a(&mut m, 40);
    detail(m)
}

/// 934 `b 1142`: 1142 `iaddiu vi03, vi00, 150`, 1143-1146 (`b 1112`).
fn pass50(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    open_b(&mut m, 150);
    detail(m)
}

/// 1112-1141: per layer (vi07 of them: the command's `.z`), its select kicked and the vertices' UVs (.xy
/// of each vertex's first quadword) scaled by the layer's float (qw +7.x) into the output, vi14 past the
/// layer's eight quadwords.
fn detail(mut m: M) -> Result<u32, Refusal> {
    save(&mut m); // 1112-1114
    let v = m.ilw(14, 339, 2); // 1115 ilw.z vi07, 339(vi14)
    m.svi(7, v);
    m.n(4);
    loop {
        m.svi(5, m.vi(14) + 340); // 1116
        m.svi(14, m.vi(14) + 8); // 1117
        reload(&mut m); // 1118-1120
        m.svi(7, m.vi(7).wrapping_sub(1)); // 1121
        m.kick(5); // 1122 xgkick vi05; 1123
        m.lqd(25, XYZW, 3, 0); // 1124 lq vf25, 0(vi03)
        m.lqd(30, X, 5, 7); // 1125 lq.x vf30, 7(vi05)
        m.n(10);
        loop {
            let r = hw::mul4(m.vf(25), bc(m.vf(30), 0)); // 1126 mulx.xy vf25, vf25, vf30x
            m.fm(25, XY, r);
            m.svi(9, m.vi(9).wrapping_sub(1)); // 1127
            m.svi(3, m.vi(3) + 3); // 1128; 1129
            m.sqr(25, XY, 4, 0); // 1130 sq.xy vf25, 0(vi04); 1131-1133
            m.lqd(25, XYZW, 3, 0); // 1134; 1135
            m.svi(4, m.vi(4) + 3); // 1136 ibne vi09, vi00, 1126; 1137 iaddiu vi04, vi04, 3 (its delay slot)
            m.n(12);
            if m.vi(9) == 0 {
                break;
            }
        }
        m.n(2); // 1138 ibne vi07, vi00, 1116; 1139
        if m.vi(7) == 0 {
            break;
        }
        m.over()?;
    }
    Ok(jr6(m)) // 1140 jr vi06, 1141
}

// ---------------------------------------------------------------------------------------------------
// 52 / 54: the specular map

/// 936 `b 1234`: 1234 `iaddiu vi03, vi01, 4`, 1235-1237.
fn pass52(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    let s = m.vi(1) + 4;
    open_a(&mut m, s);
    specular(m)
}

/// 938 `b 1323`: 1323 `iadd vi03, vi00, vi08`, 1324-1327 (`b 1238`).
fn pass54(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    let s = m.vi(8);
    open_b(&mut m, s);
    specular(m)
}

/// 1238-1322: per pass (vi07: the command's `.z`), the select kicked (vi05), the frame (qw +6..+8: vf17-19,
/// their w the camera's position), the band (+9: vf27; +10.xyw: vf23); per vertex the reflected eye vector
/// through the frame to a UV (.xy) and the colour's alpha scaled (vf27 to +1 of the output).
fn specular(mut m: M) -> Result<u32, Refusal> {
    m.svi(5, m.vi(14) + 340); // 1238
    save(&mut m); // 1239-1241
    let v = m.ilw(14, 339, 2); // 1242 ilw.z vi07, 339(vi14)
    m.svi(7, v);
    m.n(5);
    loop {
        reload(&mut m); // 1243-1245
        m.svi(7, m.vi(7).wrapping_sub(1)); // 1246
        m.kick(5); // 1247 xgkick vi05; 1248
        m.lqd(17, XYZW, 5, 6); // 1249-1252
        m.lqd(18, XYZW, 5, 7);
        m.lqd(19, XYZW, 5, 8);
        m.lqd(27, XYZW, 5, 9);
        m.lqd(23, XYW, 5, 10); // 1253 lq.xyw vf23, 10(vi05)
        let v0 = m.vf(0);
        let r = hw::add4(v0, bc(m.vf(17), 3)); // 1254 addw.x vf20, vf00, vf17w | lq vf24, 0(vi03)
        m.lqd(24, XYZW, 3, 0);
        m.fm(20, X, r);
        let r = hw::add4(v0, bc(m.vf(18), 3)); // 1255 addw.y vf20, vf00, vf18w | lq vf25, 1(vi03)
        m.lqd(25, XYZW, 3, 1);
        m.fm(20, Y, r);
        let r = hw::add4(v0, bc(m.vf(19), 3)); // 1256 addw.z vf20, vf00, vf19w | iaddiu vi14, vi14, 11
        m.svi(14, m.vi(14) + 11);
        m.fm(20, Z, r);
        let r = hw::add4(v0, bc(m.vf(27), 3)); // 1257 addw.x vf30, vf00, vf27w | lq.w vf20, 2(vi03); 1258
        m.lqd(20, W, 3, 2);
        m.fm(30, X, r);
        m.n(16);
        loop {
            let r = hw::sub4(m.vf(24), m.vf(20)); // 1259 sub.xyz vf28, vf24, vf20 | mr32.yz vf29, vf25
            let l = mr32(m.vf(25));
            m.fm(28, XYZ, r);
            m.put(29, YZ, l);
            // 1260 addx.w vf27, vf00, vf30x | mr32.w vf27, vf30: both write vf27.w; the upper lands last
            let r = hw::add4(v0, bc(m.vf(30), 0));
            let l = mr32(m.vf(30));
            if plant() == 2 {
                m.fm(27, W, r);
                m.put(27, W, l);
            } else {
                m.put(27, W, l);
                m.fm(27, W, r);
            }
            let r = hw::add4(v0, bc(m.vf(24), 3)); // 1261 addw.x vf29, vf00, vf24w | erleng.xyz p, vf28
            m.cx.s.p = erleng(m.vf(28));
            m.fm(29, X, r);
            let v = m.vf(24); // 1262-1265: the vertex through the camera, into vf24
            camera(&mut m, v, 24);
            let r = hw::mul4(m.vf(28), m.vf(29)); // 1266 mul.xyz vf21, vf28, vf29
            m.fm(21, XYZ, r);
            let a = hw::mul4(v0, bc(m.vf(21), 0)); // 1267 mulax.w acc, vf00, vf21x
            m.fa(W, a);
            let a = hw::madd4(m.acc(), v0, bc(m.vf(21), 1)); // 1268 madday.w acc, vf00, vf21y | loi 1/128
            m.fa(W, a);
            m.cx.s.i = 0x3C00_0000;
            let r = hw::madd4(m.acc(), v0, bc(m.vf(21), 2)); // 1269 maddz.w vf21, vf00, vf21z | div q, vf00w, vf24w
            m.cx.s.q = hw::div(v0[3], m.vf(24)[3]);
            m.fm(21, W, r);
            let r = hw::mul4(m.vf(20), m.i()); // 1270 muli.w vf20, vf20, i
            m.fm(20, W, r);
            m.cx.s.i = 0xC000_0000; // 1271 loi -2.0; 1272
            let r = hw::mul4(m.vf(21), m.i()); // 1273 muli.w vf21, vf21, i
            m.fm(21, W, r);
            m.cx.s.i = 0x3F00_0000; // 1274 loi 0.5; 1275
            let r = hw::add4(v0, m.i()); // 1276 addi.y vf31, vf00, i
            m.fm(31, Y, r);
            let r = hw::mul4(m.vf(29), bc(m.vf(21), 3)); // 1277 mulw.xyz vf22, vf29, vf21w | iaddi vi09, vi09, -1
            m.svi(9, m.vi(9).wrapping_sub(1));
            m.fm(22, XYZ, r);
            m.svi(3, m.vi(3) + 3); // 1278
            m.svi(4, m.vi(4) + 3); // 1279
            m.lqd(24, XYZW, 3, 0); // 1280 lq vf24, 0(vi03)
            let r = hw::add4(m.vf(22), m.vf(28)); // 1281 add.xyz vf26, vf22, vf28
            m.fm(26, XYZ, r);
            m.cx.s.i = 0x3F80_0000; // 1282 loi 1.0
            let r = hw::add4(v0, m.i()); // 1283 addi.z vf23, vf00, i; 1284
            m.fm(23, Z, r);
            let u = m.vf(26);
            let a = hw::mul4(m.vf(17), bc(u, 0)); // 1285 mulax.xyz acc, vf17, vf26x
            m.fa(XYZ, a);
            let a = hw::madd4(m.acc(), m.vf(18), bc(u, 1)); // 1286 madday.xyz acc, vf18, vf26y
            m.fa(XYZ, a);
            let mac1286 = if plant() == 1 { mac_of(a, XYZ) } else { 0 };
            let r = hw::madd4(m.acc(), m.vf(19), bc(u, 2)); // 1287 maddz.xyz vf26, vf19, vf26z | mfp.w vf31, p
            let p = m.cx.s.p;
            m.put(31, W, [p; 4]);
            m.fm(26, XYZ, r);
            m.svi(5, 32); // 1288; 1289 iaddiu vi05, vi00, 32
            m.cx.s.i = 0x3F00_0000; // 1290 loi 0.5
            // 1291 fmand vi13, vi05: the MAC of 1287 (four pairs back, and the newest), its z sign (32)
            let mac = if plant() == 1 { mac1286 } else { m.mac_now() };
            m.svi(13, mac & m.vi(5));
            m.n(33); // 1259-1291
            // 1292 ibeq vi13, vi00, 1302 (vi13 a FMAND's: never delayed); 1293
            m.n(2);
            if m.vi(13) != 0 {
                let r = hw::add4(m.vf(26), bc(m.vf(23), 1)); // 1294 addy.z vf23, vf26, vf23y
                m.fm(23, Z, r);
                let r = max4(m.vf(26), bc(v0, 1)); // 1295 maxy.z vf26, vf26, vf00y | loi 2.0
                m.put(26, Z, r);
                m.cx.s.i = 0x4000_0000;
                m.cx.s.p = erleng(m.vf(26)); // 1296 erleng.xyz p, vf26; 1297 waitp
                let r = hw::mul4(m.vf(23), bc(m.vf(23), 3)); // 1298 mulw.z vf23, vf23, vf23w | mfp.w vf31, p
                let p = m.cx.s.p;
                m.put(31, W, [p; 4]);
                m.fm(23, Z, r);
                m.n(8); // 1294-1301
            }
            let r = hw::mul4(m.vf(26), bc(m.vf(31), 3)); // 1302 mulw.xy vf26, vf26, vf31w
            m.fm(26, XY, r);
            let r = max4(m.vf(23), bc(v0, 1)); // 1303 maxy.z vf23, vf23, vf00y
            m.put(23, Z, r);
            let r = hw::mul4(m.vf(27), bc(m.vf(20), 3)); // 1304 mulw.w vf27, vf27, vf20w; 1305
            m.fm(27, W, r);
            let r = hw::mul4(m.vf(26), bc(m.vf(23), 0)); // 1306 mulx.xy vf26, vf26, vf23x | lq vf25, 1(vi03)
            m.lqd(25, XYZW, 3, 1);
            m.fm(26, XY, r);
            let r = hw::mul4(m.vf(27), bc(m.vf(23), 2)); // 1307; 1308 mulz.w vf27, vf27, vf23z; 1309
            m.fm(27, W, r);
            let r = hw::add4(m.vf(26), bc(m.vf(31), 1)); // 1310 addy.xy vf26, vf26, vf31y
            m.fm(26, XY, r);
            m.lqd(20, W, 3, 2); // 1311 lq.w vf20, 2(vi03); 1312, 1313
            let r = hw::mul4(m.vf(26), m.q()); // 1314 mulq.xy vf26, vf26, q; 1315
            m.fm(26, XY, r);
            m.sqr(27, XYZW, 4, -2); // 1316 sq.xyzw vf27, -2(vi04)
            m.sqr(26, XY, 4, -3); // 1317 ibne vi09, vi00, 1259; 1318 sq.xy vf26, -3(vi04) (its delay slot)
            m.n(17);
            if m.vi(9) == 0 {
                break;
            }
            m.over()?;
        }
        m.n(2); // 1319 ibne vi07, vi00, 1243; 1320
        if m.vi(7) == 0 {
            break;
        }
        m.over()?;
    }
    Ok(jr6(m)) // 1321 jr vi06, 1322
}

// ---------------------------------------------------------------------------------------------------
// 56 / 58: the light maps

/// 940 `b 1152`: 1152 `iaddiu vi03, vi01, 4`, 1153-1155. Fuzz-held only.
fn pass56(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    let s = m.vi(1) + 4;
    open_a(&mut m, s);
    light(m)
}

/// 942 `b 1147`: 1147 `iadd vi03, vi00, vi08`, 1148-1151 (`b 1156`). Fuzz-held only.
fn pass58(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    let s = m.vi(8);
    open_b(&mut m, s);
    light(m)
}

/// 1156-1233: one light (`VuLightMap`: the first light's command carries the select, kicked and skipped:
/// six quadwords), its position (+0: vf21), ranges (+1: vf27) and colour (+2: vf17); per vertex the light's
/// direction in the vertex's frame to a UV (vf22.xy through 1/w), the falloff into the colour's alpha.
fn light(mut m: M) -> Result<u32, Refusal> {
    m.svi(5, m.vi(14) + 340); // 1156
    let v = m.ilw(14, 339, 2); // 1157 ilw.z vi07, 339(vi14)
    m.svi(7, v);
    save(&mut m); // 1158-1160
    m.n(7); // .. 1161 ibeq vi07, vi00, 1167; 1162
    if m.vi(7) != 0 {
        m.kick(5); // 1163 xgkick vi05; 1164
        m.svi(5, m.vi(5) + 6); // 1165
        m.svi(14, m.vi(14) + 6); // 1166
        m.n(4);
    }
    reload(&mut m); // 1167-1169
    m.lqd(24, XYZW, 3, 0); // 1170, 1171
    m.lqd(25, XYZW, 3, 1);
    m.lqd(17, XYZW, 5, 2); // 1172-1174
    m.lqd(21, XYZW, 5, 0);
    m.lqd(27, XYZW, 5, 1);
    let v0 = m.vf(0);
    let r = hw::add4(m.vf(17), bc(v0, 0)); // 1175 addx.xyzw vf20, vf17, vf00x | iaddiu vi05, vi05, 3
    m.svi(5, m.vi(5) + 3);
    m.fm(20, XYZW, r);
    m.svi(14, m.vi(14) + 3); // 1176
    m.n(10);
    loop {
        let r = hw::sub4(m.vf(21), m.vf(24)); // 1177 sub.xyz vf30, vf21, vf24 | mr32.yz vf26, vf25
        let l = mr32(m.vf(25));
        m.fm(30, XYZ, r);
        m.put(26, YZ, l);
        let r = hw::add4(v0, bc(m.vf(24), 3)); // 1178-1180; 1181 addw.x vf26, vf00, vf24w
        m.fm(26, X, r);
        let v = m.vf(24); // 1182-1185: through the camera into vf29
        camera(&mut m, v, 29);
        m.cx.s.q = hw::div(v0[3], m.vf(29)[3]); // 1186-1188; 1189 div q, vf00w, vf29w
        let l = mr32(m.vf(26)); // 1190 mr32.xy vf29, vf26
        m.put(29, XY, l);
        m.cx.s.i = 0xBF80_0000; // 1191 loi -1.0; 1192, 1193
        let r = hw::add4(v0, bc(m.vf(26), 0)); // 1194 addx.z vf29, vf00, vf26x
        m.fm(29, Z, r);
        let r = hw::mul4(m.vf(29), m.i()); // 1195 muli.yz vf29, vf29, i
        m.fm(29, YZ, r);
        let (a, b) = outer(m.vf(29), m.vf(26)); // 1196 opmula.xyz acc, vf29, vf26
        let r = hw::mul4(a, b);
        m.fa(XYZ, r);
        let (a, b) = outer(m.vf(26), m.vf(29)); // 1197 opmsub.xyz vf28, vf26, vf29
        let r = hw::msub4(m.acc(), a, b);
        m.fm(28, XYZ, r);
        let r = hw::mul4(m.vf(29), bc(m.vf(27), 1)); // 1198 muly.xyz vf29, vf29, vf27y
        m.fm(29, XYZ, r);
        let r = hw::mul4(m.vf(28), bc(m.vf(27), 1)); // 1199 muly.xyz vf28, vf28, vf27y
        m.fm(28, XYZ, r);
        let r = hw::mul4(m.vf(30), m.vf(29)); // 1200 mul.xyz vf31, vf30, vf29
        m.fm(31, XYZ, r);
        let u = m.vf(31); // 1201-1203
        dot_w(&mut m, u, 23);
        let r = hw::mul4(m.vf(30), m.vf(28)); // 1204 mul.xyz vf31, vf30, vf28 | iaddiu vi03, vi03, 3
        m.svi(3, m.vi(3) + 3);
        m.fm(31, XYZ, r);
        let u = m.vf(31); // 1205-1207 (1207's lower: loi 0.5)
        dot_w(&mut m, u, 22);
        m.cx.s.i = 0x3F00_0000;
        let r = hw::add4(v0, bc(m.vf(23), 3)); // 1208 addw.x vf22, vf00, vf23w
        m.fm(22, X, r);
        let r = hw::add4(v0, bc(m.vf(22), 3)); // 1209 addw.y vf22, vf00, vf22w
        m.fm(22, Y, r);
        let r = hw::add4(m.vf(22), m.i()); // 1210 addi.xy vf22, vf22, i
        m.fm(22, XY, r);
        let r = hw::mul4(m.vf(30), m.vf(26)); // 1211 mul.xyz vf31, vf30, vf26
        m.fm(31, XYZ, r);
        let u = m.vf(31); // 1212-1214
        dot_w(&mut m, u, 23);
        let r = max4(m.vf(23), bc(v0, 0)); // 1215 maxx.w vf23, vf23, vf00x
        m.put(23, W, r);
        let r = min4(m.vf(23), bc(v0, 3)); // 1216 miniw.w vf22, vf23, vf00w
        m.put(22, W, r);
        let r = hw::mul4(m.vf(22), m.q()); // 1217 mulq.xy vf22, vf22, q
        m.fm(22, XY, r);
        let r = hw::sub4(m.vf(27), bc(m.vf(23), 3)); // 1218 subw.z vf23, vf27, vf23w
        m.fm(23, Z, r);
        let r = hw::mul4(m.vf(27), bc(m.vf(23), 2)); // 1219 mulz.w vf23, vf27, vf23z | loi 0.5
        m.fm(23, W, r);
        m.cx.s.i = 0x3F00_0000;
        let r = min4(m.vf(23), bc(v0, 3)); // 1220 miniw.w vf23, vf23, vf00w
        m.put(23, W, r);
        let r = max4(m.vf(23), bc(v0, 0)); // 1221 maxx.w vf23, vf23, vf00x
        m.put(23, W, r);
        let r = hw::mul4(m.vf(23), m.i()); // 1222 muli.w vf23, vf23, i
        m.fm(23, W, r);
        let r = hw::mul4(m.vf(17), bc(m.vf(23), 3)); // 1223 mulw.xyzw vf20, vf17, vf23w
        m.fm(20, XYZW, r);
        let r = hw::mul4(m.vf(20), bc(m.vf(22), 3)); // 1224 mulw.w vf20, vf20, vf22w
        m.fm(20, W, r);
        m.lqd(24, XYZW, 3, 0); // 1225, 1226
        m.lqd(25, XYZW, 3, 1);
        m.sqr(22, XY, 4, 0); // 1227 sq.xy vf22, 0(vi04)
        m.svi(9, m.vi(9).wrapping_sub(1)); // 1228
        m.sqr(20, XYZW, 4, 1); // 1229 sq.xyzw vf20, 1(vi04)
        m.svi(4, m.vi(4) + 3); // 1230 ibne vi09, vi00, 1177; 1231 iaddiu vi04, vi04, 3 (its delay slot)
        m.n(55);
        if m.vi(9) == 0 {
            break;
        }
        m.over()?;
    }
    Ok(jr6(m)) // 1232 jr vi06, 1233
}

// ---------------------------------------------------------------------------------------------------
// 118 / 120: the projected map

/// 1002 `b 1328`: 1328 `iaddiu vi03, vi01, 4`, 1329-1331. Fuzz-held only.
fn pass118(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    let s = m.vi(1) + 4;
    open_a(&mut m, s);
    projected(m)
}

/// 1004 `b 1387`: 1387 `iadd vi03, vi00, vi08`, 1388-1391 (`b 1332`). Fuzz-held only.
fn pass120(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    let s = m.vi(8);
    open_b(&mut m, s);
    projected(m)
}

/// 1332-1386: the map (`VuProjectedMap`: the select, the projection +6..+9: vf17-20, its position +10:
/// vf21, the colour +11: vf28); per vertex the projection to a UV (vf22.xy through 1/w), the facing (the
/// normal against the map's direction, clamped 0..1) into the colour's alpha.
fn projected(mut m: M) -> Result<u32, Refusal> {
    save(&mut m); // 1332-1334
    let v = m.ilw(14, 339, 2); // 1335 ilw.z vi07, 339(vi14)
    m.svi(7, v);
    m.svi(5, m.vi(14) + 340); // 1336
    m.svi(14, m.vi(14) + 12); // 1337
    reload(&mut m); // 1338-1340
    m.svi(7, m.vi(7).wrapping_sub(1)); // 1341
    m.kick(5); // 1342 xgkick vi05; 1343
    m.lqd(24, XYZW, 3, 0); // 1344-1351
    m.lqd(25, XYZW, 3, 1);
    m.lqd(21, XYZW, 5, 10);
    m.lqd(17, XYZW, 5, 6);
    m.lqd(18, XYZW, 5, 7);
    m.lqd(19, XYZW, 5, 8);
    m.lqd(28, XYZW, 5, 11);
    m.lqd(20, XYZW, 5, 9);
    m.n(20);
    let v0 = m.vf(0);
    loop {
        let r = hw::sub4(m.vf(21), m.vf(24)); // 1352 sub.xyz vf30, vf21, vf24 | mr32.z vf26, vf24
        let l = mr32(m.vf(24));
        m.fm(30, XYZ, r);
        m.put(26, Z, l);
        let v = m.vf(24);
        let a = hw::mul4(m.vf(17), bc(v, 0)); // 1353 mulax.xyz acc, vf17, vf24x
        m.fa(XYZ, a);
        let a = hw::madd4(m.acc(), m.vf(18), bc(v, 1)); // 1354
        m.fa(XYZ, a);
        let a = hw::madd4(m.acc(), m.vf(19), bc(v, 2)); // 1355
        m.fa(XYZ, a);
        let r = hw::madd4(m.acc(), m.vf(20), bc(v0, 3)); // 1356 maddw.xyz vf22, vf20, vf00w | mr32.y vf26, vf26
        let l = mr32(m.vf(26));
        m.fm(22, XYZ, r);
        m.put(26, Y, l);
        let l = m.vf(25); // 1357 mulax.xyzw acc, vf01, vf24x | move.zw vf26, vf25 (and 1358-1360)
        camera(&mut m, v, 29);
        m.put(26, ZW, l);
        let l = mr32(m.vf(26)); // 1361 mr32.xyz vf26, vf26
        m.put(26, XYZ, l);
        m.cx.s.i = 0x4E6E_6B28; // 1362 loi 1e9; 1363
        let r = hw::add4(v0, m.i()); // 1364 addi.w vf26, vf00, i | div q, vf00w, vf29w
        m.cx.s.q = hw::div(v0[3], m.vf(29)[3]);
        m.fm(26, W, r);
        let r = hw::mul4(m.vf(30), m.vf(26)); // 1365 mul.xyz vf30, vf30, vf26; 1366-1368
        m.fm(30, XYZ, r);
        let (u, s) = (m.vf(30), m.vf(26)); // 1369-1371: vf26 * vf30's lanes summed into vf30.w
        let a = hw::mul4(s, bc(u, 0));
        m.fa(W, a);
        let a = hw::madd4(m.acc(), s, bc(u, 1));
        m.fa(W, a);
        let r = hw::madd4(m.acc(), s, bc(u, 2));
        m.fm(30, W, r);
        let r = hw::mul4(m.vf(22), m.q()); // 1372 mulq.xy vf22, vf22, q; 1373
        m.fm(22, XY, r);
        let u = m.vf(29); // 1374-1376: vf29's length squared into vf29.w (with moves and stores beside)
        let a = hw::mul4(v0, bc(u, 0)); // 1374 mulax.w acc, vf00, vf29x | move.xyzw vf26, vf28
        m.fa(W, a);
        let l = m.vf(28);
        m.put(26, XYZW, l);
        let a = hw::madd4(m.acc(), v0, bc(u, 1)); // 1375 madday.w acc, vf00, vf29y | iaddiu vi03, vi03, 3
        m.fa(W, a);
        m.svi(3, m.vi(3) + 3);
        let r = hw::madd4(m.acc(), v0, bc(u, 2)); // 1376 maddz.w vf29, vf00, vf29z | sq.xy vf22, 0(vi04)
        m.sqr(22, XY, 4, 0);
        m.fm(29, W, r);
        let r = max4(m.vf(30), bc(v0, 1)); // 1377 maxy.w vf30, vf30, vf00y
        m.put(30, W, r);
        let r = min4(m.vf(30), bc(v0, 3)); // 1378 miniw.w vf30, vf30, vf00w | lq vf24, 0(vi03)
        m.lqd(24, XYZW, 3, 0);
        m.put(30, W, r);
        m.lqd(25, XYZW, 3, 1); // 1379
        let r = hw::mul4(m.vf(26), bc(m.vf(30), 3)); // 1380 mulw.w vf26, vf26, vf30w
        m.fm(26, W, r);
        m.svi(9, m.vi(9).wrapping_sub(1)); // 1381
        m.svi(4, m.vi(4) + 3); // 1382
        m.sqr(26, XYZW, 4, -2); // 1383 ibne vi09, vi00, 1352; 1384 sq.xyzw vf26, -2(vi04) (its delay slot)
        m.n(33);
        if m.vi(9) == 0 {
            break;
        }
        m.over()?;
    }
    Ok(jr6(m)) // 1385 jr vi06, 1386
}

// ---------------------------------------------------------------------------------------------------
// 60 / 62: the shadow maps

/// 944 `b 1392`: 1392 `iaddiu vi03, vi01, 4`, 1393-1395.
fn pass60(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    let s = m.vi(1) + 4;
    open_a(&mut m, s);
    shadow(m)
}

/// 946 `b 1472`: 1472 `iadd vi03, vi00, vi08`, 1473-1476 (`b 1396`).
fn pass62(cx: &mut Cx) -> Result<u32, Refusal> {
    let mut m = M::new(cx);
    let s = m.vi(8);
    open_b(&mut m, s);
    shadow(m)
}

/// 1396-1471: one shadow map (`VuShadowMap`: the select, the projection +6..+9: vf17-20, position +10:
/// vf21, direction +11: vf23 negated, range and falloff +12: vf27, colour +13: vf28); per vertex the
/// projection to a UV, and the product of three clamped terms -- the facing, the facing to the map's
/// direction, the range's falloff -- into the colour's alpha.
fn shadow(mut m: M) -> Result<u32, Refusal> {
    save(&mut m); // 1396-1398
    let v = m.ilw(14, 339, 2); // 1399 ilw.z vi07, 339(vi14)
    m.svi(7, v);
    m.svi(5, m.vi(14) + 340); // 1400
    m.svi(14, m.vi(14) + 14); // 1401
    reload(&mut m); // 1402-1404
    m.svi(7, m.vi(7).wrapping_sub(1)); // 1405
    m.kick(5); // 1406 xgkick vi05; 1407
    m.lqd(23, XYZW, 5, 11); // 1408
    m.lqd(24, XYZW, 3, 0); // 1409, 1410
    m.lqd(25, XYZW, 3, 1);
    m.cx.s.i = 0xBF80_0000; // 1411 loi -1.0
    m.lqd(21, XYZW, 5, 10); // 1412
    let r = hw::mul4(m.vf(23), m.i()); // 1413 muli.xyzw vf23, vf23, i | lq vf17, 6(vi05)
    m.lqd(17, XYZW, 5, 6);
    m.fm(23, XYZW, r);
    m.lqd(18, XYZW, 5, 7); // 1414-1418
    m.lqd(19, XYZW, 5, 8);
    m.lqd(27, XYZW, 5, 12);
    m.lqd(28, XYZW, 5, 13);
    m.lqd(20, XYZW, 5, 9);
    m.n(23);
    let v0 = m.vf(0);
    loop {
        let r = hw::sub4(m.vf(21), m.vf(24)); // 1419 sub.xyz vf30, vf21, vf24 | mr32.z vf26, vf24
        let l = mr32(m.vf(24));
        m.fm(30, XYZ, r);
        m.put(26, Z, l);
        let v = m.vf(24);
        let a = hw::mul4(m.vf(17), bc(v, 0)); // 1420-1422
        m.fa(XYZ, a);
        let a = hw::madd4(m.acc(), m.vf(18), bc(v, 1));
        m.fa(XYZ, a);
        let a = hw::madd4(m.acc(), m.vf(19), bc(v, 2));
        m.fa(XYZ, a);
        let r = hw::madd4(m.acc(), m.vf(20), bc(v0, 3)); // 1423 maddw.xyz vf22, vf20, vf00w | mr32.y vf26, vf26
        let l = mr32(m.vf(26));
        m.fm(22, XYZ, r);
        m.put(26, Y, l);
        let l = m.vf(25); // 1424 mulax.xyzw acc, vf01, vf24x | move.zw vf26, vf25 (and 1425-1427)
        camera(&mut m, v, 29);
        m.put(26, ZW, l);
        let l = mr32(m.vf(26)); // 1428 mr32.xyz vf26, vf26; 1429, 1430
        m.put(26, XYZ, l);
        m.cx.s.q = hw::div(v0[3], m.vf(29)[3]); // 1431 div q, vf00w, vf29w
        let r = hw::mul4(m.vf(30), m.vf(26)); // 1432 mul.xyz vf30, vf30, vf26; 1433-1435
        m.fm(30, XYZ, r);
        let u = m.vf(30); // 1436-1438
        dot_w(&mut m, u, 30);
        let r = hw::mul4(m.vf(23), m.vf(26)); // 1439 mul.xyz vf29, vf23, vf26; 1440
        m.fm(29, XYZ, r);
        let r = hw::mul4(m.vf(22), m.q()); // 1441 mulq.xy vf22, vf22, q
        m.fm(22, XY, r);
        let r = hw::sub4(m.vf(27), bc(m.vf(30), 3)); // 1442 subw.z vf31, vf27, vf30w
        m.fm(31, Z, r);
        let u = m.vf(29);
        let a = hw::mul4(v0, bc(u, 0)); // 1443 mulax.w acc, vf00, vf29x | move.xyzw vf26, vf28
        m.fa(W, a);
        let l = m.vf(28);
        m.put(26, XYZW, l);
        let a = hw::madd4(m.acc(), v0, bc(u, 1)); // 1444 madday.w acc, vf00, vf29y | iaddiu vi03, vi03, 3
        m.fa(W, a);
        m.svi(3, m.vi(3) + 3);
        let r = hw::madd4(m.acc(), v0, bc(u, 2)); // 1445 maddz.w vf29, vf00, vf29z | sq.xy vf22, 0(vi04)
        m.sqr(22, XY, 4, 0);
        m.fm(29, W, r);
        let r = hw::mul4(m.vf(27), bc(m.vf(31), 2)); // 1446 mulz.w vf31, vf27, vf31z
        m.fm(31, W, r);
        let r = min4(m.vf(30), bc(v0, 3)); // 1447 miniw.w vf30, vf30, vf00w; 1448
        m.put(30, W, r);
        let r = min4(m.vf(29), bc(v0, 3)); // 1449 miniw.w vf29, vf29, vf00w
        m.put(29, W, r);
        if plant() != 4 {
            let r = min4(m.vf(31), bc(v0, 3)); // 1450 miniw.w vf31, vf31, vf00w
            m.put(31, W, r);
        }
        let r = max4(m.vf(30), bc(v0, 1)); // 1451 maxy.w vf30, vf30, vf00y; 1452
        m.put(30, W, r);
        let r = max4(m.vf(29), bc(v0, 1)); // 1453
        m.put(29, W, r);
        let r = max4(m.vf(31), bc(v0, 1)); // 1454; 1455, 1456
        m.put(31, W, r);
        let r = hw::mul4(m.vf(29), bc(m.vf(30), 3)); // 1457 mulw.w vf29, vf29, vf30w; 1458-1460
        m.fm(29, W, r);
        let r = hw::mul4(m.vf(29), bc(m.vf(31), 3)); // 1461 mulw.w vf29, vf29, vf31w; 1462
        m.fm(29, W, r);
        m.lqd(24, XYZW, 3, 0); // 1463, 1464
        m.lqd(25, XYZW, 3, 1);
        let r = hw::mul4(m.vf(26), bc(m.vf(29), 3)); // 1465 mulw.w vf26, vf26, vf29w
        m.fm(26, W, r);
        m.svi(9, m.vi(9).wrapping_sub(1)); // 1466
        m.svi(4, m.vi(4) + 3); // 1467
        m.sqr(26, XYZW, 4, -2); // 1468 ibne vi09, vi00, 1419; 1469 sq.xyzw vf26, -2(vi04) (its delay slot)
        m.n(51);
        if m.vi(9) == 0 {
            break;
        }
        m.over()?;
    }
    Ok(jr6(m)) // 1470 jr vi06, 1471
}
