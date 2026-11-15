//! gamez against the decomp, over socom2-native-port's oracle, disc-wide: every
//! .ZAR on the disc opened both ways (the key trees, every key's bytes), every
//! .rdr in them read both ways, their tags found both ways, the typed finders run
//! both ways; every map's .zdb mounted both ways and each .zed in it opened.
//!
//! SKIPs (passes, saying so) without the oracle or the disc.

use gamez::files::Files;
use gamez::rdr::{self, Found, Value};
use gamez::zar::{Key, Zar};
use oracle::Oracle;

fn setup() -> Option<(Oracle, Files)> {
    let disc = oracle::disc()?;
    let o = Oracle::open()?;
    Some((o, Files::new(disc)))
}

fn disc_names(f: &Files, ext: &str) -> Vec<String> {
    let mut v: Vec<String> = f
        .disc
        .entries()
        .iter()
        .map(|e| e.path.clone())
        .filter(|p| p.to_ascii_uppercase().ends_with(ext))
        .collect();
    v.sort();
    v
}

/// Every leaf key with its path from the root.
fn leaves<'a>(k: &'a Key, path: &mut Vec<&'a [u8]>, out: &mut Vec<(Vec<&'a [u8]>, &'a Key)>) {
    for c in &k.children {
        path.push(c.name.as_deref().unwrap_or(b""));
        if c.children.is_empty() {
            out.push((path.clone(), c));
        }
        leaves(c, path, out);
        path.pop();
    }
}

/// Every string in a tree that is followed by an item somewhere, and every
/// string that ends an array (the past-the-end case).
fn strings(v: &Value, out: &mut std::collections::BTreeSet<Vec<u8>>) {
    for it in v.items() {
        if let Some(s) = it.string() {
            out.insert(s.to_vec());
        }
        strings(it, out);
    }
}

fn packed_of(z: &Zar, k: &Key) -> Option<Vec<u8>> {
    z.fetch(k).map(<[u8]>::to_vec)
}

#[test]
fn crc32_string() {
    let Some(mut o) = Oracle::open() else { return };
    let mut rng = 1u64;
    let mut next = || {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (rng >> 33) as u32
    };
    let mut vecs: Vec<Vec<u8>> = vec![b"".to_vec(), b"123456789".to_vec(), b"SOUNDS/VAGSTORE".to_vec()];
    for _ in 0..2000 {
        let n = 1 + next() % 63;
        vecs.push((0..n).map(|_| 1 + (next() % 255) as u8).collect());
    }
    for v in &vecs {
        assert_eq!(gamez::crc::crc32_string(v), o.crc32(v), "{v:?}");
    }
    eprintln!("crc32: {} strings agree", vecs.len());
}

#[test]
fn every_zar_and_rdr_on_the_disc() {
    let Some((mut o, mut f)) = setup() else { return };
    let (mut nzar, mut nkey, mut nrdr, mut nfind, mut npast, mut nget) = (0, 0, 0, 0, 0, 0);
    for path in disc_names(&f, ".ZAR") {
        let bytes = f.disc_file(&path).unwrap();
        let mine = Zar::open(&bytes, 1, 1);
        let theirs = o.zar(&path, 1, 1);
        assert_eq!(mine.is_some(), theirs.is_some(), "{path}: opens");
        let (Some(z), Some((start, root))) = (mine, theirs) else { continue };
        nzar += 1;
        assert_eq!(z.data_start, start, "{path}: m_data_start");
        assert_eq!(z.root, root, "{path}: the key tree");
        let mut ls = vec![];
        leaves(&z.root, &mut vec![], &mut ls);
        // every key of a small archive, a spread of 300 of a large one (each fetch reopens the
        // archive in the oracle); every .rdr key always
        let step = (ls.len() / 300).max(1);
        for (j, (kp, leaf)) in ls.iter().enumerate() {
            if j % step != 0 && !leaf.name_str().to_ascii_lowercase().ends_with(".rdr") {
                continue;
            }
            // the oracle's walk: the first key of each name (a later namesake is not reachable)
            let Some(k) = z.root.path(kp) else { continue };
            if k.size < 0 {
                continue;
            }
            nkey += 1;
            let want = o.zar_fetch(&path, 1, 1, kp);
            assert_eq!(z.fetch(k).map(<[u8]>::to_vec), want, "{path}:{:?}: Fetch", k.name_str());
            if !k.name_str().to_ascii_lowercase().ends_with(".rdr") {
                continue;
            }
            // CRdrFile::Load
            let packed = packed_of(&z, k);
            let mine = packed.as_deref().and_then(rdr::create);
            let theirs = o.zar_rdr(&path, 1, 1, kp);
            assert_eq!(mine, theirs, "{path}:{}: CRdrFile::Load", k.name_str());
            let (Some(tree), Some(packed)) = (mine, packed) else { continue };
            nrdr += 1;
            if nrdr % 16 == 1 {
                assert_eq!(o.rdr(&packed).as_ref(), Some(&tree), "{path}:{}: CRdrFile::Create", k.name_str());
            }
            // zrdr_findtag on every string of the tree (capped per file)
            let mut tags = Default::default();
            strings(&tree, &mut tags);
            for (i, t) in tags.iter().enumerate() {
                if i >= 400 {
                    break;
                }
                match rdr::findtag(&tree, t) {
                    // the game answers the slot past the array, whatever was packed beside it (the
                    // oracle's own put_val of it can fault): nothing to compare
                    Some(Found::PastEnd) => npast += 1,
                    mine => {
                        nfind += 1;
                        assert_eq!(
                            mine.and_then(|f| f.value()).cloned(),
                            o.rdr_find(&packed, &[t]),
                            "{path}:{}: findtag {:?}",
                            k.name_str(),
                            String::from_utf8_lossy(t)
                        );
                    }
                }
                // the typed finders on a sample
                if i % 7 == 0 && !matches!(rdr::findtag(&tree, t), Some(Found::PastEnd)) {
                    for (kind, count) in [(1u32, 1i32), (1, 3), (2, 1), (2, 4), (3, 2), (4, 1), (5, 1), (6, 1)] {
                        nget += 1;
                        let got = o.rdr_get(&packed, kind, count, &[t]);
                        assert_eq!(
                            get(&tree, kind, count, t),
                            got,
                            "{path}:{}: finder {kind}x{count} {:?}",
                            k.name_str(),
                            String::from_utf8_lossy(t)
                        );
                    }
                }
            }
        }
    }
    eprintln!(
        "{nzar} archives, {nkey} keys fetched, {nrdr} .rdr files, {nfind} findtags (and {npast} past an array's end, not comparable), {nget} typed finds: all agree"
    );
    assert!(nzar > 0 && nrdr > 0);
}

