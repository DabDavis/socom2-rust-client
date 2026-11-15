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
    x4::madd(acc, a, b, false)
}
#[inline]
pub fn msub4(acc: [u32; 4], a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    x4::madd(acc, a, b, true)
}

/// MAC's bits from four results: zero (bits 3..0, x first), sign (bits 7..4).
#[inline]
pub fn mac4(v: [u32; 4]) -> u32 {
    x4::mac(v)
}

/// The four-lane forms in SSE2 (x86-64's baseline), under the host's default rounding (to
/// nearest, no FTZ/DAZ: what Rust assumes), the toward-zero result made exactly:
///
/// * operands as `operand` reads them, in f32: exponent 255 as +-FLT_MAX, a denormal as a zero of
///   its sign (both by lane masks);
/// * a sum: r = x + y rounded to nearest, and its error e by Fast2Sum on the operands ordered by
///   magnitude, exact (an addition's error is a float, subnormal results included). The true sum is r + e: when e is nonzero and of the other
///   sign than r, r was rounded away from zero, and the single toward zero from it is its bits
///   minus one (below a power of two too: the spacing halves there, and r - e lies above the
///   single below); otherwise r is the true sum truncated. Then +-infinity (the true sum at least
///   FLT_MAX in magnitude: never a NaN, the operands are finite) is +-FLT_MAX by a min/max, and an
///   exponent-0 result a zero of its sign (FTZ: the true magnitude is below 2^-126, which also
///   catches 2^-126 stepped down). A sum that is exactly zero is +0 (or -0 + -0), as in f64;
/// * a product: exact in f64 (24 + 24 bits), below 2^-126 a zero of its sign, the low 29 mantissa
///   bits cleared (truncation: then the conversion to f32 is exact), +-infinity (an overflow) as
///   +-FLT_MAX. A rounded product is normal or a zero, so an FMAC adds it as is.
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

    /// `operand` on four lanes, as f32s (`neg`: negated).
    #[inline(always)]
    fn operand(u: [u32; 4], neg: bool) -> __m128 {
        unsafe {
            let u = ld(u);
            let mag = _mm_and_si128(u, _mm_set1_epi32(0x7FFF_FFFF));
            let mut sign = _mm_andnot_si128(mag, u);
            if neg {
                sign = _mm_xor_si128(sign, _mm_set1_epi32(SIGN as i32));
            }
            let big = _mm_cmpgt_epi32(mag, _mm_set1_epi32(FMAX as i32)); // exponent 255
            let tiny = _mm_cmplt_epi32(mag, _mm_set1_epi32(0x0080_0000)); // exponent 0
            let mag = _mm_or_si128(
                _mm_andnot_si128(_mm_or_si128(big, tiny), mag),
                _mm_and_si128(big, _mm_set1_epi32(FMAX as i32)),
            );
            _mm_castsi128_ps(_mm_or_si128(mag, sign))
        }
    }

    /// +-infinity as +-FLT_MAX, then an exponent-0 value as a zero of its sign.
    #[inline(always)]
    fn finish(v: __m128) -> [u32; 4] {
        unsafe {
            let v = _mm_min_ps(_mm_max_ps(v, _mm_set1_ps(-f32::MAX)), _mm_set1_ps(f32::MAX));
            let b = _mm_castps_si128(v);
            let z = _mm_cmpeq_epi32(_mm_and_si128(b, _mm_set1_epi32(0x7F80_0000)), _mm_setzero_si128());
            st(_mm_andnot_si128(_mm_and_si128(z, _mm_set1_epi32(0x7FFF_FFFF)), b))
        }
    }

    #[inline(always)]
    fn sum(x: __m128, y: __m128) -> [u32; 4] {
        unsafe {
            let r = _mm_add_ps(x, y);
            // Fast2Sum on the operands ordered by magnitude (a the larger): z = r - a and
            // e = b - z are exact, and z cannot overflow while r is finite (TwoSum's r - x can:
            // -FLT_MAX + x rounded away from zero, minus x, is past FLT_MAX)
            let (xi, yi) = (_mm_castps_si128(x), _mm_castps_si128(y));
            let absm = _mm_set1_epi32(0x7FFF_FFFF);
            let swap = _mm_cmpgt_epi32(_mm_and_si128(yi, absm), _mm_and_si128(xi, absm));
            let d = _mm_and_si128(swap, _mm_xor_si128(xi, yi));
            let (a, b) = (_mm_castsi128_ps(_mm_xor_si128(xi, d)), _mm_castsi128_ps(_mm_xor_si128(yi, d)));
            let e = _mm_sub_ps(b, _mm_sub_ps(r, a));
            // e nonzero (a NaN e, from an infinite r, is settled by finish) and of r's other sign
            let other = _mm_srai_epi32::<31>(_mm_xor_si128(_mm_castps_si128(e), _mm_castps_si128(r)));
            let dec = _mm_and_si128(other, _mm_castps_si128(_mm_cmpneq_ps(e, _mm_setzero_ps())));
            finish(_mm_castsi128_ps(_mm_add_epi32(_mm_castps_si128(r), dec)))
        }
    }

    /// The products rounded toward zero, as f32s (+-FLT_MAX for an overflow).
    #[inline(always)]
    fn product(x: __m128, y: __m128) -> __m128 {
        unsafe {
            let absm = _mm_castsi128_pd(_mm_set1_epi64x(0x7FFF_FFFF_FFFF_FFFF));
            let trunc = _mm_castsi128_pd(_mm_set1_epi64x(!((1i64 << 29) - 1)));
            let min_normal = _mm_set1_pd(f64::from_bits(super::MIN_NORMAL_BITS));
            let half = |p: __m128d| {
                let tiny = _mm_cmplt_pd(_mm_and_pd(p, absm), min_normal);
                _mm_cvtpd_ps(_mm_and_pd(_mm_andnot_pd(_mm_and_pd(tiny, absm), p), trunc))
            };
            let lo = half(_mm_mul_pd(_mm_cvtps_pd(x), _mm_cvtps_pd(y)));
            let hi = half(_mm_mul_pd(_mm_cvtps_pd(_mm_movehl_ps(x, x)), _mm_cvtps_pd(_mm_movehl_ps(y, y))));
            let p = _mm_movelh_ps(lo, hi);
            _mm_min_ps(_mm_max_ps(p, _mm_set1_ps(-f32::MAX)), _mm_set1_ps(f32::MAX))
        }
    }

    #[inline(always)]
    pub fn mul(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
        unsafe { st(_mm_castps_si128(product(operand(a, false), operand(b, false)))) }
    }

    /// A four-lane mask (lane c at bit c) with lane c at bit 3 - c.
    const REV: [u8; 16] = [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15];

    #[inline(always)]
    pub fn mac(v: [u32; 4]) -> u32 {
        unsafe {
            let x = ld(v);
            let zero = _mm_cmpeq_epi32(_mm_and_si128(x, _mm_set1_epi32(0x7FFF_FFFF)), _mm_setzero_si128());
            let z = _mm_movemask_ps(_mm_castsi128_ps(zero)) as usize;
            let s = _mm_movemask_ps(_mm_castsi128_ps(x)) as usize;
            REV[z & 15] as u32 | (REV[s & 15] as u32) << 4
        }
    }

    #[inline(always)]
    pub fn add(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
        sum(operand(a, false), operand(b, false))
    }

    /// acc + a * b (or acc - a * b: the product negated, as the scalar form's sub negates it).
    #[inline(always)]
    pub fn madd(acc: [u32; 4], a: [u32; 4], b: [u32; 4], negate: bool) -> [u32; 4] {
        sum(operand(acc, false), product(operand(a, negate), operand(b, false)))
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
    #[inline(always)]
    pub fn mac(v: [u32; 4]) -> u32 {
        let mut mm = 0;
        for (c, &x) in v.iter().enumerate() {
            mm |= ((x & 0x7FFF_FFFF == 0) as u32) << (3 - c);
            mm |= (x >> 31) << (7 - c);
        }
        mm
    }
    #[inline(always)]
    pub fn madd(acc: [u32; 4], a: [u32; 4], b: [u32; 4], negate: bool) -> [u32; 4] {
        std::array::from_fn(|c| {
            let p = super::mul(a[c], b[c]);
            if negate { super::sub(acc[c], p) } else { super::add(acc[c], p) }
        })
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
