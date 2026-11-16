//! An .rdr printed as a tree (game data: print, never commit the output). Usage:
//! rdr_dump ZAR_PATH NAME [MOUNT_ZDB]  (e.g. run/sp/m51/readerm.zar mission.rdr /run/sp/m51.zdb)
use gamez::rdr::{Data, Value};
fn show(v: &Value, d: usize) {
    let pad = "  ".repeat(d);
    match &v.data {
        Data::Array(items) => {
            println!("{pad}[");
            for i in items {
                show(i, d + 1);
            }
            println!("{pad}]");
        }
        Data::Str(t) => println!("{pad}{:?}", String::from_utf8_lossy(t)),
        Data::Word(w) if v.ty == 2 => println!("{pad}{}", f32::from_bits(*w)),
        Data::Word(w) => println!("{pad}{}", *w as i32),
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let disc = oracle::disc().expect("the disc");
    let mut files = gamez::files::Files::new(disc);
    if let Some(z) = a.get(3) {
        let zdb = files.disc.entries().iter().map(|e| e.path.clone()).find(|p| p.to_ascii_lowercase().ends_with(&z.to_ascii_lowercase())).expect("zdb");
        files.mount(Some(&zdb)).expect("mount");
    }
    let b = files.open(&a[1]).expect("zar");
    let z = gamez::zar::Zar::open(&b, std::env::var("ZAR_FLAG").map(|v| v.parse().unwrap()).unwrap_or(0), 1).expect("zar");
    let r = gamez::rdr::create(z.fetch(z.root.find(a[2].as_bytes()).expect("name")).unwrap()).unwrap();
    show(&r, 0);
}
