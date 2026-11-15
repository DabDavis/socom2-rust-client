//! The VU's float arithmetic as the port's interpreter computes it (`vu_core.inc`): single
//! precision under an MXCSR of round toward zero, flush to zero and denormals are zero, with an
//! exponent-255 operand read as +-FLT_MAX. Rust has no rounding-mode control, so each operation is
//! done here in f64 and rounded toward zero by hand:
//!
//! * a product of two singles is exact in f64 (24 + 24 bits);
//! * a sum is not, but TwoSum gives its exact error;
//! * a quotient or square root is correctly rounded in f64, and when that lands exactly on a single
//!   the true value's side of it is settled exactly (q * b against a, s * s against x: both exact).
//!
//! When the f64 result is not itself a single, every single lies on the same side of it as of the
//! true value (rounding is monotonic and singles are f64s), so truncating it is the true value
//! truncated; when it is a single, the true value is that single or just below it in magnitude.
//! Underflow: a result below 2^-126 in magnitude becomes a zero of its sign (FTZ; with round toward
//! zero, tininess before and after rounding agree). Overflow: FLT_MAX (round toward zero never
//! reaches infinity). No operation here can make a NaN: operands are finite, 0/x and x/0 are
//! answered before dividing, and square roots take the magnitude.

/// FLT_MAX's bits.
pub const FMAX: u32 = 0x7F7F_FFFF;
const SIGN: u32 = 0x8000_0000;

/// `F()`: an exponent-255 operand as +-FLT_MAX, otherwise the bits as they are.
#[inline]
pub fn clamp(u: u32) -> u32 {
    if (u >> 23) & 0xFF == 0xFF { (u & SIGN) | FMAX } else { u }
}

/// `fzero()`: exponent 0, a zero or a denormal (which DAZ reads as zero).
#[inline]
pub fn fzero(u: u32) -> bool {
    (u >> 23) & 0xFF == 0
}

/// An operand as the SSE unit reads it: clamped, then a denormal as a zero of its sign (DAZ).
#[inline]
fn operand(u: u32) -> f64 {
    let u = clamp(u);
    if fzero(u) {
        if u & SIGN != 0 { -0.0 } else { 0.0 }
    } else {
        f32::from_bits(u) as f64
    }
}

/// The magnitude bits of 2^-126 and of FLT_MAX, as f64s: for non-negative f64s the bits order as
/// the values do.
const MIN_NORMAL_BITS: u64 = 0x3810_0000_0000_0000;
const FMAX_BITS: u64 = 0x47EF_FFFF_E000_0000;

/// Rounds `x` (the f64 result) toward zero to a single. `below`: whether the true value's magnitude
/// is less than `x`'s -- evaluated only when `x` is exactly a single (its low 29 mantissa bits
/// zero), so an operation's exactness test costs nothing on the common path.
///
/// On the bits: a normal-range f64 `E << 52 | m` truncates to `(E - 896) << 23 | m >> 29`, which is
/// `(a >> 29) - (896 << 23)` modulo 2^32 (the exponent's top bits fall off, the difference fits).
#[inline(always)]
fn rtz(x: f64, below: impl FnOnce() -> bool) -> u32 {
    let b = x.to_bits();
    let sign = ((b >> 32) as u32) & SIGN;
    let a = b & !(1u64 << 63);
    if a < MIN_NORMAL_BITS {
        return sign; // zero, or tiny: flushed
    }
    if a > FMAX_BITS {
        return sign | FMAX;
    }
    let r = ((a >> 29) as u32).wrapping_sub(896 << 23);
    if a & ((1u64 << 29) - 1) == 0 && below() {
        // r is at least 0x0080_0000 here; one below it is a denormal, flushed
        return if r == 0x0080_0000 { sign } else { sign | (r - 1) };
    }
    sign | r
}

#[inline]
pub fn mul(a: u32, b: u32) -> u32 {
    rtz(operand(a) * operand(b), || false)
}

#[inline]
pub fn add(a: u32, b: u32) -> u32 {
    let (x, y) = (operand(a), operand(b));
    let s = x + y;
    rtz(s, || {
        // TwoSum: the exact error of s
        let bb = s - x;
        let e = (x - (s - bb)) + (y - bb);
        e != 0.0 && ((e < 0.0) != (s < 0.0))
    })
}

#[inline]
pub fn sub(a: u32, b: u32) -> u32 {
    add(a, b ^ SIGN)
}