/// The typed finder as the oracle reports it: (ok, the output's bytes).
fn get(tree: &Value, kind: u32, count: i32, tag: &[u8]) -> (bool, Vec<u8>) {
    let n = count as usize;
    match kind {
        1 => {
            let mut v = vec![0i32; n];
            let ok = rdr::find_int(tree, tag, &mut v);
            (ok, v.iter().flat_map(|x| x.to_le_bytes()).collect())
        }
        2 => {
            let mut v = vec![0f32; n];
            let ok = rdr::find_real(tree, tag, &mut v);
            (ok, v.iter().flat_map(|x| x.to_bits().to_le_bytes()).collect())
        }
        3 => {
            let mut v = vec![0u32; n];
            let ok = rdr::find_uint(tree, tag, &mut v);
            (ok, v.iter().flat_map(|x| x.to_le_bytes()).collect())
        }
        4 => {
            let b = rdr::find_bool(tree, tag);
            (b.is_some(), vec![b.unwrap_or(false) as u8])
        }
        5 => match rdr::find_string(tree, tag) {
            Some(Some(s)) => (true, oracle::s(s)),
            Some(None) => (true, u32::MAX.to_le_bytes().to_vec()),
            None => (false, u32::MAX.to_le_bytes().to_vec()),
        },
        _ => {
            let p = rdr::find_pnt3d(tree, tag);
            (
                p.is_some(),
                p.unwrap_or_default().iter().flat_map(|x| x.to_bits().to_le_bytes()).collect(),
            )
        }
    }
}

#[test]
fn every_map_package_and_its_zeds() {
    let Some((mut o, mut f)) = setup() else { return };
    let ver = o.version();
    assert_eq!(ver, gamez::WORLD_VERSION, "CWorld::GetVersion");
    let (mut nzdb, mut nzed, mut nkey) = (0, 0, 0);
    for path in disc_names(&f, ".ZDB") {
        if path.to_ascii_uppercase().ends_with("APACHE00.ZDB") {
            continue; // the encrypted overlays, not a package
        }
        let game = path.to_ascii_lowercase();
        let theirs = o.package(&game);
        let mine = f
            .mount(Some(&game))
            .map(|p| p.entries.iter().map(|e| (e.name.clone(), e.offset, e.size)).collect::<Vec<_>>());
        assert_eq!(mine, theirs, "{path}: the package's directory");
        let Some(ents) = mine else { continue };
        nzdb += 1;
        for (name, _, _) in &ents {
            let name = String::from_utf8_lossy(name).into_owned();
            if !name.to_ascii_uppercase().ends_with(".ZED") {
                continue;
            }
            let mine = f.open(&name).and_then(|b| Zar::open(&b, ver, 1));
            let theirs = o.zar(&name, ver, 1);
            assert_eq!(mine.is_some(), theirs.is_some(), "{path}:{name}: opens");
            let (Some(z), Some((start, root))) = (mine, theirs) else { continue };
            nzed += 1;
            assert_eq!(z.data_start, start, "{path}:{name}: m_data_start");
            assert_eq!(z.root, root, "{path}:{name}: the key tree");
            let mut ls = vec![];
            leaves(&z.root, &mut vec![], &mut ls);
            // a spread of keys fetched (each fetch reopens the archive in the oracle)
            let step = (ls.len() / 12).max(1);
            for (kp, _) in ls.iter().step_by(step) {
                let Some(k) = z.root.path(kp) else { continue };
                if k.size < 0 {
                    continue;
                }
                nkey += 1;
                assert_eq!(
                    z.fetch(k).map(<[u8]>::to_vec),
                    o.zar_fetch(&name, ver, 1, kp),
                    "{path}:{name}:{}: Fetch",
                    k.name_str()
                );
            }
        }
        f.mount(None);
        o.package("");
    }
    eprintln!("{nzdb} packages, {nzed} .zed archives, {nkey} keys fetched: all agree");
    assert!(nzdb > 0);
}

/// The .zeds to read textures and palettes from: (the package to mount or None, the .zed's name).
fn every_zed(o: &mut Oracle, f: &mut Files) -> Vec<(Option<String>, String)> {
    let mut v: Vec<(Option<String>, String)> = disc_names(f, ".ZED").into_iter().map(|p| (None, p)).collect();
    for zdb in disc_names(f, ".ZDB") {
        if zdb.to_ascii_uppercase().ends_with("APACHE00.ZDB") {
            continue;
        }
        let game = zdb.to_ascii_lowercase();
        if let Some(p) = f.mount(Some(&game)) {
            for e in &p.entries {
                let n = String::from_utf8_lossy(&e.name).into_owned();
                if n.to_ascii_uppercase().ends_with(".ZED") {
                    v.push((Some(game.clone()), n));
                }
            }
        }
    }
    f.mount(None);
    let _ = o;
    v
}

