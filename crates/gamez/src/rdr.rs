//! The .rdr reader: `CRdrFile::Create` (zrdr/zrdr_file.cpp) over a packed buffer,
//! and the finders of zrdr_main.cpp.
//!
//! A packed file is a 12-byte header -- u16 version (the reader's, 1), u16 flags
//! (bit 0: already resolved), u32 the string table's size, i32 the root value's
//! offset -- the strings from byte 12, and 8-byte values: a type byte, a flags
//! byte (isclone, packed, nofree in bits 0-2), a u16 length (an array's count),
//! and a word. `_resolveB` makes the words pointers: an array's word is an offset
//! from the ROOT value (not the buffer) to its first item, a string's an offset
//! into the table -- and a negative one makes the value the integer 0.
//!
//! The file itself is a value too (`CRdrFile` derives from `_zrdr`): type array,
//! flags 0, the root's count and the root's items.
//!
//! Where the game's code would read memory the buffer does not describe, this
//! refuses ([`create`] answers `None`) instead of guessing: a value outside the
//! buffer, a string with no NUL, a string or array slot the resolve reaches twice
//! (`_resolveB` would adjust it twice), an item no resolving walk reaches (a
//! `nofree` array -- the packer's alias of another array's items, `_resolveB`
//! does not descend into it -- whose owner is missing), a buffer already
//! resolved, a root that is not an array. None occurs on the disc
//! (`tests/oracle.rs` reads every .rdr there).

pub const INTEGER: u8 = 1;
pub const REAL: u8 = 2;
pub const STRING: u8 = 3;
pub const ARRAY: u8 = 4;

/// The reader's version, the u16 a packed file starts with (`data_003DFF58`).
pub const VERSION: u16 = 1;

/// A `_zrdr`.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub ty: u8,
    /// isclone | packed << 1 | nofree << 2
    pub flags: u8,
    pub length: u16,
    pub data: Data,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    /// An integer's, a real's (its bits) or an unknown type's word.
    Word(u32),
    /// A string's bytes, no NUL.
    Str(Vec<u8>),
    Array(Vec<Value>),
}

