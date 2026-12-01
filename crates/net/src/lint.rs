//! (lane n17) The RT library's big integers and its RSA key pair (decomp `src/lib/medius/largeint.c`, `rsa.c`,
//! `prime.c`; SCEA's rt_crypt, SOCOM 1's LargeInt/RSA objects): the boot's key pair -- `KM_GenerateRSAKeyPair` ->
//! `RSAGenerateKeyPair`, two `lintPrime(p, 256)` searches over `lintRandomize`'s draws (rt_mt.c's twister, seeded once
//! with 0x2EB3AE77 through the platform: [`boot_seed`]) -- whose public half is every ClientConnects' key.
//!
//! A [`Lint`] is LargeInt's LINT: 32 words, least significant first. The C part is ported line for line where the
//! result depends on its exact steps (lintRandomize's XOR into what the number held, lintPrime's 210-wheel and its
//! deltas, the two tests, the key pair's extended Euclid); the assembly's arithmetic (largeint_asm.s: MODIP, MULT,
//! XMOD, the shifts, the in-place add and subtract) and the Montgomery power (`func_006283F8`) are the values they
//! compute, not their steps.
//!
//! Two of LargeInt's choices decide which prime a search takes, so they are kept as the game has them:
//! - **lintRandomize XORs its draws into the number** (`p->d[i] ^= randomMT()` below the top word): the first prime
//!   is drawn over `RSAGenerateKeyPair`'s uninitialised stack LINT, the second over the first prime (the C copies p
//!   to q and draws p again), a search's fresh draw over its last candidate.
//! - **LucasTest is not a primality test**: it answers 1 only when 3^((n-1)/2) is not 1 and squares to 1 mod n --
//!   for a prime, when 3 is a quadratic non-residue. Half the primes the strong test passes are refused.
use crate::mt::Mt;

pub const WORDS: usize = 32;

/// LargeInt.c's LINT.
pub type Lint = [u32; WORDS];

/// The fixed seed `lintRandomize` hands `setNewSeed` at its first call.
pub const RANDOMIZE_SEED: u32 = 0x2EB3_AE77;

/// OVL2's (r0001) tables lintPrime reads (decomp data.txt): gCommonPrimes, gCommonPrimes2 (the small primes'
/// products, 0x80 each) and gPrimeSearchDeltas (50 words).
pub const COMMON_PRIMES_VA: u32 = 0x0065_1218;
pub const COMMON_PRIMES2_VA: u32 = 0x0065_1298;
pub const SEARCH_DELTAS_VA: u32 = 0x0065_1318;

fn trim(a: &[u32]) -> &[u32] {
    let n = a.iter().rposition(|&w| w != 0).map_or(0, |i| i + 1);
    &a[..n]
}

fn lint_of(v: &[u32]) -> Lint {
    let mut l = [0u32; WORDS];
    for (d, s) in l.iter_mut().zip(v) {
        *d = *s;
    }
    l
}

/// `lintGetBits`: the number of significant bits.
pub fn bits(a: &Lint) -> u32 {
    trim(a).last().map_or(0, |&w| 32 * (trim(a).len() as u32 - 1) + 32 - w.leading_zeros())
}

pub fn get_bit(a: &Lint, n: u32) -> bool {
    a[(n / 32) as usize] & (1 << (n % 32)) != 0
}

pub fn set_bit(a: &mut Lint, n: u32) {
    a[(n / 32) as usize] |= 1 << (n % 32);
}

pub fn small(n: u32) -> Lint {
    let mut l = [0u32; WORDS];
    l[0] = n;
    l
}

pub fn is_one(a: &Lint) -> bool {
    a[0] == 1 && a[1..].iter().all(|&w| w == 0)
}

pub fn is_zero(a: &Lint) -> bool {
    a.iter().all(|&w| w == 0)
}

fn cmp(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
    let (a, b) = (trim(a), trim(b));
    a.len().cmp(&b.len()).then_with(|| a.iter().rev().cmp(b.iter().rev()))
}

