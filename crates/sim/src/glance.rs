//! Lane n48: the AI's glance on its frame slice -- `func_00558640` (OVL2, seal_ai.cpp; SensorPreTick's call
//! after EventTick) and the round robin it takes its turn on, `CAiSlice` (zseal.h: `ai_slice1`). Written from the
//! decomp:
//! - [`Slice`]: `CAiSlice`'s `Reset`, `Has`, `SetSize`, `Next` and seal_ai.cpp's `Widen`;
//! - [`Table`]: the glance counts at the AI's 0x284 (`CAiRowTable`), as SEAL_AI_PARAMS's constructor (0x60BF40,
//!   on `this + 0x250`) makes them -- the cell `CAiMapLoc::invalid` (the static at 0x66AED0), the range 15, the
//!   rise 7, `m_c` 0, both direction counts zero with the range 15 and flags 0 (read from the target: the decomp
//!   leaves 0x284-0x324 as bytes);
//! - [`glance`]: func_00558640's body for an AI whose turn it is.
//!
//! The slice's turns are the window's: an AI's PreTick widens it by one (SetSize(m_size + 1)) when its id is in
//! it and it is suspended and held, dead, or asleep (`Widen`, by `m_id`), and the glance widens it when the AI's
//! index is in it and it did not look (by `m_index`) -- so each frame's turns run from the window's start through
//! every AI that passes it on, and stop at the first entity that does not (the player, a non-AI entity, an AI that
//! looked). `ai_posttick` (task 10.7) moves it on: `Next(m_list.size(), 1)`.

use crate::aimap::{Loc, Map};

/// `CAiSlice`: `m_size` numbers a frame out of `m_total`, from `m_start`, the part past the end wrapped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Slice {
    pub start: i32,
    pub end: i32,
    pub size: i32,
    pub total: i32,
    pub wrap: i32,
    /// m_count: the frame's takers (the glance's looks)
    pub count: i32,
}

impl Slice {
    /// `Reset` (0x574C30 expands it): every word 0 but `m_count`.
    pub fn reset(&mut self) {
        self.start = 0;
        self.size = 0;
        self.total = 0;
        self.wrap = 0;
        self.end = self.start + self.size;
    }

    /// `Has(id)`: in the wrapped part, or in [start, end).
    pub fn has(&self, id: i32) -> bool {
        id < self.wrap || (id >= self.start && id < self.end)
    }

    /// `SetSize(size, total)`.
    pub fn set_size(&mut self, size: i32, total: i32) {
        self.wrap = 0;
        self.total = total;
        self.size = size;
        self.end = self.start + self.size;
        self.wrap = if size >= total {
            size
        } else if self.end > total {
            self.end - total
        } else {
            0
        };
    }

    /// `Next(total, size)`: the window moved past this frame's part and resized; `m_count` cleared.
    pub fn next(&mut self, total: i32, size: i32) {
        let mut start = self.start + self.size;
        if start >= self.total {
            start = if self.total == 0 { 0 } else { start % self.total };
        }
        self.start = start;
        self.size = size;
        self.total = total;
        self.wrap = 0;
        self.end = self.start + self.size;
        self.wrap = if size >= total {
            size
        } else if self.end > total {
            self.end - total
        } else {
            0
        };
        self.count = 0;
    }

    /// seal_ai.cpp's `Widen(s, id)`: one more number when `id` is in the window.
    pub fn widen(&mut self, id: i32) {
        if self.has(id) {
            self.set_size(self.size + 1, self.total);
        }
    }
}

/// `MAP_DIRCOUNT`'s parts the glance keeps: the range it counts to and each direction's count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub range: i32,
    pub count: [i32; 8],
}

/// `CAiRowTable` (the AI's 0x284): the cell last counted from, the range counted, the rise worth a look, and two
/// direction counts -- the latest at `m_c`, the other turned into the rise since the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    /// m_loc as its word (`CAiMapLoc::invalid` at first)
    pub loc: u32,
    pub range: i32,
    pub rise: i32,
    pub c: u32,
    pub dc: [Counts; 2],
}

impl Default for Table {
    /// SEAL_AI_PARAMS's constructor: `sw a1(15), 0x38`, `sw v0(7), 0x3c`, `sw zero, 0x40`; each MAP_DIRCOUNT at
    /// 0x44 + 0x48 i its flags 0 and range 15, then the 0x90 bytes from 0x44 zeroed but for the ranges' stores --
    /// the counts 0.
    fn default() -> Table {
        let c = Counts { range: 15, count: [0; 8] };
        Table { loc: crate::aimap::INVALID.word(), range: 15, rise: 7, c: 0, dc: [c, c] }
    }
}

impl Table {
    /// `IsEmpty()`: `!m_c` -- the older count's index.
    fn old(&self) -> usize {
        (self.c == 0) as usize
    }

