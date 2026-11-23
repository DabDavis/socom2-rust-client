//! The view's zoom state (lane pplayer8): CZSealBody's `m_zoomstate` stepped by the controller's zoom
//! buttons -- `IncrZoomState` / `DecrZoomState` / `SetCurZoomState` (seal.cpp, OVL2 0x5445B0 / 0x544400 /
//! 0x5448A0) -- and what the kit reads of it (`CZKit::GetCurZoom`, `IsUsingScope`, `IsUsingBinocs`: the
//! controller's gate). CSealCtrl::PreTick asks it after the hot swaps (seal_control.cpp: CanZoom, then
//! `m_state[5]` pressed DecrZoomState, else `m_state[4]` IncrZoomState, the menu down).
//!
//! The states (zseal.h's ZOOMSTATE): 0 third person, 1 first person, 2 thermal (a turret's), 3 night
//! vision, 4 the binoculars, 5-12 the weapon's zoom levels WEAPONDEF1-8 (`m_zoommode[state - 4]`).
//! The mission's view preference (`theMission`'s weapon_overrides: `primary` / `secondary`, mission.rdr)
//! for the class in hand overrides the world's `NightMission` for night vision.
//!
//! Not modelled here, said: the goggles' sounds, the `zoom_control` ZAnim SetCurZoomState activates
//! (the HUD's: `client::mzanim`), the camera's screen offsets it zeroes (the camera's: 0 in every
//! state this side runs), `InitializeSniperKick` (the kit's rifle kick baseline and the body's
//! adrenaline: [`Zoom::sniper_kicks`] counts them for the caller), `ResetRetOffsetXY` (the HUD's
//! reticle offset), a turret's thermal view (no turret: the player is not mounted).

use crate::kit::KitWeapon;

/// `theMission`'s weapon_overrides (fts_mission.cpp's Read: `m_194`/`m_198`, `m_19c`/`m_1a0`): the
/// night vision wanted (non-zero) or not for a primary and a sidearm in hand, when the mission says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Prefs {
    pub primary: Option<i32>,
    pub secondary: Option<i32>,
}

impl Prefs {
    /// mission.rdr's `weapon_overrides` { primary N secondary N } (absent: neither).
    pub fn read(mission: &gamez::rdr::Value) -> Prefs {
        let Some(w) = gamez::rdr::findtag(mission, b"weapon_overrides").and_then(|f| f.value()) else {
            return Prefs::default();
        };
        let get = |t: &[u8]| {
            let mut v = [0i32];
            gamez::rdr::find_int(w, t, &mut v).then_some(v[0])
        };
        Prefs { primary: get(b"primary"), secondary: get(b"secondary") }
    }

    /// The preference for the item in hand: (set, night vision).
    fn of(&self, item: u8) -> (bool, bool) {
        if let Some(n) = self.primary
            && matches!(id_type(item), 31 | 51 | 81 | 91 | 141 | 101)
        {
            return (true, n != 0);
        }
        if let Some(n) = self.secondary
            && id_type(item) == 4
        {
            return (true, n != 0);
        }
        (false, false)
    }
}

/// `CZWeapon::GetIDType` (ui::equip's, which sim does not depend on): the item's class by its id's
/// range -- `IsPrimary` the classes 31/51/81/91/101/141, `IsSecondary` 4, `IsLauncher` 145.
pub fn id_type(item: u8) -> u8 {
    const STARTS: [u8; 17] = [4, 31, 51, 81, 91, 101, 121, 141, 145, 151, 171, 185, 190, 201, 205, 230, 254];
    STARTS.windows(2).find(|w| item >= w[0] && item < w[1]).map_or(254, |w| w[0])
}

/// The body's zoom fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Zoom {
    /// `m_zoomstate`, `m_zoomstate_prev`, `m_zoomstate_echo`, `m_zoom_range`, `m_iszooming` (the
    /// constructor's 0, ZOOMSTATE_UNKNOWN -1, false, 1, false).
    pub state: i8,
    pub prev: i8,
    pub echo: bool,
    pub range: f32,
    pub iszooming: bool,
    /// How many times SetCurZoomState called `InitializeSniperKick` (not modelled: the caller says).
    pub sniper_kicks: u32,
}