/// `lintIncrement`: p += n (a carry past the top word lost).
pub fn increment(p: &mut Lint, n: u32) {
    let (s, mut c) = p[0].overflowing_add(n);
    p[0] = s;
    let mut i = 1;
    while c && i < WORDS {
        (p[i], c) = p[i].overflowing_add(1);
        i += 1;
    }
}

/// `lintDecrement`: p -= n.
pub fn decrement(p: &mut Lint, n: u32) {
    let (s, mut b) = p[0].overflowing_sub(n);
    p[0] = s;
    let mut i = 1;
    while b && i < WORDS {
        (p[i], b) = p[i].overflowing_sub(1);
        i += 1;
    }
}

/// `lintAddIP`: a += b.
pub fn add_ip(a: &mut Lint, b: &Lint) {
    let mut c = 0u64;
    for i in 0..WORDS {
        let t = a[i] as u64 + b[i] as u64 + c;
        a[i] = t as u32;
        c = t >> 32;
    }
}

/// `lintSubIP`: a -= b.
pub fn sub_ip(a: &mut Lint, b: &Lint) {
    let mut br = 0i64;
    for i in 0..WORDS {
        let t = a[i] as i64 - b[i] as i64 - br;
        a[i] = t as u32;
        br = (t < 0) as i64;
    }
}

/// The full product of two numbers (trimmed words).
fn mul_wide(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (a, b) = (trim(a), trim(b));
    let mut p = vec![0u32; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        let mut c = 0u64;
        for (j, &y) in b.iter().enumerate() {
            let t = p[i + j] as u64 + x as u64 * y as u64 + c;
            p[i + j] = t as u32;
            c = t >> 32;
        }
        p[i + b.len()] = c as u32;
    }
    p
}

/// Quotient and remainder (Knuth's algorithm D; `v` nonzero).
fn divrem(u: &[u32], v: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let (u, v) = (trim(u), trim(v));
    assert!(!v.is_empty(), "a division by zero");
    if cmp(u, v) == std::cmp::Ordering::Less {
        return (Vec::new(), u.to_vec());
    }
    if v.len() == 1 {
        let d = v[0] as u64;
        let mut q = vec![0u32; u.len()];
        let mut r = 0u64;
        for i in (0..u.len()).rev() {
            let t = (r << 32) | u[i] as u64;
            q[i] = (t / d) as u32;
            r = t % d;
        }
        return (q, vec![r as u32]);
    }
    let (m, n) = (u.len(), v.len());
    let s = v[n - 1].leading_zeros();
    let shl = |x: &[u32], extra: bool| -> Vec<u32> {
        let mut o = vec![0u32; x.len() + extra as usize];
        for i in 0..x.len() {
            o[i] |= x[i] << s;
            if s != 0 && i + 1 < o.len() {
                o[i + 1] |= x[i] >> (32 - s);
            }
        }
        o
    };
    let vn = shl(v, false);
    let mut un = shl(u, true);
    let mut q = vec![0u32; m - n + 1];
    let b = 1u64 << 32;
    for j in (0..=m - n).rev() {
        let num = ((un[j + n] as u64) << 32) | un[j + n - 1] as u64;
        let mut qhat = num / vn[n - 1] as u64;
        let mut rhat = num % vn[n - 1] as u64;
        while qhat >= b || qhat * vn[n - 2] as u64 > ((rhat << 32) | un[j + n - 2] as u64) {
            qhat -= 1;
            rhat += vn[n - 1] as u64;
            if rhat >= b {
                break;
            }
        }
        let mut k = 0i64;
        for i in 0..n {
            let p = qhat * vn[i] as u64;
            let t = un[i + j] as i64 - k - (p & 0xFFFF_FFFF) as i64;
            un[i + j] = t as u32;
            k = (p >> 32) as i64 - (t >> 32);
        }
        let t = un[j + n] as i64 - k;
        un[j + n] = t as u32;
        q[j] = qhat as u32;
        if t < 0 {
            q[j] = q[j].wrapping_sub(1);
            let mut c = 0u64;
            for i in 0..n {
                let t = un[i + j] as u64 + vn[i] as u64 + c;
                un[i + j] = t as u32;
                c = t >> 32;
            }
            un[j + n] = un[j + n].wrapping_add(c as u32);
        }
    }
    let mut r = vec![0u32; n];
    for i in 0..n {
        r[i] = un[i] >> s;
        if s != 0 {
            r[i] |= un[i + 1] << (32 - s);
        }
    }
    (q, r)
}

