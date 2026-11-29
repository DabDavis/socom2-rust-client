//! (lane vujit2) `Gs::image`'s row runs (`LocalMem::put_row`) against its pixel loop (`gs::gs::SLOW_IMAGE`):
//! random host->local transfers -- every format, any destination (the 2048 wrap too), any width and height,
//! the IMAGE data in random pieces, transfers begun mid-way, watched blocks, repeated transfers (the skip) --
//! the memory, every block's generations and counters and the transfer's state compared after each piece.

use gs::gs::{Gs, SLOW_IMAGE};
use std::sync::atomic::Ordering;

#[test]
fn image_by_rows_is_image_by_pixels() {
    let mut s = 0x2545_F491_4F6C_DD1Du64;
    let mut r = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let psms = [0x00u64, 0x01, 0x02, 0x0A, 0x13, 0x14, 0x1B, 0x24, 0x2C, 0x30, 0x31, 0x32, 0x3A];
    let (mut a, mut b) = (Gs::new(), Gs::new());
    let mut pieces = 0;
    for case in 0..3000 {
        let psm = psms[(r() % psms.len() as u64) as usize];
        let dbp = r() % 0x4000;
        let dbw = 1 + r() % 32;
        let (dx, dy) = if case % 4 == 0 {
            (2040 + r() % 8, 2040 + r() % 8)
        } else {
            (r() % 2048, r() % 2048)
        };
        let (w, h) = if case % 3 == 0 {
            (1 + r() % 300, 1 + r() % 40)
        } else {
            (8 << (r() % 4), 8 << (r() % 3))
        };
        let bitbltbuf = dbp << 32 | dbw << 48 | psm << 56;
        let words: Vec<u32> = (0..((w * h * 32).div_ceil(32) as usize + 8) & !3).map(|_| r() as u32).collect();
        let reps = if case % 5 == 0 { 2 } else { 1 };
        let watch: Vec<u32> = (0..4).map(|_| (r() % 16384) as u32).collect();
        let drawing = case % 7 == 0;
        let start = if case % 6 == 0 {
            Some(((r() % w) as i32, (r() % h) as i32))
        } else {
            None
        };
        for _ in 0..reps {
            for g in [&mut a, &mut b] {
                g.regs.bitbltbuf = bitbltbuf;
                g.regs.trxpos = dx << 32 | dy << 48;
                g.regs.trxreg = w | h << 32;
                g.trx.active = true;
                (g.trx.x, g.trx.y) = start.unwrap_or((0, 0));
                (g.trx.bits, g.trx.nbits) = (0, 0);
                for &k in &watch {
                    g.mem.watch(k);
                    if case % 2 == 0 {
                        g.mem.watch_fb(k);
                    }
                }
                g.mem.drawing = drawing;
            }
            let mut at = 0;
            while at < words.len() {
                let n = if case % 2 == 0 {
                    words.len() - at
                } else {
                    ((1 + r() % 64) as usize * 4).min(words.len() - at)
                };
                let piece = &words[at..at + n];
                a.image(piece);
                SLOW_IMAGE.store(true, Ordering::Relaxed);
                b.image(piece);
                SLOW_IMAGE.store(false, Ordering::Relaxed);
                at += n;
                pieces += 1;
                assert!(a.trx == b.trx, "case {case}: the transfer's state {:?} / {:?}", a.trx, b.trx);
                assert!(a.mem.bytes == b.mem.bytes, "case {case} (psm {psm:x} {w}x{h} at {dx},{dy}): memory");
                assert!(
                    a.mem.blkgen == b.mem.blkgen && a.mem.trx_gen == b.mem.trx_gen,
                    "case {case}: generations"
                );
                assert!(
                    (a.mem.trx_epoch, a.mem.fb_epoch, a.mem.watch_epoch) == (b.mem.trx_epoch, b.mem.fb_epoch, b.mem.watch_epoch),
                    "case {case}: counters"
                );
                assert!(a.mem.drawn == b.mem.drawn, "case {case}: drawn");
                assert!(a.xfers_skipped == b.xfers_skipped, "case {case}: skips");
            }
        }
    }
    assert!(a.xfers_skipped > 0, "no transfer skipped: the repeat is not exercised");
    eprintln!("{pieces} pieces equal; {} transfers skipped", a.xfers_skipped);
}

/// `LocalMem::wr_row` (the GPU back end's write-backs) against `wr` pixel by pixel: random rows of every format it
/// takes (the others refused, nothing written), drawing or not, watched blocks -- memory, generations, counters.
#[test]
fn wr_row_is_wr_by_pixels() {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut r = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let psms = [0x00u32, 0x01, 0x02, 0x0A, 0x30, 0x31, 0x32, 0x3A, 0x13];
    let (mut a, mut b) = (gs::mem::LocalMem::new(), gs::mem::LocalMem::new());
    let mut taken = 0;
    for case in 0..5000 {
        let psm = psms[(r() % psms.len() as u64) as usize];
        let (bp, bw) = ((r() % 0x4000) as u32, (1 + r() % 16) as u32);
        let x = (r() % 2000) as i32;
        let y = (r() % 2048) as i32;
        let n = (1 + r() % 48).min(2048 - x as u64) as usize;
        let vals: Vec<u32> = (0..n).map(|_| r() as u32).collect();
        let drawing = case % 3 != 0;
        let k = (r() % 16384) as u32;
        for m in [&mut a, &mut b] {
            m.drawing = drawing;
            if case % 4 == 0 {
                m.watch(k);
                m.watch_fb(k);
            }
        }
        if a.wr_row(psm, bp, bw, x, y, &vals) {
            taken += 1;
            for (i, &v) in vals.iter().enumerate() {
                b.wr(psm, bp, bw, x + i as i32, y, v);
            }
        }
        assert!(a.bytes == b.bytes, "case {case}: memory (psm {psm:x})");
        assert!(
            a.blkgen == b.blkgen && a.trx_gen == b.trx_gen && a.drawn == b.drawn,
            "case {case}: generations"
        );
        assert!(
            (a.trx_epoch, a.fb_epoch, a.watch_epoch) == (b.trx_epoch, b.fb_epoch, b.watch_epoch),
            "case {case}: counters"
        );
    }
    assert!(taken > 2500, "wr_row took {taken}");
}
