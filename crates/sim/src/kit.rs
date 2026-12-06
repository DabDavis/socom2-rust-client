//! The player's kit as the body reads it (lane S10), written from the decomp's
//! `zseal/seal_control.cpp` (CSealCtrl::PreTick's hot swaps), `zkit/seal_kit.cpp`
//! (CZKit::SetCurItemByIndex, ChangeItemModel, PreTick, CanChangeItem), `zseal/seal_env.cpp`
//! (CanChangeItem, CanFire, IsChangingWeapons, IsReloading, IsThrowing, func_005B4340, the item
//! change func_005A64C0 with ChangeToPistolMode / ChangeToRifleMode / func_005A60D0) and
//! `zseal/seal_body.cpp` (func_0057D5E0: every blend taken over to the item; Tick_0's item
//! overlays, func_0058C9E0).
//!
//! The kit is the player's loadout as M51's equipment screen leaves it untouched: item 0 the
//! rifle (fire class 1), item 1 the pistol (class 2) -- the hot swaps' L1 0 and L2 1
//! (CSealCtrl's constructor). The record holds no kit line: the swap's effect on the body (the
//! item byte, the blends) is what the record checks.
//!
//! Lane S22: the weapon selector's picks (`crate::wsel`: SetCurItemByIndex from the HUD), a
//! grenade's selection (fire class 3: ChangeItemModel's request, func_005A64C0's hand item kept
//! with the parts saved and eased over 0.3 s), WepWaitOn / WepWaitOff by the item's class, and
//! isSelectableItem (the hot swaps' and the selector's walk).
//!
//! Lane S23: the grenade's throw -- CSealCtrl::PreTick's pull (`throw_ctrl`: m_throwing, the power
//! eased from the fire button's pressure, the let-go), HandleFireWeapon's throw (func_0059D830,
//! func_005499E0's segment, the abort threshold, BeginThrowItem), TickExplosives' wait and the
//! grenade let go (`launch`: its place and velocity are `crate::throw`'s, from the posed hand).
//!
//! Refused (`Err`), never guessed: the kit's fire timing once a shot was asked (its fire delay,
//! wait and fire time are not written), a zoomed SEAL's swap (the scope's night view and the
//! camera's zoom), a launcher's change (fire class 4) and a change made at once (`now`), a moving
//! swap (MovingRifle2Pistol: the body's overlay), an anim's item overlay (AddOverlay) and the
//! weapon-up's overlays (`m_wep_seq`).

use crate::machine::{Body, Ctx, ITEM_PISTOL, ITEM_RIFLE};

type R<T> = Result<T, &'static str>;

/// `CZKit`'s state the swap reads (lane S10).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kit {
    /// The kit is modelled (a body given none -- the AI's -- never swaps).
    pub on: bool,
    /// Each item's fire class (`FireClassOf`: 1 the rifles, 2 the pistol, 3 grenades and
    /// explosives, 4 the launcher, 0 none) and whether the selector may pick it (isSelectableItem).
    pub items: Vec<(i32, bool)>,
    /// `m_selected_item`.
    pub selected: i32,
    /// CSealCtrl's `m_hotswapL1`, `m_hotswapL2`.
    pub hotswap: [f32; 2],
    /// The pad buttons of SwapWeapon1 and SwapWeapon2 (the layout's functions 9 and 10).
    pub buttons: [u8; 2],
    /// The pad button of Fire (the layout's function 2).
    pub fire: u8,
    /// `m_requested_item`, `m_bit13`.
    pub requested: bool,
    pub bit13: bool,
    /// The Fire button seen down (lane S10's mark; lane S14 models the shot, see `trigger`).
    pub fired: bool,
    /// Lane S14: the controller's `m_trigger` (0 up, 1 down, 2 falling, 3 rising: SetTrigger by
    /// the Fire button held), the kit's `m_waiting_to_raise`, `m_burst_count`, `m_81c` (the wait
    /// after a pull: GetFireDelay) and `m_tracercount`; shots fired here (for the report).
    pub trigger: i32,
    pub waiting_to_raise: bool,
    pub burst_count: i32,
    pub m_81c: f32,
    pub tracer_count: i32,
    pub shots: u32,
    /// Swaps made here (for the report).
    pub swaps: u32,
    /// Lane S14: each item's weapon as the kit's fire and reload read it (`m_item[i]`; `None` an
    /// empty slot), by item index.
    pub weapons: Vec<Option<KitWeapon>>,
    /// `m_firemode[i]`, `m_currentmag[i]`, `m_reloads[i][0..10]` by item index.
    pub fire_modes: Vec<i32>,
    pub cur_mag: Vec<i32>,
    pub reloads: Vec<[i32; 10]>,
    /// `m_fire_delay`, `m_alt_firedelay`.
    pub fire_delay: f32,
    pub alt_fire_delay: bool,
    /// The pad button of Reload (the layout's function 6: `func_002C64E0(6, pad)`).
    pub reload_button: u8,
    /// The binoculars in use and the kit's zoom (the record's gate: CZKit::IsUsingBinocs,
    /// GetCurZoom -- inputs here).
    pub binocs: bool,
    pub zoom: f32,
    /// Reloads asked (the controller's) and pushed (the body's) here, for the report.
    pub reloads_asked: u32,
    pub reloads_made: u32,
    /// Lane S16: the weapon-up (`None`: the record's line has no `ws` group -- the sequence's weight
    /// then the record's).
    pub wep: Option<WeaponUp>,
    /// Lane S16: `m_shot` as HandleFireWeapon's loop leaves it (`None` before this side's first
    /// shot: the constructor never sets it -- the heap's word, 1.0f's bits on the port).
    pub shot: Option<i32>,
    /// Lane S20: the body's `m_recoilParam` as the shots kick it (CZKit::Recoil's func_0057D510:
    /// RecoilPct added, held at 10) -- `None`: not kept here (the posed run's pose takes the
    /// record's); and the record's gate showing a zoom (the kit's zoom, the scope, the binoculars:
    /// `m_zoomstate` from 4 takes no kick -- refused).
    pub recoil: Option<f32>,
    pub zoomed_gate: bool,
    /// Lane S22: the weapon selector (`crate::wsel`).
    pub wsel: crate::wsel::WeaponSel,
    /// Lane S23: the throw. `throw_k` its constants (`None`: not modelled -- a grenade's pull
    /// refused, as before); the controller's `m_throwing`, `m_justthrew`, `m_trigger_power` and
    /// `m_124` (`None` until this side sets it: the constructor leaves the heap's word); the kit's
    /// `m_waiting_to_fire`, `m_firetime`, `m_last_selected`; `raw` the frame's fire-button pressure
    /// (func_002C6350: the pad's, fed); `launch` a grenade let go this frame (TickExplosives: the
    /// power, the state and whether the left hand -- its place is the pose's, `crate::mrun`'s);
    /// throws begun and aborted here (for the report).
    pub throw_k: Option<ThrowK>,
    pub throwing: bool,
    pub just_threw: bool,
    pub power: f32,
    pub m_124: Option<i32>,
    pub waiting_to_fire: bool,
    pub fire_time: f32,
    pub last_selected: i32,
    pub raw: f32,
    pub launch: Option<LaunchAsk>,
    pub throws: u32,
    pub aborts: u32,
}

/// The throw's constants (lane S23): dynamics.rdr's THROW_PARAMS and OVL2's data -- the pressure's
/// scale (0x650660), the let-go's ratio (0x650668), the ease's rates up and down (0x6505E0,
/// 0x6505D8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrowK {
    pub params: crate::throw::ThrowParams,
    pub scale: f32,
    pub release: f32,
    pub ease_up: f32,
    pub ease_down: f32,
    /// TickExplosives' launch switch (OVL2 data 0x650948).
    pub launch_on: bool,
}

/// A grenade let go in TickExplosives (lane S23): what CDynGrenade::Initalize reads that the kit
/// holds -- the power (`m_11c`), the body's state (the reach: standing's or crouched's) and the
/// hand (the left for TossGrenadePeekLeft), the item's index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaunchAsk {
    pub power: f32,
    pub state: i32,
    pub left: bool,
    pub index: i32,
}

/// The weapon-up's state (lane S16): the body's `m_weapon_state` (bit 4 busy), `m_wep_seq` (up,
/// hold, down, current: a `CSequence`), the wait's times (MW 0xEE4-0xEF0: up, hold, down, their
/// sum -- WepWaitOn's 0.1, 100000, 0.5, 100000.6), the controller's `m_wep_state` timer (min,
/// range, timer).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeaponUp {
    pub state: u32,
    pub seq: [f32; 4],
    pub times: [f32; 4],
    pub timer: [f32; 3],
}

/// `CSequence::LinearWeight()`: the current time clamped to the whole (written back), then rising,
/// held at 1, falling.
pub fn seq_linear_weight(q: &mut [f32; 4]) -> f32 {
    let total = q[0] + q[1] + q[2];
    q[3] = if q[3] < total { q[3] } else { total };
    if q[3] <= 0.0 {
        0.0
    } else if q[3] > q[1] + q[2] {
        (total - q[3]) / q[0]
    } else if q[3] >= q[2] {
        1.0
    } else {
        q[3] / q[2]
    }
}

/// `CSequence::Weight()`: the linear weight eased (quadW).
pub fn seq_weight(q: &mut [f32; 4]) -> f32 {
    let w = seq_linear_weight(q);
    if control() == 4 {
        return w;
    }
    crate::pose::quad_w(w)
}

/// `CSequence::Tick(dT)`: the time left run down, held at 0.
fn seq_tick(q: &mut [f32; 4], dt: f32) {
    q[3] -= dt;
    if q[3] < 0.0 {
        q[3] = 0.0;
    }
}

impl WeaponUp {
    /// From a `W` line's `ws` group.
    pub fn of(w: &crate::record::KitWep) -> Option<WeaponUp> {
        Some(WeaponUp {
            state: w.state,
            seq: w.seq,
            times: w.times,
            timer: w.timer?,
        })
    }
}

/// The weapon-up compared with a `W` line's `ws` group.
pub fn wep_diff(k: &WeaponUp, w: &crate::record::KitWep) -> Option<String> {
    let b = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    if k.state != w.state
        || b(&k.seq) != b(&w.seq)
        || b(&k.times) != b(&w.times)
        || w.timer.is_some_and(|t| b(&t) != b(&k.timer))
    {
        return Some(format!(
            "weapon-up state {} seq {:?} times {:?} timer {:?} vs {} {:?} {:?} {:?}",
            k.state, k.seq, k.times, k.timer, w.state, w.seq, w.times, w.timer
        ));
    }
    None
}

/// A ZWEAPON entry as the kit's fire delay and the body's reload read it (lane S14:
/// `ZWepReader::ReadWeapon`, `ui::equip::Weapon`'s fields): `m_ID`, `GetIDType`, `m_reloadtime`
/// (ReloadTime), func_003D2C40's wait (ReloadDelay), func_003D2C20's (ReloadDelayAfterShot) and
/// `m_firewait`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KitWeapon {
    pub id: u8,
    pub id_type: u8,
    pub reload_time: f32,
    pub reload_delay: f32,
    pub reload_delay_after_shot: f32,
    pub fire_wait: f32,
    /// `m_reloadAfterShot` and the default ammunition's `NumProjectilesFired` (the kit's m_ammo:
    /// the loadout's own ammunition is taken to be the default).
    pub reload_after_shot: bool,
    pub projectiles: i32,
    /// `m_maxfiremode` and `m_hasFireModes` (CycleFireMode's).
    pub max_fire_mode: i32,
    pub has_fire_modes: [bool; 5],
    /// The weapon list has the id (else only `id` is known: what reads the rest refuses).
    pub known: bool,
    /// Lane S20: `GetRecoilPct()` (RecoilPct): the kick each shot adds to the body's
    /// `m_recoilParam`.
    pub recoil_pct: f32,
    /// Lane S20: `GetMaxRange()` (Maximum_Range by the world's scale): the reticle's ray's reach.
    pub max_range: f32,
    /// (lane ai19) `m_ai_params`: the optimal range's two ends and `hard_min` ([`KitWeapon::ai_accuracy`]).
    pub ai_range: (f32, f32, bool),
    /// (lane aibody16) `m_soundradius` (Sound_Radius by WorldScaled: zwep_reader.cpp's SetSoundRadius) -- ChooseWeapon's
    /// hint mode 1 test (func_00563BC0 under 100)
    pub sound_radius: f32,
    /// (lane pplayer8) `m_zoommode`: the weapon's zoom levels (`NumZoomModes` of them; the first
    /// [`MAX_ZOOM`] kept -- the zoom states reach WEAPONDEF8, eight) and how many.
    pub zoom_modes: [f32; MAX_ZOOM],
    pub num_zoom: u8,
}

/// The zoom levels a [`KitWeapon`] keeps.
pub const MAX_ZOOM: usize = 8;

