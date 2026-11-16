//! The port's camera (a record's [ms] M0 line: m_mtxSet and the VU block after the frame's
//! Update) against this side's `Camera` from the same frame's [ms] W parameters and matrix
//! (as `Frame::new` builds it for a mission frame: the live half angles, `update`).
//!   cargo run --release -p pkt --example camcheck -- RUN_LOG FRAME
use pkt::camera::{Camera, p};

fn words(s: &[&str]) -> Vec<u32> {
    s.iter().map(|w| u32::from_str_radix(w, 16).unwrap()).collect()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let log = String::from_utf8_lossy(&std::fs::read(&a[1]).unwrap()).into_owned();
    let fr = &a[2];
    let (mut w, mut m0) = (None, None);
    for l in log.lines() {
        let t: Vec<&str> = l.split_whitespace().collect();
        if t.len() > 3 && t[0] == "[ms]" && t[2] == fr {
            match t[1] {
                "W" => w = Some(words(&t[3..3 + 16 + 36])),
                "M0" => m0 = Some(t[6..].iter().map(|s| s.to_string()).collect::<Vec<_>>()),
                _ => {}
            }
        }
    }
    let (w, m0) = (w.expect("no W line"), m0.expect("no M0 line"));
    let mut params = [0u8; 0x90];
    for (i, x) in w[16..].iter().enumerate() {
        params[4 * i..4 * i + 4].copy_from_slice(&x.to_le_bytes());
    }
    let mut cam = Camera::new();
    cam.load(&params);
    cam.matrix = std::array::from_fn(|i| f32::from_bits(w[i]));
    let h = f32::from_bits(w[16 + p::HFOV]);
    cam.set_half_horizontal_fov_radians(h, true);
    cam.set_half_vertical_fov_radians(h, true);
    cam.update();
    let s: Vec<&str> = m0.iter().map(|x| x.as_str()).collect();
    let port = words(&s[25..89]);
    let vi = s.iter().position(|x| *x == "vu").unwrap();
    let pvu = words(&s[vi + 2..vi + 2 + 100]);
    let mine: Vec<u32> = [cam.w2v, cam.w2clip_fov, cam.v2clip, cam.v2screen].iter().flatten().map(|f| f.to_bits()).collect();
    let names = ["w2v", "w2clip", "v2clip", "v2screen"];
    let mut nd = 0;
    for i in 0..64 {
        if port[i] != mine[i] {
            nd += 1;
            println!("{}[{}]: port {} mine {}", names[i / 16], i % 16, f32::from_bits(port[i]), f32::from_bits(mine[i]));
        }
    }
    println!("mtxSet: {nd} of 64 words differ");
    let mut nv = 0;
    for i in 0..100 {
        if pvu[i] != cam.frame[i] {
            nv += 1;
            if nv <= 20 {
                println!("vu[{i}] (qw {}): port {:08x} {} mine {:08x} {}", i / 4, pvu[i], f32::from_bits(pvu[i]), cam.frame[i], f32::from_bits(cam.frame[i]));
            }
        }
    }
    println!("VU block: {nv} of 100 words differ");
    let ps: Vec<f32> = words(&s[0..8]).iter().map(|x| f32::from_bits(*x)).collect();
    println!("port sin/cos/tan/cot {ps:?}; mine {:?} {:?} {:?} {:?}", cam.sin, cam.cos, cam.tan, cam.cot);
}