impl Value {
    pub fn is_array(&self) -> bool {
        self.ty == ARRAY
    }
    pub fn is_number(&self) -> bool {
        self.ty == INTEGER || self.ty == REAL
    }
    /// `Count()`: an array's items, 0 for anything else.
    pub fn count(&self) -> usize {
        match &self.data {
            Data::Array(v) if self.ty == ARRAY => v.len(),
            _ => 0,
        }
    }
    pub fn items(&self) -> &[Value] {
        match &self.data {
            Data::Array(v) if self.ty == ARRAY => v,
            _ => &[],
        }
    }
    pub fn item(&self, i: usize) -> Option<&Value> {
        self.items().get(i)
    }
    fn word(&self) -> u32 {
        match self.data {
            Data::Word(w) => w,
            _ => 0,
        }
    }
    /// `String()`: a string's bytes, or none.
    pub fn string(&self) -> Option<&[u8]> {
        match &self.data {
            Data::Str(s) if self.ty == STRING => Some(s),
            _ => None,
        }
    }
    /// `Real()`: a real, an integer converted, else 0.
    pub fn real(&self) -> f32 {
        match self.ty {
            REAL => f32::from_bits(self.word()),
            INTEGER => self.word() as i32 as f32,
            _ => 0.0,
        }
    }
    /// `Int()`: an integer, a real truncated, else 0. (A real out of i32's range
    /// saturates here; the EE's cvt.w.s saturates by sign too, the host oracle's
    /// cvttss2si gives i32::MIN -- no .rdr on the disc holds one.)
    pub fn int(&self) -> i32 {
        match self.ty {
            INTEGER => self.word() as i32,
            REAL => f32::from_bits(self.word()) as i32,
            _ => 0,
        }
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// `_resolveB`'s walk, without writing: the item slots it resolves, each once.
/// A `nofree` array's items are not walked (they alias another array's, which
/// resolves them); a slot reached twice that holds a string or an array would be
/// adjusted twice, and refuses.
fn resolved(buf: &[u8], root: usize, at: usize, set: &mut std::collections::HashSet<usize>, depth: u32) -> Option<()> {
    if depth > 256 {
        return None;
    }
    let ty = *buf.get(at)?;
    if ty != ARRAY || buf.get(at + 1)? & 4 != 0 {
        return Some(());
    }
    let length = u16_at(buf, at + 2)? as usize;
    let first = (root as i64 + u32_at(buf, at + 4)? as i32 as i64) as usize;
    for i in 0..length {
        let it = first.checked_add(8 * i)?;
        let t = *buf.get(it)?;
        if !set.insert(it) && (t == ARRAY || t == STRING) {
            return None;
        }
        resolved(buf, root, it, set, depth + 1)?;
    }
    Some(())
}

struct Builder<'a> {
    buf: &'a [u8],
    root: usize,
    strings: usize,
    set: std::collections::HashSet<usize>,
}

impl Builder<'_> {
    /// The value at `at` as the game reads it after the resolve: every item must
    /// be a slot the resolve reached (else its word is still an offset).
    fn value(&self, at: usize, depth: u32) -> Option<Value> {
        if depth > 256 {
            return None;
        }
        let b = self.buf;
        let ty = *b.get(at)?;
        let flags = b.get(at + 1)? & 7;
        let length = u16_at(b, at + 2)?;
        let word = u32_at(b, at + 4)?;
        Some(match ty {
            ARRAY => {
                let first = (self.root as i64 + word as i32 as i64) as usize;
                let mut items = Vec::with_capacity(length as usize);
                for i in 0..length as usize {
                    let it = first.checked_add(8 * i)?;
                    if !self.set.contains(&it) {
                        return None;
                    }
                    items.push(self.value(it, depth + 1)?);
                }
                Value {
                    ty,
                    flags,
                    length,
                    data: Data::Array(items),
                }
            }
            STRING if (word as i32) < 0 => Value {
                ty: INTEGER,
                flags,
                length,
                data: Data::Word(0),
            },
            STRING => {
                let s = self.strings.checked_add(word as usize)?;
                let end = s + b.get(s..)?.iter().position(|&c| c == 0)?;
                Value {
                    ty,
                    flags,
                    length,
                    data: Data::Str(b[s..end].to_vec()),
                }
            }
            _ => Value {
                ty,
                flags,
                length,
                data: Data::Word(word),
            },
        })
    }
}

/// `CRdrFile::Create(buf, size, 0)`: the file's value, or `None` where the game
/// would refuse (a version not the reader's) or this cannot follow it (above).
pub fn create(buf: &[u8]) -> Option<Value> {
    if u16_at(buf, 0)? != VERSION {
        return None;
    }
    if u16_at(buf, 2)? & 1 != 0 {
        return None; // already resolved: its words are the console's pointers
    }
    let root = u32_at(buf, 8)? as i32;
    if root < 0 {
        return None;
    }
    let root = root as usize;
    let mut set = Default::default();
    resolved(buf, root, root, &mut set, 0)?;
    let b = Builder {
        buf,
        root,
        strings: 12,
        set,
    };
    let v = b.value(root, 0)?;
    if v.ty != ARRAY {
        return None;
    }
    Some(Value {
        ty: ARRAY,
        flags: 0,
        length: v.length,
        data: v.data,
    })
}

/// What a finder found: the value after the tag, or the slot past the array's end
/// (the tag was the array's last item -- `&array[i + 1]`, which the game reads
/// anyway: the next 8 bytes of whatever the array was packed beside).
#[derive(Debug, PartialEq)]
pub enum Found<'a> {
    Value(&'a Value),
    PastEnd,
}

impl<'a> Found<'a> {
    pub fn value(&self) -> Option<&'a Value> {
        match self {
            Found::Value(v) => Some(v),
            Found::PastEnd => None,
        }
    }
}

