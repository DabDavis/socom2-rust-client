//! The ZAR archive: `CZAR::Open` / `ReadDirectory` (zar/zar_main.cpp), `CKey::Read`
//! and `FindKey` (zar_key.cpp), `CZAR::Fetch` (zar_search.cpp).
//!
//! A ZAR (and a map's .zed, the same container) starts with its directory: the
//! 0x64-byte TAIL (flags, key_count, stable_size, stable_ofs, padded at 0x10, the
//! data's size at 0x54, version 0x20002 at 0x60), the string table (stable_size
//! bytes), the keys -- key_count 16-byte records (name, offset, size, child count)
//! in preorder, the first the root's -- then padding to the TAIL's `padded`, then
//! the data. A key's name is its record's word less `stable_ofs`, an offset into
//! the table. The root is named "ROOT" with size and offset 0 whatever its record
//! says.
//!
//! Opened without mode 0x20 (every caller here) the data is read into a buffer
//! and the keys' offsets count from its start (`m_data_start` 0); with 0x20 they
//! count from the file's start, `m_data_start` the data's offset there.
//!
//! `dir` is not checked against anything: the game records it as the archive's
//! `appversion`. `padded` (Open's argument) is not what pads the directory either:
//! the TAIL's own word is.

pub const TAIL_SIZE: usize = 0x64;
pub const TAIL_VERSION: u32 = 0x20002;
/// Mode bit 0x20: the data stays in the file.
pub const MODE_IN_FILE: u32 = 0x20;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Key {
    /// `None` only if the game's pointer would be null (never, from a file).
    pub name: Option<Vec<u8>>,
    pub size: i32,
    pub offset: i32,
    pub children: Vec<Key>,
}

impl Key {
    /// `CKey::FindKey`: a child whose name equals `name` ignoring ASCII case, and
    /// whose size is not -1 (a deleted key's).
    pub fn find(&self, name: &[u8]) -> Option<&Key> {
        self.children
            .iter()
            .find(|k| k.size != -1 && k.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(name)))
    }

    /// The oracle's own path walk (ops 6, 7): exact names, first match, deleted keys included.
    pub fn path(&self, names: &[&[u8]]) -> Option<&Key> {
        let mut k = self;
        for n in names {
            k = k.children.iter().find(|c| c.name.as_deref() == Some(*n))?;
        }
        Some(k)
    }

    pub fn name_str(&self) -> String {
        self.name
            .as_deref()
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default()
    }
}

/// What `CZAR::Fetch(key, buf, size)` did.
#[derive(Debug, PartialEq)]
pub enum Fetched<'a> {
    Failed,
    Unread,
    Read(&'a [u8]),
}

#[derive(Clone, Debug)]
pub struct Zar {
    pub tail: [u8; TAIL_SIZE],
    pub root: Key,
    /// `m_data_start`: what keys' offsets are added to before the seek.
    pub data_start: i32,
    /// What `m_pFile` reads: the data buffer, or (mode 0x20, or no data) the whole file.
    src: Vec<u8>,
    buffered: bool,
}

fn w(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

struct Records<'a> {
    keys: &'a [u8],
    at: usize,
    table: &'a [u8],
    stable_ofs: i32,
    left: usize,
}

impl Records<'_> {
    /// `CKey::Read`: the record, then `count` children each read in turn.
    fn read(&mut self, root: bool, depth: u32) -> Option<Key> {
        if depth > 256 || self.left == 0 {
            return None;
        }
        self.left -= 1;
        let rec = self.keys.get(self.at..self.at + 16)?; // CBufferIO: a short read leaves stale words
        self.at += 16;
        let (name, offset, size, count) = (w(rec, 0)?, w(rec, 4)?, w(rec, 8)?, w(rec, 12)?);
        let mut key = if root {
            Key {
                name: Some(b"ROOT".to_vec()),
                size: 0,
                offset: 0,
                children: vec![],
            }
        } else {
            let s = usize::try_from(name.wrapping_sub(self.stable_ofs)).ok()?;
            let rest = self.table.get(s..)?;
            let end = rest.iter().position(|&c| c == 0)?;
            Key {
                name: Some(rest[..end].to_vec()),
                size,
                offset,
                children: vec![],
            }
        };
        for _ in 0..count.max(0) {
            let k = self.read(false, depth + 1)?;
            key.children.push(k);
        }
        Some(key)
    }
}