/// `f_div`: x/0 is +-FLT_MAX by the signs, 0/x a zero of their sign, else the quotient.
pub fn div(a: u32, b: u32) -> u32 {
    if fzero(b) {
        return ((a ^ b) & SIGN) | FMAX;
    }
    if fzero(a) {
        return (a ^ b) & SIGN;
    }
    let (x, y) = (operand(a), operand(b));
    let q = x / y;
    rtz(q, || q.abs() * y.abs() > x.abs())
}

/// `f_sqrt`: the root of the magnitude; a zero (or denormal) operand gives +0.
pub fn sqrt(a: u32) -> u32 {
    if fzero(a) {
        return 0;
    }
    let x = operand(a).abs();
    let s = x.sqrt();
    rtz(s, || s * s > x)
}

#[inline]
fn fkey(u: u32) -> i32 {
    (u ^ if u >> 31 != 0 { 0x7FFF_FFFF } else { 0 }) as i32
}

/// MAX: on the bits, ordered as signed magnitudes (an exponent-255 value is not clamped).
#[inline]
pub fn max(a: u32, b: u32) -> u32 {
    if fkey(a) > fkey(b) { a } else { b }
}

#[inline]
pub fn min(a: u32, b: u32) -> u32 {
    if fkey(a) < fkey(b) { a } else { b }
}

/// The value a comparison sees: clamped, denormals as zero (DAZ applies to COMISS too).
#[inline]
pub fn cmp_value(u: u32) -> f32 {
    operand(u) as f32
}

/// FTOIn: the value scaled by 2^shift (a rounded multiply), saturated, truncated.
pub fn ftoi(a: u32, shift: u32) -> u32 {
    let mut x = clamp(a);
    if shift != 0 {
        x = mul(x, (127 + shift) << 23);
    }
    let v = cmp_value(x);
    if v >= 2147483648.0 {
        return 0x7FFF_FFFF;
    }
    if v < -2147483648.0 {
        return 0x8000_0000;
    }
    v as i32 as u32
}

/// ITOFn: the integer converted toward zero, then divided by 2^shift (exact: never tiny).
pub fn itof(a: u32, shift: u32) -> u32 {
    let v = a as i32 as i64;
    if v == 0 {
        return 0;
    }
    let sign = if v < 0 { SIGN } else { 0 };
    let mag = v.unsigned_abs();
    let top = 63 - mag.leading_zeros(); // the leading bit's position
    let mant = if top > 23 { mag >> (top - 23) } else { mag << (23 - top) };
    let e = 127 + top - shift;
    sign | (e << 23) | (mant as u32 & 0x7F_FFFF)
}

/// Four lanes at once: `add`, `sub`, `mul`, and the FMAC's two roundings (`acc + a * b`,
/// `acc - a * b`), each lane exactly the scalar function's (held to the first scalar form lane by
/// lane in `tests/float_equiv.rs`). Every lane is computed; the caller keeps the dest's.
#[inline]
pub fn add4(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    x4::add(a, b)
}
#[inline]
pub fn sub4(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    x4::add(a, b.map(|v| v ^ SIGN))
}
#[inline]
pub fn mul4(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    x4::mul(a, b)
}
#[inline]
pub fn madd4(acc: [u32; 4], a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    x4::add(acc, x4::mul(a, b))
}
#[inline]
pub fn msub4(acc: [u32; 4], a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    x4::add(acc, x4::mul(a, b).map(|v| v ^ SIGN))
}

/// The four-lane forms in SSE2 (x86-64's baseline): `operand` and `rtz` on two f64 lanes per
/// register, the same arithmetic as the scalar forms with every branch a lane mask. The f64
/// arithmetic is the host's default (round to nearest, no FTZ/DAZ), as in the scalar forms.
#[cfg(target_arch = "x86_64")]
mod x4 {
    use super::{FMAX, SIGN};
    use std::arch::x86_64::*;

    // SSE2 is x86-64's baseline, always present: the `unsafe` blocks below only call its
    // intrinsics (no pointer is dereferenced). [u32; 4] and __m128i are both 16 plain bytes: the
    // transmutes only reinterpret.
    #[inline(always)]
    fn ld(v: [u32; 4]) -> __m128i {
        unsafe { std::mem::transmute::<[u32; 4], __m128i>(v) }
    }
    #[inline(always)]
    fn st(v: __m128i) -> [u32; 4] {
        unsafe { std::mem::transmute::<__m128i, [u32; 4]>(v) }
    }
    /// m ? a : b, lane by lane (m all ones or zero).
    #[inline(always)]
    fn sel(m: __m128i, a: __m128i, b: __m128i) -> __m128i {
        unsafe { _mm_or_si128(_mm_and_si128(m, a), _mm_andnot_si128(m, b)) }
    }

