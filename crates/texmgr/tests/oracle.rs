//! texmgr against oracle op 16, disc-wide: on every map's world, the manager as LoadWorld leaves
//! it, then two command scripts (every buffer loaded and signalled in index order; then in reverse,
//! each hooked up, loaded again -- the relocation path under the old chain --, signalled and
//! relocated) -- every buffer, every texture's and palette's address, select words, palette link,
//! mip parents, and each chain quadword for quadword with its refs and its GIF stream.
//!
//! Then the chains are fed to `gs::Gs` (PATH3) and every texture a chain loaded is decoded out of GS
//! memory by `gs::tex` at its relocated TEX0 (the CLUT loaded at its CBP) and compared with a decode
//! of its own pixels and its palette's bytes written here (CSM1's entry order, the formats' packing).
//! Negative controls: a TEX0 one block off, and a chain with one BITBLTBUF one block off, must fail.
//!
//! SKIPs without the oracle or the disc.

use gamez::files::Files;
use gs::mem::psm;
use oracle::{Oracle, OracleTexMgr, OracleTexState};
use texmgr::{Chain, Cmd, Data, TexId, TexManager};

fn setup() -> Option<(Oracle, Files)> {
    let disc = oracle::disc()?;
    let o = Oracle::open()?;
    Some((o, Files::new(disc)))
}

/// `TEXMGR_MISSION=1`: each map loaded as a mission's load loads it -- the map's readerm.zar
/// registered first (op 20), so doSetupBuffers reads its dyntex.rdr -- and this side's manager given
/// the same boundary (`gamez::world::dyntex_boundary`). Otherwise op 14's bare environment: the
/// constructor's fractions on both sides.
fn mission() -> bool {
    std::env::var("TEXMGR_MISSION").as_deref() == Ok("1")
}

/// The map's world loaded on both sides; the boundary this side's manager takes. `TexBufParams` is
/// a static doSetupBuffers overwrites only when a dyntex.rdr has `boundaries`: a map without one
/// keeps the last map's (`last`, the run's history).
fn load(o: &mut Oracle, f: &mut Files, game: &str, db: &str, last: &mut Option<f32>) -> Option<f32> {
    f.mount(Some(game)).unwrap();
    o.package(game);
    let b = if mission() {
        let ok = o.mission_zar(db);
        let b = gamez::world::dyntex_boundary(f, db).or(*last);
        *last = b;
        assert_eq!(
            ok,
            f.open(&format!("run/{}/{db}/readerm.zar", if db.starts_with("mp") { "mp" } else { "sp" }))
                .is_some(),
            "{db}: the archive"
        );
        b
    } else {
        None
    };
    o.world(db).unwrap();
    b
}

fn maps(f: &Files) -> Vec<String> {
    let only = std::env::var("TEXMGR_MAPS").ok().map(|s| s.to_ascii_uppercase());
    let mut v: Vec<String> = f
        .disc
        .entries()
        .iter()
        .map(|e| e.path.clone())
        .filter(|p| {
            let u = p.to_ascii_uppercase();
            u.ends_with(".ZDB")
                && !u.ends_with("APACHE00.ZDB")
                && only
                    .as_ref()
                    .is_none_or(|o| o.split(',').any(|m| u.ends_with(&format!("/{m}.ZDB"))))
        })
        .collect();
    v.sort();
    v
}

fn tex_ident(m: &TexManager, t: TexId) -> (i32, i32) {
    match m.tex[t].lib {
        Some((l, i)) => (l as i32, i as i32),
        None => (-1, 0),
    }
}