#[test]
fn every_texture_and_palette() {
    let Some((mut o, mut f)) = setup() else { return };
    let ver = o.version();
    let (mut ntex, mut npal, mut nmip, mut nzed) = (0, 0, 0, 0);
    let mut mounted: Option<String> = None;
    for (pkg, name) in every_zed(&mut o, &mut f) {
        if pkg != mounted {
            f.mount(pkg.as_deref());
            o.package(pkg.as_deref().unwrap_or(""));
            mounted = pkg.clone();
        }
        let Some(z) = f.open(&name).and_then(|b| Zar::open(&b, ver, 1)) else {
            continue;
        };
        for (list, is_tex) in [(&b"textures"[..], true), (b"palettes", false)] {
            let Some(l) = z.root.find(list) else { continue };
            nzed += 1;
            let mut seen = std::collections::HashSet::new();
            for k in &l.children {
                let Some(kn) = k.name.clone() else { continue };
                if !seen.insert(kn.clone()) {
                    continue; // the oracle's walk finds the first of a name
                }
                let where_ = format!("{name}:{}", String::from_utf8_lossy(&kn));
                if is_tex {
                    let mine = gamez::tex::read_texture(&z, k).unwrap_or_else(|| panic!("{where_}: refused"));
                    let (ok, t) = o
                        .texture(&name, ver, &kn)
                        .unwrap_or_else(|| panic!("{where_}: no key in the oracle"));
                    ntex += 1;
                    nmip += mine.mip1.is_some() as u32;
                    assert!(ok, "{where_}: the oracle's Read failed");
                    assert_eq!(mine.params, t.params, "{where_}: params");
                    assert_eq!(
                        (mine.format, mine.pal_id, mine.gs_words, mine.select_qwc as u16),
                        (t.format, t.pal_id, t.gs_words, t.select_qwc),
                        "{where_}: format, palID, gsWords, selectQwc"
                    );
                    assert_eq!(
                        (mine.tex0, mine.mip1.unwrap_or(0), mine.mip2.unwrap_or(0)),
                        (t.tex0, t.mip1, t.mip2),
                        "{where_}: TEX0, MIP1, MIP2"
                    );
                    assert_eq!(Some(&mine.pixels), t.pixels.as_ref(), "{where_}: pixels");
                    let mut sel = t.select.clone().unwrap();
                    if sel.len() >= 16 {
                        sel[12..16].fill(0); // the CTexture's own address
                    }
                    assert_eq!(mine.select, sel, "{where_}: the GIF select");
                } else {
                    let mine = gamez::tex::read_palette(&z, k);
                    let (ok, params, id, clut) = o
                        .palette(&name, ver, &kn)
                        .unwrap_or_else(|| panic!("{where_}: no key in the oracle"));
                    npal += 1;
                    assert_eq!(mine.is_some(), ok, "{where_}: Read");
                    if let Some(p) = mine {
                        assert_eq!((p.params, p.id, Some(p.clut)), (params, id, clut), "{where_}: the palette");
                    }
                }
            }
        }
    }
    o.package("");
    eprintln!("{nzed} texture/palette lists, {ntex} textures ({nmip} with mip levels), {npal} palettes: all agree");
    assert!(ntex > 0 && npal > 0);
}

fn as_oracle(n: &gamez::node::Node) -> oracle::OracleNode {
    oracle::OracleNode {
        name: Some(n.name.clone()),
        params: n.params.to_vec(),
        region_mask: n.region_mask,
        model_name: n.model_name.clone(),
        visuals: n.visuals.len() as u32,
        dis: n.dis.len() as u32,
        children: n.children.iter().map(as_oracle).collect(),
    }
}

/// The first difference between two node trees, as a path.
fn node_diff(a: &oracle::OracleNode, b: &oracle::OracleNode, path: &str) -> Option<String> {
    let here = format!("{path}/{}", String::from_utf8_lossy(a.name.as_deref().unwrap_or(b"?")));
    if a.name != b.name || a.region_mask != b.region_mask || a.model_name != b.model_name || a.visuals != b.visuals || a.dis != b.dis {
        return Some(format!(
            "{here}: name/region/model/visuals/DIs {:?} vs {:?}",
            (&a.region_mask, a.visuals, a.dis),
            (&b.region_mask, b.visuals, b.dis)
        ));
    }
    if a.params != b.params {
        let i = a.params.iter().zip(&b.params).position(|(x, y)| x != y).unwrap();
        return Some(format!(
            "{here}: params differ from byte {i:#x}: {:02x?} vs {:02x?}",
            &a.params[i & !3..(i & !3) + 4],
            &b.params[i & !3..(i & !3) + 4]
        ));
    }
    if a.children.len() != b.children.len() {
        return Some(format!("{here}: {} children vs {}", a.children.len(), b.children.len()));
    }
    a.children.iter().zip(&b.children).find_map(|(x, y)| node_diff(x, y, &here))
}

#[test]
fn every_model() {
    let Some((mut o, mut f)) = setup() else { return };
    let ver = o.version();
    let (mut nmodel, mut nnode, mut nvis, mut ndi, mut nlight, mut ninst) = (0, 0, 0, 0, 0, 0);
    let mut mounted: Option<String> = None;
    for (pkg, name) in every_zed(&mut o, &mut f) {
        if pkg != mounted {
            f.mount(pkg.as_deref());
            o.package(pkg.as_deref().unwrap_or(""));
            mounted = pkg.clone();
        }
        let Some(z) = f.open(&name).and_then(|b| Zar::open(&b, ver, 1)) else {
            continue;
        };
        let Some(l) = z.root.find(b"models") else { continue };
        let mut seen = std::collections::HashSet::new();
        for k in &l.children {
            let Some(kn) = k.name.clone() else { continue };
            if !seen.insert(kn.clone()) {
                continue;
            }
            let where_ = format!("{name}:{}", String::from_utf8_lossy(&kn));
            let mine = gamez::node::read_model(&z, k, &mut gamez::node::NoModels).unwrap_or_else(|| panic!("{where_}: refused"));
            let theirs = o
                .model(&name, ver, &kn)
                .unwrap_or_else(|| panic!("{where_}: the oracle's Create failed"));
            if let Some(d) = node_diff(&as_oracle(&mine), &theirs, &name) {
                panic!("{d}");
            }
            nmodel += 1;
            mine.walk(&mut |n| {
                nnode += 1;
                nvis += n.visuals.len();
                ndi += n.dis.len();
                nlight += (n.kind == gamez::node::Kind::Light) as u32;
            });
            // the instances the oracle skipped (no library): counted from the keys
            fn insts(k: &Key) -> usize {
                k.find(b"children").map_or(0, |c| {
                    c.children.iter().map(|c| c.find(b"model_name").is_some() as usize + insts(c)).sum()
                })
            }
            ninst += insts(k);
        }
    }
    o.package("");
    eprintln!(
        "{nmodel} models, {nnode} nodes ({nlight} lights), {nvis} visuals, {ndi} DIs ({ninst} instances skipped, no library): all agree"
    );
    assert!(nmodel > 0);
}