/// `MODIP` / `MOD`: a mod b.
pub fn modulo(a: &Lint, b: &Lint) -> Lint {
    lint_of(&divrem(a, b).1)
}

/// `QRMOD(a, b, &quot, &rem)`.
pub fn qrmod(a: &Lint, b: &Lint) -> (Lint, Lint) {
    let (q, r) = divrem(a, b);
    (lint_of(&q), lint_of(&r))
}

/// `MULT`: the product's low 32 words.
pub fn mult(a: &Lint, b: &Lint) -> Lint {
    lint_of(&mul_wide(a, b))
}

/// `XMOD`: a * b mod n.
pub fn xmod(a: &Lint, b: &Lint, n: &Lint) -> Lint {
    lint_of(&divrem(&mul_wide(a, b), n).1)
}

/// `func_006283F8` (the Montgomery power, where SOCOM 1 calls EMOD): a to the e mod n.
pub fn emod(a: &Lint, e: &Lint, n: &Lint) -> Lint {
    let mut r = small(1);
    let mut b = modulo(a, n);
    let nb = bits(e);
    for i in 0..nb {
        if get_bit(e, i) {
            r = xmod(&r, &b, n);
        }
        if i + 1 < nb {
            b = xmod(&b, &b, n);
        }
    }
    if nb == 0 { modulo(&r, n) } else { r }
}

/// `GCD`: MODIP both ways until one is zero.
pub fn gcd(a: &Lint, b: &Lint) -> Lint {
    let (mut x, mut y) = (*a, *b);
    loop {
        x = modulo(&x, &y);
        if is_zero(&x) {
            return y;
        }
        y = modulo(&y, &x);
        if is_zero(&y) {
            return x;
        }
    }
}

fn shr(a: &Lint, n: u32) -> Lint {
    let mut o = [0u32; WORDS];
    let (w, s) = ((n / 32) as usize, n % 32);
    for i in 0..WORDS - w {
        o[i] = a[i + w] >> s;
        if s != 0 && i + w + 1 < WORDS {
            o[i] |= a[i + w + 1] << (32 - s);
        }
    }
    o
}

/// `lintIsbSPRP(n, b)`: the strong probable-prime test to base b.
pub fn is_sprp(n: &Lint, b: &Lint) -> bool {
    let mut nm1 = *n;
    decrement(&mut nm1, 1);
    let mut s = 0;
    while !get_bit(&nm1, s) {
        s += 1;
    }
    let d = shr(&nm1, s);
    let mut x = emod(b, &d, n);
    if is_one(&x) || x == nm1 {
        return true;
    }
    for _ in 1..s {
        x = xmod(&x, &x, n);
        if x == nm1 {
            return true;
        }
        if is_one(&x) {
            return false;
        }
    }
    false
}

/// `LucasTest(n, b)` as the game has it (not a Lucas test): b^((n-1)/2) mod n not 1, and its square 1.
pub fn lucas(n: &Lint, b: &Lint) -> bool {
    let mut e = *n;
    decrement(&mut e, 1);
    if e[0] & 1 != 0 {
        return false;
    }
    let x = emod(b, &shr(&e, 1), n);
    if is_one(&x) {
        return false;
    }
    is_one(&xmod(&x, &x, n))
}

