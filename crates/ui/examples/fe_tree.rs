//! The recorded screens' designs, listed: each control and object, its type, parent, place.
use ui::assets::RdrArchives;
use ui::design::{Design, Obj};
fn show(o: &Obj, d: usize) {
    println!(
        "{}{} {} child_of={:?} at ({}, {}) op {} uivar {}",
        "  ".repeat(d),
        o.type_name(),
        String::from_utf8_lossy(&o.name),
        String::from_utf8_lossy(&o.child_of),
        o.x,
        o.y,
        o.opacity,
        o.uivar
    );
    for c in &o.children {
        show(c, d + 1);
    }
}
fn main() {
    let disc = oracle::disc().expect("the disc");
    let mut files = gamez::files::Files::new(disc);
    let arch = RdrArchives::front_end(&mut files);
    for n in std::env::args().skip(1) {
        let d = arch.read(&n).and_then(|r| Design::load(&r)).expect("design");
        println!(
            "== {n}: bg {:?} type {} font {:?} scripts {:?} models {}",
            String::from_utf8_lossy(&d.background),
            d.background_type,
            String::from_utf8_lossy(&d.font),
            d.scripts.iter().map(|s| String::from_utf8_lossy(s).to_string()).collect::<Vec<_>>(),
            d.models.len()
        );
        println!(" controls:");
        for o in &d.controls {
            show(o, 1);
        }
        println!(" objects:");
        for o in &d.objects {
            show(o, 1);
        }
    }
}
