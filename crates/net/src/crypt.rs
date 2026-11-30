//! The RT key master's ciphers (decomp `src/lib/medius/rt_crypt.c`, `rc.c`, `rsa.c`, `sha1.c`, `kmsoftware.c`).
//!
//! `KM_Encrypt` (rt_crypt.c:636) hashes the plaintext first -- SHA-1 (`func_0062EEC0`: sha1.c's init, update,
//! final, the digest's first four bytes read as a little-endian word) -- keeps its low 29 bits and puts in the top
//! three which key enciphered the data: 3 (`0x60000000`) the peer's symmetric RC key, 1 (`0x20000000`) the game
//! session's RC key, 7 (`0xE0000000`) the peer's RSA public key, 4 (`0x80000000`) the title's software key pair
//! (`KM_GetSoftwareKeyPair`, kmsoftware.c, whose PRIVATE key ships in the game: anyone holding the disc can read a
//! datagram sealed with it). That word is the datagram's trailer (rt_udp.c:1457). `KM_Decrypt` (:750) undoes the
//! cipher and checks the hash (-2 when it differs) -- the check this crate makes too, so a wrong key cannot pass.
//!
//! The RC cipher (rc.c) is an RC4 kind: a 256-byte permutation filled with `~i`, salted by the trailer's four bytes
//! in steps of 5, keyed by the 64-byte key in steps of 3; each byte enciphered with i stepping by 5 and the PLAIN
//! byte fed back into j. RSA (rsa.c) is 512-bit, little-endian words, e = 17, over whole 64-byte blocks only (a
//! tail shorter than a block goes out in the clear, hashed with the rest).
//!
//! The software key pair is read off the disc (OVL2's `pubKey.0` at 0x656348 and `priKey.1` at 0x656388, decomp
//! `data.txt`): nothing of the game's is kept in this crate.

/// OVL2 (r0001) address of `KM_GetSoftwareKeyPair`'s public key (the modulus), 64 bytes.
pub const SOFTWARE_PUBLIC_VA: u32 = 0x0065_6348;
/// OVL2 (r0001) address of its private exponent, 64 bytes.
pub const SOFTWARE_PRIVATE_VA: u32 = 0x0065_6388;

/// The trailer's top three bits: which key sealed the data (rt_crypt.c:627).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyClass {
    /// `0x00000000`: not enciphered (KM_Decrypt's case 0: only the hash is checked).
    Clear,
    /// `0x20000000`: the game session's RC key.
    Session,
    /// `0x60000000`: the peer's symmetric RC key (the key exchange's).
    Peer,
    /// `0x80000000`: the title's software RSA key pair.
    Software,
    /// `0xE0000000`: the peer's RSA public key (its private half never leaves that console).
    PeerPublic,
}

impl KeyClass {
    pub fn of(trailer: u32) -> Option<KeyClass> {
        Some(match trailer & 0xE000_0000 {
            0x0000_0000 => KeyClass::Clear,
            0x2000_0000 => KeyClass::Session,
            0x6000_0000 => KeyClass::Peer,
            0x8000_0000 => KeyClass::Software,
            0xE000_0000 => KeyClass::PeerPublic,
            _ => return None, // KM_Decrypt: 0x40000000 and the rest are -1
        })
    }

    pub fn bits(self) -> u32 {
        match self {
            KeyClass::Clear => 0,
            KeyClass::Session => 0x2000_0000,
            KeyClass::Peer => 0x6000_0000,
            KeyClass::Software => 0x8000_0000,
            KeyClass::PeerPublic => 0xE000_0000,
        }
    }
}

/// SHA-1 (sha1.c: FIPS 180-1, the count stored high word first by the final).
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, x) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

/// `func_0062EEC0(data, n, &nHash, 4); nHash &= 0x1FFFFFFF` (KM_Encrypt): the digest's first four bytes as the
/// EE's little-endian word, its low 29 bits.
pub fn hash29(data: &[u8]) -> u32 {
    let d = sha1(data);
    u32::from_le_bytes([d[0], d[1], d[2], d[3]]) & 0x1FFF_FFFF
}

/// The trailer KM_Encrypt returns for `plain` sealed by `class`.
pub fn trailer(class: KeyClass, plain: &[u8]) -> u32 {
    hash29(plain) | class.bits()
}

/// A 64-byte RC key (`RCKey`: KM_CreateRandomRCKey's sixteen randomMT words).
pub type RcKey = [u8; 64];