/// A head as the oracle printed it against this side's: equal but for the owner (word 2) and
/// the words made absolute, which must all differ by one address (the block's).
fn same_head(theirs: &[u8], mdl: &gamez::vis::Mdl, at: usize, delta: &mut Option<u32>) -> Result<(), String> {
    let mine = mdl.head(at).ok_or("no head")?;
    if mine.len() != theirs.len() {
        return Err(format!("{} quadwords vs {}", mine.len() / 16, theirs.len() / 16));
    }
    for q in 0..mine.len() / 16 {
        for w in 0..4 {
            let p = 16 * q + 4 * w;
            let (a, b) = (
                u32::from_le_bytes(mine[p..p + 4].try_into().unwrap()),
                u32::from_le_bytes(theirs[p..p + 4].try_into().unwrap()),
            );
            if q == 0 && w == 2 {
                continue; // the CVisBase
            }
            if mdl.relocated.contains_key(&(at + p)) {
                let d = b.wrapping_sub(a);
                if *delta.get_or_insert(d) != d {
                    return Err(format!("select {q}: made absolute by another base"));
                }
            } else if a != b {
                return Err(format!("select {q} word {w}: {a:#010x} vs the oracle's {b:#010x}"));
            }
        }
    }
    Ok(())
}

fn vnode_diff(
    m: &gamez::node::Node,
    pre: &mut std::collections::VecDeque<i32>,
    t: &oracle::OracleVNode,
    mdl: Option<&gamez::vis::Mdl>,
    block: Option<usize>,
    path: &str,
) -> Option<String> {
    let here = format!("{path}/{}", String::from_utf8_lossy(&m.name));
    if t.name.as_deref() != Some(&m.name[..]) {
        return Some(format!(
            "{here}: name {:?}",
            t.name.as_ref().map(|n| String::from_utf8_lossy(n).into_owned())
        ));
    }
    if t.params != m.params {
        let i = t.params.iter().zip(&m.params).position(|(x, y)| x != y).unwrap();
        return Some(format!("{here}: params differ at {i:#x}"));
    }
    if t.vid != m.vid as i32 || t.model.is_some() {
        return Some(format!("{here}: vid {} vs {}", t.vid, m.vid));
    }
    let p = pre.pop_front().unwrap_or(-1);
    if t.pre != p {
        return Some(format!("{here}: {} visuals before vs {p}", t.pre));
    }
    if t.visuals.len() != m.visuals.len() {
        return Some(format!("{here}: {} visuals vs {}", t.visuals.len(), m.visuals.len()));
    }
    let mut delta = None;
    for (j, (tv, mv)) in t.visuals.iter().zip(&m.visuals).enumerate() {
        let mv = mv.borrow();
        if tv.utype != mv.ty as u8 as i32 || tv.flags != mv.flags {
            return Some(format!(
                "{here}: visual {j} type/flags {}/{:#x} vs {}/{:#x}",
                tv.utype, tv.flags, mv.ty, mv.flags
            ));
        }
        if let Some(s) = tv.sub
            && s != (mv.matrix_id.unwrap_or(0xABCD) as i32, 0)
        {
            return Some(format!("{here}: visual {j} sub-mesh {s:?}"));
        }
        if tv.views.len() != mv.views.len() {
            return Some(format!("{here}: visual {j}: {} views vs {}", tv.views.len(), mv.views.len()));
        }
        for (k, (a, b)) in tv.views.iter().zip(&mv.views).enumerate() {
            match (a, b, mdl, block) {
                (None, None, _, _) => {}
                (Some((ofs, head)), Some(at), Some(mdl), Some(block)) => {
                    if *ofs as i64 != *at as i64 - block as i64 {
                        return Some(format!("{here}: visual {j} view {k}: at {ofs} vs {}", *at as i64 - block as i64));
                    }
                    if let Err(e) = same_head(head, mdl, *at, &mut delta) {
                        return Some(format!("{here}: visual {j} view {k}: {e}"));
                    }
                }
                (None, Some(_), _, None) => {} // a view the oracle cannot place without a block
                _ => return Some(format!("{here}: visual {j} view {k}: {:?} vs {:?}", a.as_ref().map(|x| x.0), b)),
            }
        }
    }
    if t.children.len() != m.children.len() {
        return Some(format!("{here}: {} children vs {}", t.children.len(), m.children.len()));
    }
    m.children
        .iter()
        .zip(&t.children)
        .find_map(|(c, tc)| vnode_diff(c, pre, tc, mdl, block, &here))
}

