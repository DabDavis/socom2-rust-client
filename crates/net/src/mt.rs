//! (lane n13) RT's random numbers (rt_mt.c: Cokus's MT19937, SOCOM 1's gMT), from which the session id, each
//! connection's first reliable sequence, the RC keys and the RSA key pairs' prime search draw. The port's trace
//! (`PLAT_NET_TRACE>=3`: `[net] F call seedMTUsingArray(64) W0 .. W63`, rt_mt_platform.c's seed array) gives the
//! generator's whole state; [`Mt::draw`] then answers every `randomMT` in order (`[net] F call randomMT -> X (draw D)`).

const N: usize = 624;
const M: usize = 397;
const K: u32 = 0x9908_B0DF;

/// `MTState`: `state[N + 1]` and the last word's index (N + 1 before any seed).
#[derive(Clone, Debug)]
pub struct Mt {
    state: Vec<u32>,
    index: usize,
}

impl Mt {
    /// `seedMTUsingArray(pArray, nLength)`: the state from the array, at most N - 1 words of it.
    pub fn from_array(a: &[u32]) -> Self {
        let mut state = vec![0u32; N + 1];
        let mut x: u32 = 0xFFFF_FFFF;
        let mut n = a.len().min(N - 1);
        let mut it = a.iter();
        state[0] = x;
        for s in state.iter_mut().skip(1).take(N) {
            if n != 0 {
                x ^= *it.next().unwrap();
                n -= 1;
            }
            x = x.wrapping_mul(69069);
            *s = x;
        }
        Mt { state, index: N - 1 }
    }

    /// `reloadMT` (a seeded generator only: an unseeded one seeds itself with 0x3579ABCD through the platform).
    fn reload(&mut self) {
        let mix = |s0: u32, s1: u32| ((s0 & 0x8000_0000) | (s1 & 0x7FFF_FFFF)) >> 1 ^ if s1 & 1 != 0 { K } else { 0 };
        let st = &mut self.state;
        for i in 0..N - M {
            st[i] = st[i + M] ^ mix(st[i], st[i + 1]);
        }
        for i in N - M..N - 1 {
            st[i] = st[i + M - N] ^ mix(st[i], st[i + 1]);
        }
        st[N - 1] = st[M - 1] ^ mix(st[N - 1], st[0]);
        self.index = 0;
    }

    /// `randomMT`.
    pub fn draw(&mut self) -> u32 {
        self.index += 1;
        if self.index >= N {
            self.reload();
        }
        let mut y = self.state[self.index];
        y ^= y >> 11;
        y ^= (y << 7) & 0x9D2C_5680;
        y ^= (y << 15) & 0xEFC6_0000;
        y ^ (y >> 18)
    }
}