fn compare_tex(m: &TexManager, t: TexId, o: &OracleTexState, wh: &str) {
    let x = &m.tex[t];
    assert!(o.has_tex0, "{wh}: no TEX0 in the oracle");
    assert_eq!((x.gsaddr, x.gs_words), (o.gsaddr, o.gs_words), "{wh}: gsaddr, gsWords");
    assert_eq!(
        (x.tex0, x.mip1.unwrap_or(0), x.mip2.unwrap_or(0)),
        (o.tex0, o.mip1, o.mip2),
        "{wh}: TEX0, MIPTBP1, MIPTBP2"
    );
    let pal = x.palette.map_or((-1, -1), |p| (m.pal[p].lib.0 as i32, m.pal[p].lib.1 as i32));
    assert_eq!(pal, o.palette, "{wh}: palette");
    let parents: Vec<_> = x.reverse.iter().map(|&p| tex_ident(m, p)).collect();
    assert_eq!(parents, o.parents, "{wh}: mip parents");
}

/// The state, all of it. Returns how many handle addresses were compared.
fn compare_state(m: &TexManager, t: &OracleTexMgr, db: &str) -> usize {
    assert_eq!(
        (m.base, m.end, m.params),
        (t.base, t.end, t.params),
        "{db}: base, end, TexBufParams"
    );
    assert_eq!(m.phase, t.phase, "{db}: TexPhase");
    assert_eq!(m.buffers.len(), t.buffers.len(), "{db}: buffers");
    let mut nh = 0;
    for (i, (b, o)) in m.buffers.iter().zip(&t.buffers).enumerate() {
        let wh = format!("{db}: buffer {i} {}", b.name);
        assert_eq!(b.name.as_bytes(), &o.name[..], "{wh}: name");
        assert_eq!(
            (
                b.check_overflow,
                b.start,
                b.next,
                b.end,
                b.lib.map_or(-2, |l| l as i32),
                b.chain.is_some(),
                b.storage
            ),
            (o.check_overflow, o.start, o.next, o.end, o.lib, o.chain, o.storage),
            "{wh}: overflow, start, next, end, lib, chain, storage"
        );
        let pals: Vec<_> = b.pals.iter().map(|&p| (m.pal[p].lib.0 as i32, m.pal[p].lib.1 as i32)).collect();
        assert_eq!(pals, o.pals, "{wh}: palettes");
        let texs: Vec<_> = b.texs.iter().map(|&x| tex_ident(m, x)).collect();
        assert_eq!(texs, o.texs.iter().map(|x| x.0).collect::<Vec<_>>(), "{wh}: textures");
        for (&x, ot) in b.texs.iter().zip(&o.texs) {
            if let Some(g) = m.tex[x].handle_gs {
                assert_eq!(g, ot.1, "{wh}: {}'s handle m_gsAddr", String::from_utf8_lossy(&m.tex[x].name));
                nh += 1;
            }
        }
    }
    assert_eq!(t.libs.len(), m.lib_count(), "{db}: libraries");
    for (l, (texs, pals)) in t.libs.iter().enumerate() {
        for (i, o) in texs.iter().enumerate() {
            let x = m.texture(l, i).unwrap_or_else(|| panic!("{db}: no texture ({l}, {i})"));
            compare_tex(
                m,
                x,
                o,
                &format!("{db}: texture ({l}, {i}) {}", String::from_utf8_lossy(&m.tex[x].name)),
            );
        }
        for (i, &(g, id)) in pals.iter().enumerate() {
            let p = m.palette(l, i).unwrap_or_else(|| panic!("{db}: no palette ({l}, {i})"));
            assert_eq!((m.pal[p].gsaddr, m.pal[p].id), (g, id), "{db}: palette ({l}, {i})");
        }
    }
    let shadow = m.tex.len() - 1;
    assert_eq!(t.extra.len(), 1, "{db}: the handles no library holds");
    let (name, [w, h, f, _size], px, st) = t.extra[0].as_ref().unwrap();
    let s = &m.tex[shadow];
    assert_eq!(
        (&s.name[..], s.width as u32, s.height as u32, s.format as u32, s.has_pixels),
        (&name[..], *w, *h, *f, *px)
    );
    compare_tex(m, shadow, st, &format!("{db}: the shadow texture"));
    nh
}

