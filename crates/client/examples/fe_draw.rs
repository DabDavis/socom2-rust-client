//! The front end drawn by this side against the port's recorded fields: `ui::fe` runs the menu on
//! the record's frame times and pads (from dlgMenu on), `client::front` draws each frame, and at
//! each recorded field the GS -- set to the recording's state before it -- takes this side's frame
//! (the previous frame's zVid_Swap, then this one's backplane, world and foreplane). Compared with
//! the recorded field replayed from the same state: GS memory byte for byte, the displayed frame
//! (the buffer the field drew, shown at F + 1) within 8 levels; port | rust | diff x4 PNGs.
//!   cargo run --release -p client --example fe_draw -- REC_DIR OUT_DIR
//! From the run's first screen (FE_FROM=dlgMenu.rdr: from that screen's load).
//! Env: FE_SHIFT (field = the record frame's + shift; default 0), FE_PARITY=record (the double
//! buffer's parity from the field, not modelled), FE_UIVARS=0 (dlgMenu's VERSION refused: a record
//! made before decomp 0dd7c36b), FE_VERBOSE (the refusals and
//! the streams' differences), FE_ONLY=F (that field alone), FE_DUMP=DIR (each path's lines).
//! Game-derived output: keep OUT_DIR outside every repository (~/.cache/socom-fe/rust).
use client::front::Front;
use client::pipeline::Pipeline;
use gs::Gs;
use gs::record::{Field, Priv, Recording, State, replay};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, out) = (&a[1], std::path::PathBuf::from(&a[2]));
    std::fs::create_dir_all(&out).unwrap();
    let shift: i64 = std::env::var("FE_SHIFT").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let verbose = std::env::var_os("FE_VERBOSE").is_some();
    let only: Option<u32> = std::env::var("FE_ONLY").ok().and_then(|s| s.parse().ok());
    let rec = Recording::new(dir);
    let fields: std::collections::BTreeSet<u32> = rec.fields().into_iter().collect();
    let log = std::fs::read(format!("{dir}/run.log")).unwrap_or_default();
    let frames = ui::fe::record::parse(&String::from_utf8_lossy(&log));
    let mut disc = oracle::disc().expect("the disc");
    let ovl = overlay::overlays(&mut disc).expect("the overlays");
    let mut pipe = Pipeline::new(&ovl).unwrap();
    let mut front = Front::new(gamez::files::Files::new(disc), &mut pipe, &ovl).expect("the front end's state");
    // FE_UIVARS=0: no UI variable shown (a record made before the port's CUIVariable fix)
    front.draw_uivars = std::env::var("FE_UIVARS").map_or(true, |v| v != "0");
    let mut fe = ui::fe::Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end");
    let mut seen = 0;
    let mut totals = (0usize, 0usize, 0usize);
    let start = std::env::var("FE_FROM").ok();
    let mut n = 0usize;
    from_record(&mut fe, &frames, start.as_deref(), |fe, f| {
        n += 1;
        while seen < fe.screens.len() {
            let name = fe.screens[seen].1.clone();
            if let Err(e) = front.screen(&name, &fe.s.design, &mut pipe) {
                println!("screen {}: {e}", String::from_utf8_lossy(&name));
            }
            seen += 1;
        }
        let menu = fe.drawn_menu(&front.tables);
        front.sync_models(&menu, &fe.model_nodes);
        // from boot, the run's first frame is CMenuState::Init's (CGame::Tick runs the queued
        // switch's Init, not the state's Tick): its scripts tick, nothing is drawn, no swap
        if n == 1 && start.is_none() {
            return fe.z.refused.is_none();
        }
        let at = (f.field as i64 + shift) as u32;
        let screen = String::from_utf8_lossy(fe.screens.last().map_or(&b"?"[..], |s| &s.1)).trim_end_matches(".rdr").to_string();
        if !fields.contains(&at) || only.is_some_and(|o| o != at) {
            // the whole frame (the relocator's, the scratchpad's, zVid's and VU1's state carried),
            // the GS not rasterising
            pipe.gs.rasterize = false;
            front.frame(&menu, &fe.s.design, &client::front::Live::of(fe), true, &mut pipe);
            return fe.z.refused.is_none();
        }
        draw_field(&rec, at, &mut pipe, &mut front, &menu, fe, &screen, &out, verbose, &mut totals)
    });
    if let Some(r) = &fe.z.refused {
        println!("the scripts' run stopped: {r}");
    }
    println!("fields: {} drawn, {} with GS memory equal, {} with the display within 8 everywhere", totals.0, totals.1, totals.2);
}

