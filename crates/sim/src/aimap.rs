//! The mission's AI maps (lane S7): `CAiMaps::ReadMapSet` over `/run/sp/<map>/aimaps.mps` as the
//! decomp reads it (`ai/ai_maps.cpp`, `ai/ai_mapio.cpp`), as far as the cells' centres need: each
//! map's header, its cells (layer 0), its rows' runs and its action table -- `CAiMap::GetCellCenter`
//! (`ai/ai.h`) and `CAiMap::GetCellAction` (`ai/ai_maptable.cpp`).
//!
//! The file: a version word, `AIMAPS_PARAMS` (0x24 bytes: the map count first), then each map's
//! `CAiMap::Read`: its version (19-23), the 0xA4 bytes of its header read over the object, its
//! cells (`m_cellcount` x 8), its rows' runs (`m_ny` x 0xC), the names, actions, links, regions and
//! spores tables, the lines, readers, routes, the extra data, the graph and the further layers.
//! Lane M11: every map is read whole (`CAiMap::read_v21`-`read_v23`: the tables past the actions
//! kept for the regions, the rest stepped over as the readers size them -- the readers' packed
//! scripts by their `m_bytes`, the graph by its block's size, a layer's cells unless a version-22
//! map marks it empty), then the set's graph and spores (`ReadMapSet`); the file must end there,
//! the check that each table was sized right ([`AiMaps::parse`] refuses otherwise). On it
//! `CAiMaps::GetLocation` over the maps (the seam's second walk) and the regions
//! (`CAiMap::region`, `GetRegion`, `Contains`) for ai::INREGION.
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
    /// (lane ai9) m_direction (4 bits, 8 for none: the A* search's door test), m_state (3 bits, the
    /// file's: _reset_cell zeroes it at load, a door's opening sets it at run time), m_type_invalid
    pub direction: u32,
    pub state: u32,
    pub type_invalid: bool,
}

/// A rectangle of cells, named and typed (`CAiMap::region`, 0x1C bytes): its corner cell, its
/// width and height in cells, its type (5 bits) and whether the line map hides it.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub loc: Loc,
    pub dx: u32,
    pub dy: u32,
    pub kind: u32,
    pub nodisplay: bool,
    pub name: String,
}

impl Region {
    /// `region::Contains`: the same map, and the cell inside the rectangle.
    pub fn contains(&self, l: Loc) -> bool {
        if l.map != self.loc.map {
            return false;
        }
        let dx = l.x as i32 - self.loc.x as i32;
        let dy = l.y as i32 - self.loc.y as i32;
        dx >= 0 && dx < self.dx as i32 && dy >= 0 && dy < self.dy as i32
    }
}

/// (lane n50) A reader (`CAiMap::reader`, 0x10 in the file: the cell, the script's pointer, the flags, the bytes).
#[derive(Clone, Debug)]
pub struct Reader {
    pub loc: Loc,
    pub flags: u32,
    pub script: Option<gamez::rdr::Value>,
}

/// (lane n50) The cells' route flags (`CAiCell::m_rtflag`) a FloodFill left set: its reset walks the region
/// `region::Union` grew, which stops at the marked cells' right-most column and bottom-most row (Union grows only
/// to make the cell the EXCLUSIVE edge; ForEachCell walks `x < x + dx`), so those flags stay set for the run and
/// every later flood steps around them. Only ValidateCells (the load) clears them. Shared state, so behind a lock
/// (the maps are read through `&`).
#[derive(Debug, Default)]
pub struct RtFlags(pub std::sync::Mutex<std::collections::HashSet<(u32, u32)>>);

