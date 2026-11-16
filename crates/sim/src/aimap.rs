//! The mission's AI maps (lane S7): `CAiMaps::ReadMapSet` over `/run/sp/<map>/aimaps.mps` as the
//! decomp reads it (`ai/ai_maps.cpp`, `ai/ai_mapio.cpp`), as far as the cells' centres need: each
//! map's header, its cells (layer 0), its rows' runs and its action table -- `CAiMap::GetCellCenter`
//! (`ai/ai.h`) and `CAiMap::GetCellAction` (`ai/ai_maptable.cpp`).
//!
//! The file: a version word, `AIMAPS_PARAMS` (0x24 bytes: the map count first), then each map's
//! `CAiMap::Read`: its version (19-23), the 0xA4 bytes of its header read over the object, its
//! cells (`m_cellcount` x 8), its rows' runs (`m_ny` x 0xC), the names, actions, links, regions and
//! spores tables, the lines, readers, routes, the extra data, the graph and the further layers.
//! Only the first map is walked to its action table here: what lies past it (the lines, the
//! readers, the routes and the graph) is not read, so the maps after the first are refused
//! ([`AiMaps::map`] answers none for them).
//!
//! `CAiMapLoc` is a word: the map id in bits 0-5, x in 6-18, y (the row, along z) in 19-31 (MW's
//! bit fields from the low end; the port's clang the same).

/// A cell of a map (`CAiMapLoc`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loc {
    pub map: u32,
    pub x: u32,
    pub y: u32,
}

impl Loc {
    pub fn from_word(w: u32) -> Loc {
        Loc {
            map: w & 0x3f,
            x: (w >> 6) & 0x1fff,
            y: w >> 19,
        }
    }
    pub fn word(&self) -> u32 {
        (self.map & 0x3f) | (self.x & 0x1fff) << 6 | (self.y & 0x1fff) << 19
    }
}

/// An action on a cell (`CAiMap::action`, 0x28 bytes): its cell and the side it opens toward
/// (`m_offset`, 8 for none).
#[derive(Clone, Debug)]
pub struct Action {
    pub loc: Loc,
    pub id: u32,
    pub kind: u32,
    pub offset: u32,
}

/// One map: the header's box, size and cell pitch, the cells' words, the rows' runs.
#[derive(Clone, Debug)]
pub struct Map {
    pub version: u32,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub nx: u32,
    pub ny: u32,
    pub dx: f32,
    pub dy: f32,
    pub name: String,
    pub cells: Vec<u32>,
    /// (m_start, m_end, m_index): read_scanlines numbers each run's first cell on from the last
    pub runs: Vec<(u16, u16, i32)>,
    pub actions: Vec<Action>,
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// The eight directions' unit vectors (`CAiMap::GetDirVec`, N to NW: north -z, east +x), the
/// diagonals `0.5f * sqrtf(2.0f)`.
pub fn dir_vec(dir: u32) -> Option<[f32; 3]> {
    let c = 0.5f32 * 2.0f32.sqrt();
    Some(match dir {
        0 => [0.0, 0.0, -1.0],
        1 => [c, 0.0, -c],
        2 => [1.0, 0.0, 0.0],
        3 => [c, 0.0, c],
        4 => [0.0, 0.0, 1.0],
        5 => [-c, 0.0, c],
        6 => [-1.0, 0.0, 0.0],
        7 => [-c, 0.0, -c],
        _ => return None,
    })
}

impl Map {
    /// `CAiMap::Read` up to the action table (versions 21-23: the names as they lie, 0x18 bytes).
    fn read(b: &[u8], mut o: usize) -> Result<Map, String> {
        let version = u32_at(b, o).ok_or("version")?;
        o += 4;
        if !(21..=23).contains(&version) {
            return Err(format!("map version {version} (only 21-23's names are read as they lie)"));
        }
        let h = b.get(o..o + 0xa4).ok_or("header")?;
        o += 0xa4;
        let f = |k: usize| f32::from_le_bytes(h[k..k + 4].try_into().unwrap());
        let w = |k: usize| u32::from_le_bytes(h[k..k + 4].try_into().unwrap());
        let (nx, ny) = (w(0x18), w(0x1c));
        let cellcount = w(0x70);
        let name = h[0x34..0x54]
            .split(|&c| c == 0)
            .next()
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .unwrap_or_default();
        let mut cells = Vec::with_capacity(cellcount as usize);
        for i in 0..cellcount as usize {
            cells.push(u32_at(b, o + 8 * i).ok_or("cells")?);
        }
        o += 8 * cellcount as usize;
        let mut runs = Vec::with_capacity(ny as usize);
        let mut index = 0i32;
        for i in 0..ny as usize {
            let r = b.get(o + 12 * i..o + 12 * i + 12).ok_or("runs")?;
            let s = u16::from_le_bytes([r[0], r[1]]);
            let e = u16::from_le_bytes([r[2], r[3]]);
            runs.push((s, e, index));
            index += e as i32 - s as i32;
        }
        o += 12 * ny as usize;
        if index as u32 != cellcount {
            return Err(format!("the runs count {index} cells, the header {cellcount}"));
        }
        // names: count, 0x18 each
        let n = u32_at(b, o).ok_or("names")? as i32;
        o += 4 + 0x18 * n.max(0) as usize;
        let n = u32_at(b, o).ok_or("actions")? as i32;
        o += 4;
        let mut actions = Vec::new();
        for i in 0..n.max(0) as usize {
            let a = o + 0x28 * i;
            let w4 = u32_at(b, a + 4).ok_or("action")?;
            let w8 = u32_at(b, a + 8).ok_or("action")?;
            actions.push(Action {
                loc: Loc::from_word(u32_at(b, a).ok_or("action")?),
                id: (w4 >> 4) & 0xffff,
                kind: (w4 >> 23) & 0x1f,
                offset: w8 & 0xf,
            });
        }
        Ok(Map {
            version,
            min: [f(0), f(4), f(8)],
            max: [f(0xc), f(0x10), f(0x14)],
            nx,
            ny,
            dx: f(0x20),
            dy: f(0x24),
            name,
            cells,
            runs,
            actions,
        })
    }

