//! Hand-assembled programs and VIF streams: no recording needed. The encodings are the VU's own
//! (upper NOP 0x2FF, lower NOP 0x8000033C, the E bit 30 of the upper word).

use vu::core::Model;
use vu::{GifPacket, RunResult, Vif1, VifHost, Vu1, VuError};

const UNOP: u32 = 0x0000_02FF;
const LNOP: u32 = 0x8000_033C;
const E: u32 = 1 << 30;

fn add(fd: u32, fs: u32, ft: u32) -> u32 {
    (0xF << 21) | (ft << 16) | (fs << 11) | (fd << 6) | 0x28
}
fn xgkick(is: u32) -> u32 {
    0x8000_06FC | (is << 11)
}

fn program(pairs: &[(u32, u32)]) -> Vu1 {
    let mut vu = Vu1::new();
    let words: Vec<u32> = pairs.iter().flat_map(|&(l, u)| [l, u]).collect();
    vu.load_micro(0, &words);
    vu
}

#[test]
fn xgkick_walks_the_packet() {
    let mut vu = program(&[(xgkick(1), UNOP | E), (LNOP, UNOP)]);
    vu.state.vi[1] = 10;
    // a PACKED tag, NLOOP 2, EOP, NREG 1 -- then two data quadwords; a stray tag after it
    vu.mem[40..44].copy_from_slice(&[2 | 1 << 15, 1 << 28, 0xE, 0]);
    vu.mem[44..48].copy_from_slice(&[1, 2, 3, 4]);
    vu.mem[48..52].copy_from_slice(&[5, 6, 7, 8]);
    vu.mem[52..56].copy_from_slice(&[0x7FFF, 0, 0, 0]);
    let r = vu.run(0).unwrap();
    assert_eq!(r.end_pc, 1, "the pc of the E bit's delay slot");
    assert_eq!(vu.state.tpc, 1);
    assert_eq!(
        r.kicks,
        vec![GifPacket {
            qw: 10,
            data: vec![[2 | 1 << 15, 1 << 28, 0xE, 0], [1, 2, 3, 4], [5, 6, 7, 8]]
        }]
    );
    // REGLIST rounds up, IMAGE counts quadwords, a non-EOP tag goes on to the next
    vu.mem[0..4].copy_from_slice(&[3, (1 << 26) | (1 << 28), 0, 0]); // REGLIST 3 x 1: 2 quadwords
    vu.mem[12..16].copy_from_slice(&[4 | 1 << 15, 2 << 26, 0, 0]); // IMAGE 4
    assert_eq!(vu::kick_length(&vu.mem, 0), 3 + 5);
}

#[test]
fn rounds_toward_zero() {
    let mut vu = program(&[(LNOP, add(3, 1, 2) | E), (LNOP, UNOP)]);
    vu.state.vf[1] = [1f32.to_bits(), (-1f32).to_bits(), 2f32.to_bits(), 0];
    let tiny = (1.5f32 * 2f32.powi(-24)).to_bits();
    let neg_tiny = (-(2f32.powi(-60))).to_bits();
    vu.state.vf[2] = [tiny, tiny, neg_tiny, 0x0000_0001]; // w: a denormal, read as zero
    vu.run(0).unwrap();
    // -1 + 1.5 * 2^-24: between -(1 - 2^-24) and -(1 - 2^-23), toward zero the latter
    assert_eq!(vu.state.vf[3], [1f32.to_bits(), 0xBF7F_FFFE, 0x3FFF_FFFF, 0]);
    // MAC: w zero (bit 0); y negative (bit 6)
    assert_eq!(vu.state.mac, 0b0100_0001);
}

#[test]
fn a_dependent_read_stalls() {
    let mut dep = program(&[(LNOP, add(3, 1, 2)), (LNOP, add(4, 3, 3) | E), (LNOP, UNOP)]);
    let mut ind = program(&[(LNOP, add(3, 1, 2)), (LNOP, add(4, 1, 1) | E), (LNOP, UNOP)]);
    let (a, b) = (dep.run(0).unwrap(), ind.run(0).unwrap());
    assert_eq!((b.cycle, b.t), (3, 3));
    assert_eq!((a.cycle, a.t), (6, 6), "three cycles waiting for VF3");
    let mut slow = program(&[(LNOP, add(3, 1, 2)), (LNOP, add(4, 3, 3) | E), (LNOP, UNOP)]);
    slow.model = Model {
        vf_latency: 5,
        ..Model::default()
    };
    assert_eq!(slow.run(0).unwrap().cycle, 7);
}

