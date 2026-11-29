//! A recorded field's GIF streams against this side's, as the GS reads them (the front end's and
//! the mission's field comparators: `examples/fe_draw.rs`, the viewer's `MSTART_FIELDS`).
//! `FE_DIFF_MAX` lines listed per path; `FE_DUMP=DIR` each path's lines written there.

/// A path's words as the GS reads them: a line per GIF tag (NLOOP, EOP, PRE/PRIM, FLG, the
/// registers), per PACKED element the bits its register takes (A+D: the register and its 64 bits;
/// RGBAQ the four bytes; ST/Q the floats; UV 14 bits each; XYZ2/XYZF2 x, y and z, the ADC bit), an
/// IMAGE's data as its length and a hash. Words the GS never reads (a tag's REGS past NREG, the
/// upper bits of a packed element) are not in it.
pub fn gif_lines(w: &[u32]) -> Vec<String> {
    let mut out = vec![];
    let mut i = 0;
    while i + 4 <= w.len() {
        let lo = w[i] as u64 | (w[i + 1] as u64) << 32;
        let regs = w[i + 2] as u64 | (w[i + 3] as u64) << 32;
        let nloop = (lo & 0x7FFF) as usize;
        let eop = lo >> 15 & 1;
        let pre = lo >> 46 & 1;
        let prim = lo >> 47 & 0x7FF;
        let flg = lo >> 58 & 3;
        let nreg = match (lo >> 60) as usize {
            0 => 16,
            n => n,
        };
        let regs_s = (0..nreg).map(|k| format!("{:x}", regs >> (4 * k) & 0xF)).collect::<String>();
        out.push(format!(
            "TAG n{nloop} e{eop} f{flg}{} r{regs_s}",
            if pre == 1 { format!(" prim {prim:x}") } else { String::new() }
        ));
        i += 4;
        match flg {
            0 => {
                for _ in 0..nloop {
                    for k in 0..nreg {
                        if i + 4 > w.len() {
                            return out;
                        }
                        let q = &w[i..i + 4];
                        let r = regs >> (4 * k) & 0xF;
                        out.push(match r {
                            0xE => format!("  AD {:02x} = {:08x}{:08x}", q[2] & 0xFF, q[1], q[0]),
                            0x1 => format!(
                                "  RGBAQ {:02x}{:02x}{:02x}{:02x}",
                                q[0] & 0xFF,
                                q[1] & 0xFF,
                                q[2] & 0xFF,
                                q[3] & 0xFF
                            ),
                            0x2 => format!("  ST {:08x} {:08x} {:08x}", q[0], q[1], q[2]),
                            0x3 => format!("  UV {:x} {:x}", q[0] & 0x3FFF, q[1] & 0x3FFF),
                            0x4 | 0x5 => format!(
                                "  XYZ{} {:x} {:x} {:x} adc{}",
                                if r == 4 { "F2" } else { "2" },
                                q[0] & 0xFFFF,
                                q[1] & 0xFFFF,
                                if r == 4 { q[2] >> 4 & 0xFFFFFF } else { q[2] },
                                q[3] >> 15 & 1
                            ),
                            0xF => "  NOP".to_string(),
                            _ => format!("  r{r:x} {:08x?}", q),
                        });
                        i += 4;
                    }
                }
            }
            1 => {
                let n = (nloop * nreg).div_ceil(2) * 4;
                out.push(format!("  REGLIST {:08x?}", &w[i..(i + n).min(w.len())]));
                i += n;
            }
            _ => {
                let n = (nloop * 4).min(w.len() - i);
                let mut h: u64 = 0xcbf29ce484222325;
                for &x in &w[i..i + n] {
                    h = (h ^ x as u64).wrapping_mul(0x100000001b3);
                }
                if n <= 4 {
                    out.push(format!("  IMAGE {n} words {:08x?}", &w[i..i + n]));
                } else {
                    out.push(format!("  IMAGE {n} words #{h:016x}"));
                }
                i += n;
            }
        }
    }
    out
}

/// Each path's stream as the GS reads it ([`gif_lines`]), the two sides compared line by line
/// (a longest common subsequence over a window: lines only one side has are listed).
pub fn stream_diff(port: Vec<(u8, Vec<u32>)>, mine: Vec<(u8, Vec<u32>)>) {
    let max: usize = std::env::var("FE_DIFF_MAX").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
    for p in 1..4u8 {
        let a: Vec<u32> = port.iter().filter(|e| e.0 == p).flat_map(|e| e.1.iter().copied()).collect();
        let b: Vec<u32> = mine.iter().filter(|e| e.0 == p).flat_map(|e| e.1.iter().copied()).collect();
        let (la, lb) = (gif_lines(&a), gif_lines(&b));
        if let Ok(d) = std::env::var("FE_DUMP") {
            std::fs::write(format!("{d}/port_p{p}.txt"), la.join("\n")).unwrap();
            std::fs::write(format!("{d}/rust_p{p}.txt"), lb.join("\n")).unwrap();
        }
        let d = diff(&la, &lb);
        let n = d.iter().filter(|x| x.0 != ' ').count();
        for (k, (c, l)) in d.iter().enumerate().filter(|x| x.1.0 != ' ').take(max) {
            println!("    P{p} {k} {c} {l}");
        }
        println!("    P{p}: port {} lines, rust {}, {n} on one side only", la.len(), lb.len());
    }
}