#[test]
fn every_model_hooked_up() {
    let Some((mut o, mut f)) = setup() else { return };
    let ver = o.version();
    let (mut ngeo, mut nmodel, mut nmesh, mut nview, mut ndrop) = (0, 0, 0, 0, 0usize);
    for zdb in disc_names(&f, ".ZDB") {
        if zdb.to_ascii_uppercase().ends_with("APACHE00.ZDB") {
            continue;
        }
        let game = zdb.to_ascii_lowercase();
        let ents: Vec<String> = f
            .mount(Some(&game))
            .unwrap()
            .entries
            .iter()
            .map(|e| String::from_utf8_lossy(&e.name).into_owned())
            .collect();
        o.package(&game);
        let upper: std::collections::HashMap<String, String> = ents.iter().map(|n| (n.to_ascii_uppercase(), n.clone())).collect();
        for geo in &ents {
            let up = geo.to_ascii_uppercase();
            let Some(stem) = up.strip_suffix("_GEO.ZED") else { continue };
            let Some(mdl) = upper.get(&format!("{stem}_MDL.ZED")) else {
                continue;
            };
            let worl = up
                .rsplit_once('\\')
                .and_then(|(d, _)| upper.get(&format!("{d}\\WORL_MDL.ZED")))
                .cloned()
                .unwrap_or_default();
            let theirs = o
                .visuals(geo, ver, mdl, &worl)
                .unwrap_or_else(|| panic!("{geo}: the oracle's GEO does not open"));
            let g = Zar::open(&f.open(geo).unwrap(), ver, 1).unwrap();
            let open = |f: &mut Files, n: &str| {
                (!n.is_empty())
                    .then(|| f.open(n).and_then(|b| Zar::open(&b, -1, 1)))
                    .flatten()
                    .map(gamez::vis::Mdl::new)
            };
            let mut za = [open(&mut f, mdl), open(&mut f, &worl)];
            assert_eq!((za[0].is_some(), za[1].is_some()), (theirs.0, theirs.1), "{geo}: the archives open");
            ngeo += 1;
            let keys: Vec<&Key> = g.root.find(b"models").map(|l| l.children.iter().collect()).unwrap_or_default();
            assert_eq!(keys.len(), theirs.2.len(), "{geo}: models");
            for (k, t) in keys.iter().zip(&theirs.2) {
                let mine = gamez::node::read_model(&g, k, &mut gamez::node::NoModels);
                assert_eq!(mine.is_some(), t.is_some(), "{geo}:{}: created", k.name_str());
                let (Some(mut m), Some(t)) = (mine, t) else { continue };
                let where_ = format!("{geo}:{}", String::from_utf8_lossy(&m.name));
                let a = if m.name == b"worldmodel" { 1 } else { 0 };
                let mesh = m.is_mesh();
                let mut pre = std::collections::VecDeque::new();
                m.walk(&mut |n| pre.push_back(n.visuals.len() as i32));
                let before = {
                    let mut c = 0;
                    m.walk(&mut |n| c += n.visuals.len());
                    c
                };
                let (size, block) = match &za[a] {
                    Some(z) => {
                        let kn = if mesh { [b"MESH_", &m.name[..]].concat() } else { m.name.clone() };
                        match z.key(&kn) {
                            Some(k) => (k.size, z.zar.fetch_lip(k)),
                            None => (-1, None),
                        }
                    }
                    None => (-1, None),
                };
                if let Some(z) = za[a].as_mut() {
                    z.hookup(&mut m, 0, false, &gamez::vis::NoTextures)
                        .unwrap_or_else(|| panic!("{where_}: refused"));
                }
                assert_eq!(size, t.size, "{where_}: the key's size");
                assert_eq!(mesh, t.meshrec.is_some(), "{where_}: a mesh");
                if let Some(rec) = &t.meshrec {
                    nmesh += 1;
                    let hook = m.mesh.as_ref();
                    let got = oracle::OracleMesh {
                        matrices: hook.map_or(0, |h| h.matrices),
                        lods: 1,
                        views: m.visuals[0].borrow().views.len() as u32,
                        head_ofs: hook.map_or(-1, |h| (h.head - h.block) as i32),
                        in_place: if block.is_some() {
                            hook.map_or(0, |h| (Some(h.block) == block) as i32)
                        } else {
                            -1
                        },
                        head: hook.and_then(|h| za[a].as_ref().unwrap().head(h.head)).map(<[u8]>::to_vec),
                    };
                    // (hookupMesh writes no owner word and makes nothing absolute: the head whole)
                    assert_eq!(&got, rec, "{where_}: the mesh");
                }
                let z = za[a].as_ref();
                if let Some(d) = vnode_diff(&m, &mut pre, &t.node, z, if mesh { None } else { block }, geo) {
                    panic!("{d}");
                }
                nmodel += 1;
                let after = {
                    let mut c = 0;
                    m.walk(&mut |n| {
                        c += n.visuals.len();
                        nview += n.visuals.iter().filter(|v| v.borrow().views.iter().any(Option::is_some)).count();
                    });
                    c
                };
                ndrop += before - after;
            }
        }
        f.mount(None);
        o.package("");
    }
    eprintln!("{ngeo} GEOs, {nmodel} models hooked up ({nmesh} meshes), {nview} visuals given buffers, {ndrop} dropped: all agree");
    assert!(nmodel > 0);
}

/// A head in a world: [`same_head`], but a select resolved to a texture (kind 5)
/// compared by its kind alone (the rest is the texture's DMA reference, a pointer).
fn same_head_textured(theirs: &[u8], mdl: &gamez::vis::Mdl, at: usize, delta: &mut Option<u32>) -> Result<(), String> {
    let mut t = theirs.to_vec();
    let mine = mdl.head(at).ok_or("no head")?;
    if mine.len() == t.len() {
        for q in 1..t.len() / 16 {
            if mdl.textured.contains_key(&(at + 16 * q)) {
                if t[16 * q + 2] != 5 {
                    return Err(format!("select {q}: resolved here, kind {} in the oracle", t[16 * q + 2]));
                }
                t[16 * q..16 * q + 16].copy_from_slice(&mine[16 * q..16 * q + 16]);
            }
            if mdl.blends.contains_key(&(at + 16 * q)) {
                // a blend list copied out (8): its word the copy's address
                t[16 * q + 4..16 * q + 8].copy_from_slice(&mine[16 * q + 4..16 * q + 8]);
            }
        }
    }
    same_head(&t, mdl, at, delta)
}