impl KitWeapon {
    /// (lane ai19) CAiWepHint::GetWeaponAccuracy(w, d, doubled) (OVL2 0x5C9340) over CZWeapon::AI_PARAMS::GetAccuracy
    /// (zwep_weapon.cpp): none at or under 0; under the optimal range's start 0 when hard, else the share of it; 1 within
    /// it; past it 1 for as far again as its end, then 0 -- doubled when asked, held to [0, 1].
    pub fn ai_accuracy(&self, d: f32, doubled: bool) -> f32 {
        let (min, max, hard) = self.ai_range;
        let mut r = 1.0f32;
        if d <= 0.0 {
            r = 0.0;
        } else if d < min {
            r = if hard { 0.0 } else { d / min };
        } else if d <= max {
            r = 1.0;
        } else if !(d - max < max) {
            r = 0.0;
        }
        if doubled {
            r *= 2.0;
        }
        r.clamp(0.0, 1.0)
    }
    /// (lane pplayer8) `m_zoommode` from a weapon list's levels (more than [`MAX_ZOOM`] refused).
    pub fn zoom_from(levels: &[f32]) -> Result<([f32; MAX_ZOOM], u8), &'static str> {
        if levels.len() > MAX_ZOOM {
            return Err("a weapon with more than eight zoom modes");
        }
        let mut z = [0f32; MAX_ZOOM];
        z[..levels.len()].copy_from_slice(levels);
        Ok((z, levels.len() as u8))
    }

    /// `CZFTSWeapon::GetZoomRange(i)`: the level, 500 past them.
    pub fn zoom_range(&self, i: u32) -> f32 {
        if self.num_zoom > 0 && (i as usize) < self.num_zoom as usize { self.zoom_modes[i as usize] } else { 500.0 }
    }
}

/// What the kit's shot reads that this side does not hold (lane S14), from the record: the weapon
/// sequence's weight (WeaponsTick: not written), `m_curr_firept` set, `m_aim_point_valid`,
/// func_005DEE90 (the aim's direction against its goal), m_258's bit 0, `m_infiniteammo`, `m_eb8`.
#[derive(Clone, Debug, Default)]
pub struct FireInputs {
    /// Lane S23: the node's matrix (`m_quat` and the place) and `m_aim_goal`, for the throw's
    /// test (func_005499E0) and its anim (GetThrowAnim's aim); `None`: a throw refused.
    pub node: Option<[f32; 16]>,
    pub aim_goal: Option<[f32; 3]>,
    pub wep_w: f32,
    pub firept: bool,
    pub aim_valid: bool,
    pub aim_dot: Option<f32>,
    pub may_fire: bool,
    pub infinite: bool,
    pub eb8: bool,
    /// (lane n48) KitIsAi: the body an AI's -- HandleFireWeapon's fallback past the aim test (the round along m_1440, the
    /// aim direction; `aifire::dir_src`'s DirM) where the player's shot goes nowhere
    pub ai: bool,
    /// (lane n48) KitIsPlayer (the controller's IsPlayer()): CZKit::Recoil returns at once for any other body -- an AI's
    /// or a remote SEAL's shot never adds RecoilPct to m_recoilParam (cb-shoot-3: SEAL 6's spray from 1473 kicked its hips
    /// here, its neck 0.16 off the record's, and the player saw it a frame early at 1493)
    pub player: bool,
}

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// The tests' negative controls (lane S14): 0 none; 1 the reload made at the controller's ask (in
/// PreTick, no wait); 2 the trigger down on the press's own frame (KEY_FALLING taken for KEY_DOWN);
/// (lane S16) 3 the blend overlay started on its push's own frame (AddBlendOverlay triggering it);
/// 4 the weapon-up's weight the linear one (quadW left out); (lane S20) 5 the shot's kick left out
/// (RecoilPct 0); (lane S23) 6 the throw's power eased at the falling rate both ways, 7 the throw's
/// fraction 0.5 (BeginThrowItem's wait), 8 func_005499E0's segment not asked (the way taken clear),
/// 9 the launch at full power.
/// (The reload's anim chosen for the other hand's item is no control: the push takes either to the
/// held item's variant.)
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}
pub(crate) fn control() -> u8 {
    CONTROL.with(|c| c.get())
}

/// Lane S33: whether CZKit::PostSetupItems leaves the satchel worn on the back shown (seal_kit.cpp,
/// OVL2 0x5C7840): `HasItem(152) && ItemHasAmmo(152) || HasItem(154) && ItemHasAmmo(154)` --
/// EnableMPBombGear(true), else false (CreateSeal's EnableMPBombGear(false) hid it). ItemHasAmmo(item)
/// is ItemHasAmmo(FindItemWithAmmo(item)): the first item of the kind with a magazine holding rounds,
/// else the last of the kind -- so the test is any item of the kind (within m_num_items, a slot set)
/// with a reload count above 0. The kit is the SEAL's as PostSetupItems leaves it (socom-port's
/// `[sim] Wk` line, [`crate::record::kit_starts`]): the player's, the teammates' and the AI's alike.
/// `ctl` the negative controls: 1 the rounds not read (the item alone), 2 the MP bomb (154) alone,
/// 3 every kit shown.
pub fn mp_bomb_gear(k: &crate::record::KitLine, ctl: u8) -> bool {
    if ctl == 3 {
        return true;
    }
    let n = (k.num_items.max(0) as usize).min(k.items.len());
    let has_with_ammo = |item: i32| {
        // FindItemWithAmmo's walk, then ItemHasAmmo(index): the found index's reloads
        let mut found: Option<usize> = None;
        for (i, it) in k.items[..n].iter().enumerate() {
            if it.id >= 0 && it.id == item {
                if it.reloads.iter().any(|&r| r > 0) {
                    found = Some(i);
                    break;
                }
                found = Some(i);
            }
        }
        found.is_some_and(|i| ctl == 1 || k.items[i].reloads.iter().any(|&r| r > 0))
    };
    (ctl != 2 && has_with_ammo(152)) || has_with_ammo(154)
}

/// `CZWeapon::IsDirectFire()` by the item's class.
fn direct_fire(id_type: u8) -> bool {
    !matches!(id_type, 171 | 185 | 121 | 151 | 190 | 230)
}

/// `CZKit::UsesAmmo` by the item's id.
fn uses_ammo(id: u8) -> bool {
    !matches!(id, 190 | 193 | 11 | 146 | 141 | 145 | 194 | 195 | 254 | 255)
}

/// What the kit's state is compared on against a `W` line (lane S14): the selected item, the
/// fire delay and its kind, the request, every item's id, fire mode, current magazine and rounds.
pub fn kit_diff(k: &Kit, l: &crate::record::KitLine) -> Option<String> {
    if k.selected != l.selected {
        return Some(format!("m_selected_item {} vs {}", k.selected, l.selected));
    }
    if k.fire_delay.to_bits() != l.fire_delay.to_bits() {
        return Some(format!("m_fire_delay {:e} vs {:e}", k.fire_delay, l.fire_delay));
    }
    if k.alt_fire_delay != l.alt_fire_delay {
        return Some(format!("m_alt_firedelay {} vs {}", k.alt_fire_delay, l.alt_fire_delay));
    }
    if k.requested != l.requested {
        return Some(format!("m_requested_item {} vs {}", k.requested, l.requested));
    }
    if (k.waiting_to_raise, k.burst_count, k.m_81c.to_bits(), k.tracer_count)
        != (l.waiting_to_raise, l.burst_count, l.m_81c.to_bits(), l.tracer_count)
    {
        return Some(format!(
            "raise/burst/81c/tracers {:?} vs {:?}",
            (k.waiting_to_raise, k.burst_count, k.m_81c, k.tracer_count),
            (l.waiting_to_raise, l.burst_count, l.m_81c, l.tracer_count)
        ));
    }
    if k.throw_k.is_some() && k.waiting_to_fire != l.waiting_to_fire {
        return Some(format!("m_waiting_to_fire {} vs {}", k.waiting_to_fire, l.waiting_to_fire));
    }
    if let Some(t) = &l.trigger
        && t.trigger != k.trigger
    {
        return Some(format!("m_trigger {} vs {}", k.trigger, t.trigger));
    }
    // (lane S16: m_shot once this side's shot set it; before, the heap's word -- not compared)
    if let Some(s) = k.shot
        && s != l.shot
    {
        return Some(format!("m_shot {s} vs {}", l.shot));
    }
    if let (Some(m), Some(w)) = (&k.wep, &l.wep)
        && let Some(d) = wep_diff(m, w)
    {
        return Some(d);
    }
    if k.weapons.len() != l.items.len() {
        return Some(format!("{} items vs {}", k.weapons.len(), l.items.len()));
    }
    for (i, it) in l.items.iter().enumerate() {
        let id = k.weapons[i].map_or(-1, |w| w.id as i32);
        if id != it.id || k.fire_modes[i] != it.fire_mode || k.cur_mag[i] != it.cur_mag || k.reloads[i] != it.reloads {
            return Some(format!(
                "item {i}: id {id} mode {} mag {} rounds {:?} vs id {} mode {} mag {} rounds {:?}",
                k.fire_modes[i], k.cur_mag[i], k.reloads[i], it.id, it.fire_mode, it.cur_mag, it.reloads
            ));
        }
    }
    None
}

/// What the throw's state is compared on against a `Wt` line (lane S23): `m_throwing`,
/// `m_justthrew`, `m_trigger_power`, `m_124` once set here, `m_firetime`, `m_last_selected`.
pub fn throw_diff(k: &Kit, l: &crate::record::ThrowLine) -> Option<String> {
    if (k.throwing, k.just_threw) != (l.throwing, l.just_threw) {
        return Some(format!("m_throwing/m_justthrew {:?} vs {:?}", (k.throwing, k.just_threw), (l.throwing, l.just_threw)));
    }
    if k.power.to_bits() != l.power.to_bits() {
        return Some(format!("m_trigger_power {:e} vs {:e}", k.power, l.power));
    }
    if let Some(m) = k.m_124
        && m != l.m_124
    {
        return Some(format!("m_124 {m} vs {}", l.m_124));
    }
    if k.fire_time.to_bits() != l.fire_time.to_bits() {
        return Some(format!("m_firetime {:e} vs {:e}", k.fire_time, l.fire_time));
    }
    if k.last_selected != l.last_selected {
        return Some(format!("m_last_selected {} vs {}", k.last_selected, l.last_selected));
    }
    None
}

impl Kit {
    /// The player's M51 kit: the rifle in hand (item index `selected`), the hot swaps 0 and 1,
    /// `buttons` the layout's SwapWeapon1 / SwapWeapon2 pad buttons.
    pub fn rifle_pistol(selected: i32, buttons: [u8; 4]) -> Kit {
        Kit {
            on: true,
            fire: buttons[2],
            reload_button: buttons[3],
            items: vec![(1, true), (2, true)],
            selected,
            hotswap: [0.0, 1.0],
            buttons: [buttons[0], buttons[1]],
            ..Default::default()
        }
    }

    /// The layout's SwapWeapon1 / SwapWeapon2 buttons from the record's `K` bytes (0xc-0x1e: six
    /// stick bytes, then the 13 functions' buttons), Fire's and Reload's (function 6).
    pub fn buttons_of(k: &[u8]) -> Option<[u8; 4]> {
        Some([*k.get(6 + 9)?, *k.get(6 + 10)?, *k.get(6 + 2)?, *k.get(6 + 6)?])
    }

    fn wrap(&self, i: i32) -> i32 {
        let n = self.items.len() as i32;
        // (kit.h's wrap: -1 for the count itself or an empty kit, else taken round the count)
        if i == n || n == 0 {
            return -1;
        }
        ((i % n) + n) % n
    }

    /// The kit as a record's first `W` line holds it (lane S14): its items' weapons (`of` the
    /// EQUIP id's ZWEAPON entry; an id the list lacks refused where read), fire modes, magazines
    /// and fire delay; the fire classes (`gamez::chars::fire_class`), the hot swaps' L1 0 and L2 1,
    /// the selector willing to take items 0 and 1 only (isSelectableItem past them: not written);
    /// `buttons` the layout's SwapWeapon1, SwapWeapon2, Fire and Reload.
    pub fn from_line(l: &crate::record::KitLine, of: &dyn Fn(u8) -> Option<KitWeapon>, buttons: [u8; 4]) -> Kit {
        let weapons: Vec<Option<KitWeapon>> = l
            .items
            .iter()
            .map(|it| {
                if it.id < 0 {
                    None
                } else {
                    Some(of(it.id as u8).unwrap_or(KitWeapon {
                        id: it.id as u8,
                        ..Default::default()
                    }))
                }
            })
            .collect();
        Kit {
            on: true,
            fire: buttons[2],
            reload_button: buttons[3],
            items: l
                .items
                .iter()
                .enumerate()
                .map(|(i, it)| {
                    (
                        if it.id < 0 {
                            0
                        } else {
                            gamez::chars::fire_class(it.id as u8) as i32
                        },
                        i < 2,
                    )
                })
                .collect(),
            selected: l.selected,
            hotswap: [0.0, 1.0],
            buttons: [buttons[0], buttons[1]],
            requested: l.requested,
            weapons,
            fire_modes: l.items.iter().map(|it| it.fire_mode).collect(),
            cur_mag: l.items.iter().map(|it| it.cur_mag).collect(),
            reloads: l.items.iter().map(|it| it.reloads).collect(),
            fire_delay: l.fire_delay,
            alt_fire_delay: l.alt_fire_delay,
            trigger: l.trigger.as_ref().map_or(0, |t| t.trigger),
            waiting_to_raise: l.waiting_to_raise,
            burst_count: l.burst_count,
            m_81c: l.m_81c,
            tracer_count: l.tracer_count,
            wep: l.wep.as_ref().and_then(WeaponUp::of),
            waiting_to_fire: l.waiting_to_fire,
            last_selected: -1,
            ..Default::default()
        }
    }