impl Zar {
    /// `CZAR::Open(name, dir, mode, padded, false)` over the file's bytes: `None`
    /// where the game's open fails (a TAIL not version 0x20002, a short TAIL) or
    /// where this cannot follow it (a name outside the table, records past the
    /// directory, a TAIL `padded` of 0 -- the game divides by it).
    pub fn open(file: &[u8], _dir: i32, mode: u32) -> Option<Zar> {
        if file.is_empty() {
            // ReadDirectory's new archive: an empty directory, the file (empty) read
            return Some(Zar {
                tail: [0; TAIL_SIZE],
                root: Key {
                    name: Some(b"ROOT".to_vec()),
                    ..Default::default()
                },
                data_start: 0,
                src: vec![],
                buffered: false,
            });
        }
        let tail: [u8; TAIL_SIZE] = file.get(..TAIL_SIZE)?.try_into().ok()?;
        if w(&tail, 0x60)? as u32 != TAIL_VERSION {
            return None;
        }
        let key_count = w(&tail, 4)?;
        let stable_size = w(&tail, 8)?;
        let stable_ofs = w(&tail, 0xC)?;
        let padded = w(&tail, 0x10)?;
        let data_size = w(&tail, 0x54)?;
        if stable_size < 0 || key_count < 0 || padded <= 0 || data_size < 0 {
            return None;
        }
        let table = file.get(TAIL_SIZE..TAIL_SIZE + stable_size as usize)?;
        let bytes = key_count as usize * 16;
        let kstart = TAIL_SIZE + stable_size as usize;
        let keys = file.get(kstart..(kstart + bytes).min(file.len()))?;
        let mut rec = Records {
            keys,
            at: 0,
            table,
            stable_ofs,
            left: key_count as usize,
        };
        let root = rec.read(true, 0)?;
        let total = bytes as i64 + stable_size as i64 + 100;
        let rem = total % padded as i64;
        let pad = if rem != 0 { padded as i64 - rem } else { 0 };
        let start = (pad + total) as usize;
        if mode & MODE_IN_FILE != 0 || data_size == 0 {
            let data_start = if mode & MODE_IN_FILE != 0 { start as i32 } else { 0 };
            return Some(Zar {
                tail,
                root,
                data_start,
                src: file.to_vec(),
                buffered: false,
            });
        }
        // the data read into a buffer of data_size (a short file leaves its end unread)
        let mut src = vec![0u8; data_size as usize];
        if let Some(d) = file.get(start.min(file.len())..) {
            let n = d.len().min(src.len());
            src[..n].copy_from_slice(&d[..n]);
        }
        Some(Zar {
            tail,
            root,
            data_start: 0,
            src,
            buffered: true,
        })
    }

    /// The TAIL's word at `at`.
    pub fn tail_word(&self, at: usize) -> i32 {
        w(&self.tail, at).unwrap_or(0)
    }

    /// Whether the data is a buffer (`m_pFile` a CBufferIO: opened without mode
    /// 0x20, the TAIL naming data). `FetchLIP` needs it.
    pub fn in_buffer(&self) -> bool {
        self.buffered
    }

    /// What `m_pFile` reads: the data buffer (see [`Zar::in_buffer`]) or the file.
    pub fn data(&self) -> &[u8] {
        &self.src
    }

    /// `CZAR::Fetch(key, buf, size, 0)`, the general form: `Failed` where it
    /// answers false; `Unread` where it answers true without reading (the key
    /// holds fewer than `size` bytes: the seek succeeded, the read is skipped).
    pub fn fetch_size(&self, key: &Key, size: usize) -> Fetched<'_> {
        if key.size == 0 {
            return Fetched::Failed;
        }
        let pos = self.data_start as i64 + key.offset as i64;
        if pos < 0 || pos > self.src.len() as i64 {
            return Fetched::Failed;
        }
        if size as i64 > key.size as i64 {
            return Fetched::Unread;
        }
        match self.src.get(pos as usize..pos as usize + size) {
            Some(b) => Fetched::Read(b),
            None => Fetched::Failed,
        }
    }

    /// `CZAR::FetchLIP(key, &p)`: the key's data in place, as the position in
    /// [`Zar::data`] the pointer would hold, or `None` where it answers false (a
    /// size of 0, a seek outside the buffer, nothing left to read). `None` too for
    /// an archive whose data is not a buffer: the game's cast gives a null CBufferIO.
    pub fn fetch_lip(&self, key: &Key) -> Option<usize> {
        if !self.in_buffer() || key.size == 0 {
            return None;
        }
        let pos = usize::try_from(key.offset).ok()?;
        (pos < self.src.len()).then_some(pos)
    }

    /// `CZAR::Fetch(key, buf, key->m_size, 0)`: the key's bytes, or `None` where
    /// the game's fetch answers false (a size of 0, a seek outside the data, a
    /// short read).
    pub fn fetch(&self, key: &Key) -> Option<&[u8]> {
        if key.size == 0 {
            return None;
        }
        let pos = self.data_start as i64 + key.offset as i64;
        if pos < 0 || pos > self.src.len() as i64 {
            return None;
        }
        let pos = pos as usize;
        let size = usize::try_from(key.size).ok()?;
        self.src.get(pos..pos.checked_add(size)?)
    }
}
