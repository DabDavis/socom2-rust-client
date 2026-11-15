//! A map's .zdb package: `CPackage` (zutil/util_main.cpp). A 0xA0-byte header
//! (the entry count at 0x98, the first entry at 0xA0) and `count` 0x5C-byte
//! entries: a 0x40-byte name at 4, the file's offset in the package at 0x44, its
//! size at 0x48. While one is mounted `CFileIO::Open` finds files in it by name,
//! ignoring case (`CPackage::Find`), and nowhere else ([`crate::files`]).

pub const HEADER: usize = 0xA0;
pub const ENTRY: usize = 0x5C;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The name's bytes up to its NUL (all 0x40 when it has none).
    pub name: Vec<u8>,
    pub offset: i32,
    pub size: i32,
}

#[derive(Clone, Debug)]
pub struct Package {
    pub entries: Vec<Entry>,
}

fn w(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

impl Package {
    /// `CPackage::Open`'s directory: `None` for a file too short to hold it.
    pub fn parse(file: &[u8]) -> Option<Package> {
        let count = w(file, 0x98)? as u32 as usize;
        let mut entries = Vec::with_capacity(count.min(4096));
        for i in 0..count {
            let e = file.get(HEADER - ENTRY + ENTRY * (i + 1)..)?.get(..ENTRY)?;
            let raw = &e[4..0x44];
            let name = raw[..raw.iter().position(|&c| c == 0).unwrap_or(0x40)].to_vec();
            entries.push(Entry {
                name,
                offset: w(e, 0x44)?,
                size: w(e, 0x48)?,
            });
        }
        Some(Package { entries })
    }

    /// `CPackage::Find`.
    pub fn find(&self, name: &[u8]) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name.eq_ignore_ascii_case(name))
    }
}
