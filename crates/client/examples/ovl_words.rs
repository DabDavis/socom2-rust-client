//! OVL1/OVL2 image words (lane pworld9): `ovl_words ADDR...` (hex) -- each address's word in the disc's r0001 image.
fn main() {
    let mut disc = oracle::disc().expect("disc");
    let o = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("overlays");
    for a in std::env::args().skip(1) {
        let va = u32::from_str_radix(a.trim_start_matches("0x"), 16).unwrap();
        let w = o
            .ftscore
            .at(va, 4)
            .or_else(|| o.zsealetc.at(va, 4))
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        println!("{va:#x}: {w:x?}");
    }
}