/// op 14's model tree against this side's: every node's name, params, view, model,
/// visuals (type, flags, sub-mesh, each view's head where its hookup put it).
/// Params with the flag bits the game leaves unwritten ([`gamez::node::Node::unset`]) cleared.
fn masked(p: &[u8], unset: u32) -> Vec<u8> {
    let mut p = p.to_vec();
    let f = u32::from_le_bytes(p[0x5C..0x60].try_into().unwrap()) & !unset;
    p[0x5C..0x60].copy_from_slice(&f.to_le_bytes());
    p
}

fn wvnode_diff(m: &gamez::node::Node, t: &oracle::OracleVNode, mdls: &[gamez::vis::Mdl], path: &str, nviews: &mut usize) -> Option<String> {
    let here = format!("{path}/{}", String::from_utf8_lossy(&m.name));
    if t.name.as_deref() != Some(&m.name[..]) {
        return Some(format!(
            "{here}: name {:?}",
            t.name.as_ref().map(|n| String::from_utf8_lossy(n).into_owned())
        ));
    }
    let tparams = masked(&t.params, m.unset);
    if tparams != masked(&m.params, m.unset) {
        let i = tparams.iter().zip(&m.params).position(|(x, y)| x != y).unwrap();
        return Some(format!(
            "{here}: params differ at {i:#x}: {:02x?} vs mine {:02x?}",
            &tparams[i & !3..(i & !3) + 4],
            &m.params[i & !3..(i & !3) + 4]
        ));
    }
    if t.vid != m.vid as i32 || t.model != m.model || t.pre != -1 {
        return Some(format!("{here}: vid/model {}/{:?} vs {}/{:?}", t.vid, t.model, m.vid, m.model));
    }
    if t.visuals.len() != m.visuals.len() {
        return Some(format!("{here}: {} visuals vs {}", t.visuals.len(), m.visuals.len()));
    }
    for (j, (tv, mv)) in t.visuals.iter().zip(&m.visuals).enumerate() {
        let mv = mv.borrow();
        if tv.utype != mv.ty as u8 as i32 || tv.flags != mv.flags {
            return Some(format!(
                "{here}: visual {j} type/flags {}/{:#x} vs {}/{:#x}",
                tv.utype, tv.flags, mv.ty, mv.flags
            ));
        }
        if let Some(s) = tv.sub
            && s != (mv.matrix_id.unwrap_or(0xABCD) as i32, 0)
        {
            return Some(format!("{here}: visual {j} sub-mesh {s:?}"));
        }
        if tv.views.len() != mv.views.len() {
            return Some(format!("{here}: visual {j}: {} views vs {}", tv.views.len(), mv.views.len()));
        }
        let mut delta = None;
        for (k, (a, b)) in tv.views.iter().zip(&mv.views).enumerate() {
            match (a, b) {
                (None, None) => {}
                (Some((ofs, head)), Some(at)) => {
                    let Some(mdl) = mv.mdl.and_then(|i| mdls.get(i)) else {
                        return Some(format!("{here}: visual {j} view {k}: no archive"));
                    };
                    let Some(&block) = mdl.owner.get(at) else {
                        return Some(format!("{here}: visual {j} view {k}: a head no hookup made ready"));
                    };
                    if *ofs as i64 != *at as i64 - block as i64 {
                        return Some(format!("{here}: visual {j} view {k}: at {ofs} vs {}", *at as i64 - block as i64));
                    }
                    if let Err(e) = same_head_textured(head, mdl, *at, &mut delta) {
                        return Some(format!("{here}: visual {j} view {k}: {e}"));
                    }
                    *nviews += 1;
                }
                _ => return Some(format!("{here}: visual {j} view {k}: {:?} vs {:?}", a.as_ref().map(|x| x.0), b)),
            }
        }
    }
    if t.children.len() != m.children.len() {
        return Some(format!(
            "{here}: {} children vs {} ({:?} / {:?})",
            t.children.len(),
            m.children.len(),
            t.children
                .iter()
                .map(|c| String::from_utf8_lossy(c.name.as_deref().unwrap_or_default()).into_owned())
                .collect::<Vec<_>>(),
            m.children
                .iter()
                .map(|c| String::from_utf8_lossy(&c.name).into_owned())
                .collect::<Vec<_>>()
        ));
    }
    m.children
        .iter()
        .zip(&t.children)
        .find_map(|(c, tc)| wvnode_diff(c, tc, mdls, &here, nviews))
}

/// op 14's world tree against this side's.
fn wnode_diff(m: &gamez::node::Node, t: &oracle::OracleWNode, path: &str, count: &mut usize) -> Option<String> {
    let here = format!("{path}/{}", String::from_utf8_lossy(&m.name));
    *count += 1;
    if t.name.as_deref() != Some(&m.name[..]) {
        return Some(format!(
            "{here}: name {:?}",
            t.name.as_ref().map(|n| String::from_utf8_lossy(n).into_owned())
        ));
    }
    let tparams = masked(&t.params, m.unset);
    if tparams != masked(&m.params, m.unset) {
        let i = tparams.iter().zip(&m.params).position(|(x, y)| x != y).unwrap();
        return Some(format!(
            "{here}: params differ at {i:#x}: {:02x?} vs mine {:02x?}",
            &tparams[i & !3..(i & !3) + 4],
            &m.params[i & !3..(i & !3) + 4]
        ));
    }
    if (t.region_mask, &t.model_name, &t.model, t.vid) != (m.region_mask, &m.model_name, &m.model, m.vid as i32) {
        return Some(format!(
            "{here}: region/modelname/model/vid {:#x}/{:?}/{:?}/{} vs {:#x}/{:?}/{:?}/{}",
            t.region_mask, t.model_name, t.model, t.vid, m.region_mask, m.model_name, m.model, m.vid
        ));
    }
    if t.children.len() != m.children.len() {
        return Some(format!(
            "{here}: {} children vs {} ({:?} / {:?})",
            t.children.len(),
            m.children.len(),
            t.children
                .iter()
                .take(6)
                .map(|c| String::from_utf8_lossy(c.name.as_deref().unwrap_or_default()).into_owned())
                .collect::<Vec<_>>(),
            m.children
                .iter()
                .take(6)
                .map(|c| String::from_utf8_lossy(&c.name).into_owned())
                .collect::<Vec<_>>()
        ));
    }
    m.children
        .iter()
        .zip(&t.children)
        .find_map(|(c, tc)| wnode_diff(c, tc, &here, count))
}