/// `func_0062FDD8`'s order: the key compared from its LAST byte down; the greater wins the exchange
/// (rt_udp.c:1694: a received key greater than the held one replaces it).
pub fn key_order(a: &RcKey, b: &RcKey) -> std::cmp::Ordering {
    for i in (0..64).rev() {
        match a[i].cmp(&b[i]) {
            std::cmp::Ordering::Equal => continue,
            o => return o,
        }
    }
    std::cmp::Ordering::Equal
}

fn rc_salty(key: &RcKey, salt: u32) -> [u8; 256] {
    let mut s = [0u8; 256];
    for (i, x) in s.iter_mut().enumerate() {
        *x = !(i as u8);
    }
    let salt = salt.to_le_bytes();
    let (mut i, mut j, mut k) = (0u8, 0u8, 0usize);
    loop {
        j = j.wrapping_add(salt[k]).wrapping_add(s[i as usize]);
        k = (k + 1) & 3;
        s.swap(i as usize, j as usize);
        i = i.wrapping_add(5);
        if i == 0 {
            break;
        }
    }
    j = 0;
    k = 0;
    loop {
        j = j.wrapping_add(key[k]).wrapping_add(s[i as usize]);
        k = (k + 1) & 0x3F;
        s.swap(i as usize, j as usize);
        i = i.wrapping_add(3);
        if i == 0 {
            break;
        }
    }
    s
}

/// RCSaltyInitialize + RCEncrypt (rc.c), in place.
pub fn rc_encrypt(key: &RcKey, salt: u32, data: &mut [u8]) {
    let mut s = rc_salty(key, salt);
    let (mut i, mut j) = (0u8, 0u8);
    for b in data.iter_mut() {
        i = i.wrapping_add(5);
        j = j.wrapping_add(s[i as usize]);
        let t = s[i as usize];
        s.swap(i as usize, j as usize);
        let c = *b;
        j = j.wrapping_add(s[c as usize]);
        let u = s[i as usize];
        *b = c ^ s[u.wrapping_add(t) as usize];
    }
}

/// RCSaltyInitialize + RCDecrypt (rc.c), in place.
pub fn rc_decrypt(key: &RcKey, salt: u32, data: &mut [u8]) {
    let mut s = rc_salty(key, salt);
    let (mut i, mut j) = (0u8, 0u8);
    for b in data.iter_mut() {
        i = i.wrapping_add(5);
        j = j.wrapping_add(s[i as usize]);
        let t = s[i as usize];
        s.swap(i as usize, j as usize);
        let u = s[i as usize];
        *b ^= s[u.wrapping_add(t) as usize];
        j = j.wrapping_add(s[*b as usize]);
    }
}

/// An RSA key pair as rsa.c holds one: two 64-byte little-endian numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPair {
    pub modulus: [u8; 64],
    pub private: [u8; 64],
}

impl KeyPair {
    /// The title's software pair read out of OVL2's image (`read(va, 64)`, e.g. `overlay::Overlay::at`).
    pub fn software(read: impl Fn(u32, usize) -> Option<Vec<u8>>) -> Option<KeyPair> {
        let m = read(SOFTWARE_PUBLIC_VA, 64)?;
        let p = read(SOFTWARE_PRIVATE_VA, 64)?;
        Some(KeyPair { modulus: m.try_into().ok()?, private: p.try_into().ok()? })
    }
}

// ---- 512-bit arithmetic, little-endian u32 words (LargeInt.c's LINT holds 32 words; the products need them) ----

type Big = Vec<u32>;

fn big(b: &[u8; 64]) -> Big {
    (0..16).map(|i| u32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]])).collect()
}

fn bytes(x: &[u32]) -> [u8; 64] {
    let mut out = [0u8; 64];
    for i in 0..16 {
        out[4 * i..4 * i + 4].copy_from_slice(&x.get(i).copied().unwrap_or(0).to_le_bytes());
    }
    out
}