#[allow(clippy::too_many_arguments)]
fn draw_field(
    rec: &Recording,
    at: u32,
    pipe: &mut Pipeline,
    front: &mut Front,
    menu: &ui::menu::Menu,
    fe: &ui::fe::Frontend,
    screen: &str,
    out: &std::path::Path,
    verbose: bool,
    totals: &mut (usize, usize, usize),
) -> bool {
    // the GS as the port's left it before the field: the window's state, the recorded fields
    // before this one replayed
    let mut from = at - 1;
    let st = loop {
        if let Ok(st) = State::read(&rec.state_path(from)) {
            break st;
        }
        if from + 3 < at {
            println!("field {at}: no state to start from");
            return true;
        }
        from -= 1;
    };
    let mut port = Gs::new();
    st.apply(&mut port);
    pipe.settle();
    // a fresh GS at the state (what the last field left in its caches is not the port's)
    pipe.gs = Gs::new();
    st.apply(&mut pipe.gs);
    let mut pr = Priv::default();
    for g in from + 1..at {
        let f = Field::read(&rec.field_path(g)).unwrap();
        replay(&mut port, &f, &mut pr);
        replay(&mut pipe.gs, &f, &mut pr);
    }
    let field = Field::read(&rec.field_path(at)).unwrap();
    port.rasterize = true;
    pipe.gs.rasterize = true;
    port.feed_log = Some(vec![]);
    pipe.gs.feed_log = Some(vec![]);
    replay(&mut port, &field, &mut pr);
    // the double buffer's parity: modelled from boot (CMenuState::Init's frame draws and swaps
    // nothing; every menu frame flips; the films write DISPFB themselves, not zVid's buffers;
    // OnPop's m_skip_swap is not reached by the records). The field's restore (FRAME_1's FBP in
    // its first PATH2 packet) is checked against it; FE_PARITY=record takes it from there instead
    // (a run started at FE_FROM, mid-way)
    let from_record = std::env::var("FE_PARITY").is_ok_and(|v| v == "record");
    if let Some(fbp) = restore_fbp(&field) {
        if pipe.zvid.display_buf != fbp {
            println!("field {at}: parity: this side displays {} before the swap, the port {fbp}", pipe.zvid.display_buf);
            if from_record {
                std::mem::swap(&mut pipe.zvid.render_buf, &mut pipe.zvid.display_buf);
            }
        }
    }
    // this side's: the last frame's swap, then the frame
    let ws = front.frame(menu, &fe.s.design, &client::front::Live::of(fe), true, pipe);
    pipe.settle();
    if verbose {
        stream_diff(port.feed_log.take().unwrap(), pipe.gs.feed_log.take().unwrap());
    }
    pipe.gs.feed_log = None;
    let a = &port.mem.bytes;
    let b = &pipe.gs.mem.bytes;
    let diff = a.iter().zip(b.iter()).filter(|(x, y)| x != y).count();
    totals.0 += 1;
    if diff == 0 {
        totals.1 += 1;
    }
    // the displayed frame: the buffer this field drew (the next swap shows it)
    let mut z = pipe.zvid.clone();
    z.swap(true, false);
    let r = gs::display::rect(&z.privr).unwrap();
    let pimg = gs::display::read_rgb(&port.mem, &r);
    let mimg = gs::display::read_rgb(&pipe.gs.mem, &r);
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
    if close == w * h {
        totals.2 += 1;
    }
    let name = out.join(format!("field_{at:06}_{screen}.png"));
    let file = std::fs::File::create(&name).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(file), (w * 3) as u32, h as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&img).unwrap();
    println!(
        "field {at} ({screen}): GS memory {diff} bytes differ; display {:.3}% within 8; world {} XGKICKs{}; refused {} -> {}",
        100.0 * close as f64 / (w * h) as f64,
        ws.xgkicks,
        ws.refused.as_ref().map_or(String::new(), |r| format!(" (stopped: {r})")),
        front.draw.faults.refused.len(),
        name.display()
    );
    if verbose {
        for r in &front.draw.faults.refused {
            println!("    {r}");
        }
    }
    fe.z.refused.is_none()
}