/// Every instance where it is: its serial, its name, view and parent's name.
fn instances_of(n: &gamez::node::Node, parent: Option<&[u8]>, out: &mut std::collections::HashMap<u32, oracle::OracleInstance>) {
    if let Some(s) = n.serial {
        out.insert(s, (Some(n.name.clone()), n.vid as i32, parent.map(<[u8]>::to_vec)));
    }
    for c in &n.children {
        instances_of(c, Some(&n.name), out);
    }
}

#[test]
fn every_world() {
    let Some((mut o, mut f)) = setup() else { return };
    let mut e = gamez::world::Engine::new();
    let (mut nmap, mut nlib, mut nmodel, mut ninst, mut nnode, mut nland, mut nview, mut nwinst) = (0, 0, 0, 0, 0, 0, 0, 0);
    for zdb in disc_names(&f, ".ZDB") {
        if zdb.to_ascii_uppercase().ends_with("APACHE00.ZDB") {
            continue;
        }
        let game = zdb.to_ascii_lowercase();
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(&game)).unwrap();
        o.package(&game);
        let theirs = o.world(&db).unwrap();
        let mine = e.load_world(&mut f, &db).unwrap_or_else(|| panic!("{db}: refused"));
        assert_eq!(mine.as_ref().map(|w| w.loaded), theirs.1.as_ref().map(|_| theirs.0), "{db}: loaded");
        let (Some(w), Some(t)) = (mine, theirs.1) else {
            panic!("{db}: the world's .zed did not open");
        };
        assert!(w.loaded && theirs.0, "{db}: LoadWorld failed");
        nmap += 1;
        let a = &e.assets;
        assert_eq!(
            a.libs.iter().map(|l| l.name.clone()).collect::<Vec<_>>(),
            t.libs.iter().map(|l| l.name.clone().unwrap_or_default()).collect::<Vec<_>>(),
            "{db}: the libraries"
        );
        let mut where_inst = std::collections::HashMap::new();
        instances_of(&w.tree, None, &mut where_inst);
        for l in &w.landmarks {
            instances_of(l, None, &mut where_inst);
        }
        for lib in &a.libs {
            for m in &lib.models {
                instances_of(&m.node, None, &mut where_inst);
            }
        }
        for n in &a.leaked {
            instances_of(n, None, &mut where_inst);
        }
        for (ml, tl) in a.libs.iter().zip(&t.libs) {
            let wl = format!("{db}:{}", String::from_utf8_lossy(&ml.name));
            nlib += 1;
            assert_eq!(
                (
                    Some(ml.root_name().to_vec()),
                    ml.autoload as i32,
                    ml.phase,
                    ml.textures.len() as u32,
                    ml.palettes as u32
                ),
                (tl.root.clone(), tl.autoload, tl.phase, tl.textures, tl.palettes),
                "{wl}: root, autoload, phase, textures, palettes"
            );
            assert_eq!(ml.models.len(), tl.models.len(), "{wl}: models");
            for (mm, tm) in ml.models.iter().zip(&tl.models) {
                let wm = format!("{wl}:{}", String::from_utf8_lossy(&mm.node.name));
                nmodel += 1;
                assert_eq!(mm.force as i32, tm.force, "{wm}: m_bForceExport");
                let insts: Vec<_> = mm
                    .list
                    .iter()
                    .map(|s| {
                        where_inst
                            .get(s)
                            .cloned()
                            .unwrap_or_else(|| panic!("{wm}: instance {s} is nowhere"))
                    })
                    .collect();
                assert_eq!(insts, tm.instances, "{wm}: m_list");
                ninst += insts.len();
                assert_eq!(mm.node.is_mesh(), tm.meshrec.is_some(), "{wm}: a mesh");
                if let Some(rec) = &tm.meshrec {
                    let hook = mm.node.mesh.as_ref();
                    let mdl = mm.node.visuals[0].borrow().mdl.and_then(|i| w.mdls.get(i));
                    let got = oracle::OracleMesh {
                        matrices: hook.map_or(0, |h| h.matrices),
                        lods: 1,
                        views: mm.node.visuals[0].borrow().views.len() as u32,
                        head_ofs: hook.map_or(-1, |h| (h.head - h.block) as i32),
                        in_place: -1,
                        head: hook.and_then(|h| mdl.and_then(|z| z.head(h.head))).map(<[u8]>::to_vec),
                    };
                    let mut r = rec.clone();
                    // a resolved name (5) by its kind alone
                    if let (Some(h), Some(z), Some(th), Some(gh)) = (hook, mdl, r.head.as_mut(), got.head.as_ref()) {
                        for q in 1..th.len().min(gh.len()) / 16 {
                            if z.textured.contains_key(&(h.head + 16 * q)) && th[16 * q + 2] == 5 {
                                th[16 * q..16 * q + 16].copy_from_slice(&gh[16 * q..16 * q + 16]);
                            }
                        }
                    }
                    assert_eq!(got, r, "{wm}: the mesh");
                }
                if let Some(d) = wvnode_diff(&mm.node, &tm.node, &w.mdls, &wl, &mut nview) {
                    panic!("{d}");
                }
            }
        }
        let mut c = 0;
        if let Some(d) = wnode_diff(&w.tree, &t.tree, &db, &mut c) {
            panic!("{d}");
        }
        assert_eq!(w.landmarks.len(), t.landmarks.len(), "{db}: landmarks");
        for (ml, tl) in w.landmarks.iter().zip(&t.landmarks) {
            if let Some(d) = wnode_diff(ml, tl, &format!("{db}:landmark"), &mut c) {
                panic!("{d}");
            }
        }
        w.tree.walk(&mut |n| nwinst += n.serial.is_some() as usize);
        nnode += c;
        nland += w.landmarks.len();
        o.world("");
        f.mount(None);
        o.package("");
    }
    eprintln!(
        "{nmap} maps, {nlib} libraries, {nmodel} models ({ninst} instances listed, {nview} views' heads), {nnode} world nodes ({nwinst} instances), {nland} landmarks: all agree"
    );
    assert!(nmap > 0);
}