/// `zrdr_findtag_startidx`: depth first, every item a candidate; an array is
/// searched, a string equal to the tag answers the item after it.
pub fn findtag_from<'a>(rdr: &'a Value, tag: &[u8], start: usize) -> Option<Found<'a>> {
    if rdr.ty != ARRAY {
        return None;
    }
    let items = rdr.items();
    for i in start..items.len() {
        let item = &items[i];
        if item.ty == ARRAY {
            if let Some(f) = findtag_from(item, tag, 0) {
                return Some(f);
            }
        } else if item.string() == Some(tag) {
            return Some(items.get(i + 1).map_or(Found::PastEnd, Found::Value));
        }
    }
    None
}

/// `zrdr_findtag`.
pub fn findtag<'a>(rdr: &'a Value, tag: &[u8]) -> Option<Found<'a>> {
    findtag_from(rdr, tag, 0)
}

/// `zrdr_findtag` applied tag by tag (the oracle's op 3 path); a past-the-end
/// result in the middle of a path ends it as the game's next walk would not.
pub fn find_path<'a>(rdr: &'a Value, tags: &[&[u8]]) -> Option<Found<'a>> {
    let mut v = Found::Value(rdr);
    for t in tags {
        v = findtag(v.value()?, t)?;
    }
    Some(v)
}

/// `zrdr_toINT`: an array of at least `out.len()` items, each `Int()`.
pub fn to_int(rdr: Option<&Value>, out: &mut [i32]) -> bool {
    match rdr {
        Some(v) if v.ty == ARRAY && v.count() >= out.len() => {
            for (o, it) in out.iter_mut().zip(v.items()) {
                *o = it.int();
            }
            true
        }
        _ => false,
    }
}

/// `zrdr_toREAL`.
pub fn to_real(rdr: Option<&Value>, out: &mut [f32]) -> bool {
    match rdr {
        Some(v) if v.ty == ARRAY && v.count() >= out.len() => {
            for (o, it) in out.iter_mut().zip(v.items()) {
                *o = it.real();
            }
            true
        }
        _ => false,
    }
}

/// `zrdr_tobool`: "true"/"on", "false"/"off" (any case), or a number; an
/// array's first item. `None` where the game leaves its output alone.
pub fn to_bool(rdr: Option<&Value>) -> Option<bool> {
    let mut v = rdr?;
    if v.ty == ARRAY && v.count() > 0 {
        v = &v.items()[0];
    }
    if let Some(s) = v.string() {
        if s.eq_ignore_ascii_case(b"true") || s.eq_ignore_ascii_case(b"on") {
            return Some(true);
        }
        if s.eq_ignore_ascii_case(b"false") || s.eq_ignore_ascii_case(b"off") {
            return Some(false);
        }
        return None;
    }
    v.is_number().then(|| v.int() != 0)
}

/// `zrdr_findSTRING`: the tag's string (an array's first item); an integer 0 is
/// found as no string (`Some(None)`).
pub fn find_string<'a>(rdr: &'a Value, tag: &[u8]) -> Option<Option<&'a [u8]>> {
    let mut t = findtag(rdr, tag)?.value()?;
    if t.ty == ARRAY && t.count() > 0 {
        t = &t.items()[0];
    }
    if t.ty == INTEGER && t.int() == 0 {
        return Some(None);
    }
    t.string().map(Some)
}

/// `zrdr_findint`.
pub fn find_int(rdr: &Value, tag: &[u8], out: &mut [i32]) -> bool {
    to_int(findtag(rdr, tag).and_then(|f| f.value()), out)
}

/// `zrdr_finduint`: `zrdr_toINT`'s integers read unsigned.
pub fn find_uint(rdr: &Value, tag: &[u8], out: &mut [u32]) -> bool {
    let mut v = vec![0i32; out.len()];
    let ok = find_int(rdr, tag, &mut v);
    if ok {
        for (o, x) in out.iter_mut().zip(v) {
            *o = x as u32;
        }
    }
    ok
}

/// `zrdr_findreal`.
pub fn find_real(rdr: &Value, tag: &[u8], out: &mut [f32]) -> bool {
    to_real(findtag(rdr, tag).and_then(|f| f.value()), out)
}

