//! (lane snd7) The mission's sounds by the port's words: the bank handle (the stand-in's, as the
//! port's `[snd]` lines carry it) and the sound id -- what a record's cmd 17/18 played.
//!
//! ```text
//! cargo run --release -p ui --example snd_names -- M51 [0x5b000500 74 ...]
//! ```
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let db = a.get(1).map(String::as_str).unwrap_or("M51");
    let files = || oracle::disc().map(gamez::files::Files::new);
    let mut f = files().expect("SOCOM_ISO");
    let mut s = ui::sound::Sounds::new(Box::new(snd::game::StandIn::default()), &mut f);
    s.boot();
    s.game.menus_ticked();
    s.mission_start(db);
    let g = &s.game;
    // SND_NAMES=file: names (a line each) resolved by GetSoundByName to their (bank handle, id)
    let mut named = std::collections::HashMap::new();
    if let Some(f) = std::env::var_os("SND_NAMES") {
        for n in std::fs::read_to_string(f).unwrap_or_default().lines().map(str::trim).filter(|n| !n.is_empty()) {
            if let Some(i) = g.by_name(n.as_bytes()) {
                named.insert(i, n.to_string());
            }
        }
    }
    for (k, b) in g.banks.iter().enumerate() {
        println!("bank {k}: {} handle {:#x} loaded {}", String::from_utf8_lossy(&b.name), b.handle, b.loaded);
    }
    // SND_BANK=name: that bank's own name table (the block's SFXBlockNames), index -> name
    if let Some(bn) = std::env::var("SND_BANK").ok() {
        let mut disc = oracle::disc().expect("SOCOM_ISO");
        let (lba, dir) = snd::game::zar_dir(&mut disc, "RUN/SOUNDS/BNKSTORE.ZAR").expect("BNKSTORE");
        let (_, off, size) = dir.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(bn.as_bytes())).expect("no such bank");
        let first = lba + off / 2048;
        let mut b = vec![0u8; ((off % 2048) as usize + *size as usize).div_ceil(2048) * 2048];
        disc.read_sectors(first, &mut b).unwrap();
        let b = &b[(off % 2048) as usize..];
        let rd = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
        let blk = rd(8);
        let names = blk + rd(blk + 0x38);
        let tab = names + rd(names + 8);
        let mut out = vec![];
        let mut o = tab;
        let count = u16::from_le_bytes([b[blk + 0x16], b[blk + 0x17]]) as usize;
        if std::env::var_os("SND_HEX").is_some() {
            for r in b[tab..tab + 256].chunks(16) {
                eprintln!("{:02x?} {}", r, String::from_utf8_lossy(r).replace(|c: char| !c.is_ascii_graphic(), "."));
            }
        }
        eprintln!("blk {blk:#x} names {names:#x} tab {tab:#x} count {count} len {:#x}", b.len());
        // the buckets' entries, an empty name between them
        while o + 20 <= b.len() && out.len() < count && o < tab + 20 * 4 * count {
            if b[o] == 0 {
                o += 20;
                continue;
            }
            let n = String::from_utf8_lossy(&b[o..o + 16]).trim_end_matches('\0').to_string();
            let i = i16::from_le_bytes([b[o + 16], b[o + 17]]);
            out.push((i, n));
            o += 20;
        }
        out.sort();
        for (i, n) in out {
            println!("{bn} {i:4} {n}");
        }
    }
    let want: Vec<(u32, u32)> = a[2..].chunks(2).filter_map(|c| Some((u32::from_str_radix(c[0].trim_start_matches("0x"), 16).ok()?, c.get(1)?.parse().ok()?))).collect();
    for (i, snd) in g.sounds.iter().enumerate() {
        if snd.bank < 0 || snd.bank as usize >= g.banks.len() {
            continue;
        }
        let h = g.banks[snd.bank as usize].handle;
        if want.is_empty() || want.contains(&(h, snd.id)) {
            let name = named.get(&i).cloned().unwrap_or_else(|| String::from_utf8_lossy(snd.name.as_deref().unwrap_or(b"?")).into_owned());
            println!("{i:5} {h:#x} {:4} {name:<32} vol {} oneshot {} ambient {} range {:?} mode {} link {:?}", snd.id, snd.vol, snd.oneshot, snd.ambient, snd.range, snd.mode, snd.link);
        }
    }
}