fn compare_chain(m: &TexManager, mine: &Chain, o: &oracle::OracleChain, assets: &gamez::world::Assets, wh: &str) {
    assert_eq!(o.status, 0, "{wh}: the oracle's walk");
    let mut raw = o.raw.clone();
    for r in &o.refs {
        raw[r.at as usize][1] = 0;
    }
    assert_eq!(mine.raw.len(), raw.len(), "{wh}: chain length");
    for (k, (a, b)) in mine.raw.iter().zip(&raw).enumerate() {
        assert_eq!(a, b, "{wh}: chain quadword {k}");
    }
    assert_eq!(mine.refs.len(), o.refs.len(), "{wh}: refs");
    for (a, b) in mine.refs.iter().zip(&o.refs) {
        let d = match b.kind {
            1 if b.item.0 >= 0 => Data::Texture(m.texture(b.item.0 as usize, b.item.1 as usize).unwrap()),
            1 => Data::Texture(m.tex.len() - 1),
            2 => Data::Palette(m.palette(b.item.0 as usize, b.item.1 as usize).unwrap()),
            k => panic!("{wh}: a ref to nothing known (kind {k})"),
        };
        assert_eq!((a.at as u32, a.qwc, a.data, a.offset), (b.at, b.qwc, d, b.offset), "{wh}: ref");
    }
    let gif = m.gif(mine, assets).unwrap_or_else(|| panic!("{wh}: the chain reads past its data"));
    assert!(
        gif == o.gif,
        "{wh}: the GIF stream ({} against {} quadwords)",
        gif.len(),
        o.gif.len()
    );
}

/// A texture decoded from its own bytes: what the GS should hold at its TEX0 once loaded. Texel
/// (x, y) of the w x h upload; the CLUT entry i of a CSM1 load is the upload's 16-wide image at
/// (i with bits 3 and 4 swapped) for 8 bits, (i % 8, i / 8) for 4 bits.
#[allow(clippy::too_many_arguments)]
fn reference(pix: &[u8], w: usize, x: usize, y: usize, fmt: u32, clut: Option<&[u8]>, cpsm: u32, ctx: &gs::tex::TexCtx) -> Option<u32> {
    let i = y * w + x;
    let entry = |e: usize, t8: bool| -> Option<u32> {
        let c = clut?;
        let pos = if t8 {
            (e & 0xE7) | ((e & 8) << 1) | ((e & 16) >> 1)
        } else {
            (e >> 3) * 16 + (e & 7)
        };
        Some(if cpsm == 0 {
            u32::from_le_bytes(c.get(4 * pos..4 * pos + 4)?.try_into().ok()?)
        } else {
            gs::tex::expand16(u16::from_le_bytes(c.get(2 * pos..2 * pos + 2)?.try_into().ok()?) as u32, ctx)
        })
    };
    match fmt {
        psm::CT32 => Some(u32::from_le_bytes(pix.get(4 * i..4 * i + 4)?.try_into().ok()?)),
        psm::CT24 => {
            let b = pix.get(3 * i..3 * i + 3)?;
            Some(b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16 | ctx.ta0 << 24)
        }
        psm::CT16 => Some(gs::tex::expand16(
            u16::from_le_bytes(pix.get(2 * i..2 * i + 2)?.try_into().ok()?) as u32,
            ctx,
        )),
        psm::T8 => entry(*pix.get(i)? as usize, true),
        psm::T4 => entry((*pix.get(i / 2)? >> (4 * (i & 1)) & 15) as usize, false),
        _ => None,
    }
}

#[derive(Default)]
struct GsStats {
    textures: usize,
    texels: usize,
    away: usize,
    csa: usize,
    aliased: usize,
    clobbered: usize,
    clobbered_texels: usize,
    clut_clobbered: usize,
    caught: usize,
}

