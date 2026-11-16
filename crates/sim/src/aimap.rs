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
            idx: f(0x28),
            idy: f(0x2c),
            id: 0,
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

    /// The cell's index in the layer (`GetCell`'s), none off the runs.
    pub fn cell_index(&self, l: Loc) -> Option<usize> {
        if l.y >= self.ny {
            return None;
        }
        let (s, e, i) = self.runs[l.y as usize];
        (l.x >= s as u32 && l.x < e as u32).then(|| (i + (l.x - s as u32) as i32) as usize).filter(|&k| k < self.cells.len())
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
        let c = self.cell(l)?;
        if c & 0x100 != 0 {
            return None;
        }
        let center = self.cell_center(l, action_offset)?;
        let v = [pos[0] - center[0], pos[1] - center[1], pos[2] - center[2]];
        let d: u32 = if v[0] > 0.0 {
            if v[2] < 0.0 { 0 } else { 2 }
        } else if v[2] < 0.0 {
            6
        } else {
            4
        };
        let half = 0.5 * self.dx;
        let mut dir = [0.0f32; 3];
        let mut first: Option<Loc> = None;
        for i in [0u32, 2] {
            let nd = (d + i + 8) % 8;
            if let Some((nloc, ncell)) = self.neighbor(l, nd)
                && !Self::traversable(ncell)
            {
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