impl Clone for RtFlags {
    fn clone(&self) -> Self {
        RtFlags(std::sync::Mutex::new(self.0.lock().unwrap().clone()))
    }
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
    /// m_idx, m_idy: the inverse pitches (the file's own, not recomputed)
    pub idx: f32,
    pub idy: f32,
    /// this map's index in the set (`m_mapid`)
    pub id: u32,
    pub name: String,
    pub cells: Vec<u32>,
    /// (m_start, m_end, m_index): read_scanlines numbers each run's first cell on from the last
    pub runs: Vec<(u16, u16, i32)>,
    pub actions: Vec<Action>,
    /// (lane n50) `m_readerTable`: each reader's cell and its packed script (`CRdrFile::ReadPacked`: the bytes
    /// resolved as a file; `None` where it will not read -- the game frees it and keeps a null reader)
    pub readers: Vec<Reader>,
    /// the region table (`m_regionTable`), its cells given the map's id (ValidateCells)
    pub regions: Vec<Region>,
    /// (lane pworld) the names table (`m_namesTable`: each name's cell and its 16 bytes), in the file's order --
    /// CAiMaps sorts its tables case-blind (names::Sort); FindName takes the first strncasecmp(.., 15) match
    pub names: Vec<(Loc, Vec<u8>)>,
    /// (lane hud6) each name's kind (`m_15`, the record's byte 0x15; `names`' order): CAiMaps::UpdateNameTables
    /// lists kinds 1-5 apart -- kind 1 the nav points (CMission::CreateCompassNavPoints)
    pub name_kinds: Vec<u8>,
    /// Lane M14: the extra data (`m_mapex`: `ex_bytes` per cell of the first layer, by the cell's
    /// index) -- `CAiMap::GetMapEx`, whose byte 3 ftsGetAltitudeApprox takes for the ground's material.
    pub ex_bytes: u32,
    pub ex: Vec<u8>,
    /// (lane ai9) whether the map carries a graph (header flag 1: `m_graph`, CAiPath::plan_addleg's detour)
    pub has_graph: bool,
    /// (lane n50) the route flags FloodFill left set (`RtFlags`)
    pub rtflags: RtFlags,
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
    /// `CAiMap::Read` (versions 21-23: the names as they lie, 0x18 bytes; a version-23 map's links
    /// 0xC, older ones' 8), the map given its index; the offset past it.
    fn read(b: &[u8], mut o: usize, id: u32) -> Result<(Map, usize), String> {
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
        let (flags, mapex, layercount) = (w(0x58), w(0x60), w(0x80));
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
        // names: count, 0x18 each (CAiMap::name: the cell, 16 bytes of name, two bytes)
        let n = u32_at(b, o).ok_or("names")? as i32;
        let mut names = Vec::new();
        let mut name_kinds = Vec::new();
        for i in 0..n.max(0) as usize {
            let a = o + 4 + 0x18 * i;
            let r = b.get(a..a + 0x18).ok_or("name")?;
            let loc = Loc::from_word(u32::from_le_bytes(r[0..4].try_into().unwrap()));
            let nm = r[4..20].split(|&c| c == 0).next().unwrap_or(&[]).to_vec();
            names.push((loc, nm));
            name_kinds.push(r[0x15]);
        }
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
                direction: w4 & 0xf,
                state: (w4 >> 20) & 7,
                type_invalid: (w8 >> 4) & 1 != 0,
            });
        }
        o += 0x28 * n.max(0) as usize;
        // the links: 0xC from version 23 (a word of bits after the two cells), 8 before
        let n = u32_at(b, o).ok_or("links")? as i32;
        o += 4 + if version >= 23 { 0xc } else { 8 } * n.max(0) as usize;
        // the regions (0x1C: the cell, dx:16 dy:16, type:5 nodisplay:1 flags:16, the name's 16)
        let n = u32_at(b, o).ok_or("regions")? as i32;
        o += 4;
        let mut regions = Vec::new();
        for i in 0..n.max(0) as usize {
            let r = b.get(o + 0x1c * i..o + 0x1c * i + 0x1c).ok_or("region")?;
            let wd = |k: usize| u32::from_le_bytes(r[k..k + 4].try_into().unwrap());
            let mut loc = Loc::from_word(wd(0));
            loc.map = id;
            regions.push(Region {
                loc,
                dx: wd(4) & 0xffff,
                dy: wd(4) >> 16,
                kind: wd(8) & 0x1f,
                nodisplay: wd(8) >> 5 & 1 != 0,
                name: r[12..28].split(|&c| c == 0).next().map(|x| String::from_utf8_lossy(x).into_owned()).unwrap_or_default(),
            });
        }
        o += 0x1c * n.max(0) as usize;
        // the spores (0xC)
        let n = u32_at(b, o).ok_or("spores")? as i32;
        o += 4 + 0xc * n.max(0) as usize;
        // read_lines: the count, each line's cells (a cell table) and its data word
        let n = u32_at(b, o).ok_or("lines")?;
        o += 4;
        for _ in 0..n {
            let c = u32_at(b, o).ok_or("line")? as i32;
            o += 4 + 4 * c.max(0) as usize + 4;
        }
        // read_readers: the table (0x10 each: the cell, the script, the flags, the bytes), then each
        // reader's packed script of its bytes
        let n = u32_at(b, o).ok_or("readers")? as i32;
        o += 4;
        let mut readers = vec![];
        let mut at = o + 0x10 * n.max(0) as usize;
        for i in 0..n.max(0) as usize {
            let size = u32_at(b, o + 0x10 * i + 0xc).ok_or("reader")? as usize;
            let mut loc = Loc::from_word(u32_at(b, o + 0x10 * i).ok_or("reader")?);
            loc.map = id;
            let flags = u32_at(b, o + 0x10 * i + 8).ok_or("reader")?;
            let script = if size == 0 { None } else { b.get(at..at + size).and_then(gamez::rdr::create) };
            readers.push(Reader { loc, flags, script });
            at += size;
        }
        o = at;
        // read_routes: the count, each route's two regions and flags, its waypoints and its path
        let n = u32_at(b, o).ok_or("routes")?;
        o += 4;
        for _ in 0..n {
            o += 12;
            for _ in 0..2 {
                let c = u32_at(b, o).ok_or("route")? as i32;
                o += 4 + 4 * c.max(0) as usize;
            }
        }
        // the extra data: m_mapex_bytes per cell
        let ex = b.get(o..o + mapex as usize * cellcount as usize).ok_or("the extra data")?.to_vec();
        o += mapex as usize * cellcount as usize;
        // the graph (flag 1): CGraph::Read's block, its size in its header
        if flags & 1 != 0 {
            let size = u32_at(b, o + 4).ok_or("graph")? as usize;
            if size < 16 {
                return Err(format!("map {id}: a graph block of {size} bytes"));
            }
            o += size;
        }
        // the further layers: a 40-byte header each, then the cells unless a version-22 map's flag 2
        // marks it empty
        for _ in 1..layercount.max(1) {
            let lf = u32_at(b, o + 0x10).ok_or("layer")?;
            o += 40;
            if !(version >= 22 && lf & 2 != 0) {
                o += 8 * cellcount as usize;
            }
        }
        if o > b.len() {
            return Err(format!("map {id} ends at {o:#x}, past the file's {:#x}", b.len()));
        }
        let map = Map {
            version,
            min: [f(0), f(4), f(8)],
            max: [f(0xc), f(0x10), f(0x14)],
            nx,
            ny,
            dx: f(0x20),
            dy: f(0x24),
            idx: f(0x28),
            idy: f(0x2c),
            id,
            name,
            cells,
            runs,
            actions,
            readers,
            regions,
            names,
            name_kinds,
            ex_bytes: mapex,
            ex,
            has_graph: flags & 1 != 0,
            rtflags: RtFlags::default(),
        };
        Ok((map, o))
    }

    /// `CAiMap::GetRegion(loc)`: the region whose corner is the cell.
    pub fn region_at(&self, l: Loc) -> Option<&Region> {
        self.regions.iter().find(|r| r.loc == l)
    }

    /// Lane ai11: `CAiMap::Tile(region, value, flags, 0)` (ai_mapwalk.cpp, SOCOM 1's): `ForEachCell` over the
    /// region's rows clamped to the map's (`_saturate` of y and y + dy to the run count) and each row's run (x from
    /// max(run start, region x) to min(run end, region x + dx), u16 as the game's), the first of the flags 4 (the
    /// soil: set where it differs and either flag 1 or the old soil the default, 1, or flag 2 and the old soil steep,
    /// 11), 8 (the boundary's two bits, 19-20), 16 (the shadow's, 22-23, from the value's low two), 32 (the occupied
    /// bit, 5); whether any cell changed.
    pub fn tile(&mut self, r: &Region, value: u32, flags: u32) -> bool {
        let n = self.runs.len() as i32;
        let (y0, y1) = ((r.loc.y as i32).clamp(0, n), (r.loc.y as i32 + r.dy as i32).clamp(0, n));
        let mut changed = false;
        for y in y0..y1 {
            let (s, e, i) = self.runs[y as usize];
            let x0 = (s as i32).max(r.loc.x as u16 as i32);
            let x1 = (e as i32).min((r.loc.x + r.dx) as u16 as i32);
            for x in x0..x1 {
                let Some(c) = self.cells.get_mut((i + (x - s as i32)) as usize) else { continue };
                let (mask, shift, v) = if flags & 4 != 0 {
                    let (old, soil) = (*c & 0x1f, value & 0xff);
                    if old == soil || !(flags & 1 != 0 || old == SOIL_DEFAULT || (flags & 2 != 0 && old == SOIL_STEEP)) {
                        continue;
                    }
                    (0x1f, 0, soil)
                } else if flags & 8 != 0 {
                    (3, 19, value & 0xff)
                } else if flags & 0x10 != 0 {
                    (3, 22, value)
                } else if flags & 0x20 != 0 {
                    (1, 5, (value != 0) as u32)
                } else {
                    return changed;
                };
                // the compare is the whole value against the field (shadow: `shadow != GetShadow()`, then `& 3`)
                if v == (*c >> shift) & mask && flags & 4 == 0 {
                    continue;
                }
                *c = (*c & !(mask << shift)) | ((v & mask) << shift);
                changed = true;
            }
        }
        changed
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

    /// The cell's index in the layer (`GetCell`'s), none off the runs.
    pub fn cell_index(&self, l: Loc) -> Option<usize> {
        if l.y >= self.ny {
            return None;
        }
        let (s, e, i) = self.runs[l.y as usize];
        (l.x >= s as u32 && l.x < e as u32).then(|| (i + (l.x - s as u32) as i32) as usize).filter(|&k| k < self.cells.len())
    }

    /// (lane ai8) The cell at layer index `i` ([`Map::cell_index`]'s inverse): the walk's steps carry the index
    /// (`WalkStep::index`), not y * nx + x -- the cells are stored by runs.
    pub fn loc_of_index(&self, i: usize) -> Option<Loc> {
        self.runs.iter().enumerate().find_map(|(y, &(s, e, k))| {
            let k = k as i64;
            let n = (e as i64) - (s as i64);
            ((i as i64) >= k && (i as i64) < k + n).then(|| Loc { map: self.id, x: (s as i64 + i as i64 - k) as u32, y: y as u32 })
        })
    }

    /// `CAiMap::GetMapEx(loc)` (lane M14): the cell's extra data, none without any or off the runs.
    pub fn map_ex(&self, l: Loc) -> Option<&[u8]> {
        if self.ex_bytes == 0 || l.x >= self.nx {
            return None;
        }
        let i = self.cell_index(l)?;
        let n = self.ex_bytes as usize;
        self.ex.get(i * n..i * n + n)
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

/// The invalid cell (`CAiMapLoc::invalid`: 0x1FFF, 0x1FFF, map 0x3F).
pub const INVALID: Loc = Loc { map: 0x3f, x: 0x1fff, y: 0x1fff };

/// What a line walk hands its callback (`MAP_LINEWALK_STRUCT`): the cell reached, its word and the
/// one before, how far along, the step's direction (x and z unit, y the two centres' height apart:
/// only x and z are scaled), the line's two cells.
#[derive(Clone, Debug)]
pub struct WalkStep {
    pub start: Loc,
    pub end: Loc,
    pub loc: Loc,
    pub cell: u32,
    /// the cell's index in the layer (the decomp compares the cells' pointers), the one before's
    pub index: usize,
    pub prev: Option<(usize, u32)>,
    pub dist: f32,
    pub dir: [f32; 3],
    pub t: f32,
}

impl Map {
    /// `CAiMap::GetLocation(pos)`: over the box in x and z, the offsets scaled by the inverse pitch
    /// and truncated toward zero (vftoi0), x and y kept to their 13 bits, on the map's rows and
    /// columns (not necessarily on a run).
    pub fn location(&self, pos: [f32; 3]) -> Option<Loc> {
        let inside = pos[0] >= self.min[0] && pos[0] <= self.max[0] && pos[2] >= self.min[2] && pos[2] <= self.max[2];
        if !inside {
            return None;
        }
        let vx = (self.idx * (pos[0] - self.min[0])) as i32;
        let vy = (self.idy * (pos[2] - self.min[2])) as i32;
        let l = Loc { map: self.id, x: vx as u32 & 0x1fff, y: (vy as u16 as u32) & 0x1fff };
        (l.y < self.ny && l.x < self.nx).then_some(l)
    }

    /// `_on_run`: the row's run holds the cell.
    pub fn on_run(&self, l: Loc) -> bool {
        l.y < self.ny && {
            let (s, e, _) = self.runs[l.y as usize];
            l.x >= s as u32 && l.x < e as u32
        }
    }

    /// The two `CAiMap::WalkLine`s: from a cell's centre to a point (`to_loc` None: the start must be
    /// on a run, the end cell left invalid) or to another cell's centre (both centres needed), in
    /// steps of `step` cells -- each new cell on a run handed to `f`, which stops the walk with
    /// false; a point off the map or off a run stops it too. The line's end tried once more at t = 1.
    pub fn walk_line(
        &self,
        from: Loc,
        to: Result<Loc, [f32; 3]>,
        step: f32,
        action_offset: f32,
        f: &mut dyn FnMut(&WalkStep) -> bool,
    ) -> bool {
        let (end, l0, l1) = match to {
            Err(p) => {
                if !self.on_run(from) {
                    return false;
                }
                let Some(c) = self.cell_center(from, action_offset) else { return false };
                (INVALID, c, p)
            }
            Ok(t) => {
                let (Some(a), Some(b)) = (self.cell_center(from, action_offset), self.cell_center(t, action_offset)) else {
                    return false;
                };
                (t, a, b)
            }
        };
        let mut h = [l1[0] - l0[0], l1[1] - l0[1], l1[2] - l0[2]];
        let len = (h[0] * h[0] + h[2] * h[2]).sqrt();
        if len != 0.0 {
            let inv = 1.0 / len;
            h[0] *= inv;
            h[2] *= inv;
        }
        let dt = 1.0 / (len / (step * self.dx));
        let mut s = WalkStep { start: from, end, loc: INVALID, cell: 0, index: 0, prev: None, dist: 0.0, dir: h, t: 0.0 };
        let mut have_cell = false;
        let mut ok = true;
        let mut t = 0.0f32;
        let mut visit = |t: f32, s: &mut WalkStep, have: &mut bool, l: Loc| -> bool {
            s.dist = t * len;
            s.prev = if *have { Some((s.index, s.cell)) } else { None };
            let c = self.cell_index(l);
            s.t = t;
            s.loc = l;
            *have = false;
            match c {
                Some(i) => {
                    s.index = i;
                    s.cell = self.cells[i];
                    *have = true;
                    f(s)
                }
                None => false,
            }
        };
        while ok && t < 1.0 {
            let p = [l0[0] * (1.0 - t) + l1[0] * t, 0.0, l0[2] * (1.0 - t) + l1[2] * t];
            match self.location(p) {
                Some(l) if self.on_run(l) => {
                    if l != s.loc {
                        ok = visit(t, &mut s, &mut have_cell, l);
                    }
                    t += dt;
                }
                _ => ok = false,
            }
        }
        if ok {
            let t = 1.0f32;
            let p = [l0[0] * (1.0 - t) + l1[0] * t, 0.0, l0[2] * (1.0 - t) + l1[2] * t];
            if let Some(l) = self.location(p)
                && self.on_run(l)
                && l != s.loc
            {
                ok = visit(t, &mut s, &mut have_cell, l);
            }
        }
        ok
    }

    /// Soil 11, steep ground.
    pub const STEEP: u32 = 11;

    /// A cell's altitude from its word (`CellAltitude`).
    pub fn altitude(&self, cell: u32) -> f32 {
        self.min[1] + 0.000976563f32 * (self.max[1] - self.min[1]) * ((cell >> 9) & 0x3ff) as f32
    }

    /// `CAiMap::CanTravelLine` (`_TravelLineCallback`): the feet stop on a cell a step may not end on
    /// (soils 0, 8, 9, 10) and on steep ground (soil 7) that climbs from the cell before.
    pub fn can_travel_line(&self, from: Loc, to: Loc, action_offset: f32) -> bool {
        self.walk_line(from, Ok(to), 0.2, action_offset, &mut |s| {
            let soil = s.cell & 0x1f;
            let mut travel = !matches!(soil, 0 | 8 | 9 | 10);
            if travel && soil == Self::STEEP && s.prev.is_some_and(|(i, _)| i != s.index) {
                let (from, to) = (self.altitude(s.prev.unwrap().1), self.altitude(s.cell));
                if to > from {
                    travel = false;
                }
            }
            travel
        })
    }
}

/// `CAiMap::neighbor`: each direction's step in cells, N to NW.
pub const NEIGHBOR: [[i32; 2]; 8] = [[0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0], [-1, -1]];

impl Map {
    /// `GetNeighbor`: the cell a direction's step away, on the map's rows and columns and a run.
    pub fn neighbor(&self, l: Loc, dir: u32) -> Option<(Loc, u32)> {
        let x = l.x as i32 + NEIGHBOR[dir as usize][0];
        let y = l.y as i32 + NEIGHBOR[dir as usize][1];
        if x >= 0 && (x as u32) < self.nx && y >= 0 && (y as u32) < self.ny {
            let o = Loc { map: self.id, x: x as u32, y: y as u32 };
            return self.cell(o).map(|c| (o, c));
        }
        None
    }

    /// `CAiCell::IsTraversable`: a step may end on it (not soils 0, 8, 9, 10).
    pub fn traversable(cell: u32) -> bool {
        !matches!(cell & 0x1f, 0 | 8 | 9 | 10)
    }

    /// `CAiMap::GetCellRepelParams`: how the cell's untraversable neighbours push a point within
    /// `range` of their side -- the two sides of the point's quadrant (N or E, S or W first, then
    /// two steps on), each closer than half a cell less the range adding its side's direction times
    /// the overlap; the push, its length and the first pushing cell. None on a linked cell.
    pub fn cell_repel(&self, l: Loc, pos: [f32; 3], range: f32, action_offset: f32) -> Option<([f32; 3], f32, Loc)> {
        self.repel_cell(l, action_offset)?.push(pos, range)
    }

    /// (lane ai8) What `CAiMap::GetCellRepelParams` reads of cell `l` (its centre, its eight neighbours' cells and
    /// whether each is untraversable), taken once so a body's step can ask it (`RepelCell::push`); None on a linked
    /// cell or a cell off the map.
    pub fn repel_cell(&self, l: Loc, action_offset: f32) -> Option<RepelCell> {
        let c = self.cell(l)?;
        if c & 0x100 != 0 {
            return None;
        }
        let center = self.cell_center(l, action_offset)?;
        let mut blocked = [None; 8];
        for (nd, b) in blocked.iter_mut().enumerate() {
            if let Some((nloc, ncell)) = self.neighbor(l, nd as u32)
                && !Self::traversable(ncell)
            {
                *b = Some(nloc);
            }
        }
        Some(RepelCell { center, half: 0.5 * self.dx, blocked })
    }
}

/// (lane ai8) A cell as `CAiMap::GetCellRepelParams` reads it ([`Map::repel_cell`]): its centre, half its size, and
/// each untraversable neighbour by direction.
#[derive(Clone, Copy, Debug)]
pub struct RepelCell {
    pub center: [f32; 3],
    pub half: f32,
    pub blocked: [Option<Loc>; 8],
}

impl RepelCell {
    /// The push on `pos` within `range` of an untraversable neighbour's side -- the two sides of the point's quadrant
    /// (N or E, S or W first, then two steps on), each closer than half a cell less the range adding its side's
    /// direction times the overlap; the push, its length and the first pushing cell.
    pub fn push(&self, pos: [f32; 3], range: f32) -> Option<([f32; 3], f32, Loc)> {
        let center = self.center;
        let v = [pos[0] - center[0], pos[1] - center[1], pos[2] - center[2]];
        let d: u32 = if v[0] > 0.0 {
            if v[2] < 0.0 { 0 } else { 2 }
        } else if v[2] < 0.0 {
            6
        } else {
            4
        };
        let half = self.half;
        let mut dir = [0.0f32; 3];
        let mut first: Option<Loc> = None;
        for i in [0u32, 2] {
            let nd = (d + i + 8) % 8;
            if let Some(nloc) = self.blocked[nd as usize] {
                let n = dir_vec(nd)?;
                let dot = n[0] * v[0] + n[1] * v[1] + n[2] * v[2];
                if dot > 0.0 {
                    let k = half - (dot + range);
                    if k < 0.0 {
                        let push = [n[0] * k, n[1] * k, n[2] * k];
                        dir = [dir[0] + push[0], dir[1] + push[1], dir[2] + push[2]];
                        first.get_or_insert(nloc);
                    }
                }
            }
        }
        let cell = first?;
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        Some((dir, len, cell))
    }
}

/// The mission's maps (`AiMaps`): the first, and the rest by their index.
#[derive(Clone, Debug)]
pub struct AiMaps {
    pub count: u32,
    pub first: Map,
    /// the maps after the first (ids 1..count)
    pub rest: Vec<Map>,
    /// `CAiMap::s_actionOffset` (OVL2 0x65B030)
    pub action_offset: f32,
    /// (lane n5) the set's spores (`CAiMaps::m_spores`, ReadMapSet's last table: the multiplayer starts), in the
    /// file's order (kept sorted by id: `GetRange` walks them so)
    pub spores: Vec<Spore>,
}

/// (lane n5) A spore (`CAiMap::spore`, 0xC bytes): its cell, then a word of bit fields -- the direction it faces (4
/// bits, `CAiMap::DIR`), its id (12) -- and a third word not read here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spore {
    pub loc: Loc,
    pub dir: u32,
    pub id: u32,
}

/// A cell word's fields (`CAiCell`): the soil (5 bits), the seam (`m_mes`, bit 21).
fn soil(cell: u32) -> u32 {
    cell & 0x1f
}
fn seam(cell: u32) -> bool {
    cell >> 21 & 1 != 0
}
/// `_no_ground`: a step may not end on the cell (soils 0, 10, 8, 9).
fn no_ground(cell: u32) -> bool {
    matches!(soil(cell), 0 | 10 | 8 | 9)
}
/// `_close_enough<f>`: |a - b| <= eps, as `d >= -eps && d <= eps`.
fn close_enough(a: f32, b: f32, eps: f32) -> bool {
    let d = a - b;
    d >= -eps && d <= eps
}
const SOIL_NOALT: u32 = 10;
/// CAiMap::SOIL_DEFAULT, SOIL_STEEP (_tile_soil's tests)
const SOIL_DEFAULT: u32 = 1;
const SOIL_STEEP: u32 = 11;

impl AiMaps {
    /// `ReadMapSet`: the version, AIMAPS_PARAMS (0x24 bytes), each map, the set's graph and its
    /// spores -- which must end the file.
    pub fn parse(b: &[u8], action_offset: f32) -> Result<AiMaps, String> {
        let count = u32_at(b, 4).ok_or("params")?;
        let mut o = 0x28;
        let mut maps = vec![];
        for id in 0..count {
            let (m, end) = Map::read(b, o, id)?;
            maps.push(m);
            o = end;
        }
        // the set's graph (CGraph::Create: a block of its size), then its spores (0xC each)
        let size = u32_at(b, o + 4).ok_or("the set's graph")? as usize;
        if size < 16 {
            return Err(format!("the set's graph block of {size} bytes"));
        }
        o += size;
        let n = u32_at(b, o).ok_or("the set's spores")? as usize;
        let spores = (0..n)
            .map(|i| {
                let p = o + 4 + 0xc * i;
                let w = u32_at(b, p + 4).ok_or("a spore")?;
                Ok(Spore { loc: Loc::from_word(u32_at(b, p).ok_or("a spore")?), dir: w & 15, id: (w >> 4) & 0xfff })
            })
            .collect::<Result<Vec<_>, String>>()?;
        o += 4 + 0xc * n;
        if o != b.len() {
            return Err(format!("the map set ends at {o:#x}, the file at {:#x}: a table misread", b.len()));
        }
        let mut it = maps.into_iter();
        let first = it.next().ok_or("no map")?;
        Ok(AiMaps {
            count,
            first,
            rest: it.collect(),
            action_offset,
            spores,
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
        if id == 0 { Some(&self.first) } else { self.rest.get(id as usize - 1) }
    }

    /// The maps in their order (`CAiMaps`'s list).
    pub fn maps(&self) -> impl Iterator<Item = &Map> {
        std::iter::once(&self.first).chain(self.rest.iter())
    }

    /// `CAiMaps::GetLocation(pos)`: the first map whose run holds the point -- passed over when the
    /// first map's cell is a seam and this one's is SOIL_NOALT; when that cell is no ground or lies
    /// more than half a unit off the point's height and the first map's cell is a seam, the maps
    /// after it tried too: a cell not NOALT, on its run, no more than 10 under the point, taken when
    /// its height lies no further off than the best's (half a unit more when it is ground and the
    /// best not).
    pub fn location(&self, p: [f32; 3]) -> Option<Loc> {
        let maps: Vec<&Map> = self.maps().collect();
        let mut is_seam = false;
        let mut i = 0;
        while i < maps.len() {
            let map = maps[i];
            let Some(l) = map.location(p).filter(|&l| map.on_run(l)) else {
                i += 1;
                continue;
            };
            let cell = map.cell(l)?;
            if i == 0 {
                is_seam = seam(cell);
            }
            if is_seam && soil(cell) == SOIL_NOALT {
                i += 1;
                continue;
            }
            let mut best = Loc { map: i as u32, ..l };
            let mut dh = p[1] - map.altitude(cell);
            let mut ground = !no_ground(cell);
            if (!ground || !close_enough(dh, 0.0, 0.5)) && is_seam {
                for (j, m) in maps.iter().enumerate().skip(i + 1) {
                    let Some(l2) = m.location(p) else { continue };
                    if !m.on_run(l2) {
                        continue;
                    }
                    let c = m.cell(l2)?;
                    if soil(c) == SOIL_NOALT {
                        continue;
                    }
                    let dh2 = p[1] - m.altitude(c);
                    if dh2 <= -10.0 {
                        continue;
                    }
                    let ground2 = !no_ground(c);
                    let better = if !ground2 || ground { close_enough(dh2, 0.0, dh.abs()) } else { close_enough(dh2, 0.0, 0.5 + dh.abs()) };
                    if better {
                        ground = ground2;
                        dh = dh2;
                        best = Loc { map: j as u32, ..l2 };
                    }
                }
            }
            return Some(best);
        }
        None
    }

    /// `CAiMaps::GetRegion(loc)`: the cell's map's region cornered there.
    pub fn region_at(&self, l: Loc) -> Option<&Region> {
        self.map(l.map)?.region_at(l)
    }

    /// Lane aistate: CZSealBody::UpdateAiMapLoc's cells (seal_env.cpp 0x?, PostTick's): `GetLocation(m_posW)`; when found
    /// m_mapLoc is it, and m_mapLocValid becomes it when its map calls it traversable and it moved off the valid cell's
    /// x/y (or `bit14`, the fall's flag, is set). Answers (m_mapLoc, m_mapLocValid, moved) -- `None` for m_mapLoc when not
    /// found (both kept: SetOffMap). The snake point, SetOccupied, m_624 and the off-map bits are the caller's.
    pub fn update_loc(&self, pos: [f32; 3], loc: Loc, valid: Loc, bit14: bool) -> (Option<Loc>, Loc, bool) {
        let Some(l) = self.location(pos) else { return (None, valid, false) };
        let _ = loc;
        let moved = valid.x != l.x || valid.y != l.y;
        let walk = self.map(l.map).and_then(|m| m.cell(l)).is_some_and(Map::traversable);
        if walk && (moved || bit14) {
            return (Some(l), l, moved);
        }
        (Some(l), valid, moved)
    }

    /// Lane ai11: CTPaint::Tick's map part (seal_tasks.cpp, OVL2 0x5D5700): the region cornered at `loc`
    /// (CAiMaps::GetRegion), modes 1 and 2 `CAiMaps::Tile(region, value, flags)` (none: nothing) -- whether any cell
    /// changed; the caller then owes ai::ResetPathPlan (the queue's front plan restarted) --, mode 3
    /// `SetRegionType(region, (u8)value)` (a missing region is read through null: refused; the type's region lists,
    /// CAiMaps::m_regions, are not kept here: refused when the type changes). Any other mode does nothing.
    pub fn paint(&mut self, loc: Loc, value: u16, flags: u32, mode: u8) -> Result<bool, &'static str> {
        let map = if loc.map == 0 {
            Some(&mut self.first)
        } else {
            self.rest.get_mut(loc.map as usize - 1)
        };
        let Some(map) = map else {
            return match mode {
                3 => Err("ai::PAINT: SetRegionType on no region (a null read)"),
                _ => Ok(false),
            };
        };
        let r = map.region_at(loc).cloned();
        match mode {
            1 | 2 => Ok(r.is_some_and(|r| map.tile(&r, value as u32, flags))),
            3 => {
                let r = r.ok_or("ai::PAINT: SetRegionType on no region (a null read)")?;
                if r.kind == (value & 0xff) as u32 {
                    Ok(false)
                } else {
                    Err("ai::PAINT: SetRegionType changing a region's type (CAiMaps::m_regions' lists not kept)")
                }
            }
            _ => Ok(false),
        }
    }

    /// `CAiMaps::GetRegion(name, loc)`: the first map's region of the name (case-blind).
    pub fn region_named(&self, name: &str) -> Option<&Region> {
        self.maps().flat_map(|m| m.regions.iter()).find(|r| r.name.eq_ignore_ascii_case(name))
    }

    /// (lane pworld) `CAiMaps::GetLocation(name, loc)`: the first map with the name (CAiMap::FindName:
    /// strncasecmp over 15 bytes), the location given that map's id.
    pub fn location_named(&self, name: &[u8]) -> Option<Loc> {
        let cmp = |a: &[u8]| {
            let n = 15;
            let a = &a[..a.len().min(n)];
            let b = &name[..name.len().min(n)];
            a.eq_ignore_ascii_case(b)
        };
        for (i, m) in self.maps().enumerate() {
            if let Some((l, _)) = m.names.iter().find(|(_, nm)| cmp(nm)) {
                return Some(Loc { map: i as u32, ..*l });
            }
        }
        None
    }

    /// `CAiMaps::GetCellCenter`.
    pub fn cell_center(&self, l: Loc) -> Option<[f32; 3]> {
        self.map(l.map)?.cell_center(l, self.action_offset)
    }

    /// (lane n5) `CAiMap::spores::GetRange(id)` (ai_maptable.cpp): (first, count) -- the first spore whose id is at
    /// least `id`, the run up to the one before the first larger id (the table's end when none); a first spore of a
    /// larger id gives a count of 0.
    pub fn spore_range(&self, id: u32) -> (usize, usize) {
        let (mut first, mut last) = (None, None);
        for (n, s) in self.spores.iter().enumerate() {
            if s.id < id {
                continue;
            }
            first.get_or_insert(n);
            if id < s.id {
                last = Some(n as i64 - 1);
                break;
            }
        }
        let Some(first) = first else { return (0, 0) };
        let last = last.unwrap_or(self.spores.len() as i64 - 1);
        (first, (last - first as i64 + 1).max(0) as usize)
    }

    /// (lane n5) `CAiMaps::GetSporeCount(id)`.
    pub fn spore_count(&self, id: u32) -> usize {
        self.spore_range(id).1
    }

    /// (lane n5) `CAiMaps::GetSporeLocation(id, n)` (ai_maps.cpp): the n-th spore of the id's run (n wrapped), its
    /// cell's centre and the way it faces -- the direction's unit step (SOCOM 1's eight vectors, 0.707 the diagonals,
    /// north for any other) turned round. None: no run, or the centre's test failed.
    pub fn spore_location(&self, id: u32, n: u32) -> Option<([f32; 3], [f32; 3])> {
        let (first, count) = self.spore_range(id);
        if count == 0 {
            return None;
        }
        let n = if n as usize >= count { n as usize % count } else { n as usize };
        let s = self.spores[first + n];
        let pos = self.cell_center(s.loc)?;
        let d = match s.dir {
            0 => [0.0, 0.0, -1.0],
            1 => [0.707, 0.0, -0.707],
            2 => [1.0, 0.0, 0.0],
            3 => [0.707, 0.0, 0.707],
            4 => [0.0, 0.0, 1.0],
            5 => [-0.707, 0.0, 0.707],
            6 => [-1.0, 0.0, 0.0],
            7 => [-0.707, 0.0, -0.707],
            _ => [0.0, 0.0, -1.0],
        };
        Some((pos, [-d[0], -d[1], -d[2]]))
    }
}