    /// `operand` on four lanes: lanes 0-1 and 2-3 as f64 pairs.
    #[inline(always)]
    fn operand(u: [u32; 4]) -> (__m128d, __m128d) {
        unsafe {
            let u = ld(u);
            let expm = _mm_set1_epi32(0x7F80_0000);
            let e = _mm_and_si128(u, expm);
            let sign = _mm_and_si128(u, _mm_set1_epi32(SIGN as i32));
            let v = sel(_mm_cmpeq_epi32(e, expm), _mm_or_si128(sign, _mm_set1_epi32(FMAX as i32)), u);
            let v = sel(_mm_cmpeq_epi32(e, _mm_setzero_si128()), sign, v);
            let f = _mm_castsi128_ps(v);
            (_mm_cvtps_pd(f), _mm_cvtps_pd(_mm_movehl_ps(f, f)))
        }
    }

    /// The low (`LO`) or high 32 bits of each 64-bit lane of two registers, as four lanes.
    #[inline(always)]
    fn pack_lo(a: __m128i, b: __m128i) -> __m128i {
        unsafe { _mm_castps_si128(_mm_shuffle_ps::<0b10_00_10_00>(_mm_castsi128_ps(a), _mm_castsi128_ps(b))) }
    }
    #[inline(always)]
    fn pack_hi(a: __m128i, b: __m128i) -> __m128i {
        unsafe { _mm_castps_si128(_mm_shuffle_ps::<0b11_01_11_01>(_mm_castsi128_ps(a), _mm_castsi128_ps(b))) }
    }

    /// `rtz` on four results (two f64 pairs), `below` as 64-bit lane masks.
    #[inline(always)]
    fn rtz(lo: __m128d, hi: __m128d, below_lo: __m128d, below_hi: __m128d) -> [u32; 4] {
        unsafe {
            let absm = _mm_castsi128_pd(_mm_set1_epi64x(0x7FFF_FFFF_FFFF_FFFF));
            let (alo, ahi) = (_mm_and_pd(lo, absm), _mm_and_pd(hi, absm));
            let min_normal = _mm_set1_pd(f64::from_bits(super::MIN_NORMAL_BITS));
            let fmax = _mm_set1_pd(f64::from_bits(super::FMAX_BITS));
            let tiny = pack_lo(
                _mm_castpd_si128(_mm_cmplt_pd(alo, min_normal)),
                _mm_castpd_si128(_mm_cmplt_pd(ahi, min_normal)),
            );
            let big = pack_lo(_mm_castpd_si128(_mm_cmpgt_pd(alo, fmax)), _mm_castpd_si128(_mm_cmpgt_pd(ahi, fmax)));
            let below = pack_lo(_mm_castpd_si128(below_lo), _mm_castpd_si128(below_hi));
            let (blo, bhi) = (_mm_castpd_si128(alo), _mm_castpd_si128(ahi));
            // the low 29 mantissa bits are in the low word
            let low = pack_lo(blo, bhi);
            let exact = _mm_cmpeq_epi32(_mm_and_si128(low, _mm_set1_epi32((1 << 29) - 1)), _mm_setzero_si128());
            let r = pack_lo(_mm_srli_epi64::<29>(blo), _mm_srli_epi64::<29>(bhi));
            let r = _mm_sub_epi32(r, _mm_set1_epi32(896 << 23));
            let sign = _mm_and_si128(pack_hi(_mm_castpd_si128(lo), _mm_castpd_si128(hi)), _mm_set1_epi32(SIGN as i32));
            let dec = _mm_and_si128(exact, below);
            let flush = _mm_and_si128(dec, _mm_cmpeq_epi32(r, _mm_set1_epi32(0x0080_0000)));
            let r = _mm_add_epi32(r, dec); // dec is all ones: one below
            let v = sel(big, _mm_set1_epi32(FMAX as i32), r);
            let v = _mm_andnot_si128(_mm_or_si128(tiny, flush), v);
            st(_mm_or_si128(v, sign))
        }
    }

    #[inline(always)]
    pub fn mul(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
        unsafe {
            let (xl, xh) = operand(a);
            let (yl, yh) = operand(b);
            let z = _mm_setzero_pd();
            rtz(_mm_mul_pd(xl, yl), _mm_mul_pd(xh, yh), z, z)
        }
    }