    /// (lane pplayer7) The kit as the player's creation and the mission's start leave it, before its
    /// first PreTick's FirstFrame has run its fire modes: PostCreateSeal's SetItem for each of the
    /// type's weapons in order (`items`: the weapon, its `Ammo_Capacity` and `NumMags` -- the custom
    /// type's counts are 0, so SetItemAmmo(slot, ammo) fills `NumMags` magazines of the capacity, at
    /// most 10), the current magazine 0 and the fire mode 0 (SetItemByIndex), item 0 selected;
    /// then CZKit::FirstFrame's modes -- CycleFireMode on the selected item, item 0 to mode 2 when it
    /// has it (and item 1 likewise: `m_fd3` clear, the hand's mode none); the saved fire modes
    /// (`data_0045A0C1`) are a profile's, none on a new game. The weapon-up (`wep`) the
    /// constructors' (below).
    pub fn created(items: &[(KitWeapon, i32, i32)], buttons: [u8; 4]) -> R<Kit> {
        let line = crate::record::KitLine {
            num_items: items.len() as i32,
            items: items
                .iter()
                .map(|(w, cap, mags)| {
                    let mut reloads = [0; 10];
                    for r in reloads.iter_mut().take((*mags).clamp(0, 10) as usize) {
                        *r = *cap;
                    }
                    crate::record::KitItem { id: w.id as i32, fire_mode: 0, cur_mag: 0, reloads }
                })
                .collect(),
            ..Default::default()
        };
        let ws: Vec<KitWeapon> = items.iter().map(|x| x.0).collect();
        let mut k = Kit::from_line(&line, &|id| ws.iter().find(|w| w.id == id).copied(), buttons);
        // the weapon-up as the constructors leave it: CZSealBody's m_weapon_state 2 (put away) and
        // WepWaitOn's times (up 0.1, held 100000, down 0.5, their sum 100000.6), m_wep_seq at rest
        // (CSequence's zeros); CSealCtrl's m_wep_state CAiTimer(0.0f) with m_min 5, m_range 0
        k.wep = Some(WeaponUp { state: 2, seq: [0.0; 4], times: [0.1, 100000.0, 0.5, 100000.6], timer: [5.0, 0.0, 0.0] });
        k.cycle_fire_mode(0)?;
        for i in 0..2 {
            if let Some(Some(w)) = k.weapons.get(i)
                && w.has_fire_modes[2]
            {
                k.fire_modes[i] = 2;
            }
        }
        Ok(k)
    }

    /// `CSealCtrl::SetTrigger(down)`: the trigger's edge state stepped by the button.
    pub fn set_trigger(&mut self, down: bool) {
        self.trigger = match (self.trigger, down) {
            (0, d) => {
                if d {
                    2
                } else {
                    0
                }
            }
            (1, d) | (2, d) => {
                if d {
                    1
                } else {
                    3
                }
            }
            (3, d) => {
                if d {
                    2
                } else {
                    0
                }
            }
            (t, _) => t,
        };
    }

    /// `CurItemHasAmmo()` (ItemHasAmmo under the item's fire mode: a launcher's mode refused by the
    /// callers) and `CurMagHasAmmo()` (infinite ammunition: always).
    pub fn cur_item_has_ammo(&self) -> bool {
        self.item_has_ammo(self.selected.max(0) as usize)
    }
    pub fn cur_mag_has_ammo(&self, infinite: bool) -> bool {
        if infinite {
            return true;
        }
        let i = self.selected.max(0) as usize;
        self.reloads
            .get(i)
            .zip(self.cur_mag.get(i))
            .is_some_and(|(r, &m)| r.get(m.max(0) as usize).copied().unwrap_or(0) > 0)
    }