/// A line diff (dynamic programming over the two lists; they are a few thousand lines).
pub fn diff(a: &[String], b: &[String]) -> Vec<(char, String)> {
    let (n, m) = (a.len(), b.len());
    if n * m > 60_000_000 {
        return vec![('!', format!("too long to diff: {n} x {m}"))];
    }
    let mut t = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i * (m + 1) + j] = if a[i] == b[j] {
                t[(i + 1) * (m + 1) + j + 1] + 1
            } else {
                t[(i + 1) * (m + 1) + j].max(t[i * (m + 1) + j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push((' ', a[i].clone()));
            i += 1;
            j += 1;
        } else if t[(i + 1) * (m + 1) + j] >= t[i * (m + 1) + j + 1] {
            out.push(('-', a[i].clone()));
            i += 1;
        } else {
            out.push(('+', b[j].clone()));
            j += 1;
        }
    }
    out.extend(a[i..].iter().map(|l| ('-', l.clone())));
    out.extend(b[j..].iter().map(|l| ('+', l.clone())));
    out
}

/// FRAME_1's FBP in the field's first PATH2 packet (the restore zVid_Swap sends), if it sets it.
pub fn restore_fbp(field: &gs::record::Field) -> Option<u32> {
    let w = field.events.iter().find_map(|e| match e {
        gs::record::Event::Data { path: 2, words } => Some(words),
        _ => None,
    })?;
    w.chunks(4)
        .skip(1)
        .find(|q| q.len() == 4 && q[2] & 0xFF == 0x4C)
        .map(|q| q[0] & 0x1FF)
}

/// Two GSs after the same field: the bytes of GS memory that differ, and the displayed frame
/// (the buffer `zvid`'s next swap shows) compared -- the share of pixels within 8 levels on every
/// channel; and the picture port | this side | difference x4 (RGB, width, height).
pub fn compare(port: &gs::Gs, mine: &gs::Gs, zvid: &crate::zvid::ZVid) -> (usize, f64, (Vec<u8>, u32, u32)) {
    let diff = port.mem.bytes.iter().zip(mine.mem.bytes.iter()).filter(|(x, y)| x != y).count();
    let mut z = zvid.clone();
    z.swap(true, false);
    let Some(r) = gs::display::rect(&z.privr) else {
        return (diff, 0.0, (vec![], 0, 0));
    };
    let pimg = gs::display::read_rgb(&port.mem, &r);
    let mimg = gs::display::read_rgb(&mine.mem, &r);
    let (w, h) = (r.w as usize, r.h as usize);
    let mut img = vec![0u8; w * 9 * h];
    let mut close = 0;
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 3;
            let mut worst = 0;
            for c in 0..3 {
                let d = (pimg[i + c] as i32 - mimg[i + c] as i32).unsigned_abs();
                worst = worst.max(d);
                let row = y * w * 9;
                img[row + x * 3 + c] = pimg[i + c];
                img[row + (w + x) * 3 + c] = mimg[i + c];
                img[row + (2 * w + x) * 3 + c] = (d * 4).min(255) as u8;
            }
            if worst <= 8 {
                close += 1;
            }
        }
    }
    (diff, close as f64 / (w * h).max(1) as f64, (img, (w * 3) as u32, h as u32))
}

/// Where two paths' line lists first part: the first line that differs, and the first that
/// differs once the texture-address registers are set aside (TEX0_1/2, MIPTBP1/2, TEX2_1/2,
/// BITBLTBUF: where the texture manager put a texture, not what is drawn with it). Per path 1-3:
/// (port lines, this side's, first difference, first difference past the addresses), each with
/// the two lines there.
pub fn divergence(port: &[(u8, Vec<u32>)], mine: &[(u8, Vec<u32>)]) -> Vec<String> {
    const ADDR: [&str; 7] = ["  AD 06", "  AD 07", "  AD 34", "  AD 35", "  AD 16", "  AD 17", "  AD 50"];
    let first = |a: &[String], b: &[String]| (0..a.len().max(b.len())).find(|&k| a.get(k) != b.get(k));
    let mut out = vec![];
    for p in 1..4u8 {
        let a: Vec<u32> = port.iter().filter(|e| e.0 == p).flat_map(|e| e.1.iter().copied()).collect();
        let b: Vec<u32> = mine.iter().filter(|e| e.0 == p).flat_map(|e| e.1.iter().copied()).collect();
        let (la, lb) = (gif_lines(&a), gif_lines(&b));
        let keep = |l: &Vec<String>| {
            l.iter()
                .filter(|x| !ADDR.iter().any(|r| x.starts_with(r)))
                .cloned()
                .collect::<Vec<_>>()
        };
        let (na, nb) = (keep(&la), keep(&lb));
        let show = |a: &[String], b: &[String], k: Option<usize>| match k {
            None => "none".to_string(),
            Some(k) => format!(
                "{k} ({:?} | {:?})",
                a.get(k).map_or("-", |s| s.trim()),
                b.get(k).map_or("-", |s| s.trim())
            ),
        };
        out.push(format!(
            "P{p}: port {} lines, rust {}; first difference {}; past the texture addresses {}",
            la.len(),
            lb.len(),
            show(&la, &lb, first(&la, &lb)),
            show(&na, &nb, first(&na, &nb))
        ));
    }
    out
}