    /// TwoSum's error's side: e nonzero and of the other sign than s.
    #[inline(always)]
    fn below_sum(x: __m128d, y: __m128d, s: __m128d) -> __m128d {
        unsafe {
            let bb = _mm_sub_pd(s, x);
            let e = _mm_add_pd(_mm_sub_pd(x, _mm_sub_pd(s, bb)), _mm_sub_pd(y, bb));
            let z = _mm_setzero_pd();
            _mm_or_pd(
                _mm_and_pd(_mm_cmplt_pd(e, z), _mm_cmpgt_pd(s, z)),
                _mm_and_pd(_mm_cmpgt_pd(e, z), _mm_cmplt_pd(s, z)),
            )
        }
    }

    #[inline(always)]
    pub fn add(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
        unsafe {
            let (xl, xh) = operand(a);
            let (yl, yh) = operand(b);
            let (sl, sh) = (_mm_add_pd(xl, yl), _mm_add_pd(xh, yh));
            rtz(sl, sh, below_sum(xl, yl, sl), below_sum(xh, yh, sh))
        }
    }
}

/// The four-lane forms elsewhere: the scalar ones, lane by lane.
#[cfg(not(target_arch = "x86_64"))]
mod x4 {
    #[inline(always)]
    pub fn mul(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
        std::array::from_fn(|c| super::mul(a[c], b[c]))
    }
    #[inline(always)]
    pub fn add(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
        std::array::from_fn(|c| super::add(a[c], b[c]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(x: f32) -> u32 {
        x.to_bits()
    }

    #[test]
    fn truncates() {
        // 1/3 rounds down either way; 2/3 rounds up to nearest, down here
        assert_eq!(div(b(2.0), b(3.0)), 0x3F2A_AAAA);
        assert_eq!(b(2.0f32 / 3.0), 0x3F2A_AAAB);
        assert_eq!(div(b(-2.0), b(3.0)), 0xBF2A_AAAA);
        // 1 + 2^-24 * 1.5: nearest rounds up, toward zero keeps 1
        assert_eq!(add(b(1.0), b(1.5 * 2f32.powi(-24))), b(1.0));
        // 1 - tiny: just below 1
        assert_eq!(sub(b(1.0), b(2f32.powi(-60))), 0x3F7F_FFFF);
        assert_eq!(add(b(-1.0), b(2f32.powi(-60))), 0xBF7F_FFFF);
        assert_eq!(sqrt(b(2.0)), 0x3FB5_04F3);
        assert_eq!(sqrt(b(4.0)), b(2.0));
        assert_eq!(mul(b(3.0), b(1.0 / 3.0)), b(1.0)); // 1.0000000298: down to 1
    }

    #[test]
    fn limits() {
        assert_eq!(mul(FMAX, b(2.0)), FMAX);
        assert_eq!(mul(0xFF80_0000, b(1.0)), 0xFF7F_FFFF); // -inf read as -FLT_MAX
        assert_eq!(mul(b(1e-30), b(1e-30)), 0);
        assert_eq!(mul(b(-1e-30), b(1e-30)), SIGN);
        assert_eq!(mul(0x0000_0001, b(1e30)), 0); // a denormal is zero
        assert_eq!(add(b(1.0), b(-1.0)), 0);
        assert_eq!(add(SIGN, SIGN), SIGN);
        assert_eq!(div(b(1.0), 0), FMAX);
        assert_eq!(div(b(-1.0), 0), FMAX | SIGN);
        assert_eq!(div(0, b(-3.0)), SIGN);
        assert_eq!(sqrt(b(-4.0)), b(2.0));
        // exactly 2^-126 - 2^-150 from a subtraction: tiny, flushed
        assert_eq!(sub(0x0080_0001, 0x0080_0000), 0);
    }

    #[test]
    fn conversions() {
        assert_eq!(ftoi(b(1.75), 0), 1);
        assert_eq!(ftoi(b(-1.75), 0), (-1i32) as u32);
        assert_eq!(ftoi(b(1.5), 4), 24);
        assert_eq!(ftoi(b(3e9), 0), 0x7FFF_FFFF);
        assert_eq!(ftoi(b(-3e9), 0), 0x8000_0000);
        assert_eq!(itof(16777217, 0), b(16777216.0)); // toward zero
        assert_eq!(itof((-16777219i32) as u32, 0), b(-16777218.0));
        assert_eq!(itof(24, 4), b(1.5));
        assert_eq!(itof(0x7FFF_FFFF, 0), 0x4EFF_FFFF);
        assert_eq!(itof(0x8000_0000, 0), b(-2147483648.0));
    }
}