    /// `CZKit::WillFireWeapon()` on the kit alone (lane ai17: the player's and an AI's kit): `wep_w` the
    /// weapon-up sequence's Weight, `infinite` the SEAL's infinite ammunition, `can_fire(not_thrown)` the body's
    /// CanFire(true, not_thrown), asked only where the game asks it.
    pub fn will_fire_gate(&mut self, wep_w: f32, infinite: bool, can_fire: &mut dyn FnMut(bool) -> R<bool>) -> R<bool> {
        let i = self.selected.max(0) as usize;
        let Some(w) = self.weapons.get(i).copied().flatten() else {
            return Ok(false);
        };
        if !w.known {
            return Err("an item the weapon list lacks (its kind)");
        }
        let t = w.id_type;
        let not_thrown = t != 121 && t != 151;
        let trig = self.trigger;
        if trig == 0 || trig == 3 {
            self.burst_count = 0;
            return Ok(false);
        }
        let shots = self.shot_count();
        let mut go = true;
        if !(trig == 1 || trig == 2) && !self.waiting_to_raise {
            go = false;
        }
        let direct = direct_fire(t);
        if go && !self.waiting_to_raise && wep_w < 1.0 && direct {
            self.waiting_to_raise = true;
            return Ok(false);
        }
        if go
            && (!(direct && wep_w < 1.0) || t == 205)
            && self.burst_count < shots
            && can_fire(not_thrown)?
            && self.m_81c <= 0.0
            && (self.cur_mag_has_ammo(infinite) || !uses_ammo(w.id))
        {
            // (offline the explosives' count is not asked: a grenade's pull fires -- lane S23 -- and
            // the explosives' and launchers' rounds are refused where they are handled)
            if matches!(t, 151 | 171 | 185) || (t == 121 && self.throw_k.is_none()) {
                return Err("a throwable's or an explosive's pull (the explosives' count): not written");
            }
            if self.launcher_mode()? && !self.cur_item_has_ammo() {
                return Ok(false);
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// CZKit::Tick's empty magazine with no pull (lane ai17: the player's and an AI's kit): a gun using ammunition, the
    /// burst not spent and the trigger down or falling -- a round left in the item asks the reload (true: the caller's
    /// `kit_reload`), else the burst counted. Offline: no refill.
    pub fn empty_click(&mut self, infinite: bool) -> bool {
        let i = self.selected.max(0) as usize;
        let Some(w) = self.weapons.get(i).copied().flatten() else { return false };
        if self.cur_mag_has_ammo(infinite) || !(uses_ammo(w.id) && direct_fire(w.id_type)) {
            return false;
        }
        let shots = self.shot_count();
        let more = self.burst_count < shots;
        let click = more && (self.trigger == 1 || self.trigger == 2);
        if click {
            if more && self.cur_item_has_ammo() {
                return true;
            } else if more {
                self.burst_count += 1;
            }
        }
        false
    }

    /// `GetShotCount()`: one without ammunition, none on safety, three in burst, all in automatic.
    pub fn shot_count(&self) -> i32 {
        if !self.cur_item_has_ammo() {
            return 1;
        }
        match self.fire_modes[self.selected.max(0) as usize] {
            0 => 0,
            1 => 1,
            m if m > 3 => 1,
            2 => 3,
            3 => 10000,
            _ => 0,
        }
    }

    /// `GetFireDelay()`: the item's FireWait (0.1 without one), 1 on safety, 0.8 of it in burst and
    /// automatic.
    pub fn get_fire_delay(&self) -> f32 {
        let delay = self.cur().map_or(0.1, |w| w.fire_wait);
        match self.fire_modes[self.selected.max(0) as usize] {
            0 => 1.0,
            1 => delay,
            m if m > 3 => delay,
            2 | 3 => 0.8 * delay,
            _ => 0.2 * delay,
        }
    }

    /// `GetCurItem()`: the selected item's weapon.
    pub fn cur(&self) -> Option<KitWeapon> {
        self.weapons.get(self.selected.max(0) as usize).copied().flatten()
    }

    /// (lane hud6) `HasItemWithAmmo(item)`: the first item of that id, a magazine of it holding rounds (the
    /// team panel's satchel dot asks 152).
    pub fn has_item_with_ammo(&self, id: u8) -> bool {
        self.weapons.iter().position(|w| w.is_some_and(|w| w.id == id)).is_some_and(|i| self.item_has_ammo(i))
    }

    /// (lane ai26) seal_ai.cpp's HasGrenadeRounds(ai, item, count >= 0): `HasItem(item)` and `GetAmmoTotal(GetItemIndex(item))
    /// >= count` -- GetItemIndex the first item of that id with a magazine holding rounds, else the last of that id;
    /// GetAmmoTotal the sum of its ten magazines.
    pub fn has_rounds(&self, id: u8, count: i32) -> bool {
        let mut found = None;
        for (i, w) in self.weapons.iter().enumerate() {
            if w.is_some_and(|w| w.id == id) {
                found = Some(i);
                if self.reloads.get(i).is_some_and(|r| r.iter().any(|&x| x > 0)) {
                    break;
                }
            }
        }
        let Some(i) = found else { return false };
        self.reloads.get(i).map_or(0, |r| r.iter().sum::<i32>()) >= count
    }

    /// (lane ai24) `CZKit::SetCurFireMode(mode)` (OVL2 0x5C37B0) for a mode up to AUTOFIRE (3): set when the item has
    /// it (`m_maxfiremode`) and the ammunition (ItemHasAmmo); m_weaponinfoChanged (the HUD's) not kept. False with no item.
    pub fn set_cur_fire_mode(&mut self, mode: i32) -> bool {
        let Some(w) = self.cur() else { return false };
        let sel = self.selected.max(0) as usize;
        if mode <= w.max_fire_mode && self.item_has_ammo(sel) && sel < self.fire_modes.len() {
            self.fire_modes[sel] = mode;
        }
        true
    }

    /// `ItemHasAmmo(index)`: a magazine of the item holding rounds.
    pub fn item_has_ammo(&self, i: usize) -> bool {
        i < self.reloads.len() && self.reloads[i].iter().any(|&r| r > 0)
    }

    /// A launcher's fire mode on the selected item (`m_firemode > AUTOFIRE`: CurWeaponIsM203Mode,
    /// CurWeaponIsLauncherMode and CurWeaponIsGrenadeLauncherMode ask the weapon's kind past it --
    /// not written: refused).
    pub(crate) fn launcher_mode(&self) -> R<bool> {
        match self.fire_modes.get(self.selected.max(0) as usize) {
            Some(&m) if m > 3 => Err("a launcher's fire mode (CurWeaponIsM203Mode / LauncherMode): not written"),
            _ => Ok(false),
        }
    }

    /// `CycleFireMode()`: zoomed past 1.01 nothing; else the selected item's mode stepped -- past
    /// its last back to 1 (a launcher's next mode: refused) -- and stepped again over a mode the
    /// weapon lacks. The hand's mode and item it keeps are not compared.
    fn cycle_fire_mode(&mut self, depth: u32) -> R<()> {
        let i = self.selected.max(0) as usize;
        let Some(w) = self.weapons.get(i).copied().flatten() else {
            return Ok(());
        };
        if depth > 8 {
            return Err("CycleFireMode's recursion over modes the weapon lacks");
        }
        if !w.known {
            return Err("an item the weapon list lacks (its fire modes)");
        }
        if self.zoom <= 1.01 {
            self.fire_modes[i] += 1;
            if w.max_fire_mode < self.fire_modes[i] {
                if w.id_type == 145 || w.id_type == 141 {
                    return Err("a launcher's next fire mode (NextFireMode): not written");
                } else if w.max_fire_mode != 0 {
                    self.fire_modes[i] = 1;
                }
            }
            let m = self.fire_modes[i];
            let has = m > 4 || (m >= 0 && w.has_fire_modes[m as usize]);
            if !has {
                return self.cycle_fire_mode(depth + 1);
            }
        }
        Ok(())
    }

    /// `SetFireDelay(delay, alt)`: -1 the current item's reload wait -- its ReloadDelayAfterShot
    /// when `alt`, else its ReloadDelay -- (none: the delay kept), else the delay given.
    fn set_fire_delay(&mut self, delay: f32, alt: bool) -> R<()> {
        if delay == -1.0 {
            if let Some(w) = self.cur() {
                if !w.known {
                    return Err("an item the weapon list lacks (its reload wait)");
                }
                self.fire_delay = if alt { w.reload_delay_after_shot } else { w.reload_delay };
            }
        } else {
            self.fire_delay = delay;
        }
        self.alt_fire_delay = alt;
        Ok(())
    }
}

impl Body {
    fn f587f10(&self, cx: &Ctx) -> bool {
        self.is_current(cx, 10) || self.is_current(cx, 11)
    }
    fn f587f50(&self, cx: &Ctx) -> bool {
        self.is_current(cx, 8) || self.is_current(cx, 9)
    }
    fn f587f90(&self, cx: &Ctx) -> bool {
        self.is_current(cx, cx.t("EEF8")) || self.is_current(cx, cx.t("EF00"))
    }
    fn f587fe0(&self, cx: &Ctx) -> bool {
        self.is_current(cx, cx.t("EEE8")) || self.is_current(cx, cx.t("EEF0"))
    }
    fn f588030(&self, cx: &Ctx) -> bool {
        self.is_current(cx, cx.t("EED0")) || self.is_current(cx, cx.t("EED8"))
    }
    fn top_type(&self) -> R<i32> {
        Ok(self.top()?.anim_type as i32)
    }
    /// A type the decoded `AnimTypes` statics name (refused when the context lacks it).
    fn ty(cx: &Ctx, n: &str) -> R<i32> {
        match cx.types.get(n) {
            Some(&t) => Ok(t),
            None => Err("an AnimTypes static the context lacks (sim::kit::var_types)"),
        }
    }

    /// `IsThrowing(started)`.
    pub(crate) fn is_throwing(&self, cx: &Ctx, started: bool) -> R<bool> {
        let t = self.top_type()?;
        for n in [
            "ThrowGrenade",
            "CrouchThrowGrenade",
            "ProneThrowGrenade",
            "TossGrenade",
            "PistolTossGrenade",
            "ProneTossGrenade",
            "PistolProneTossGrenade",
        ] {
            if t == Self::ty(cx, n)? {
                return Ok(true);
            }
        }
        Ok(!started && (t == Self::ty(cx, "TossGrenadePeekRight")? || t == Self::ty(cx, "TossGrenadePeekLeft")?))
    }

    /// `func_0058A470(type)`: the type anywhere on the stack.
    fn on_stack(&self, ty: i32) -> bool {
        self.stack.blends.iter().any(|b| b.anim_type as i32 == ty)
    }

    /// `IsReloading()`: the kit's fire delay (refused once a shot was asked), a reload's anim on
    /// top or anywhere on the stack, a moving reload's overlay.
    pub(crate) fn is_reloading(&self, cx: &Ctx) -> R<bool> {
        // IsFireDelayed (lane S14: the kit's fire delay is this side's)
        if self.kit.fire_delay > 0.0 {
            return Ok(true);
        }
        let t = self.top_type()?;
        let names = [
            "RifleReload",
            "PistolReload",
            "RifleCrouchReload",
            "PistolCrouchReload",
            "RifleProneReload",
            "PistolProneReload",
            "RifleM203Reload",
            "F0B8",
            "F0C0",
            "F0C8",
            "F098",
            "F0A0",
            "F0A8",
        ];
        for n in names {
            if t == Self::ty(cx, n)? {
                return Ok(true);
            }
        }
        for n in names {
            if self.on_stack(Self::ty(cx, n)?) {
                return Ok(true);
            }
        }
        // (lane S16) the overlay a moving reload's
        if let Some(id) = self.overlay_id() {
            return Ok(id == Self::ty(cx, "MovingRifleReload")? || id == Self::ty(cx, "MovingPistolReload")?);
        }
        if self.overlay && !self.ov_traced {
            return Err("IsReloading over the record's overlay (no ov group: its anim unknown)");
        }
        Ok(false)
    }

    /// `IsChangingWeapons(kit)`.
    pub(crate) fn is_changing_weapons(&self, cx: &Ctx, kit: bool) -> R<bool> {
        if kit && self.kit.requested {
            return Ok(true);
        }
        for t in [
            53,
            54,
            55,
            Self::ty(cx, "F0E0")?,
            Self::ty(cx, "F0E8")?,
            Self::ty(cx, "F108")?,
            Self::ty(cx, "F110")?,
        ] {
            if self.is_current(cx, t) {
                return Ok(true);
            }
        }
        // (lane S16) the overlay the walking swap's or SOCOM II's 0x3DF0F0 / 0x3DF0F8
        if let Some(id) = self.overlay_id() {
            return Ok(id == Self::ty(cx, "MovingRifle2Pistol")? || id == Self::ty(cx, "F0F0")? || id == Self::ty(cx, "F0F8")?);
        }
        if self.overlay && !self.ov_traced {
            return Err("IsChangingWeapons over the record's overlay (no ov group: its anim unknown)");
        }
        Ok(false)
    }

    /// `CanFire(kit, timing)`.
    pub(crate) fn can_fire(&self, cx: &Ctx, kit: bool, timing: bool) -> R<bool> {
        if !matches!(self.stack.state, 0 | 1 | 2 | 3 | 6) {
            return Ok(false);
        }
        // (lane pplayer9) m_iszooming: set by SetCurZoomState, cleared by CameraZoom's goal
        if self.iszooming {
            return Ok(false);
        }
        let top = self.top()?;
        if top.state == 8 {
            return Ok(false);
        }
        if self.is_throwing(cx, false)? || self.is_reloading(cx)? || self.is_changing_weapons(cx, kit)? {
            return Ok(false);
        }
        let t = top.anim_type as i32;
        for n in ["PistolStab", "Stab", "ApplyRestraints", "PistolApplyRestraints", "CQB", "PistolCQB"] {
            if t == Self::ty(cx, n)? {
                return Ok(false);
            }
        }
        if self.stack.state == 9 || self.f587f90(cx) {
            return Ok(false);
        }
        if self.overlay || self.fall.carry || self.stunned {
            return Ok(false);
        }
        if self.f587f50(cx) || self.f587f10(cx) {
            return Err("CanFire's item 151 test on a ladder's anims: not written");
        }
        if !timing {
            return Ok(true);
        }
        // the top blend's anims past their scripts' fire point (the last one's answer: the
        // first anim and its overlay chain)
        let rev = top.flags & crate::blend::flag::REVERSE != 0;
        let tf = top.tfrac;
        // (the first anim, then its overlays: the last one's answer)
        let a = top.anims.first().ok_or("an empty blend")?;
        let last = match a.overlays.last() {
            Some((s, _)) => s.ok_or("an overlay without its script")?,
            None => a.script.ok_or("no script")?,
        };
        let at = cx.common(last)?.tune.no_fire;
        Ok(if rev { tf < 1.0 - at } else { !(tf <= at) })
    }

    /// `func_005B4340(seal, 4)`: the change of an item (`act_ok`).
    fn can_act_4(&self, cx: &Ctx) -> R<bool> {
        self.act_ok(cx, 4)
    }

    /// (lane pplayer8) `CZSealBody::CanZoom()` (seal_env.cpp, OVL2 0x5A8DA0; offline): alive; standing,
    /// crouched, prone, peeking or in the air; the top blend not in state 8; not throwing (the start
    /// included), changing weapons (the kit asked), stabbing, restraining or in a CQB attack; no overlay;
    /// not mounted (func_0054F6E0: no turret or vehicle here -- the player is never mounted in `--play`);
    /// not in the defuse-bomb anim set (`animset` bit 4); no carried body homing (func_00579EA0: a body
    /// carried is refused, its blends are not this side's).
    pub(crate) fn can_zoom(&self, cx: &Ctx) -> R<bool> {
        if !self.alive || !matches!(self.stack.state, 0 | 1 | 2 | 3 | 6) {
            return Ok(false);
        }
        let top = self.top()?;
        if top.state == 8 || self.is_throwing(cx, false)? || self.is_changing_weapons(cx, true)? {
            return Ok(false);
        }
        let t = top.anim_type as i32;
        for n in ["PistolStab", "Stab", "ApplyRestraints", "PistolApplyRestraints", "CQB", "PistolCQB"] {
            if t == Self::ty(cx, n)? {
                return Ok(false);
            }
        }
        if self.overlay || self.animset & 4 != 0 {
            return Ok(false);
        }
        if self.fall.carry {
            return Err("CanZoom with a body carried (func_00579EA0: the carried body's top blend homing): not written");
        }
        Ok(true)
    }

    /// `CZSealBody::CanChangeItem()` (the network's test aside: a mission).
    pub(crate) fn can_change_item(&self, cx: &Ctx) -> R<bool> {
        if !self.alive || !self.can_fire(cx, true, true)? || !self.can_act_4(cx)? {
            return Ok(false);
        }
        if self.airborne || self.stack.state == 6 {
            return Ok(false);
        }
        // (m_eb8 and the trigger held: a press of the swap with the trigger down is refused by
        // the kit's fire state, below)
        Ok(true)
    }

    /// CSealCtrl::PreTick's hot swaps (functions 9 and 10 pressed: KEY_STATE 1): the body and the
    /// kit willing, the item made the current one (CZKit::SetCurItemByIndex) -- else the error
    /// sound. The Fire button down marks a shot (its kit timing is not written); `zoomed` the record's gate (kit zoom, scope, binoculars).
    pub fn hot_swap(&mut self, cx: &Ctx, pad: &[u8], zoomed: bool) -> R<()> {
        if !self.kit.on {
            return Ok(());
        }
        if pad.get(self.kit.fire as usize).copied().unwrap_or(0) != 0 {
            self.kit.fired = true;
        }
        for k in 0..2 {
            let b = self.kit.buttons[k];
            if pad.get(b as usize).copied().unwrap_or(0) != 1 {
                continue;
            }
            if zoomed {
                return Err("a zoomed SEAL's hot swap (m_iszooming, the scope's view): not written");
            }
            // (CZKit::CanChangeItem: m_waiting_to_fire and m_firetime, which a gun's shot never
            // sets -- an explosive's or a throw's is refused where it would be made)
            let hs = self.kit.hotswap[k];
            // (lane S22: isSelectableItem itself; the kit's own items' flags were 0 and 1 only)
            let selectable = |b: &Self| -> R<bool> {
                if b.kit.weapons.is_empty() {
                    let i = b.kit.wrap(hs as i32);
                    return Ok(i >= 0 && b.kit.items[i as usize].1);
                }
                b.is_selectable_item(hs as i32)
            };
            if self.can_change_item(cx)? && selectable(self)? && hs <= self.kit.items.len() as f32 {
                self.set_cur_item(hs as i32)?;
            }
        }
        Ok(())
    }

    /// `CZKit::SetCurItemByIndex(index)`: the same item only checks its reticle; else the item
    /// selected and ChangeItemModel's request by the new item's fire class.
    pub fn set_cur_item(&mut self, index: i32) -> R<()> {
        let i = self.kit.wrap(index);
        if i == -1 || i == self.kit.selected {
            return Ok(());
        }
        self.kit.selected = i;
        // (lane S23) the controller told: SetThrowing(false), func_00592D40 (the power 0)
        self.kit.throwing = false;
        self.kit.power = 0.0;
        let class = self.kit.items[i as usize].0;
        // (lane S22) the weapon-up's wait by the item's type: on for a primary, a sidearm or a
        // launcher (WepWaitOn), off for the rest (WepWaitOff)
        if let Some(w) = self.kit.wep.as_mut() {
            w.times = if matches!(class, 1 | 2 | 4) { [0.1, 100000.0, 0.5, 100000.6] } else { [0.0; 4] };
        }
        match class {
            1 | 2 => {
                if self.item != class {
                    self.kit.requested = true;
                    self.kit.bit13 = false;
                }
            }
            // (lane S22) a grenade or an explosive: asked for whatever the hand holds, its node hung
            // on "aimnodes" inactive (AttachItemNode: no body part -- nothing the pose reads)
            3 => {
                self.kit.requested = true;
                self.kit.bit13 = false;
            }
            4 => return Err("a launcher's selection (ChangeItemModel 4, func_005A6D30's anim set): not written"),
            _ => return Err("an item with no fire class (AttachItemNode): not written"),
        }
        // (lane S14) a fire mode chosen when the item has none: one CycleFireMode
        if self.kit.fire_modes.get(i as usize) == Some(&0) {
            self.kit.cycle_fire_mode(0)?;
        }
        Ok(())
    }

    /// `CZKit::isSelectableItem(index)` (lane S22): not a grenade launcher's ammunition (types 171,
    /// 185), no item past 201 nor of nine kinds. Refused: a launcher (its mode and the body's test),
    /// the detonator (the remote charges down), an empty slot.
    pub(crate) fn is_selectable_item(&self, index: i32) -> R<bool> {
        let i = self.kit.wrap(index);
        if i == -1 {
            return Ok(false);
        }
        let Some(w) = self.kit.weapons.get(i as usize).copied().flatten() else {
            return Err("isSelectableItem on an empty slot (m_item[i] null): not written");
        };
        let t = gamez::chars::id_type(w.id);
        if t == 171 || t == 185 {
            return Ok(false);
        }
        if t == 145 {
            return Err("isSelectableItem on a launcher (func_005C45C0's mode, func_005857E0): not written");
        }
        Ok(match w.id {
            202..=255 => false,
            194 | 154 | 152 | 195 | 151 | 141 => false,
            193 => return Err("isSelectableItem on the detonator (the remote charges down): not written"),
            _ => true,
        })
    }

    /// `m_kit.GetCurItemFireClass()` (lane S18: UpdateAimParams' item).
    pub fn cur_fire_class(&self) -> Option<u8> {
        self.kit.items.get(usize::try_from(self.kit.selected).ok()?).map(|i| i.0 as u8)
    }

    /// `CZKit::PreTick` (WeaponsTick's last call): an item asked for handed to the body with its
    /// fire class (func_005A64C0), the request bits cleared.
    pub fn kit_pre_tick(&mut self, cx: &Ctx) -> R<()> {
        if !self.kit.on {
            return Ok(());
        }
        if self.kit.requested {
            let class = self.kit.items[self.kit.selected as usize].0;
            self.change_item(cx, self.item, class, self.kit.bit13)?;
            self.kit.swaps += 1;
        }
        self.kit.requested = false;
        self.kit.bit13 = false;
        Ok(())
    }

    /// A part event for the pose (lane S18: `crate::blend::PartEv`).
    fn part_ev(&mut self, e: crate::blend::PartEv) {
        self.stack.log.0.push(e);
    }

    /// `ChangeToPistolMode(hand)` (OVL2 0x5A7260): the pistol into the right hand when asked
    /// (func_005A7690), the rifle slung on the lower spine -- still in its slot, made inactive --,
    /// the weapon's slot cleared, the pistol the item in hand (lane S18: the parts' work logged).
    pub(crate) fn change_to_pistol_mode(&mut self, hand: bool) {
        use crate::blend::{Hang, PartEv::*};
        if hand {
            self.parenting_pistol_rhand();
        }
        for e in [Hang(1, Hang::Spinelo), Slot(1, true), Inactive(1), NoWeapon] {
            self.part_ev(e);
        }
        self.item = ITEM_PISTOL;
    }

    /// `ChangeToRifleMode(holster)` (OVL2 0x5A70F0): the rifle into the right hand (func_005A7480),
    /// the pistol holstered as gear when asked, the weapon's slot cleared, the rifle the item in
    /// hand.
    pub(crate) fn change_to_rifle_mode(&mut self, holster: bool) {
        use crate::blend::{Hang, PartEv::*};
        for e in [Hang(1, Hang::RHand), Slot(1, true), Inactive(1)] {
            self.part_ev(e);
        }
        if holster {
            self.parenting_pistol_thigh();
        }
        self.part_ev(NoWeapon);
        self.item = ITEM_RIFLE;
    }

    /// ParentPistolToRHandCallback / func_005A7690: the pistol into the right hand, in its slot.
    fn parenting_pistol_rhand(&mut self) {
        use crate::blend::{Hang, PartEv::*};
        for e in [Hang(2, Hang::RHand), Slot(2, true), Inactive(2)] {
            self.part_ev(e);
        }
    }

    /// ParentPistolToRThighAsGearCallback: the pistol holstered on the right thigh as gear.
    fn parenting_pistol_thigh(&mut self) {
        use crate::blend::{Hang, PartEv::*};
        for e in [Hang(2, Hang::RThigh), Slot(2, false), Inactive(2), AsGear(2)] {
            self.part_ev(e);
        }
    }

    /// `func_005A64C0(from, to, now)`: an item in hand changed -- the swap's anim by the stance,
    /// or the change made at once.
    fn change_item(&mut self, cx: &Ctx, from: i32, to: i32, now: bool) -> R<()> {
        if now {
            return Err("an item change made at once (the kit's parts put right): not written");
        }
        if from == 4 || to == 4 {
            return Err("a launcher's change (func_005A6B70, func_005A6D30): not written");
        }
        let from_hand = from == ITEM_RIFLE || from == ITEM_PISTOL;
        let to_hand = to == ITEM_RIFLE || to == ITEM_PISTOL;
        if !from_hand {
            return Err("a change from no hand's item (the rifle's or the pistol's parent read): not written");
        }
        if !to_hand {
            // (lane S22) a hand's item to a grenade's (fire class 3): the item in hand kept, the
            // parts saved and eased over 0.3 s -- no anim, no fire points looked up
            self.stack.note_save();
            self.stack.interp1 = 0.3;
            self.stack.interp2 = 0.3;
            return Ok(());
        }
        let v = self.vel_m;
        let moving = v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > 400.0;
        match to {
            1 if from != 1 && from != 3 => match self.stack.state {
                // (lane S16) the walking swap: MovingRifle2Pistol's push, the body's overlay
                s @ (0 | 1) if moving => {
                    self.push(cx, Self::ty(cx, "MovingRifle2Pistol")?, s, false)?;
                }
                0 => {
                    self.change_to_pistol_mode(false);
                    self.push(cx, 53, 0, true)?;
                }
                1 => {
                    self.change_to_pistol_mode(false);
                    self.push(cx, 54, 1, true)?;
                }
                2 => {
                    self.change_to_pistol_mode(false);
                    self.push(cx, 55, 2, true)?;
                }
                _ => {
                    self.change_to_rifle_mode(true);
                    self.change_mode(cx, 1)?;
                }
            },
            1 => {
                self.change_to_rifle_mode(true);
                self.change_mode(cx, 1)?;
            }
            2 if from != 2 && from != 3 => match self.stack.state {
                s @ (0 | 1) if moving => {
                    self.push(cx, Self::ty(cx, "MovingRifle2Pistol")?, s, false)?;
                }
                0 => {
                    self.change_to_pistol_mode(false);
                    self.take_over(cx, ITEM_PISTOL)?;
                    self.push(cx, 53, 0, false)?;
                }
                1 => {
                    self.change_to_pistol_mode(false);
                    self.take_over(cx, ITEM_PISTOL)?;
                    self.push(cx, 54, 1, false)?;
                }
                2 => {
                    self.change_to_pistol_mode(false);
                    self.take_over(cx, ITEM_PISTOL)?;
                    self.push(cx, 55, 2, false)?;
                }
                _ => {
                    self.change_to_pistol_mode(true);
                    self.take_over(cx, ITEM_PISTOL)?;
                    self.change_mode(cx, 2)?;
                }
            },
            2 => {
                self.change_to_pistol_mode(true);
                self.change_mode(cx, 2)?;
            }
            _ => unreachable!(),
        }
        self.find_points();
        Ok(())
    }

    /// `seal->m_curr_aimpt = GetFirepointNode("aimpoint"); m_curr_firept = ("firepoint")` (lane
    /// S20): logged for the aim with the kit's current fire class (`GetCurItemFireClass`: none
    /// selected is class 0).
    pub(crate) fn find_points(&mut self) {
        let fc = self.cur_fire_class().unwrap_or(0);
        self.part_ev(crate::blend::PartEv::FindPoints(fc));
    }

    /// `func_005A60D0(item, 0)`: to the pistol the rifle stowed (parts only); to the rifle its
    /// mode, every blend taken over to it.
    pub(crate) fn change_mode(&mut self, cx: &Ctx, item: i32) -> R<()> {
        use crate::blend::{Hang, PartEv::*};
        if item == ITEM_PISTOL {
            // (lane S18) the rifle slung on the lower spine as gear
            for e in [Hang(1, Hang::Spinelo), Inactive(1), AsGear(1)] {
                self.part_ev(e);
            }
        } else if item == ITEM_RIFLE {
            self.change_to_rifle_mode(false);
            self.take_over(cx, ITEM_RIFLE)?;
            self.part_ev(AsGear(2));
        }
        // (lane S20) FindFirepoints
        self.find_points();
        Ok(())
    }

    /// `func_0057D5E0(item)`: unless a rifle swap is current, every blend's representative's type
    /// taken over to the item (func_0058C820) and its anim looked up again (the weapon's, else
    /// weapon 0's), `m_curblend` the top's base type.
    pub(crate) fn take_over(&mut self, cx: &Ctx, item: i32) -> R<()> {
        if self.is_current(cx, Self::ty(cx, "SwapRifle")?) {
            return Ok(());
        }
        let saved = self.item;
        self.item = item;
        let mut out = Ok(());
        for i in (0..self.stack.blends.len()).rev() {
            let id = self.stack.blends[i].rep().id as i32;
            let t = match self.for_item(cx, id) {
                Ok(t) => t,
                Err(e) => {
                    out = Err(e);
                    break;
                }
            };
            let s = match cx.script(t, self.weapon_id)? {
                Some(s) => Some(s),
                None => cx.script(t, 0)?,
            };
            let b = &mut self.stack.blends[i];
            let r = 0;
            b.anims[r].id = t as i16;
            if let Some(s) = s {
                b.anims[r].script = Some(s);
            }
        }
        self.item = saved;
        out?;
        let top = self.top()?.rep().id as i32;
        self.curblend = cx.base(top) as i16;
        Ok(())
    }

    /// The weapons' parenting a blend's callback runs (ParentPistolToRHandCallback,
    /// ParentPistolToRThighAsGearCallback, func_005A7520, func_005A73C0): the parts' nodes moved
    /// between the hands, the thigh and the spine -- nothing the machine holds.
    pub(crate) fn run_parenting(&mut self, func: u32) -> R<()> {
        use crate::blend::{Hang, PartEv::*};
        // (lane S18: logged for the pose) 1 ParentPistolToRThighAsGearCallback, 2
        // ParentPistolToRHandCallback, 3 func_005A7520 (the rifle into the right hand), 4
        // func_005A73C0 (the rifle slung on the lower spine as gear)
        match func {
            1 => self.parenting_pistol_thigh(),
            2 => self.parenting_pistol_rhand(),
            3 => {
                for e in [Hang(1, Hang::RHand), Slot(1, true), Inactive(1)] {
                    self.part_ev(e);
                }
            }
            4 => {
                for e in [Hang(1, Hang::Spinelo), Slot(1, false), Inactive(1), AsGear(1)] {
                    self.part_ev(e);
                }
            }
            // (a callback taken from a record, whose function the record does not name: the pose
            // refuses it)
            0 => self.part_ev(Unknown),
            // (lane combat3) func_005A2680, the death's: func_005A0040 drops the kit as pickups (DropItem's
            // parts: the pose refuses it until written)
            5 => self.part_ev(DropKit),
            _ => return Err("a parenting callback the kit does not know"),
        }
        Ok(())
    }

    /// Tick_0's item overlays (`func_0058C9E0(type, m_item)` on each anim of the top blend): the
    /// item's own type where it differs -- its script hung on the anim as an overlay (AddOverlay at
    /// 1.0, lane S14) -- else the anim's overlays cleared; with the top blend looping and the
    /// weapon-up's sequence weighing in (`m_wep_seq`'s weight, the record's: WeaponsTick not written)
    /// outside the throwables' set, the first-person overlay (lane S14): the type's rifle base
    /// (func_0058C820(type, 1)) taken to the item's first-person variant (func_0058C970: RifleFPAnim,
    /// PistolFPAnim), its script hung at the sequence's weight -- none, the chain cut there.
    pub(crate) fn item_overlays(&mut self, cx: &Ctx) -> R<()> {
        let looped = self.top()?.flags & crate::blend::flag::LOOPED != 0;
        let item = self.item;
        let n = self.top()?.anims.len();
        for k in 0..n {
            let id = self.top()?.anims[k].id as i32;
            let t = match item {
                1 => id,
                2 => {
                    let r = cx.sets.pistol_anim(cx.set.get(), id)?;
                    if r < 0 { id } else { r }
                }
                _ => id,
            };
            let script = if t as i16 as i32 == id { None } else { cx.script(t, 0)? };
            // the item's script hung on the anim at 1.0 (AddOverlay), else the anim's overlays cut
            self.top_mut()?.anims[k].overlays.clear();
            if let Some(sc) = script {
                self.top_mut()?.anims[k].overlays.push((Some(sc), 1.0));
            }
            if looped && self.wep_w > 0.0 && self.animset & 8 == 0 {
                // func_0058C820(type, 1): the rifle's base anim, else the type
                let b = cx.base(id);
                let t1 = if b >= 0 { b } else { id };
                let t2 = match item {
                    1 => cx.sets.rifle_fp_anim(cx.set.get(), t1)?,
                    2 => cx.sets.pistol_fp_anim(cx.set.get(), t1)?,
                    _ => t1,
                };
                let fp = if t2 < 0 { None } else { cx.script(t2, 0)? };
                if let Some(fp) = fp {
                    let w = self.wep_w;
                    self.top_mut()?.anims[k].overlays.push((Some(fp), w));
                }
            }
        }
        Ok(())
    }

    // ---- lane S16: the weapon-up (the controller's SetWeaponState by the trigger, WeaponsTick)

    /// `CZSealBody::SetWeaponState(state)` (OVL2 0x5DFE30): nothing for the state it is in (bit 4
    /// aside), 16 or 4; drawing (1) -- with `m_258`'s bit 0 (`may`) -- the busy draw (17), the
    /// sequence started from rest (the wait's times) unless item 190 is in hand, or the busy bit
    /// cleared once past the rise; putting away (2) the sequence run back from its weight (at most
    /// 0.99) over the fall, the busy put-away (18).
    pub(crate) fn set_weapon_state(&mut self, state: u32, may: bool) -> R<()> {
        let id = self.kit.cur().map(|w| w.id);
        let Some(w) = self.kit.wep.as_mut() else {
            return Ok(());
        };
        if state == w.state & !0x10 {
            return Ok(());
        }
        let mut t = w.seq[3];
        if t > 0.0 {
            t = w.times[3] - t;
        }
        match state {
            16 | 4 => {}
            1 => {
                if may {
                    w.state = 17;
                    if t == 0.0 {
                        if id.is_some_and(|i| i != 190) {
                            // CSequence::Start(up, hold, down)
                            let [up, hold, down, _] = w.times;
                            w.seq = [up, hold, down, down + (up + hold)];
                        }
                    } else if !(t < w.times[0]) && t < w.times[0] + w.times[1] {
                        w.state &= !0x10;
                    }
                }
            }
            2 => {
                let lw = seq_linear_weight(&mut w.seq);
                let x = if 0.99 < lw { 0.99 } else { lw };
                w.seq[3] = x * w.times[2];
                w.state = 18;
            }
            // (lane aibody16) the switch has no default (seal_weapon.cpp): any other state -- func_00565B80's 0 --
            // writes nothing
            _ => {}
        }
        Ok(())
    }

    /// CSealCtrl::PreTick's weapon state (after SetTrigger, not throwing): `ws` 2, or 1 with targets
    /// in view (`m_targetSum`) or zoomed in a scope; the trigger pulled (falling) or held draws (a
    /// grenade's pull with ammunition starts the throw: refused), the timer restarted; let go
    /// (rising) restarts it; up, a grenade puts away, else `ws` 2 waits the timer out (5 s) before 1,
    /// any other restarts the timer -- SetWeaponState(`ws`). `gate` the input off or a menu up
    /// (lane n36: ThrottlesPreTick's arm, run before -- `sim::play` -- let the trigger go and set state 2; PreTick returned).
    /// (lane pplayer5) `target_sum` `None`: m_targetSum not known (the player's sense not computed) --
    /// refused where it decides the state (the trigger up, no grenade, no scope).
    pub fn weapon_ctrl(&mut self, dt: f32, target_sum: Option<u32>, scoped: bool, may: bool, gate: bool) -> R<()> {
        if !self.kit.on || self.kit.wep.is_none() {
            return Ok(());
        }
        if gate {
            // ThrottlesPreTick's arm let the trigger go and put the weapon away (sim::play's), and PreTick returned
            return Ok(());
        }
        let grenade = self.kit.cur().is_some_and(|w| w.id_type == 0x79);
        let mut ws = 2u32;
        if scoped {
            ws = 1;
        } else if self.kit.trigger == 0 && !grenade {
            if target_sum.ok_or("m_targetSum (the player's targets seen: CSealCtrl::SensorTick's perception, the AI's): not computed")? as i32 > 0 {
                ws = 1;
            }
        } else if target_sum.is_some_and(|t| t as i32 > 0) {
            ws = 1;
        }
        let period = |w: &WeaponUp| -> R<f32> {
            // CAiTimer::Period: the minimum, plus a draw over the range when there is one
            if w.timer[1] != 0.0 {
                return Err("the weapon timer's random period (rand()): not written");
            }
            Ok(w.timer[0])
        };
        match self.kit.trigger {
            2 => {
                let w = self.kit.wep.as_mut().unwrap();
                w.timer[2] = period(w)?;
                if grenade && self.kit.cur_item_has_ammo() {
                    // (lane S23) the pull: m_throwing, the trigger let go twice -- no weapon state
                    if self.kit.throw_k.is_none() {
                        return Err("a grenade's pull (the throw begun): not written");
                    }
                    self.kit.throwing = true;
                    self.kit.set_trigger(false);
                    self.kit.set_trigger(false);
                    return Ok(());
                }
                self.set_weapon_state(1, may)?;
            }
            1 => {
                self.set_weapon_state(1, may)?;
                let w = self.kit.wep.as_mut().unwrap();
                w.timer[2] = period(w)?;
            }
            3 => {
                let w = self.kit.wep.as_mut().unwrap();
                w.timer[2] = period(w)?;
            }
            0 => {
                let w = self.kit.wep.as_mut().unwrap();
                if grenade {
                    ws = 2;
                } else if ws == 2 {
                    // TickWepTimer (the never-expiring period: refused -- never set on the player's)
                    if w.timer[2] > 1.0e9 {
                        return Err("the weapon timer at CAiTimer::infinite: not written");
                    }
                    w.timer[2] -= dt;
                    if !(w.timer[2] <= 0.0) {
                        ws = 1;
                    }
                } else {
                    w.timer[2] = period(w)?;
                }
                self.set_weapon_state(ws, may)?;
            }
            _ => return Err("a trigger state outside 0..3"),
        }
        Ok(())
    }

    /// `func_0059D830(seal)` (OVL2 0x59D830): alive, the top blend none of the throws (IsNoJumpAnim:
    /// IsThrowing(false)'s set), CanFire(true, true), on the ground and not in the air's state.
    pub(crate) fn f59d830(&self, cx: &Ctx) -> R<bool> {
        if !self.alive {
            return Ok(false);
        }
        if self.is_throwing(cx, false)? {
            return Ok(false);
        }
        if !self.can_fire(cx, true, true)? {
            return Ok(false);
        }
        Ok(!(self.airborne || self.stack.state == 6))
    }

    /// Whether CSealCtrl::PreTick takes its throw branch this frame (lane S23): throwing or just
    /// thrown, and func_0059D830 -- else the trigger and the weapon state as ever.
    pub fn in_throw(&self, cx: &Ctx) -> R<bool> {
        if !self.kit.on || !(self.kit.throwing || self.kit.just_threw) {
            return Ok(false);
        }
        self.f59d830(cx)
    }

    /// CSealCtrl::PreTick's throw (lane S23): the fire button's pressure (func_002C6350, scaled);
    /// before the let-go, the power eased toward it while it stays above the power's share
    /// (Eased: faster rising), else the let-go -- SetWeaponState(1), the trigger down, m_justthrew,
    /// m_124 1; after it, nothing while the throw's anim plays, then all put back (the weapon state
    /// 2, the power 0, the trigger up).
    pub fn throw_ctrl(&mut self, cx: &Ctx, dt: f32, may: bool) -> R<()> {
        let k = self.kit.throw_k.ok_or("the throw's constants")?;
        let mut p = self.kit.raw;
        p *= k.scale;
        if !self.kit.just_threw {
            if p > self.kit.power * k.release {
                let cur = self.kit.power;
                let r = if p > cur { dt * k.ease_up } else { dt * k.ease_down };
                let r = if control() == 6 { dt * k.ease_down } else { r };
                self.kit.power = cur * (1.0 - r) + p * r;
            } else {
                self.set_weapon_state(1, may)?;
                self.kit.set_trigger(true);
                self.kit.just_threw = true;
                self.kit.m_124 = Some(1);
            }
        } else if self.is_throwing(cx, false)? {
        } else {
            self.kit.throwing = false;
            self.kit.just_threw = false;
            self.set_weapon_state(2, may)?;
            self.kit.power = 0.0;
            self.kit.set_trigger(false);
        }
        Ok(())
    }

    /// (lane S26) GetThrowAnim's lean in a peek: IsCurrentBlend(30) or (32) right (1), (29) or (31)
    /// left (-1), else 0.
    fn peek_lean(&self, cx: &Ctx) -> i32 {
        let k = if crate::peek::control() == 5 { -1 } else { 1 };
        k * if self.is_current(cx, 30) || self.is_current(cx, 32) {
            1
        } else if self.is_current(cx, 29) || self.is_current(cx, 31) {
            -1
        } else {
            0
        }
    }

    /// `CZSealBody::BeginThrowItem(power, out)` (OVL2 0x5802B0): GetThrowAnim's anim pushed in the
    /// body's state, the time into it its fraction makes (`base` 0 + frac x LoopTime of the pushed
    /// blend's representative). `None`: no throw anim (the kit clears its wait).
    fn begin_throw_item(&mut self, cx: &Ctx, power: f32, aim_y: f32) -> R<Option<f32>> {
        let k = self.kit.throw_k.ok_or("the throw's constants")?;
        let t = crate::throw::Thrower { state: self.stack.state, vel_m: self.vel_m, aim_y, lean: self.peek_lean(cx) };
        let Some(a) = crate::throw::throw_anim(&k.params, &t, power)? else {
            return Ok(None);
        };
        let ty = Self::ty(cx, a.anim)?;
        let state = self.stack.state;
        if !self.push(cx, ty, state, false)? {
            return Err("the throw's push refused (the game reads the null blend's representative)");
        }
        let s = self.top()?.rep().script.ok_or("no script")?;
        let lt = cx.common(s)?.loop_time();
        let frac = if control() == 7 { 0.5 } else { a.frac };
        Ok(Some(0.0 + frac * lt))
    }

    /// `CZSealBody::WeaponsTick(dT)` (OVL2 0x5DFC80) as far as the weapon-up: busy, a draw holds
    /// until the sequence is past its rise (then idle), a put-away runs out (then cleared); idle, a
    /// draw whose weight fell from 1 draws again, a put-away whose weight is not 0 puts away again.
    /// State 16 busy returns at once (false: UpdateAimDir, AimWeapon and the kit's PreTick skipped).
    pub fn weapons_tick(&mut self, dt: f32, may: bool) -> R<bool> {
        let Some(w) = self.kit.wep.as_mut() else {
            return Ok(true);
        };
        let ws = w.state & !0x10;
        if w.state & 0x10 != 0 {
            match ws {
                16 => return Ok(false),
                4 => {}
                1 => {
                    let hold = w.times[1];
                    if w.seq[3] <= w.times[2] + hold {
                        w.seq[3] = w.times[2] + hold;
                        w.state &= !0x10;
                    } else {
                        seq_tick(&mut w.seq, dt);
                    }
                }
                2 => {
                    seq_tick(&mut w.seq, dt);
                    if w.seq[3] <= 0.0 {
                        w.state &= !0x10;
                        w.seq = [0.0; 4];
                    }
                }
                _ => {}
            }
        } else {
            match ws {
                1 => {
                    if seq_weight(&mut w.seq) != 1.0 {
                        w.state = 2;
                        self.set_weapon_state(1, may)?;
                    }
                }
                2 => {
                    if seq_weight(&mut w.seq) != 0.0 {
                        w.state = 1;
                        self.set_weapon_state(2, may)?;
                    }
                }
                _ => {}
            }
        }
        Ok(true)
    }

    /// `m_wep_seq.Weight()` as this side holds it (the record's when the weapon-up is not modelled).
    pub fn wep_weight(&mut self) -> Option<f32> {
        self.kit.wep.as_mut().map(|w| seq_weight(&mut w.seq))
    }

    // ---- lane S14: the reload (the controller's ask, the kit's Tick, CZKit::Reload, CZSealBody::Reload)

    /// `func_005A78D0`: a climb's or step's anim on top (42, 33, 44, ClimbMedium, ClimbOver, StepUp).
    fn f5a78d0(&self, cx: &Ctx) -> R<bool> {
        for t in [
            42,
            Self::ty(cx, "ClimbMedium")?,
            33,
            Self::ty(cx, "ClimbOver")?,
            Self::ty(cx, "StepUp")?,
            44,
        ] {
            if self.is_current(cx, t) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `PeekBaseState()`: the first blend's state from the top that is not a peek (3), else 0.
    pub(crate) fn peek_base_state(&self) -> i32 {
        self.stack
            .blends
            .iter()
            .rev()
            .map(|b| b.state as i32)
            .find(|&s| s != 3)
            .unwrap_or(0)
    }

    /// `func_005B4340(seal, kind)` (OVL2 0x5B4340): whether the SEAL may start an action of a kind --
    /// alive, out of state 8, no dead-carry anim, not in 0x3DEAE0, off a ladder, not in 0x3DEF08; then
    /// each kind's tests. Kinds 1-8 and 11 (10: not written, refused; 1 lane S26's).
    pub(crate) fn act_ok(&self, cx: &Ctx, kind: u8) -> R<bool> {
        if !self.alive || self.stack.state == 8 {
            return Ok(false);
        }
        if self.f588030(cx) || self.f587fe0(cx) {
            return Ok(false);
        }
        if self.is_current(cx, cx.t("EAE0")) {
            return Ok(false);
        }
        let ts = self.top()?.state as i32;
        if self.stack.state == 5 || ts == 5 {
            return Ok(false);
        }
        if self.is_current(cx, cx.t("EF08")) {
            return Ok(false);
        }
        if kind == 1 {
            // (lane S26: the controller's side-room check, func_00596D60) standing, crouched, prone
            // or peeking; carrying nothing; out of a peek the top blend interruptible; on the
            // ground, off the ladders; not in 0x3DEAE8, a throw (IsThrowAnim: the peek's tosses are
            // not among them) or 0x3DF130 (func_0057DF10); the top blend's state not 4, 5 or 7
            let st = self.stack.state;
            if !(0..=3).contains(&st) || self.fall.carry {
                return Ok(false);
            }
            if st != 3 && !self.can_interrupt(cx)? {
                return Ok(false);
            }
            if self.airborne || self.f587f50(cx) || self.f587f10(cx) {
                return Ok(false);
            }
            if self.is_current(cx, cx.t("EAE8")) {
                return Ok(false);
            }
            let t = self.top_type()?;
            for n in [
                "ThrowGrenade",
                "CrouchThrowGrenade",
                "ProneThrowGrenade",
                "TossGrenade",
                "PistolTossGrenade",
                "ProneTossGrenade",
                "PistolProneTossGrenade",
            ] {
                if t == Self::ty(cx, n)? {
                    return Ok(false);
                }
            }
            if cx.t("F130") == -2 {
                return Err("func_0057DF10's anim type (0x3DF130) the context lacks");
            }
            if self.is_current(cx, cx.t("F130")) {
                return Ok(false);
            }
            return Ok(!matches!(ts, 4 | 5 | 7));
        }
        if kind == 10 {
            return Err("func_005B4340's kind 10: not written");
        }
        let st = self.stack.state;
        if (2..=8).contains(&kind) {
            if st == 8 || ts == 8 || st == 9 || st == 10 || self.fall.carry {
                return Ok(false);
            }
            if self.is_changing_weapons(cx, true)? || self.is_reloading(cx)? {
                return Ok(false);
            }
            let t = self.top_type()?;
            for n in ["CQB", "PistolCQB", "PistolStab", "Stab", "ApplyRestraints", "PistolApplyRestraints"] {
                if t == Self::ty(cx, n)? {
                    return Ok(false);
                }
            }
            // m_am_stunned; m_animset == data_0044D3F8 (the k line's animset bit 2)
            if self.stunned || self.animset & 4 != 0 {
                return Ok(false);
            }
        }
        if (3..=8).contains(&kind) && (st == 4 || ts == 4) {
            return Ok(false);
        }
        // kinds 2, 6, 7, 8, 11: not prone, not in the sets 0x44D408 / 0x44D410 (bits 3, 4)
        if matches!(kind, 2 | 6 | 7 | 8 | 11) && (st == 2 || self.animset & (8 | 16) != 0) {
            return Ok(false);
        }
        if kind == 4 {
            if st == 3 || ts == 3 || self.airborne || st == 6 {
                return Ok(false);
            }
            if self.f587f50(cx) || self.f587f10(cx) || !(self.fall.m_1340 <= 0.001) {
                return Ok(false);
            }
        }
        if kind == 3 {
            if self.is_current(cx, 46) {
                return Ok(false);
            }
            if self.top()?.flags & 4 != 0 || self.f588030(cx) || self.f587fe0(cx) || self.f587f90(cx) {
                return Ok(false);
            }
            let m203 = self.kit.launcher_mode()?;
            if !m203 && (self.airborne || st == 6) {
                return Ok(false);
            }
            if (self.f587f50(cx) || self.f587f10(cx)) && !m203 {
                return Ok(false);
            }
            // func_0057B510: the top blend's representative's script takes UseVelY
            let rep = self.top()?.rep();
            if cx.common(rep.script.ok_or("no script")?)?.tune.use_vel_y {
                return Ok(false);
            }
        }
        if kind == 7 && (self.f587f50(cx) || self.f587f10(cx)) {
            return Ok(false);
        }
        Ok(true)
    }

    /// CSealCtrl::PreTick's reload (the layout's function 6 pressed: KEY_STATE 1) unless reloading:
    /// the kit's fire delay set to the item's reload wait (`SetFireDelay(-1, false)`).
    pub fn reload_ask(&mut self, cx: &Ctx, pad: &[u8]) -> R<()> {
        if !self.kit.on || pad.get(self.kit.reload_button as usize).copied().unwrap_or(0) != 1 {
            return Ok(());
        }
        if !self.is_reloading(cx)? {
            if control() == 1 {
                self.kit_reload(cx)?;
                return Ok(());
            }
            self.kit.set_fire_delay(-1.0, false)?;
            self.kit.reloads_asked += 1;
        }
        Ok(())
    }

    /// The controller's trigger (CSealCtrl::PreTick, not throwing: SetTrigger by the Fire button
    /// held -- KEY_DOWN, the press's own frame not).
    pub fn trigger_tick(&mut self, pad: &[u8]) {
        if !self.kit.on {
            return;
        }
        let st = pad.get(self.kit.fire as usize).copied().unwrap_or(0);
        let down = if control() == 2 { st == 1 || st == 2 } else { st == 2 };
        self.kit.set_trigger(down);
    }

    /// `CZKit::Tick(dT)` (PrePostTick's, after the controller's PostTick) as far as it touches the
    /// body or the kit's compared state: the reticle, the laser, the waits and the projectile's flash
    /// are the HUD's and the parts'; the fire delay run down (TickFireDelay) -- its end the reload
    /// (or, `m_alt_firedelay`, the launcher's next round: refused); with no delay, the explosives
    /// (none placed: the player's kit places none in the records), the trigger answered
    /// (WillFireWeapon, HandleFireWeapon), an empty magazine's click and reload, `m_81c` run down
    /// and a fire mode 0 put right. `inp` what the shot reads that this side does not hold: the
    /// weapon sequence's weight, the fire point set, the aim's validity and its direction against
    /// its goal, m_258's bit 0, infinite ammunition (the record's).
    pub fn kit_tick(&mut self, cx: &Ctx, dt: f32, inp: &FireInputs, clear: &mut dyn FnMut(&Self, [f32; 3], [f32; 3]) -> R<bool>) -> R<()> {
        if std::env::var_os("AI25_TRACE").is_some() && self.kit.trigger != 0 {
            eprintln!("[ai25] kit_tick: on {} trig {} fire_delay {} raise {} wep_w {} shots {}", self.kit.on, self.kit.trigger, self.kit.fire_delay, self.kit.waiting_to_raise, inp.wep_w, self.kit.shots);
        }
        if !self.kit.on {
            return Ok(());
        }
        if self.kit.fire_delay != 0.0 {
            self.kit.fire_delay -= dt;
            if self.kit.fire_delay < 0.0 {
                if self.kit.alt_fire_delay {
                    return Err("the launcher's next round (ChamberLauncherRound): not written");
                }
                self.kit_reload(cx)?;
                self.kit.fire_delay = 0.0;
            }
            return Ok(());
        }
        // (lane S23) TickExplosives: the wait after a throw's pull run down, the grenade let go
        if !self.tick_explosives(inp, dt)? {
            return Ok(());
        }
        let i = self.kit.selected.max(0) as usize;
        let fire = self.will_fire(cx, inp)?;
        if fire {
            let b = self.kit.get_fire_delay();
            self.handle_fire(cx, b, inp, clear)?;
            self.kit.waiting_to_raise = false;
        } else if self.kit.empty_click(inp.infinite) {
            self.kit_reload(cx)?;
        }
        self.kit.m_81c -= dt;
        if self.kit.m_81c <= 0.0 {
            self.kit.m_81c = 0.0;
        }
        if let Some(w) = self.kit.weapons.get(i).copied().flatten() {
            if !self.kit.item_has_ammo(i) && (w.id_type == 145 || w.id_type == 141) {
                return Err("a launcher's empty mode cycled (the kit's Tick): not written");
            }
            if self.kit.fire_modes[i] == 0 {
                // the fire mode put right: stepped to the weapon's own (1-3), else once
                let def = w.max_fire_mode;
                if def < 4 && def > 0 {
                    let mut n = 0;
                    while self.kit.fire_modes[i] != def {
                        self.kit.cycle_fire_mode(0)?;
                        n += 1;
                        if n > 16 {
                            return Err("CycleFireMode never reaching the weapon's mode (the game's loop would not end)");
                        }
                    }
                } else {
                    self.kit.cycle_fire_mode(0)?;
                }
            }
        }
        Ok(())
    }

    /// `CZKit::TickExplosives(dT)` (OVL2 0x5C1970) for a grenade (lane S23): the wait after the pull
    /// run down (while not below 0) and, out, the grenade let go -- the burst counted, a round taken
    /// (unless infinite), `m_81c` 0, the launch asked of the pose (`launch`: CDynGrenade from the
    /// hand, CZKit::Fire), the item put back when one was saved. False with no item in hand. The
    /// explosives placed (the C4, the satchel, the mines) refused.
    fn tick_explosives(&mut self, inp: &FireInputs, dt: f32) -> R<bool> {
        let i = self.kit.selected.max(0) as usize;
        let Some(w) = self.kit.weapons.get(i).copied().flatten() else {
            return Ok(false);
        };
        if self.kit.waiting_to_fire && !(self.kit.fire_time < 0.0) {
            self.kit.fire_time -= dt;
        }
        if !(self.kit.waiting_to_fire && self.kit.fire_time <= 0.0) {
            return Ok(true);
        }
        if matches!(w.id, 151 | 152 | 153 | 154 | 158) {
            return Err("an explosive placed (TickExplosives' place and floor): not written");
        }
        self.kit.waiting_to_fire = false;
        self.kit.fire_time = 0.0;
        self.kit.burst_count += 1;
        if !inp.infinite {
            let m = self.kit.cur_mag[i].max(0) as usize;
            if self.kit.reloads[i][m] > 0 {
                self.kit.reloads[i][m] -= 1;
            }
        }
        self.kit.m_81c = 0.0;
        // (data_00650948, the launch's switch: the image's word) the player's grenade fired from
        // the hand -- the left for a peek's left toss (refused before here) -- and the item saved
        // put back
        let k = self.kit.throw_k.ok_or("the throw's constants")?;
        if k.launch_on {
            self.kit.launch = Some(LaunchAsk {
                power: self.kit.power,
                state: self.stack.state,
                left: false,
                index: i as i32,
            });
            self.fire_round(i, w, inp.player)?;
            if self.kit.last_selected >= 0 {
                return Err("the item saved before an explosive put back (m_last_selected): not written");
            }
        }
        Ok(true)
    }

    /// `CZKit::WillFireWeapon()`: the trigger up or let go ends the burst; held (or a raise waited
    /// on) a direct-fire weapon not yet up waits for its raise; up, the burst not spent, the SEAL able
    /// (CanFire with the kit's tests, timed but for a thrown item) and the wait after the last pull
    /// out, a round in the magazine (or none used). The explosives' online count aside (a mission).
    fn will_fire(&mut self, cx: &Ctx, inp: &FireInputs) -> R<bool> {
        // (lane ai17) the kit's own test, shared with an AI's kit; CanFire asked of the body only where the game asks
        // it (nothing of the kit changed before that point, so the body reads the kit as it stands)
        let mut k = self.kit.clone();
        let r = k.will_fire_gate(inp.wep_w, inp.infinite, &mut |nt| self.can_fire(cx, true, nt));
        self.kit = k;
        r
    }
    /// `CZKit::HandleFireWeapon(index, a, b)` for a gun: the burst counted and the wait after the
    /// pull set; the fire point (the record's: `m_curr_firept`), the aim (valid and within 0.9 of its
    /// goal, or prone; else the player shoots nothing), m_258's bit 0; then each projectile of the
    /// ammunition fired (`fire`) and a round taken from the current magazine. The laser, the
    /// explosives, the throws, a turret's and the grenade launcher's are refused.
    fn handle_fire(&mut self, cx: &Ctx, b: f32, inp: &FireInputs, clear: &mut dyn FnMut(&Self, [f32; 3], [f32; 3]) -> R<bool>) -> R<()> {
        let index = self.kit.selected.max(0) as usize;
        let w = self.kit.weapons[index].ok_or("no item")?;
        if w.id_type == 121 && !matches!(w.id, 11 | 151 | 152 | 153 | 154 | 158 | 193) && self.kit.throw_k.is_some() {
            // (lane S23) a grenade's throw: func_0059D830 and func_005499E0 (the throw's way clear),
            // the power under the abort threshold or no way -- func_00592D40 (the power 0) -- else
            // BeginThrowItem's anim and wait; no burst counted
            let k = self.kit.throw_k.unwrap();
            let a = self.kit.power;
            let aim_y = inp.aim_goal.ok_or("the aim's goal (GetThrowAnim)")?[1];
            let mut can = self.f59d830(cx)?;
            if can {
                let m = inp.node.ok_or("the node's matrix (func_005499E0)")?;
                let t = crate::throw::Thrower { state: self.stack.state, vel_m: self.vel_m, aim_y, lean: self.peek_lean(cx) };
                can = match crate::throw::clear_segment(&k.params, &t, a, &m)? {
                    None => true,
                    Some(None) => false,
                    Some(Some((from, to))) => control() == 8 || clear(self, from, to)?,
                };
            }
            if a < k.params.abort || !can {
                self.kit.power = 0.0;
                self.kit.aborts += 1;
            } else if let Some(t) = self.begin_throw_item(cx, a, aim_y)? {
                self.kit.fire_time = t;
                self.kit.waiting_to_fire = true;
                self.kit.throws += 1;
            } else {
                self.kit.waiting_to_fire = false;
                self.kit.fire_time = 0.0;
            }
            return Ok(());
        }
        if matches!(w.id, 11 | 151 | 152 | 153 | 154 | 158 | 193) || w.id_type == 121 {
            return Err("the laser's, an explosive's or a throw's pull (HandleFireWeapon): not written");
        }
        let _ = cx;
        self.kit.burst_count += 1;
        self.kit.m_81c = b;
        self.kit.launcher_mode()?;
        if inp.eb8 {
            return Err("a turret's shot (m_eb8): not written");
        }
        if !inp.firept {
            return Err("the fire point from the model (GetFirepointPos, no m_curr_firept): not written");
        }
        let aim = inp.aim_dot.ok_or("the aim against its goal (func_005DEE90): not in the record")?;
        if !(inp.aim_valid && (aim > 0.9 || self.stack.state == 2)) && !inp.ai {
            // the player shoots along nothing: no round fired (an AI's goes along m_1440: cb-shoot-3 1473, SEAL 6's
            // spray with its aim point not valid)
            return Ok(());
        }
        if !inp.may_fire {
            return Ok(());
        }
        let shots = w.projectiles.max(1);
        let t = w.id_type;
        let mut k = 0;
        while k < shots {
            self.fire_round(index, w, inp.player)?;
            if (t != 81 || k == 0) && !inp.infinite {
                let m = self.kit.cur_mag[index].max(0) as usize;
                if self.kit.reloads[index][m] > 0 {
                    self.kit.reloads[index][m] -= 1;
                }
            }
            k += 1;
        }
        // (`for (m_shot = 0; m_shot < shots; m_shot++)`: left at the count)
        self.kit.shot = Some(k);
        self.kit.shots += 1;
        Ok(())
    }

    /// `CZKit::Fire(index, ...)` as far as the kit holds it: the tracer counted for an unsilenced
    /// automatic, the reload asked on the last round (`GetAmmoCount == 0`: SetFireDelay(ReloadDelay))
    /// or a bolt's wait (ReloadAfterShot: refused). The projectile, its sounds, the threat arrows, the
    /// fire anim and the recoil are not the kit's compared state.
    fn fire_round(&mut self, index: usize, w: KitWeapon, player: bool) -> R<()> {
        if matches!(w.id_type, 31 | 51 | 91 | 141 | 205) && !matches!(w.id, 67 | 33 | 105 | 62 | 16) && w.id != 255 {
            self.kit.tracer_count += 1;
        }
        let m = self.kit.cur_mag[index].max(0) as usize;
        let last = self.kit.reloads[index][m] == 0;
        if uses_ammo(w.id) && last {
            self.kit.set_fire_delay(w.reload_delay, false)?;
        } else if w.reload_after_shot {
            return Err("a bolt's wait after the shot (ReloadAfterShot): not written");
        }
        // (lane S20) Fire's last call, CZKit::Recoil(w) for the player (`KitIsPlayer`: any other body returns at once):
        // past the reticle's knock and dilation (the HUD's), func_0057D510(m_body, RecoilPct)
        if let (true, Some(r)) = (player || std::env::var_os("N48_NEG_RECOIL").is_some(), self.kit.recoil) {
            if self.kit.zoomed_gate {
                return Err("a zoomed shot's kick (m_zoomstate: none from 4 on): not written");
            }
            if !w.known {
                return Err("an item the weapon list lacks (its RecoilPct)");
            }
            let k = if control() == 5 { 0.0 } else { w.recoil_pct };
            let x = r + k;
            self.kit.recoil = Some(if x < 10.0 { x } else { 10.0 });
        }
        Ok(())
    }

    /// `CZKit::Reload()`: not airborne, dead, throwing, reloading, climbing (func_005A78D0) or
    /// carrying; func_005B4340(3); not through binoculars; with rounds in another magazine the body's
    /// reload run and that magazine the current one. Offline an item with no other magazine
    /// holding rounds reloads nothing (but is answered true).
    pub(crate) fn kit_reload(&mut self, cx: &Ctx) -> R<bool> {
        if self.airborne
            || !self.alive
            || self.is_throwing(cx, false)?
            || self.is_reloading(cx)?
            || self.f5a78d0(cx)?
            || self.stack.state == 9
        {
            return Ok(false);
        }
        if !self.act_ok(cx, 3)? {
            return Ok(false);
        }
        if self.kit.binocs {
            return Ok(false);
        }
        let index = self.kit.selected.max(0) as usize;
        self.kit.launcher_mode()?;
        if !self.kit.item_has_ammo(index) {
            return Ok(false);
        }
        let cur = self.kit.cur_mag[index];
        let mut mag = cur + 1;
        let mut found = false;
        if mag > 9 {
            mag = 0;
        }
        while mag != cur && !found {
            if self.kit.reloads[index][mag as usize] > 0 {
                found = true;
            } else {
                mag += 1;
                if mag > 9 {
                    mag = 0;
                }
            }
        }
        if found {
            if !self.body_reload(cx, false)? {
                return Ok(false);
            }
            self.kit.cur_mag[index] = mag;
        }
        Ok(true)
    }

    /// `CZSealBody::Reload(b)` (OVL2 0x5A82E0): func_005B4340(3) willing, a reload's blend pushed by
    /// the stance the blends rest in (PeekBaseState) -- a launcher's, an item of kind 81 when asked,
    /// item 84 or a pistol-kind (101) item but 104-106, the rifle, else the pistol; moving or still --
    /// in the air only a launcher's; the stack cleared to its base first when still in the state it
    /// rests in; still, the representative's rate made the script's time over the weapon's
    /// ReloadTime. The throwables' set (0x44D408) refused.
    fn body_reload(&mut self, cx: &Ctx, b: bool) -> R<bool> {
        let w = self.kit.cur();
        if w.is_some_and(|w| !w.known) {
            return Err("an item the weapon list lacks (its kind and reload time)");
        }
        let (kind, id) = w.map_or((255u8, 255u8), |w| (w.id_type, w.id));
        let rifle = self.item == crate::machine::ITEM_RIFLE;
        if !self.act_ok(cx, 3)? {
            return Ok(false);
        }
        let v = self.vel_m;
        let moving = v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > 400.0;
        let launcher = self.kit.launcher_mode()?;
        let pistolkind = kind == 101 && (id as u32).wrapping_sub(104) > 2;
        let state = self.stack.state;
        let base = self.peek_base_state();
        if self.animset & 8 != 0 {
            return Err("the throwables' set's reload (0x3DF0D8, its ShowProjectile callback): not written");
        }
        let n = |s: &str| Self::ty(cx, s);
        let (mv, still) = (moving, !moving);
        let anim = match base {
            0 | 1 => {
                if launcher {
                    if mv { n("MovingRifleReload")? } else { n("RifleM203Reload")? }
                } else if b && kind == 81 {
                    if mv {
                        n("F0D0")?
                    } else if base == 0 {
                        n("F0B8")?
                    } else {
                        n("F0C0")?
                    }
                } else if id == 84 || pistolkind {
                    if mv {
                        n("F0B0")?
                    } else if base == 0 {
                        n("F098")?
                    } else {
                        n("F0A0")?
                    }
                } else if rifle {
                    if mv {
                        n("MovingRifleReload")?
                    } else if base == 0 {
                        n("RifleReload")?
                    } else {
                        n("RifleCrouchReload")?
                    }
                } else if mv {
                    n("MovingPistolReload")?
                } else if base == 0 {
                    n("PistolReload")?
                } else {
                    n("PistolCrouchReload")?
                }
            }
            2 => {
                if launcher {
                    n("RifleM203Reload")?
                } else if b && kind == 81 {
                    n("F0C8")?
                } else if id == 84 || pistolkind {
                    n("F0A8")?
                } else if rifle {
                    n("RifleProneReload")?
                } else {
                    n("PistolProneReload")?
                }
            }
            6 if launcher => n("MovingRifleReload")?,
            _ => return Ok(true),
        };
        if anim != -1 {
            if still && state == base {
                self.clear_to_base(cx, false)?;
            }
            let pushed = self.push(cx, anim, state, false)?;
            if still {
                if !pushed {
                    return Err("the reload's push refused (the game reads the null blend's representative)");
                }
                let t = w.map_or(0.0, |w| w.reload_time);
                if !(t <= 0.0) {
                    let s = self.top()?.rep().script.ok_or("no script")?;
                    let time = cx.common(s)?.time;
                    self.top_mut()?.anims[0].script_wt = time / t;
                }
            }
            self.kit.reloads_made += 1;
        }
        Ok(true)
    }
}

/// The `AnimTypes` statics by name -- as the record's `T` line names them (the OVL1 address's last
/// four hex digits, or the `AnimTypes` member's name) -- from `InitializeAnimNames`' code
/// (`gamez::animset::anim_type_vars`) looked up in the sets' type names.
pub fn var_types(sets: &gamez::animset::AnimSets, vars: &[(u32, Vec<u8>)]) -> std::collections::HashMap<String, i32> {
    let named: [(u32, &str); 50] = [
        (0x3DEB20, "TossGrenadePeekRight"),
        (0x3DEB30, "TossGrenadePeekLeft"),
        (0x3DEB40, "KickGrenade"),
        (0x3DEBA8, "ProneThrowGrenade"),
        (0x3DEBB8, "CrouchThrowGrenade"),
        (0x3DEBC8, "ThrowGrenade"),
        (0x3DEBD8, "ProneTossGrenade"),
        (0x3DEBE0, "PistolProneTossGrenade"),
        (0x3DEBE8, "TossGrenade"),
        (0x3DEBF0, "PistolTossGrenade"),
        (0x3DEB58, "PistolReload"),
        (0x3DEB60, "RifleReload"),
        (0x3DEB68, "MovingPistolReload"),
        (0x3DEB70, "MovingRifleReload"),
        (0x3DEB78, "PistolCrouchReload"),
        (0x3DEB80, "RifleCrouchReload"),
        (0x3DEB88, "PistolProneReload"),
        (0x3DEB90, "RifleProneReload"),
        (0x3DEBF8, "RifleM203Reload"),
        (0x3DEC48, "Stand2Prone"),
        (0x3DEC50, "PistolStand2Prone"),
        (0x3DEC68, "MovingRifle2Pistol"),
        (0x3DEC78, "SwapRifle"),
        (0x3DEC80, "StepUp"),
        (0x3DEC90, "ClimbMedium"),
        (0x3DECA0, "ClimbOver"),
        (0x3DECB0, "CrouchStrafeLeft"),
        (0x3DECC0, "ProneRStrafe"),
        (0x3DECD0, "ProneLStrafe"),
        (0x3DEE08, "Stab"),
        (0x3DEE10, "PistolStab"),
        (0x3DEE18, "Stabbed"),
        (0x3DEE20, "CQB"),
        (0x3DEE28, "PistolCQB"),
        (0x3DEE30, "CQBVictimFallBackwards"),
        (0x3DEE38, "CQBVictimFallForwards"),
        (0x3DEE40, "ReceiveRestraints"),
        (0x3DEE48, "ApplyRestraints"),
        (0x3DEE50, "PistolApplyRestraints"),
        (0x3DEE68, "BuddyCarryStand"),
        (0x3DEE78, "BuddyCarriedStand"),
        (0x3DEE80, "BuddyCarryBody"),
        (0x3DEE88, "BuddyCarryWalk"),
        (0x3DEEB8, "BuddyCarryStep"),
        (0x3DEE98, "BuddyCarriedWalk"),
        (0x3DEEA0, "BuddyCarryPickup"),
        (0x3DEEB0, "BuddyCarriedPickup"),
        (0x3DEEC8, "BuddyCarriedStep"),
        (0x3DEC58, "EC58"),
        (0x3DEAE0, "EAE0"),
    ];
    let mut m = std::collections::HashMap::new();
    for (a, n) in vars {
        let t = sets.type_named(n).unwrap_or(-1);
        m.insert(format!("{:04X}", a & 0xFFFF), t);
        if let Some((_, name)) = named.iter().find(|x| x.0 == *a) {
            m.insert(name.to_string(), t);
        }
    }
    m
}

/// The item variants defined on `sets` (`AnimSet::DefineFPAnims`, from `InitializeAnimNames` read off
/// OVL2) and the statics by name ([`var_types`]).
pub fn item_variants(sets: &mut gamez::animset::AnimSets, zsealetc: &overlay::Overlay) -> R<std::collections::HashMap<String, i32>> {
    let vars = gamez::animset::anim_type_vars(&|a, n| zsealetc.at(a, n).map(|b| b.to_vec()))
        .ok_or("InitializeAnimNames' code is not of the shape read")?;
    sets.define_fp_anims(&vars)?;
    Ok(var_types(sets, &vars))
}