/// lintPrime's tables (OVL2's .data).
#[derive(Clone, Debug)]
pub struct Tables {
    pub common: Lint,
    pub common2: Lint,
    pub deltas: Vec<u32>,
}

impl Tables {
    /// Read out of OVL2's image (`read(va, n)`, e.g. `overlay::Overlay::at`).
    pub fn read(read: impl Fn(u32, usize) -> Option<Vec<u8>>) -> Option<Tables> {
        let words = |va: u32, n: usize| -> Option<Vec<u32>> {
            Some(read(va, 4 * n)?.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect())
        };
        Some(Tables { common: lint_of(&words(COMMON_PRIMES_VA, 32)?), common2: lint_of(&words(COMMON_PRIMES2_VA, 32)?), deltas: words(SEARCH_DELTAS_VA, 50)? })
    }
}

/// `lintRandomize(p, nBits)` over a seeded generator: a draw XORed into each word below the top one, the top word
/// drawn with its top bit set and shifted down, the words above cleared.
pub fn randomize(p: &mut Lint, mut nbits: u32, mt: &mut Mt) {
    nbits = nbits.min(1024);
    let mut i = 0;
    while nbits > 32 {
        p[i] ^= mt.draw();
        nbits -= 32;
        i += 1;
    }
    p[i] = (mt.draw() | 0x8000_0000) >> (32 - nbits);
    for w in p.iter_mut().skip(i + 1) {
        *w = 0;
    }
}

/// `lintPrime(pPrime, nBits)`: in place over what `p` held (see the module's notes). Answers the candidates tried.
pub fn prime(p: &mut Lint, nbits: u32, t: &Tables, mt: &mut Mt) -> u32 {
    let mut tries = 0u32;
    loop {
        randomize(p, nbits, mt);
        p[0] |= 1;
        assert_eq!(nbits, bits(p), "LargeInt.c:864");
        set_bit(p, nbits - 2);
        let r = modulo(p, &small(210));
        increment(p, 210 - r[0]);
        let mut i = 0;
        loop {
            tries = tries.wrapping_add(1);
            if tries & 0x7F == 0 {
                break;
            }
            increment(p, t.deltas[i]);
            i += 1;
            if is_one(&gcd(p, &t.common)) && is_one(&gcd(p, &t.common2)) && is_sprp(p, &small(2)) && lucas(p, &small(3)) {
                return tries;
            }
            if t.deltas[i] & 1 != 0 {
                increment(p, t.deltas[i]);
                i = 0;
            }
        }
    }
}

/// `RSAGenerateKeyPair(pPublic, pPrivate)` over a seeded generator, `stack` the uninitialised LINT the first prime is
/// drawn over: the public modulus n = p q and the private exponent d (17 d = 1 mod (p-1)(q-1)), 64 bytes each.
pub fn key_pair(stack: Lint, t: &Tables, mt: &mut Mt) -> ([u8; 64], [u8; 64]) {
    let block = |l: &Lint| -> [u8; 64] {
        let mut b = [0u8; 64];
        for i in 0..16 {
            b[4 * i..4 * i + 4].copy_from_slice(&l[i].to_le_bytes());
        }
        b
    };
    let mut p = stack;
    let mut d;
    let mut public;
    prime(&mut p, 256, t, mt);
    loop {
        let mut q = p;
        prime(&mut p, 256, t, mt);
        let mut n = mult(&p, &q);
        public = block(&n);
        increment(&mut n, 1);
        sub_ip(&mut n, &p);
        sub_ip(&mut n, &q);
        q = small(1);
        let mut a = small(17);
        let (dq, mut b) = qrmod(&n, &a);
        d = dq;
        add_ip(&mut d, &q);
        let a0 = a;
        b = {
            let mut x = a0;
            sub_ip(&mut x, &b);
            x
        };
        loop {
            match cmp(&a, &b) {
                std::cmp::Ordering::Greater => {
                    if cmp(&q, &d) == std::cmp::Ordering::Less {
                        add_ip(&mut q, &n);
                    }
                    sub_ip(&mut q, &d);
                    sub_ip(&mut a, &b);
                    if is_one(&a) {
                        d = q;
                        break;
                    }
                }
                std::cmp::Ordering::Less => {
                    if cmp(&d, &q) == std::cmp::Ordering::Less {
                        add_ip(&mut d, &n);
                    }
                    sub_ip(&mut d, &q);
                    sub_ip(&mut b, &a);
                    if is_one(&b) {
                        break;
                    }
                }
                std::cmp::Ordering::Equal => {
                    d = small(0);
                    break;
                }
            }
        }
        if !is_zero(&d) {
            break;
        }
    }
    (public, block(&d))
}