/// A path's words as the GS reads them: a line per GIF tag (NLOOP, EOP, PRE/PRIM, FLG, the
/// registers), per PACKED element the bits its register takes (A+D: the register and its 64 bits;
/// RGBAQ the four bytes; ST/Q the floats; UV 14 bits each; XYZ2/XYZF2 x, y and z, the ADC bit), an
/// IMAGE's data as its length and a hash. Words the GS never reads (a tag's REGS past NREG, the
/// upper bits of a packed element) are not in it.
fn gif_lines(w: &[u32]) -> Vec<String> {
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
        let nreg = match (lo >> 60) as usize { 0 => 16, n => n };
        let regs_s = (0..nreg).map(|k| format!("{:x}", regs >> (4 * k) & 0xF)).collect::<String>();
        out.push(format!("TAG n{nloop} e{eop} f{flg}{} r{regs_s}", if pre == 1 { format!(" prim {prim:x}") } else { String::new() }));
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
                            0x1 => format!("  RGBAQ {:02x}{:02x}{:02x}{:02x}", q[0] & 0xFF, q[1] & 0xFF, q[2] & 0xFF, q[3] & 0xFF),
                            0x2 => format!("  ST {:08x} {:08x} {:08x}", q[0], q[1], q[2]),
                            0x3 => format!("  UV {:x} {:x}", q[0] & 0x3FFF, q[1] & 0x3FFF),
                            0x4 | 0x5 => format!("  XYZ{} {:x} {:x} {:x} adc{}", if r == 4 { "F2" } else { "2" }, q[0] & 0xFFFF, q[1] & 0xFFFF, if r == 4 { q[2] >> 4 & 0xFFFFFF } else { q[2] }, q[3] >> 15 & 1),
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
fn stream_diff(port: Vec<(u8, Vec<u32>)>, mine: Vec<(u8, Vec<u32>)>) {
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
fn diff(a: &[String], b: &[String]) -> Vec<(char, String)> {
    let (n, m) = (a.len(), b.len());
    if n * m > 60_000_000 {
        return vec![('!', format!("too long to diff: {n} x {m}"))];
    }
    let mut t = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i * (m + 1) + j] = if a[i] == b[j] { t[(i + 1) * (m + 1) + j + 1] + 1 } else { t[(i + 1) * (m + 1) + j].max(t[i * (m + 1) + j + 1]) };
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

/// The front end run on the record's frames from a screen's load (`None`: the run's first screen,
/// CMenuState::Init's load, its scripts ticked in the same frame), as `ui`'s fe_replay runs it: the
/// valves the record held before it, the card's unwritten slot and the start-up valves the front
/// end does not make (NETCNF_REQUIRED, NumMultiMissions; lodLevel and mc_changed_slot each frame)
/// taken from the record. `each` after every frame; false stops.
fn from_record(fe: &mut ui::fe::Frontend, frames: &[ui::fe::record::Frame], screen: Option<&str>, mut each: impl FnMut(&mut ui::fe::Frontend, &ui::fe::record::Frame) -> bool) {
    let k = match screen {
        Some(s) => frames.iter().position(|f| f.screens.iter().any(|x| x == s)),
        None => frames.iter().position(|f| !f.screens.is_empty()),
    };
    let Some(k) = k else { return };
    let screen = frames[k].screens[0].clone();
    for f in &frames[..k] {
        for (n, v) in &f.valves {
            let i = fe.z.valve_create(n.as_bytes(), 2);
            fe.z.valves[i].value = *v;
        }
    }
    fe.s.card.changed_slot = frames
        .iter()
        .flat_map(|f| &f.valves)
        .find(|(n, v)| n == "mc_changed_slot" && *v != 0)
        .map(|(_, v)| *v as i32);
    let boot = frames[..k].iter().all(|f| f.screens.is_empty());
    if boot {
        for (n, v) in &frames[k].valves {
            if matches!(n.as_str(), "NETCNF_REQUIRED" | "NumMultiMissions") {
                let i = fe.z.valve_create(n.as_bytes(), 1);
                fe.z.valves[i].value = *v;
            }
        }
    }
    fe.frame = k;
    for (i, f) in frames.iter().enumerate().skip(k) {
        if i == k {
            fe.load(screen.as_bytes());
            fe.render();
            if boot {
                fe.tick(f.dt, &f.pad);
            }
        } else {
            fe.tick(f.dt, &f.pad);
        }
        for name in ["mc_changed_slot", "lodLevel"] {
            if let Some((_, v)) = f.valves.iter().find(|(n, _)| n == name) {
                let x = fe.z.valve_create(name.as_bytes(), 1);
                fe.z.valves[x].value = *v;
            }
        }
        if !each(fe, f) {
            break;
        }
    }
}

/// FRAME_1's FBP in the field's first PATH2 packet (the restore zVid_Swap sends), if it sets it.
fn restore_fbp(field: &Field) -> Option<u32> {
    let w = field.events.iter().find_map(|e| match e {
        gs::record::Event::Data { path: 2, words } => Some(words),
        _ => None,
    })?;
    w.chunks(4).skip(1).find(|q| q.len() == 4 && q[2] & 0xFF == 0x4C).map(|q| q[0] & 0x1FF)
}