/// Micro memory written directly, without `code_changed`: the interpreter keeps decoded pairs and
/// planned blocks across launches, and must notice the words changed under them (the next run
/// checks them) -- the same results as a fresh interpreter's, in both directions.
#[test]
fn micro_written_directly_is_noticed() {
    let first = [(LNOP, add(3, 1, 2)), (LNOP, add(4, 3, 3) | E), (LNOP, UNOP)];
    let second = [(LNOP, add(3, 1, 1)), (LNOP, add(4, 1, 1) | E), (LNOP, UNOP)];
    let mut vu = program(&first);
    vu.state.vf[1] = [1f32.to_bits(); 4];
    vu.state.vf[2] = [2f32.to_bits(); 4];
    let start = vu.state;
    for (k, prog) in [&second, &first, &second].into_iter().enumerate() {
        vu.run(0).unwrap();
        // the words rewritten in place, no code_changed
        for (i, &(l, u)) in prog.iter().enumerate() {
            vu.micro[i * 2] = l;
            vu.micro[i * 2 + 1] = u;
        }
        vu.state = start;
        let got = vu.run(0).unwrap();
        let mut fresh = program(prog);
        fresh.state = start;
        let want = fresh.run(0).unwrap();
        assert_eq!((got.cycle, got.t, got.end_pc), (want.cycle, want.t, want.end_pc), "rewrite {k}");
        assert_eq!(vu.state, fresh.state, "rewrite {k}");
        vu.state = start;
    }
}

#[test]
fn bad_ops_are_refused() {
    let mut vu = program(&[(0xFFFF_FFFF, UNOP | E), (LNOP, UNOP)]);
    assert!(matches!(vu.run(0), Err(VuError::BadOp { pc: 0, .. })));
}

#[derive(Default)]
struct Seen {
    tops: Vec<u32>,
    direct: Vec<u32>,
}
impl VifHost for Seen {
    fn before_launch(&mut self, vu: &mut Vu1, _pc: u32) {
        self.tops.push(vu.state.top);
    }
    fn after_launch(&mut self, _vu: &mut Vu1, r: Result<RunResult, VuError>) {
        assert_eq!(r.unwrap().end_pc, 1);
    }
    fn direct(&mut self, w: &[u32]) {
        self.direct.extend_from_slice(w);
    }
}

#[test]
fn vif_mpg_unpack_mscal() {
    let (mut vu, mut vif, mut host) = (Vu1::new(), Vif1::new(), Seen::default());
    let stream = [
        0x4A01_0000, // MPG 1 pair at 0
        LNOP,
        UNOP | E,
        0x0100_0101, // STCYCL 1 1
        0x6802_0005, // UNPACK V3-32, 2 vectors at 5
        1,
        2,
        3,
        4,
        5,
        6,
        0x6502_4008, // UNPACK V2-16 unsigned (bit 14), 2 vectors at 8
        0x0002_FFFF,
        0x0004_0003,
        0x6501_0009, // the same signed, 1 vector at 9
        0xFFFF_FFFE,
        0x0300_0010, // BASE 0x10
        0x0200_0020, // OFFSET 0x20
        0x1400_0000, // MSCAL 0
        0x1500_0000, // MSCALF 0
        0x5000_0001, // DIRECT 1 quadword
        9,
        10,
        11,
        12,
    ];
    // fed in pieces: a code's data may arrive across feeds
    for chunk in stream.chunks(3) {
        vif.feed(chunk, &mut vu, &mut host);
    }
    assert_eq!(&vu.micro[0..2], &[LNOP, UNOP | E]);
    // V3: the w is the stream's next element (for the last vector, whatever the buffer held after)
    assert_eq!(&vu.mem[20..24], &[1, 2, 3, 4]);
    assert_eq!(&vu.mem[24..27], &[4, 5, 6]);
    assert_eq!(&vu.mem[32..36], &[0xFFFF, 2, 0xFFFF, 2]);
    assert_eq!(&vu.mem[36..40], &[0xFFFF_FFFE, 0xFFFF_FFFF, 0xFFFF_FFFE, 0xFFFF_FFFF]);
    assert_eq!(host.tops, vec![0x10, 0x30], "the double buffer flips at each run");
    assert_eq!(host.direct, vec![9, 10, 11, 12]);
}

#[test]
fn vif_write_cycle_and_masks() {
    let (mut vu, mut vif) = (Vu1::new(), Vif1::new());
    let stream = [
        0x3000_0000, // STROW
        100,
        200,
        300,
        400,
        0x2000_0000, // STMASK: row 0 field x from ROW, field w kept
        0b1100_0001,
        0x0500_0001, // STMOD 1: data plus ROW
        0x0100_0201, // STCYCL WL 2, CL 1: filling (every second vector from ROW)
        0x7C02_0000, // UNPACK V4-32 masked, 2 vectors at 0: one with data
        1,
        2,
        3,
        4,
    ];
    vu.mem[3] = 77;
    vu.mem[7] = 88;
    vif.feed(&stream, &mut vu, &mut vu::NoHost);
    // vector 0: x from ROW (mask 1), y and z data + ROW, w kept
    assert_eq!(&vu.mem[0..4], &[100, 202, 303, 77]);
    // vector 1 (no data, filling): row 1 of the mask is 0 -> ROW
    assert_eq!(&vu.mem[4..8], &[100, 200, 300, 400]);
}
