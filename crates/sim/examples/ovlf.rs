//! Prints OVL2 floats by address (the r0001 overlays): `ovlf 0x64FDE8 ...`.
fn main() {
    let mut d = oracle::disc().expect("disc");
    let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).unwrap();
    for a in std::env::args().skip(1) {
        let x = u32::from_str_radix(a.trim_start_matches("0x"), 16).unwrap();
        let b = ovl.zsealetc.at(x, 4).unwrap();
        println!("{a}: {}", f32::from_le_bytes(b.try_into().unwrap()));
    }
}