/// The seed array `setNewSeed(0x2EB3AE77)` hands `seedMTUsingArray` at the boot (rt_mt_platform.c's: the seed, RT's
/// stamp -- 0 s and 5 us at the boot's draw, field 5 on every record -- the RTC's "hh:mm:ss" (`tod` seconds), the
/// platform's seed word at word 10).
pub fn boot_seed(tod: u32, word: u32) -> Vec<u32> {
    let mut a = vec![0u32; 64];
    a[0] = RANDOMIZE_SEED;
    a[1] = 0;
    a[2] = 5;
    let s = format!("{:02}:{:02}:{:02}", (tod / 3600) % 24, (tod / 60) % 60, tod % 60);
    let b = s.as_bytes();
    a[3] = u32::from_le_bytes(b[0..4].try_into().unwrap());
    a[4] = u32::from_le_bytes(b[4..8].try_into().unwrap());
    a[10] = word;
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_u128(x: u128) -> Lint {
        lint_of(&[x as u32, (x >> 32) as u32, (x >> 64) as u32, (x >> 96) as u32])
    }

    #[test]
    fn arithmetic() {
        let (a, b) = (0x1234_5678_9abc_def0_1122_3344_5566_7788u128, 0xfedc_ba98_7654_3211u128);
        assert_eq!(modulo(&from_u128(a), &from_u128(b)), from_u128(a % b));
        let (q, r) = qrmod(&from_u128(a), &from_u128(b));
        assert_eq!((q, r), (from_u128(a / b), from_u128(a % b)));
        assert_eq!(xmod(&from_u128(b), &from_u128(b + 7), &from_u128(a)), lint_of(&divrem(&mul_wide(&from_u128(b), &from_u128(b + 7)), &from_u128(a)).1));
        assert_eq!(emod(&small(3), &small(20), &from_u128(1_000_000_007)), from_u128(3u128.pow(20) % 1_000_000_007));
        assert_eq!(bits(&small(1)), 1);
        assert_eq!(bits(&from_u128(1u128 << 100)), 101);
    }

    #[test]
    fn tests_as_the_game_has_them() {
        // 1,000,000,007 is prime; 3 is a non-residue mod it ((p mod 12) = 11), so the game's LucasTest passes it.
        // 1,000,000,009 is prime with 3 a residue (p mod 12 = 1): refused. 561 (Carmichael) fails the strong test.
        let (p1, p2) = (from_u128(1_000_000_007), from_u128(1_000_000_009));
        assert!(is_sprp(&p1, &small(2)) && lucas(&p1, &small(3)));
        assert!(is_sprp(&p2, &small(2)) && !lucas(&p2, &small(3)));
        assert!(!is_sprp(&small(561), &small(2)));
    }
}

/// (lane n17) An instance's boot key pair: the seed array (the RTC's `tod` seconds, the platform's seed `word`)
/// through the twister into [`key_pair`], over a zero stack LINT (the port's: both qrn7 instances' keys equal).
pub fn boot_pair(t: &Tables, tod: u32, word: u32) -> ([u8; 64], [u8; 64]) {
    key_pair([0; WORDS], t, &mut Mt::from_array(&boot_seed(tod, word)))
}