/// Op 18: the grid LoadWorld left -- each cell's atoms (world children, in list order), its two
/// clutter lists (flags, the front count, the props in order), each prop's bytes and holders.
#[test]
fn every_grid() {
    let Some((mut o, mut f)) = setup() else { return };
    let mut e = gamez::world::Engine::new();
    let (mut nmap, mut natoms, mut nprops, mut nentries) = (0, 0, 0, 0);
    for zdb in disc_names(&f, ".ZDB") {
        if zdb.to_ascii_uppercase().ends_with("APACHE00.ZDB") {
            continue;
        }
        let game = zdb.to_ascii_lowercase();
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(&game)).unwrap();
        o.package(&game);
        let theirs = o.world(&db).unwrap();
        if !theirs.0 {
            o.package("");
            f.mount(None);
            continue;
        }
        let t = o.grid().expect("op 18");
        let w = e.load_world(&mut f, &db).unwrap().unwrap_or_else(|| panic!("{db}: refused"));
        let g = &w.cells;
        assert_eq!(
            (g.origin, g.dim.to_bits(), g.cx, g.cy),
            (t.origin, t.dim.to_bits(), t.cx, t.cy),
            "{db}: the grid's parameters"
        );
        assert_eq!(
            (g.cell_tol.to_bits(), g.clutter_tol.to_bits()),
            (t.cell_tol.to_bits(), t.clutter_tol.to_bits()),
            "{db}: tolerances"
        );
        assert_eq!(w.no_far_clip, t.no_far, "{db}: m_numNoFarClipNodes");
        assert_eq!(g.cells.len(), t.cells.len(), "{db}: cells");
        // the props by the oracle's numbering (first sight, cell by cell, list by list)
        let mut map: std::collections::HashMap<usize, u32> = Default::default();
        for (i, (c, tc)) in g.cells.iter().zip(&t.cells).enumerate() {
            let mine: Vec<i32> = c.atoms.iter().map(|&a| a as i32).collect();
            let theirs: Vec<i32> = tc.atoms.iter().map(|a| a.0).collect();
            assert_eq!(
                mine,
                theirs,
                "{db}: cell {i}'s atoms ({:?})",
                tc.atoms
                    .iter()
                    .map(|a| String::from_utf8_lossy(&a.1).into_owned())
                    .collect::<Vec<_>>()
            );
            natoms += mine.len();
            assert_eq!(tc.visuals, 0, "{db}: a cell with visuals");
            for l in 0..2 {
                let (ml, tl) = (&c.lists[l], &tc.lists[l]);
                // (an empty list's repel flag and farthest fade are the heap's: the constructor
                // leaves them, the first Add sets them, and Render returns before reading them)
                if tl.3.is_empty() {
                    assert_eq!((ml.items.len(), ml.front), (0, tl.2), "{db}: cell {i} list {l}");
                    continue;
                }
                assert_eq!(
                    (ml.repel, ml.max_far.to_bits(), ml.front),
                    (tl.0, tl.1.to_bits(), tl.2),
                    "{db}: cell {i} list {l}'s flags (lengths {} {} vs {} {})",
                    c.lists[0].items.len(),
                    c.lists[1].items.len(),
                    tc.lists[0].3.len(),
                    tc.lists[1].3.len()
                );
                assert_eq!(ml.items.len(), tl.3.len(), "{db}: cell {i} list {l}'s length");
                for (&m, &tid) in ml.items.iter().zip(&tl.3) {
                    let n = map.len() as u32;
                    let id = *map.entry(m).or_insert(n);
                    assert_eq!(id, tid, "{db}: cell {i} list {l}: a prop out of order");
                    nentries += 1;
                }
            }
        }
        assert_eq!(map.len(), t.clutter.len(), "{db}: props");
        let mut by: Vec<(u32, usize)> = map.iter().map(|(&m, &id)| (id, m)).collect();
        by.sort();
        for (id, m) in by {
            let (raw, name, count) = &t.clutter[id as usize];
            let c = &g.clutter[m];
            let mut mine = c.raw;
            let w = (u32::from_le_bytes(mine[0x4C..0x50].try_into().unwrap()) & !(0x3FFF << 18)) | (c.count & 0xF) << 14;
            mine[0x4C..0x50].copy_from_slice(&w.to_le_bytes());
            assert_eq!(&mine[..], &raw[..], "{db}: prop {id}'s bytes");
            let (l, mm) = c.model.unwrap();
            assert_eq!(
                Some(&e.assets.libs[l].models[mm].node.name),
                name.as_ref(),
                "{db}: prop {id}'s model"
            );
            assert_eq!(c.count as i32, *count, "{db}: prop {id}'s holders");
            nprops += 1;
        }
        nmap += 1;
        o.world("");
        f.mount(None);
        o.package("");
    }
    eprintln!("op 18: {nmap} maps' grids agree: {natoms} atoms, {nprops} clutter props in {nentries} list entries");
    assert!(nmap > 0);
}
