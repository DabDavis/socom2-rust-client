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
    if let ui::design::Spec::Button {
        size,
        offset,
        scale,
        caption,
        hcentered,
        font,
        states,
        actions,
        ..
    } = &o.spec
    {
        println!(
            "{}  size {size:?} offset {offset:?} scale {scale} caption {:?} hc {hcentered} font {:?}",
            "  ".repeat(d),
            String::from_utf8_lossy(caption),
            font.as_ref().map(|f| String::from_utf8_lossy(f).to_string())
        );
        for s in states.iter() {
            println!(
                "{}    state img {:?} color {:?} scale {} pulse {} glow {:?}",
                "  ".repeat(d),
                String::from_utf8_lossy(&s.image),
                s.color,
                s.scale,
                s.pulse,
                s.glow
            );
        }
        for a in actions {
            println!(
                "{}    action ev {} {:?} arg {:?} state {} code {}",
                "  ".repeat(d),
                a.event,
                a.animation.as_ref().map(|x| String::from_utf8_lossy(x).to_string()),
                a.argument.as_ref().map(|x| String::from_utf8_lossy(x).to_string()),
                a.state,
                a.code
            );
        }
    }
    for c in &o.children {
        show(c, d + 1);
    }
}
fn main() {
    let disc = oracle::disc().expect("the disc");
    let mut files = gamez::files::Files::new(disc);
    let arch = RdrArchives::front_end(&mut files);
    for n in std::env::args().skip(1) {
        let d = arch.read(&n).and_then(|r| Design::load_with(&r, &|_| Some(Some(b"UIVAR?".to_vec())))).expect("design");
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