    /// func_00558AA0(t, i): the older count's (after a recount, the rise's) direction i.
    pub fn rise_of(&self, i: u32) -> i32 {
        self.dc[self.old()].count[(i & 0xff) as usize]
    }
}

/// func_00558A80: a direction wrapped into the eight (`((d + 8) % 8) & 0xff`, C's remainder).
pub fn wrap_dir(d: i32) -> u32 {
    (((d + 8) % 8) & 0xff) as u32
}

/// What the glance did on the AI's turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// not eligible (bit 13, the state's Virtual3C, mode 7): ClearLook(9); the window widened
    Clear,
    /// eligible, no direction rose past the limit: the window widened
    Quiet,
    /// a direction rose: the slice's taker counted, the window not widened; `Some(dir)` the look SetLookDirW(9, dir)
    /// asked (below look mode 9, the best direction neither the facing one nor none)
    Looked(Option<u32>),
}

/// What the glance reads of the AI when its index is in the window.
pub struct In<'a> {
    /// `m_aibit13 && GetAiState()->Virtual3C(ai) && m_3f4 != 7`
    pub eligible: bool,
    /// the entity's m_mapLocValid and the map it names (`AiMaps.GetMapByIndex(loc.m_mapid)`: None, no recount)
    pub loc: Loc,
    pub map: Option<&'a Map>,
    /// the node matrix's row 2 (the glance faces its negation)
    pub row2: [f32; 3],
    /// m_look_mode
    pub look_mode: i32,
}

/// func_00558640 on the AI's turn (`ai_slice1.Has(m_index)`): the eligible AI's counts taken again once its cell
/// moved, any direction's rise past the limit a look; the caller does the look (`Turn::Looked(Some(dir))`:
/// SetLookDirW(9, dir); `Turn::Clear`: ClearLook(9)), `m_count++` on a look and the window's SetSize(m_size + 1)
/// otherwise (`Slice::set_size`).
pub fn glance(t: &mut Table, i: &In) -> Turn {
    if !i.eligible {
        return Turn::Clear;
    }
    let back = [-i.row2[0], -i.row2[1], -i.row2[2]];
    let mut best = crate::hide::closest_dir(back);
    let mut rose = false;
    let w = i.loc.word();
    if w != t.loc
        && let Some(map) = i.map
    {
        t.loc = w;
        t.c = (t.c == 0) as u32;
        let old = t.old();
        let c = t.c as usize;
        t.dc[c].range = t.range;
        t.dc[c].count = crate::hide::count_vis(map, i.loc, 0, t.dc[c].range).count;
        for d in 0..8 {
            let n = t.dc[c].count[d] - t.dc[old].count[d];
            t.dc[old].count[d] = n;
            if n > t.rise {
                rose = true;
            }
        }
    }
    if !rose {
        return Turn::Quiet;
    }
    if i.look_mode >= 9 {
        return Turn::Looked(None);
    }
    let face = best;
    let mut most = t.rise_of(face);
    for step in [1, -1, 2, -2] {
        let d = wrap_dir(face as i32 + step);
        let n = t.rise_of(d);
        if n >= most {
            best = d;
            most = n;
        }
    }
    Turn::Looked((best != 8 && best != face).then_some(best))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's period with every AI passing it on: non-AI entities at 0 and 1, the player at 2, the AIs from 3 --
    /// after Reset and two Nexts frame 0 starts at 1, and every third frame from then runs 3 to the end and wraps
    /// (the free loop takes three Nexts, `client::mzfree`'s PRE_POSTTICKS: the same period a frame later).
    #[test]
    fn window_runs_the_chain_and_wraps() {
        let n = 38;
        let mut s = Slice::default();
        s.reset();
        s.next(n, 1);
        s.next(n, 1);
        let mut turns = vec![];
        for _frame in 0..6 {
            let mut t = vec![];
            for idx in 0..n {
                if idx >= 3 && s.has(idx) {
                    t.push(idx);
                    s.set_size(s.size + 1, s.total);
                }
            }
            turns.push(t);
            s.next(n, 1);
        }
        assert!(turns[0].is_empty() && turns[1].is_empty());
        assert_eq!(turns[2], (3..n).collect::<Vec<_>>());
        assert!(turns[3].is_empty() && turns[4].is_empty());
        assert_eq!(turns[5], (3..n).collect::<Vec<_>>());
    }

    #[test]
    fn wrap_is_c_remainder() {
        assert_eq!(wrap_dir(-2 + 0), 6);
        assert_eq!(wrap_dir(7 + 1), 0);
        assert_eq!(wrap_dir(8 + 2), 2);
    }

    #[test]
    fn table_starts_as_the_constructor_leaves_it() {
        let t = Table::default();
        assert_eq!((t.range, t.rise, t.c), (15, 7, 0));
        assert_eq!(t.loc, crate::aimap::INVALID.word());
    }
}
