//! The string tables (`zutil/util_loc.cpp`): `CStringTables::Load(name, lang)` reads
//! `<name>LOC.rdr` out of `RUN\LOCALE\<language>\<name>LOC.zar` (`ReadLocFile`, the ZAR form:
//! `s_useZar` is set), and `CLocTable::Read` turns its first item's list into entries -- the null
//! entry (id 0, "", "") first, then each item's `ID`, `MSG_ID`, `LOCALIZED` (`SCALE` and `OFFSET`
//! are read and dropped) -- sorted by id (`std::sort`) and hashed by name into 17 buckets.

use gamez::files::Files;
use gamez::rdr::{self, Value};
use gamez::zar::Zar;

/// `LANGUAGE` (zsnd_subtitles.h) and `s_languageNames`: the locale directories. The disc ships
/// STATES alone, and the port's `GetLanguage()` answers it.
pub const LANGUAGES: [&str; 9] = ["STATES", "UK", "FRANCE", "GERMANY", "SPAIN", "ITALY", "JAPAN", "KOREA", "TEST"];

/// A `LOCENTRY`: its id, its name (`MSG_ID`) and text (`LOCALIZED`); `None` for a null string
/// (`CSTable::CreateString(0)`: an item without the tag).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: u16,
    pub msgid: Option<Vec<u8>>,
    pub text: Option<Vec<u8>>,
}

/// A `CLocTable`.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub name: String,
    /// `m_maxId`.
    pub max_id: i32,
    /// `m_entries`, sorted by id.
    pub entries: Vec<Entry>,
    /// `m_hash`: each bucket's entries (indices into `entries`) in push order.
    pub hash: Vec<Vec<usize>>,
}

/// `HashName`: the first and middle bytes summed (as `char`s: signed), modulo 17 by sign.
pub fn hash_name(name: &[u8]) -> usize {
    let c = |i: usize| name.get(i).map_or(0, |&b| b as i8 as i32);
    let h = c(0) + c(name.len() / 2);
    (if h < 0 { -h % 17 } else { h % 17 }) as usize
}

impl Table {
    /// `CLocTable::Read(name, rdr)`. The entries vector is reserved to the list's count + 1 and
    /// `Add` keeps an entry only while there is room: every item of the list fits.
    pub fn read(name: &str, rdr: &Value) -> Table {
        let mut entries = vec![Entry {
            id: 0,
            msgid: Some(vec![]),
            text: Some(vec![]),
        }];
        let mut max_id = -1i32;
        max_id = max_id.max(0);
        let list = rdr.item(0);
        let n = list.map_or(0, Value::count);
        for j in 0..n {
            let item = &list.unwrap().items()[j];
            let mut id = [0i32];
            rdr::find_int(item, b"ID", &mut id);
            let msgid = findstring(item, b"MSG_ID");
            let text = findstring(item, b"LOCALIZED");
            max_id = max_id.max(id[0]);
            entries.push(Entry {
                id: id[0] as u16,
                msgid: msgid.map(<[u8]>::to_vec),
                text: text.map(<[u8]>::to_vec),
            });
        }
        // std::sort by id: no two ids are equal on the disc (tests/oracle.rs), where a stable sort
        // and MSL's agree
        entries.sort_by_key(|e| e.id);
        let mut hash = vec![vec![]; 17];
        for (i, e) in entries.iter().enumerate() {
            hash[hash_name(e.msgid.as_deref().unwrap_or(b""))].push(i);
        }
        Table {
            name: name.to_string(),
            max_id,
            entries,
            hash,
        }
    }

    /// `CLocTable::Find(int)` (without its `m_last` cache, which only shortens the walk): 0 or
    /// past the largest id nothing; an id not past the first entry's answers the first entry.
    pub fn find_id(&self, id: i32) -> Option<&Entry> {
        if id <= 0 || id > self.max_id {
            return None;
        }
        if self.entries[0].id as i32 >= id {
            return Some(&self.entries[0]);
        }
        self.entries.iter().find(|e| e.id as i32 == id)
    }

    /// `CLocTable::Find(const char *)`: a message id (it starts with '_') in its bucket.
    pub fn find_name(&self, name: &[u8]) -> Option<&Entry> {
        if name.first() != Some(&b'_') {
            return None;
        }
        self.hash[hash_name(name)]
            .iter()
            .map(|&i| &self.entries[i])
            .find(|e| e.msgid.as_deref() == Some(name))
    }
}

/// `zrdr_findstring`: the tag's string, or an array's first item's.
fn findstring<'a>(rdr: &'a Value, tag: &[u8]) -> Option<&'a [u8]> {
    let t = rdr::findtag(rdr, tag)?.value()?;
    if t.ty == rdr::STRING {
        return t.string();
    }
    if t.ty == rdr::ARRAY {
        return t.item(0).and_then(Value::string);
    }
    None
}

/// `ReadLocFile` + `CLocTable::Read`: the table `name` in `lang` (an index into [`LANGUAGES`]),
/// `None` where the game makes no table (no archive, no such file).
pub fn load(files: &mut Files, name: &str, lang: usize) -> Option<Table> {
    let dir = LANGUAGES.get(lang)?;
    let zar = Zar::open(&files.open(&format!("run/locale/{dir}/{name}loc.zar"))?, 0, 1)?;
    let key = zar.root.find(format!("{name}LOC.rdr").as_bytes())?;
    let rdr = rdr::create(zar.fetch(key)?)?;
    Some(Table::read(name, &rdr))
}

/// `CStringTables`: the loaded tables in load order.
#[derive(Default)]
pub struct Tables {
    pub tables: Vec<Table>,
}

impl Tables {
    /// `CStringTables::Load`: once per name.
    pub fn load(&mut self, files: &mut Files, name: &str, lang: usize) {
        if self.tables.iter().any(|t| t.name == name) {
            return;
        }
        if let Some(t) = load(files, name, lang) {
            self.tables.push(t);
        }
    }

    /// `CStringTables::GetString(id, 0)`: the text, or "(UNLOCALIZED)".
    pub fn string(&self, id: i32) -> &[u8] {
        self.tables
            .iter()
            .find_map(|t| t.find_id(id))
            .and_then(|e| e.text.as_deref())
            .unwrap_or(b"(UNLOCALIZED)")
    }

    /// `CStringTables::GetId(name, 0)`.
    pub fn id(&self, name: &[u8]) -> u16 {
        self.tables.iter().find_map(|t| t.find_name(name)).map_or(0, |e| e.id)
    }
}
