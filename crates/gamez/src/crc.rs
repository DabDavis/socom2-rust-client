//! `CRC32String` (zutil/util_crc.cpp): the reflected CRC-32 (zlib's) of a C
//! string -- up to its first NUL, as `strlen` measures it. The sound cues' hash.

const fn table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

static TABLE: [u32; 256] = table();

/// The game's hash of `text`; bytes after a NUL are not hashed (the game never sees them).
pub fn crc32_string(text: &[u8]) -> u32 {
    let len = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    let mut crc = 0xFFFF_FFFFu32;
    for &b in &text[..len] {
        crc = (crc >> 8) ^ TABLE[((crc & 0xFF) as u8 ^ b) as usize];
    }
    !crc
}

#[cfg(test)]
mod tests {
    #[test]
    fn check_value() {
        assert_eq!(super::crc32_string(b"123456789"), 0xCBF4_3926);
        assert_eq!(super::crc32_string(b""), 0);
        assert_eq!(super::crc32_string(b"ab\0cd"), super::crc32_string(b"ab"));
    }
}