impl Default for Zoom {
    fn default() -> Zoom {
        Zoom { state: 0, prev: -1, echo: false, range: 1.0, iszooming: false, sniper_kicks: 0 }
    }
}

/// What the zoom's steps read of the SEAL and its kit.
pub struct In<'a> {
    /// The current item's id and its weapon (`m_kit.GetCurItem()`).
    pub item: u8,
    pub weapon: Option<&'a KitWeapon>,
    pub eb8: bool,
    /// `m_kit.CurWeaponIsLauncherMode()`.
    pub launcher_mode: bool,
    pub night: bool,
    pub prefs: Prefs,
    pub is_player: bool,
}

impl Zoom {
    /// `CZKit::GetCurZoom()`: the item's zoom at `state - 4` (unsigned) within its modes, else 1.
    pub fn cur_zoom(&self, w: Option<&KitWeapon>) -> f32 {
        match w {
            Some(w) => {
                let mode = (self.state as i32 - 4) as u32;
                if (mode as usize) < w.num_zoom as usize { w.zoom_range(mode) } else { 1.0 }
            }
            None => 1.0,
        }
    }
    /// `IsUsingScope()` / `IsUsingBinocs()`.
    pub fn scope(&self) -> bool {
        self.state >= 5
    }
    pub fn binocs(&self) -> bool {
        self.state == 4
    }

    /// (lane loop) `SetCurZoomState(ZOOMSTATE_3RDPERSON)` (no item read: state 0's arm), as CZSealBody::OnDeath's
    /// local-player arm calls it.
    pub fn set_none(&mut self, is_player: bool) {
        if self.state == 0 {
            return;
        }
        self.prev = self.state;
        self.state = 0;
        self.echo = true;
        if is_player {
            self.iszooming = true;
        }
        self.range = 1.0;
    }

    /// `SetCurZoomState(zs)`.
    pub fn set(&mut self, zs: i8, i: &In) {
        if zs == self.state {
            return;
        }
        self.prev = self.state;
        self.state = zs;
        self.echo = true;
        if i.is_player {
            self.iszooming = true;
        }
        match zs {
            0 => self.range = 1.0,
            1..=3 => self.range = 1.01,
            4 => {
                self.range = 9.0;
                self.sniper_kicks += 1;
            }
            5..=12 => {
                if let Some(w) = i.weapon
                    && ((zs as i32 - 4) as u32 as usize) < w.num_zoom as usize
                {
                    self.range = w.zoom_range((zs - 4) as u32);
                }
                if self.prev != 6 {
                    self.sniper_kicks += 1;
                }
            }
            _ => {}
        }
    }

    /// `DecrZoomState()`.
    pub fn decr(&mut self, i: &In) -> i8 {
        let (pref, nvg) = i.prefs.of(i.item);
        let mut zs = self.state;
        match self.state {
            1 | 2 => zs = 0,
            3 | 4 => zs = 1,
            5..=12 => {
                if let Some(w) = i.weapon {
                    let level = self.state as i32 - 4;
                    if level - 1 <= 0 {
                        zs = if (!pref && i.night) || nvg { 3 } else { 1 };
                    } else if level - 1 < w.num_zoom as i32 {
                        zs = self.state - 1;
                    }
                }
            }
            _ => {}
        }
        self.set(zs, i);
        zs
    }

    /// `IncrZoomState()` (no turret: the third person's step is first person).
    pub fn incr(&mut self, i: &In) -> i8 {
        let (pref, nvg) = i.prefs.of(i.item);
        let w = i.weapon;
        let mut zs = self.state;
        match self.state {
            0 => zs = 1,
            1 => {
                if !(i.eb8 || id_type(i.item) == 145 || i.launcher_mode) {
                    zs = if (!pref && i.night) || nvg {
                        3
                    } else if w.is_some_and(|w| w.num_zoom > 1) {
                        5
                    } else {
                        4
                    };
                }
            }
            3 | 4 => {
                if w.is_some_and(|w| w.num_zoom > 1) {
                    zs = 5;
                }
            }
            5..=11 => {
                if let Some(w) = w
                    && ((self.state - 4) as u32 + 1) < w.num_zoom as u32
                {
                    zs = self.state + 1;
                }
            }
            _ => {}
        }
        self.set(zs, i);
        zs
    }
}