/// The chain fed to a fresh GS; every texture it loaded decoded at TEX0 (`tex0` of each) and
/// compared. `shift` plants an error (TBP0 that many blocks off): the count of textures that
/// differ is returned.
fn gs_check(m: &TexManager, chain: &Chain, assets: &gamez::world::Assets, shift: u32, st: &mut GsStats, wh: &str) -> usize {
    let gif = m.gif(chain, assets).unwrap();
    let mut g = gs::Gs::new();
    for q in &gif {
        g.gif_feed(3, q);
    }
    let mut bad = 0;
    // each upload's destination (its BITBLTBUF and TRXREG, five and three quadwords before its ref)
    // and the GS blocks it writes, to know what a LATER upload overwrote: the buffers pack items by
    // gsWords, which does not follow the swizzle -- a 32x64 PSMT8 texture (8 blocks by count) writes
    // blocks 0-3 and 8-11 of its page, so the next item, 8 blocks on, lands on its lower half
    let mut dbp_of = std::collections::HashMap::new();
    let mut writes: Vec<std::collections::HashSet<u32>> = vec![];
    for r in &chain.refs {
        if r.offset != 0 {
            writes.push(Default::default());
            continue;
        }
        let (bb, rg) = (chain.raw[r.at - 5], chain.raw[r.at - 3]);
        let (dbp, dbw, dpsm) = (bb[1] & 0x3FFF, bb[1] >> 16 & 0x3F, bb[1] >> 24 & 0x3F);
        dbp_of.insert(r.data, dbp);
        let mut set = std::collections::HashSet::new();
        for y in 0..rg[1] as i32 {
            for x in 0..rg[0] as i32 {
                set.insert(gs::mem::LocalMem::block_of(dpsm, dbp, dbw, x, y));
            }
        }
        writes.push(set);
    }
    let later = |k: usize, b: u32| writes[k + 1..].iter().any(|s| s.contains(&b));
    for (k, r) in chain.refs.iter().enumerate() {
        let Data::Texture(t) = r.data else { continue };
        if r.offset != 0 {
            continue;
        }
        let x = &m.tex[t];
        let tex0 = x.tex0;
        let t0 = gs::regs::Tex0::from(tex0);
        if t0.tbp != dbp_of[&r.data] {
            st.away += 1; // the select points away from where the chain put it (MakeChain skipped one before)
            continue;
        }
        // an indexed format's page is two TBW units wide: an odd TBW (gs.c's and the GS's bw >> 1)
        // folds the texture's second row of pages onto its first, so the GS holds a mix of its
        // lines -- the game's layout, not compared texel by texel
        let page_h = if t0.psm == psm::T8 { 64 } else { 128 };
        if gs::mem::psm::is_indexed(t0.psm) && t0.tbw & 1 == 1 && x.height as u32 > page_h {
            st.aliased += 1;
            continue;
        }
        if gs::mem::psm::is_4bit(t0.psm) && t0.csa != 0 {
            st.csa += 1;
            continue;
        }
        let ctx = gs::tex::TexCtx {
            tbp: (t0.tbp + shift) & 0x3FFF,
            tbw: t0.tbw,
            psm: t0.psm,
            tw: t0.tw.min(10),
            th: t0.th.min(10),
            cpsm: t0.cpsm,
            ta0: 0x80,
            ta1: 0x80,
            ..Default::default()
        };
        let clut = x.palette.and_then(|p| m.data(assets, Data::Palette(p)));
        if gs::mem::psm::is_indexed(t0.psm) {
            // the CLUT loaded as TEX0's CLD 1 loads it
            let cld = tex0 & !(7u64 << 61) | 1u64 << 61;
            let cld = (cld & !(0x3FFFu64 << 37)) | (((t0.cbp + shift) & 0x3FFF) as u64) << 37;
            g.write(0x06, cld);
            if clut.is_none() {
                continue;
            }
        }
        let dec = gs::tex::decode(&g.mem, &g.clut, &ctx);
        let pix = m.data(assets, r.data).unwrap();
        let (w, h) = (x.width as usize, x.height as usize);
        let (tw, th) = (1usize << ctx.tw, 1usize << ctx.th);
        let mut ok = true;
        let mut clobbered = false;
        let cblocks: Vec<u32> = (0..16)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .map(|(x, y)| gs::mem::LocalMem::block_of(if t0.cpsm == 0 { psm::CT32 } else { psm::CT16 }, t0.cbp, 1, x, y))
            .collect();
        if gs::mem::psm::is_indexed(t0.psm) && cblocks.iter().any(|&b| later(k, b)) {
            st.clut_clobbered += 1;
            continue;
        }
        for y in 0..h.min(th) {
            for xx in 0..w.min(tw) {
                if later(k, gs::mem::LocalMem::block_of(t0.psm, t0.tbp, t0.tbw, xx as i32, y as i32)) {
                    clobbered = true;
                    st.clobbered_texels += (shift == 0) as usize;
                    continue;
                }
                let want = reference(pix, w, xx, y, t0.psm, clut, t0.cpsm, &ctx);
                if want != Some(dec[y * tw + xx]) {
                    if ok && shift == 0 {
                        eprintln!(
                            "{wh}: {} psm {} cpsm {} {}x{} tbw {} tw {} th {} at ({xx},{y}) want {want:x?} got {:x} pal {:?} cbp {}",
                            String::from_utf8_lossy(&x.name),
                            t0.psm,
                            t0.cpsm,
                            w,
                            h,
                            t0.tbw,
                            ctx.tw,
                            ctx.th,
                            dec[y * tw + xx],
                            x.palette.map(|p| &m.pal[p]),
                            t0.cbp
                        );
                    }
                    ok = false;
                }
                st.texels += shift.eq(&0) as usize;
            }
        }
        if !ok {
            bad += 1;
            if shift == 0 {
                panic!("{wh}: {} decodes differently out of GS memory", String::from_utf8_lossy(&x.name));
            }
        } else if shift == 0 {
            st.textures += 1;
            st.clobbered += clobbered as usize;
        }
    }
    bad
}

