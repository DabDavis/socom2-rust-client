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