/// `zrdr_findbool`.
pub fn find_bool(rdr: &Value, tag: &[u8]) -> Option<bool> {
    to_bool(findtag(rdr, tag).and_then(|f| f.value()))
}

/// `zrdr_findPNT3D`: three reals.
pub fn find_pnt3d(rdr: &Value, tag: &[u8]) -> Option<[f32; 3]> {
    let mut p = [0f32; 3];
    find_real(rdr, tag, &mut p).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A packed file: the header, `strings`, then `values` (8 bytes each) with
    /// the root the first; array words are offsets from the root.
    fn packed(strings: &[u8], values: &[(u8, u8, u16, u32)]) -> Vec<u8> {
        let root = 12 + strings.len() as u32;
        let mut b = VERSION.to_le_bytes().to_vec();
        b.extend(0u16.to_le_bytes());
        b.extend((strings.len() as u32).to_le_bytes());
        b.extend(root.to_le_bytes());
        b.extend(strings);
        for &(t, f, n, w) in values {
            b.extend([t, f]);
            b.extend(n.to_le_bytes());
            b.extend(w.to_le_bytes());
        }
        b
    }

    #[test]
    fn reads_tags_and_values() {
        // root [ "a" 5 ]
        let b = packed(b"a\0", &[(ARRAY, 0, 2, 8), (STRING, 0, 0, 0), (INTEGER, 0, 0, 5)]);
        let t = create(&b).unwrap();
        assert_eq!(t.count(), 2);
        assert_eq!(findtag(&t, b"a"), Some(Found::Value(&t.items()[1])));
        let mut v = [0];
        assert!(!find_int(&t, b"a", &mut v)); // toINT wants an array
        assert_eq!(find_bool(&t, b"a"), Some(true));
    }

    #[test]
    fn a_tag_last_in_its_array_is_past_the_end() {
        let b = packed(b"a\0", &[(ARRAY, 0, 1, 8), (STRING, 0, 0, 0)]);
        assert_eq!(findtag(&create(&b).unwrap(), b"a"), Some(Found::PastEnd));
    }

    #[test]
    fn a_negative_string_offset_is_the_integer_0() {
        let b = packed(b"", &[(ARRAY, 0, 1, 8), (STRING, 0, 0, u32::MAX)]);
        let t = create(&b).unwrap();
        assert_eq!((t.items()[0].ty, t.items()[0].int()), (INTEGER, 0));
    }

    #[test]
    fn a_nofree_alias_reads_its_owners_items() {
        // root [ [x] alias-of-[x] ]; the owner first
        let b = packed(b"x\0", &[(ARRAY, 0, 2, 8), (ARRAY, 0, 1, 24), (ARRAY, 4, 1, 24), (STRING, 0, 0, 0)]);
        let t = create(&b).unwrap();
        assert_eq!(t.items()[0].items(), t.items()[1].items());
        assert_eq!(t.items()[1].flags, 4);
    }

    #[test]
    fn refuses_what_the_game_would_misread() {
        // a nofree alias with no owner: its item is never resolved
        assert!(create(&packed(b"x\0", &[(ARRAY, 0, 1, 8), (ARRAY, 4, 1, 16), (STRING, 0, 0, 0)])).is_none());
        // a string slot two arrays share: resolved twice
        assert!(
            create(&packed(
                b"x\0",
                &[(ARRAY, 0, 2, 8), (ARRAY, 0, 1, 24), (ARRAY, 0, 1, 24), (STRING, 0, 0, 0)]
            ))
            .is_none()
        );
        // another version, an already-resolved buffer, a string with no NUL
        let mut b = packed(b"", &[(ARRAY, 0, 0, 8)]);
        b[0] = 2;
        assert!(create(&b).is_none());
        let mut b = packed(b"", &[(ARRAY, 0, 0, 8)]);
        b[2] = 1;
        assert!(create(&b).is_none());
        let mut b = packed(b"", &[(ARRAY, 0, 1, 8), (STRING, 0, 0, 16)]);
        b.push(b'y'); // the string at the buffer's last byte, unterminated
        assert!(create(&b).is_none());
    }
}