#[test]
fn every_world_texture_manager() {
    let Some((mut o, mut f)) = setup() else { return };
    let mut e = gamez::world::Engine::new();
    let (mut nmap, mut nbuf, mut nchain, mut nqw, mut nref, mut nhandle) = (0, 0, 0, 0, 0, 0);
    let mut st = GsStats::default();
    let mut last = None;
    for zdb in maps(&f) {
        let game = zdb.to_ascii_lowercase();
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        let bound = load(&mut o, &mut f, &game, &db, &mut last);
        let w = e.load_world(&mut f, &db).unwrap_or_else(|| panic!("{db}: refused"));
        assert!(w.is_some(), "{db}: no world");
        let assets = &e.assets;
        let mut m = TexManager::new(assets, bound).unwrap_or_else(|r| panic!("{db}: refused: {}", r.0));
        let t = o.texmgr(&[]).unwrap();
        nhandle += compare_state(&m, &t, &db);
        nmap += 1;
        nbuf += m.buffers.len();

        let n = m.buffers.len();
        let script1: Vec<Cmd> = (0..n).flat_map(|b| [Cmd::Load(b), Cmd::Signal(b)]).collect();
        let script2: Vec<Cmd> = (0..n)
            .rev()
            .flat_map(|b| [Cmd::Hookup(b), Cmd::Load(b), Cmd::Signal(b), Cmd::Relocate(b)])
            .collect();
        for (si, script) in [script1, script2].into_iter().enumerate() {
            let req: Vec<(u32, i32)> = script
                .iter()
                .map(|c| match *c {
                    Cmd::Load(b) => (1, b as i32),
                    Cmd::Signal(b) => (2, b as i32),
                    Cmd::Hookup(b) => (3, b as i32),
                    Cmd::Relocate(b) => (4, b as i32),
                })
                .collect();
            let t = o.texmgr(&req).unwrap();
            for (c, oc) in script.iter().zip(&t.cmds) {
                let wh = format!("{db}: script {si} {c:?}");
                let mine = m.run(*c).unwrap_or_else(|r| panic!("{wh}: refused: {}", r.0));
                match (&mine, &oc.3) {
                    (Some(a), Some(b)) => {
                        compare_chain(&m, a, b, assets, &wh);
                        nchain += 1;
                        nqw += a.raw.len();
                        nref += a.refs.len();
                    }
                    (None, None) => {}
                    _ => panic!("{wh}: a chain on one side only"),
                }
            }
            nhandle += compare_state(&m, &t, &db);
        }

        // the chains through the GS, each buffer's with the selects its signal left
        let mut g = TexManager::new(assets, bound).unwrap();
        for b in 0..n {
            let Some(chain) = g.load(b).cloned() else { continue };
            g.update_selects(b).unwrap();
            gs_check(&g, &chain, assets, 0, &mut st, &format!("{db}: buffer {b}"));
            // negative controls: the select one block off; the chain's first BITBLTBUF one block off
            if chain.refs.iter().any(|r| matches!(r.data, Data::Texture(_))) {
                st.caught += (gs_check(&g, &chain, assets, 1, &mut GsStats::default(), "") > 0) as usize;
            }
        }
        let mut planted = m.clone();
        if let Some(b) = (0..n).find(|&b| planted.buffers[b].chain.as_ref().is_some_and(|c| !c.refs.is_empty())) {
            let c = planted.buffers[b].chain.as_mut().unwrap();
            let at = c.refs[0].at - 5;
            c.raw[at][1] += 1;
            let t = o.texmgr(&[(1, b as i32)]).unwrap();
            let theirs = t.cmds[0].3.as_ref().unwrap();
            let mut raw = theirs.raw.clone();
            for r in &theirs.refs {
                raw[r.at as usize][1] = 0;
            }
            assert_ne!(
                planted.buffers[b].chain.as_ref().unwrap().raw,
                raw,
                "{db}: negative control: a BITBLTBUF one block off agrees"
            );
        }
        eprintln!("{db}: {} buffers, agree (boundary {bound:?})", m.buffers.len());
        o.world("");
        f.mount(None);
        o.package("");
        if mission() {
            o.mission_zar("");
        }
    }
    eprintln!(
        "{nmap} maps, {nbuf} buffers, {nchain} chains ({nqw} quadwords, {nref} refs), {nhandle} handle addresses: all agree; \
         through the GS {} textures ({} texels) decode equal, {} selects point away from their load, {} with texels a later load overwrote ({} texels skipped), {} whose CLUT a later load overwrote, {} 4-bit with CSA and {} with an odd TBW over two page rows not compared; \
         negative control: a TEX0 one block off caught in {} buffers",
        st.textures, st.texels, st.away, st.clobbered, st.clobbered_texels, st.clut_clobbered, st.csa, st.aliased, st.caught
    );
    assert!(nmap > 0);
    assert!(st.caught > 0, "negative control never caught");
}