fn ge(a: &[u32], b: &[u32]) -> bool {
    let n = a.len().max(b.len());
    for i in (0..n).rev() {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    true
}

fn sub_in(a: &mut [u32], b: &[u32]) {
    let mut borrow = 0i64;
    for i in 0..a.len() {
        let d = a[i] as i64 - b.get(i).copied().unwrap_or(0) as i64 - borrow;
        borrow = (d < 0) as i64;
        a[i] = d as u32;
    }
}

fn add(a: &[u32], b: &[u32], words: usize) -> Big {
    let mut out = vec![0u32; words];
    let mut carry = 0u64;
    for (i, o) in out.iter_mut().enumerate() {
        let s = a.get(i).copied().unwrap_or(0) as u64 + b.get(i).copied().unwrap_or(0) as u64 + carry;
        *o = s as u32;
        carry = s >> 32;
    }
    out
}

/// a * b mod m (m nonzero), by schoolbook product and binary long division.
fn mulmod(a: &[u32], b: &[u32], m: &[u32]) -> Big {
    let mut p = vec![0u32; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, &y) in b.iter().enumerate() {
            let t = p[i + j] as u64 + x as u64 * y as u64 + carry;
            p[i + j] = t as u32;
            carry = t >> 32;
        }
        p[i + b.len()] = carry as u32;
    }
    let mut r = vec![0u32; m.len() + 1];
    for bit in (0..p.len() * 32).rev() {
        let mut c = (p[bit / 32] >> (bit % 32)) & 1;
        for w in r.iter_mut() {
            let n = (*w >> 31) & 1;
            *w = (*w << 1) | c;
            c = n;
        }
        if ge(&r, m) {
            sub_in(&mut r, m);
        }
    }
    r.truncate(m.len());
    r
}

fn modexp(base: &[u32], exp: &[u32], m: &[u32]) -> Big {
    let mut r: Big = vec![0; m.len()];
    r[0] = 1;
    let mut b = mulmod(base, &[1], m);
    for bit in 0..exp.len() * 32 {
        if (exp[bit / 32] >> (bit % 32)) & 1 == 1 {
            r = mulmod(&r, &b, m);
        }
        b = mulmod(&b, &b, m);
    }
    r
}

/// RSADecrypt(modulus, private, ...) over the whole blocks (rsa.c), then KM_Decrypt's re-check (rt_crypt.c:805):
/// when the hash disagrees, the FIRST block passed through `func_00631008` -- the modulus added back (a block that
/// was not below the modulus came out reduced) -- and hashed again. `None` when neither hash is the trailer's.
pub fn rsa_open(pair: &KeyPair, trailer: u32, data: &[u8]) -> Option<Vec<u8>> {
    let n = big(&pair.modulus);
    let d = big(&pair.private);
    let mut out = data.to_vec();
    for block in out.chunks_exact_mut(64) {
        let c = big(&<[u8; 64]>::try_from(&block[..]).unwrap());
        block.copy_from_slice(&bytes(&modexp(&c, &d, &n)));
    }
    let want = trailer;
    let class = trailer & 0xE000_0000;
    if hash29(&out) | class == want {
        return Some(out);
    }
    if out.len() >= 64 {
        let first = big(out[..64].try_into().unwrap());
        out[..64].copy_from_slice(&bytes(&add(&first, &n, 16)));
        if hash29(&out) | class == want {
            return Some(out);
        }
    }
    None
}

/// RSAEncrypt(modulus, ...) (e = 17) over the whole blocks; the tail as it is.
pub fn rsa_seal(modulus: &[u8; 64], data: &[u8]) -> Vec<u8> {
    let n = big(modulus);
    let mut out = data.to_vec();
    for block in out.chunks_exact_mut(64) {
        let m = big(&<[u8; 64]>::try_from(&block[..]).unwrap());
        block.copy_from_slice(&bytes(&modexp(&m, &[17], &n)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_fips() {
        // FIPS 180-1's "abc"
        let d = sha1(b"abc");
        assert_eq!(d[..4], [0xa9, 0x99, 0x3e, 0x36]);
        assert_eq!(d[16..], [0x9c, 0xd0, 0xd8, 0x9d]);
    }

    #[test]
    fn rc_round_trip() {
        let mut key = [0u8; 64];
        for (i, k) in key.iter_mut().enumerate() {
            *k = (i * 37 + 11) as u8;
        }
        let plain: Vec<u8> = (0..100u8).collect();
        let mut x = plain.clone();
        rc_encrypt(&key, 0x6123_4567, &mut x);
        assert_ne!(x, plain);
        rc_decrypt(&key, 0x6123_4567, &mut x);
        assert_eq!(x, plain);
    }

    #[test]
    fn modexp_small() {
        // 4^13 mod 497 = 445
        assert_eq!(modexp(&[4], &[13], &[497])[0], 445);
    }
}
