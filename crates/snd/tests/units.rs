//! What needs no disc: the trace's grammar and the note table.

use snd::trace::{parse, Rec};

#[test]
fn trace_lines_back_to_words() {
    let t = "[snd989] 5 started\n\
[snd] 5 C 0 StartSoundSystem(p0x87454f8, 0) -> 0\n\
[snd] 5 L 3 BankLoadByLoc(2010461, 0) -> bank 0x5b000100\n\
[snd] 5 B 0/1 8 ResolveBankXREFS() -> 0\n\
[snd] 5 R 2\n\
[snd] 6 V\n\
[snd] 6 B 0/3 44 PlayVAGStreamByLoc_CB(1176842, 0, 757|0, -1|0, 1, 0, 0x7f, 0x4) -> -2130706424\n\
[snd] 6 B 1/3 25 SoundIsStillPlaying_CB(h0) -> 0\n";
    let r = parse(t).unwrap();
    assert_eq!(r.len(), 8);
    assert_eq!(r[0], Rec::Cmd { field: 5, no: 0, words: vec![0x87454f8, 0], result: 0 });
    assert_eq!(r[1], Rec::LoadLoc { field: 5, lsn: 2010461, offset: 0, bank: 0x5b000100 });
    assert_eq!(r[2], r[3]);
    assert_eq!(r[3], r[4]);
    assert_eq!(r[5], Rec::Mix { field: 6 });
    assert_eq!(
        r[6],
        Rec::Cmd { field: 6, no: 44, words: vec![1176842, 0, 757 << 16, 0xFFFF_0000, 1, 0, 0x7f, 4], result: -2130706424 }
    );
    assert_eq!(r[7], Rec::Cmd { field: 6, no: 25, words: vec![0], result: 0 });
    // a trace with no V lines gets one at each new field
    let r = parse("[snd] 5 B 0/1 8 ResolveBankXREFS() -> 0\n[snd] 7 B 0/1 8 ResolveBankXREFS() -> 0\n").unwrap();
    assert!(matches!(r[0], Rec::Mix { field: 5 }) && matches!(r[2], Rec::Mix { field: 7 }));
}

#[test]
fn note_to_pitch_is_sce_sd_note2pitch() {
    // the centre note is 0x1000 (48 kHz); an octave up doubles, down halves
    assert_eq!(snd::server::note2pitch(60, 0, 60, 0), 0x1000);
    assert_eq!(snd::server::note2pitch(60, 0, 72, 0), 0x2000);
    assert_eq!(snd::server::note2pitch(60, 0, 48, 0), 0x0800);
}