    /// `GetCell(loc, 0)`: the run's cell, none off the map.
    pub fn cell(&self, l: Loc) -> Option<u32> {
        if l.y >= self.ny {
            return None;
        }
        let (s, e, i) = self.runs[l.y as usize];
        if l.x >= s as u32 && l.x < e as u32 {
            return self.cells.get((i + (l.x - s as u32) as i32) as usize).copied();
        }
        None
    }

    /// `GetCellAction`: the table walked for the cell (the whole word compared).
    pub fn action(&self, l: Loc) -> Option<&Action> {
        self.actions.iter().find(|a| a.loc == l)
    }

    /// `CAiMap::GetCellCenter`: the corner plus half a cell (x, z), the cell's altitude (the box's
    /// floor plus `m_alt_quant` times its ten bits), moved `s_actionOffset` toward its action's side
    /// when the cell's action bit is set and the table has the action (ValidateCells clears the bit
    /// otherwise).
    pub fn cell_center(&self, l: Loc, action_offset: f32) -> Option<[f32; 3]> {
        let cell = self.cell(l)?;
        let mut c = [0.0f32; 3];
        c[0] = self.min[0] + (l.x as f32 * self.dx + 0.5 * self.dx);
        c[2] = self.min[2] + (l.y as f32 * self.dy + 0.5 * self.dy);
        let quant = 0.000976563f32 * (self.max[1] - self.min[1]);
        c[1] = self.min[1] + quant * ((cell >> 9) & 0x3ff) as f32;
        if cell & 0x80 != 0
            && let Some(a) = self.action(l)
            && let Some(v) = dir_vec(a.offset)
        {
            c[0] += v[0] * action_offset;
            c[1] += v[1] * action_offset;
            c[2] += v[2] * action_offset;
        }
        Some(c)
    }
}

/// The mission's maps (`AiMaps`): the first read, the rest refused.
#[derive(Clone, Debug)]
pub struct AiMaps {
    pub count: u32,
    pub first: Map,
    /// `CAiMap::s_actionOffset` (OVL2 0x65B030)
    pub action_offset: f32,
}

impl AiMaps {
    pub fn parse(b: &[u8], action_offset: f32) -> Result<AiMaps, String> {
        let count = u32_at(b, 4).ok_or("params")?;
        let first = Map::read(b, 0x28)?;
        Ok(AiMaps {
            count,
            first,
            action_offset,
        })
    }

    /// `ReadMapSet("aimaps.mps", "/run/sp/<db>/")` off the files, the action offset off OVL2.
    pub fn load(files: &mut gamez::files::Files, db: &str, zsealetc: &overlay::Overlay) -> Result<AiMaps, String> {
        let dir = if db.starts_with("mp") { "mp" } else { "sp" };
        let b = files.open(&format!("/run/{dir}/{db}/aimaps.mps")).ok_or("no aimaps.mps")?;
        let off = zsealetc.at(0x0065_B030, 4).ok_or("s_actionOffset")?;
        Self::parse(&b, f32::from_le_bytes(off.try_into().unwrap()))
    }

    pub fn map(&self, id: u32) -> Option<&Map> {
        (id == 0).then_some(&self.first)
    }

    /// `CAiMaps::GetCellCenter`.
    pub fn cell_center(&self, l: Loc) -> Option<[f32; 3]> {
        self.map(l.map)?.cell_center(l, self.action_offset)
    }
}