/// Op 17's texture commands: RenderWorld's loads (the common buffer, the alpha buffer with the
/// frame's list -- the translucent visuals' textures pkt's walk added, the world's decal textures
/// and the particles' -- and the HUD's first), each chain quadword for quadword, frame after frame
/// on one manager (the second camera's loads relocate under the first's chains; the alpha buffer's
/// list drops its chain every frame). The decal and particle lists are runtime state the oracle's
/// engine start-up made: taken from op 17's answer.
#[test]
fn every_frame_texture_commands() {
    let Some((mut o, mut f)) = setup() else { return };
    let mut e = gamez::world::Engine::new();
    let (mut nframe, mut nchain, mut nalpha) = (0, 0, 0);
    let mut last = None;
    for zdb in maps(&f) {
        let game = zdb.to_ascii_lowercase();
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        let bound = load(&mut o, &mut f, &game, &db, &mut last);
        let w = e.load_world(&mut f, &db).unwrap().unwrap();
        let assets = &e.assets;
        let mut m = TexManager::new(assets, bound).unwrap();
        let pts: Vec<[f32; 3]> = w
            .tree
            .children
            .iter()
            .filter(|n| n.ty() != 10)
            .map(|n| [n.matrix()[12], n.matrix()[13], n.matrix()[14]])
            .collect();
        let k = pts.len().max(1) as f32;
        let c = pts
            .iter()
            .fold([0f32; 3], |a, p| [a[0] + p[0] / k, a[1] + p[1] / k, a[2] + p[2] / k]);
        let look = |eye: [f32; 3], at: [f32; 3]| {
            let z = [eye[0] - at[0], eye[1] - at[1], eye[2] - at[2]];
            let n = (z[0] * z[0] + z[1] * z[1] + z[2] * z[2]).sqrt();
            let z = [z[0] / n, z[1] / n, z[2] / n];
            let x = [z[2], 0.0, -z[0]];
            let n = (x[0] * x[0] + x[2] * x[2]).sqrt();
            let x = [x[0] / n, 0.0, x[2] / n];
            let y = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
            [
                x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, eye[0], eye[1], eye[2], 1.0,
            ]
        };
        let cams = [
            (look([c[0] - 300.0, c[1] + 120.0, c[2] - 300.0], c), 0u32),
            (
                look([c[0] + 40.0, c[1] + 15.0, c[2] + 25.0], [c[0] + 400.0, c[1], c[2] - 300.0]),
                u32::MAX,
            ),
            (look([c[0] + 200.0, c[1] + 400.0, c[2] + 10.0], c), u32::MAX),
        ];
        for (ci, (cam, regions)) in cams.iter().enumerate() {
            let t = o.render_world(cam, 0.0, 0, *regions, 1).unwrap();
            let mut fr = pkt::frame::Frame::new(&w, assets, cam, 0.0, *regions).unwrap();
            let wf = fr.render_world();
            assert!(wf.refused.is_none(), "{db}: the walk refused");
            let ids = |v: &[(i32, i32)]| -> Vec<TexId> { v.iter().map(|&(l, i)| m.texture(l as usize, i as usize).unwrap()).collect() };
            let decals = ids(&t.decals);
            let parts = ids(&t.particle_textures);
            let tid = |id: u32| m.texture((id >> 16) as usize, (id & 0xFFFF) as usize).unwrap();
            let mut alpha: Vec<TexId> = vec![];
            for a in &wf.alpha_textures {
                let own: Vec<TexId> = a.textures.iter().map(|&i| tid(i)).collect();
                alpha.extend(if a.searched { m.with_mip_levels(&own) } else { own });
                alpha.extend(a.material.map(tid));
            }
            let mut ch = t.chains.iter();
            for (cmd, _) in &wf.cmds {
                if let pkt::frame::TexCmd::Load(p, s) = *cmd {
                    let b = m.phase_buf(p, s);
                    if (p, s) == (11, 1) {
                        let (tl, pl) = m.dyn_list(&alpha);
                        m.set_dyn_list(b, &tl, &pl);
                        if let Some(lm) = m.light_map {
                            m.add_dyn_tex(b, lm);
                        }
                        m.add_tex_list(b, &decals, true);
                        m.add_tex_list(b, &parts, true);
                        nalpha += 1;
                    }
                    let theirs = ch.next().unwrap();
                    let mine = m.load(b).cloned();
                    let wh = format!("{db} camera {ci}: load of buffer {b} (phase {p} {s})");
                    match (mine, theirs) {
                        (Some(a), Some(th)) => {
                            compare_chain(&m, &a, th, assets, &wh);
                            nchain += 1;
                        }
                        (None, None) => {}
                        (a, th) => panic!("{wh}: a chain {} vs the oracle's {}", a.is_some(), th.is_some()),
                    }
                }
            }
            nframe += 1;
        }
        o.package("");
        if mission() {
            o.mission_zar("");
        }
        f.mount(None);
    }
    o.world("");
    eprintln!("op 17's texture commands: {nframe} frames, {nchain} chains equal (the alpha buffer's frame list {nalpha} times)");
    assert!(nframe > 0);
}
