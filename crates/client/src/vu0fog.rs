//! VU0's micro program at 0 -- the altitude fog of one point (`vcallms 0x0`: vf20 the point, vf17
//! and vf18 the camera's `m_vuFogAlt`, the answer vf14's x word) -- on the `vu` crate's
//! interpreter, the game's own microcode: zMath_Init's `vu0_CodeSegment` (r0001 FTSCore 0x3D7540,
//! a DMA tag then VIF MPGs) loaded into micro memory as VIF0 would. The particles' draw
//! (`BufferElement::Draw`) runs it per sprite ([`pkt::frame::FogProgram`]).

use overlay::Overlays;

/// `vu0_CodeSegment`.
pub const VU0_CODE: u32 = 0x3D7540;

pub struct Vu0Fog {
    vu: vu::Vu1,
}

impl Vu0Fog {
    /// The chain's MPGs loaded; `None` if the image lacks them.
    pub fn new(ovl: &Overlays) -> Option<Vu0Fog> {
        let o = &ovl.ftscore;
        let w = |a: u32| -> Option<u32> { Some(u32::from_le_bytes(o.at(a, 4)?.try_into().ok()?)) };
        let tag = w(VU0_CODE)?;
        let end = VU0_CODE + 16 + (tag & 0xFFFF) * 16;
        let mut vu = vu::Vu1::new();
        let (mut p, mut loaded) = (VU0_CODE + 8, 0);
        while p < end {
            let c = w(p)?;
            match (c >> 24) & 0x7F {
                0 => p += 4,
                0x4A => {
                    let num = match (c >> 16) & 0xFF {
                        0 => 256,
                        n => n,
                    };
                    let b = o.at(p + 4, num as usize * 8)?;
                    let words: Vec<u32> = b.chunks(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).collect();
                    vu.load_micro((c & 0xFFFF) * 8, &words);
                    loaded += num;
                    p += 4 + num * 8;
                }
                _ => break,
            }
        }
        // (lane vu1native) micro memory is written only above (load_micro); the fog routine runs as native Rust
        // (vu::native::vu0's entry 0, held to the interpreter; VU_NATIVE_CHECK=1 runs both)
        vu.set_micro_trusted(true);
        vu.set_native(true);
        (loaded > 0).then_some(Vu0Fog { vu })
    }
}

impl pkt::frame::FogProgram for Vu0Fog {
    fn fog(&mut self, vf20: [u32; 4], vf17: [u32; 4], vf18: [u32; 4]) -> u32 {
        let st = &mut self.vu.state;
        st.vf[20] = vf20;
        st.vf[17] = vf17;
        st.vf[18] = vf18;
        if let Err(e) = self.vu.run(0) {
            eprintln!("[vu0] the fog program: {e:?}");
        }
        self.vu.state.vf[14][0]
    }
}
