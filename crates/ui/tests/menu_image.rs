//! The menu's images against the decomp (oracle op 27): the front end's texture state set up as
//! CMenuState::Init and CGameMenu::LoadFromDesign set it (LoadWorld("ui"), the design's libraries
//! hooked up, the relocator's three buffers), then every texture of those libraries drawn as a
//! C2DBitmap through the relocator, in order and again (the relocator's cache): each load's chain,
//! its GIF stream and the texture's TEX0 after the select update, the image's PRIM word, its kicks'
//! VIF1 stream (the relocated select read through the reference).
//!
//! SKIPs (passes, saying so) without the oracle or the disc.

use gamez::files::Files;
use gamez::world::Engine;
use oracle::Oracle;
use pkt::spr::{Spr, Word};
use texmgr::TexManager;
use ui::bitmap::{Bitmap, Reloc};
use ui::string::Screen;

const LIBS: [&[u8]; 2] = [b"ui/assetlib/ui2d", b"ui/assetlib/uibf"];

#[test]
fn menu_images() {
    let Some(disc) = oracle::disc() else { return };
    let Some(mut o) = Oracle::open() else { return };
    let mut files = Files::new(disc);
    let mut eng = Engine::new();
    eng.load_world(&mut files, "ui").expect("refused").expect("ui.zed");
    let mut tm = TexManager::new(&eng.assets, None).expect("texmgr refused");
    let mut libs = vec![];
    for name in LIBS {
        let l = eng.lib_ref(&mut files, name).expect("library");
        if l == tm.lib_count() {
            tm.add_lib(&eng.assets, l).unwrap();
        }
        eng.assets.libs[l].autoload = false;
        tm.hookup_lib(l).unwrap();
        libs.push(l);
    }
    let mut reloc = Reloc::init(&mut tm);
    // every texture of the design's libraries, then the first twenty again (cached or not)
    let mut names: Vec<Vec<u8>> = libs.iter().flat_map(|&l| eng.assets.libs[l].textures.clone()).collect();
    let again: Vec<Vec<u8>> = names.iter().take(20).cloned().collect();
    names.extend(again);
    // the same texture twice running: the relocator's cache (no load)
    let first = names[0].clone();
    names.push(first.clone());
    names.push(first);
    names.push(b"no_such_texture.tif".to_vec());

    let mut req = 1u32.to_le_bytes().to_vec();
    req.extend((LIBS.len() as u32).to_le_bytes());
    for l in LIBS {
        req.extend(oracle::s(l));
    }
    req.extend((names.len() as u32).to_le_bytes());
    let place = |i: usize| -> [f32; 8] {
        let f = i as f32;
        [
            f * 3.0,
            f * 2.0 + 0.5,
            640.0 - f,
            448.0 - f * 1.5,
            128.0,
            100.0 + f,
            64.0,
            if i % 3 == 0 { 128.0 } else { 90.0 },
        ]
    };
    for (i, n) in names.iter().enumerate() {
        req.extend(oracle::s(n));
        for v in place(i) {
            req.extend(v.to_le_bytes());
        }
        req.extend(0u32.to_le_bytes());
    }
    let (_, mut r) = o.call(27, &req);
    assert_eq!(r.i(), 1, "the oracle's ui world");
    let scr = Screen {
        topx: r.f(),
        topy: r.f(),
        xpixel: r.f(),
        ypixel: r.f(),
        yoffset: [0.0; 2],
    };
    let max_z = r.f();
    let (mut loads, mut drawn, mut quads, mut cached) = (0, 0, 0, 0);
    let mut past_end: Vec<String> = vec![];
    for (i, n) in names.iter().enumerate() {
        let at = String::from_utf8_lossy(n).to_string();
        let t = tm.handle(n);
        assert_eq!(r.i() != 0, t.is_some(), "{at}: found");
        let mut bmp = Bitmap::default();
        let v = place(i);
        bmp.load(v[0], v[1], v[2], v[3], t);
        bmp.set_color(v[4], v[5], v[6]);
        bmp.set_trans(v[7]);
        let mut spr = Spr::new();
        let mut loaded = None;
        if let Some(tt) = t {
            loaded = reloc.pre_get(&mut tm, &eng.assets, t).expect("refused");
            let (l, k) = tm.tex[tt].lib.unwrap();
            let qwc = eng.assets.libs[l].texdata[k].select_qwc;
            bmp.make_packet(&mut spr, &scr, max_z, Some(qwc as u32));
        }
        let idx = r.i();
        assert_eq!(idx, loaded.as_ref().map_or(-1, |l| l.0 as i32), "{at}: the buffer loaded");
        if t.is_some() && loaded.is_none() {
            cached += 1;
        }
        if let Some((_, ld)) = &loaded {
            let oc = r.chain();
            assert_eq!(oc.status, 0);
            assert_eq!(oc.raw.len(), ld.chain.raw.len(), "{at}: chain");
            for (k, (a, b)) in oc.raw.iter().zip(&ld.chain.raw).enumerate() {
                let is_ref = b[0] >> 28 & 7 == 3;
                assert!(
                    a[0] == b[0] && a[2] == b[2] && a[3] == b[3] && (is_ref || a[1] == b[1]),
                    "{at}: chain quadword {k}"
                );
            }
            // a texture of 512 KB or more: MakeChain's second ref starts 0x80000 into the pixels, past
            // the first's 0x7FFF0 -- it sends the archive's bytes after them, which this side does
            // not hold (texmgr::gif answers None): the chain is compared, its stream not
            let gif = tm.gif(&ld.chain, &eng.assets);
            match &gif {
                Some(g) => assert!(*g == oc.gif, "{at}: the GIF stream the load sends"),
                None => past_end.push(at.clone()),
            }
            let ts = r.texstate();
            assert_eq!(ts.tex0, tm.tex[t.unwrap()].tex0, "{at}: TEX0 after the select update");
            loads += 1;
            quads += gif.map_or(0, |g| g.len());
        }
        assert_eq!(r.u(), bmp.prim, "{at}: PRIM");
        let ok = r.kicks();
        let mine = spr.take();
        assert_eq!(mine.len(), ok.kicks.len(), "{at}: kicks");
        if let Some(t) = t {
            let sel = tm.select(&eng.assets, t).unwrap();
            let mut v: Vec<Option<u32>> = vec![];
            for k in &mine {
                let mut q = 0;
                while q < k.len() {
                    let w0 = k[q][0].bits();
                    let (qwc, id) = ((w0 & 0xFFFF) as usize, w0 >> 28 & 7);
                    v.push(k[q][2].v());
                    v.push(k[q][3].v());
                    q += 1;
                    if id == 3 {
                        for (j, w) in sel.chunks(4).enumerate().take(qwc * 4) {
                            v.push(if j == 3 {
                                None
                            } else {
                                Some(u32::from_le_bytes(w.try_into().unwrap()))
                            });
                        }
                    } else {
                        for x in &k[q..q + qwc] {
                            v.extend(x.iter().map(|w: &Word| w.v()));
                        }
                        q += qwc;
                    }
                }
            }
            let ov: Vec<u32> = ok.vif.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
            assert_eq!(v.len(), ov.len(), "{at}: the VIF1 stream");
            for (j, (a, b)) in v.iter().zip(&ov).enumerate() {
                if let Some(a) = a {
                    assert_eq!(a, b, "{at}: VIF1 word {j}");
                }
            }
            drawn += 1;
        }
    }
    eprintln!(
        "op 27: {drawn} images of {} drawn as the oracle's ({cached} from the relocator's cache), {loads} relocator loads equal ({quads} GIF quadwords; the streams of {} not compared: {past_end:?})",
        names.len(),
        past_end.len()
    );
}
