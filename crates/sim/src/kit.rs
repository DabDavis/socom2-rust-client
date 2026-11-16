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
//! Refused (`Err`), never guessed: the kit's fire timing once a shot was asked (its fire delay,
//! wait and fire time are not written), a zoomed SEAL's swap (the scope's night view and the
//! camera's zoom), a launcher's or a throwable's change (fire classes 3 and 4, `now`), a moving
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
    /// A shot asked: the kit's fire timing from then on is not written.
    pub fired: bool,
    /// Swaps made here (for the report).
    pub swaps: u32,
}

impl Kit {
    /// The player's M51 kit: the rifle in hand (item index `selected`), the hot swaps 0 and 1,
    /// `buttons` the layout's SwapWeapon1 / SwapWeapon2 pad buttons.
    pub fn rifle_pistol(selected: i32, buttons: [u8; 3]) -> Kit {
        Kit {
            on: true,
            fire: buttons[2],
            items: vec![(1, true), (2, true)],
            selected,
            hotswap: [0.0, 1.0],
            buttons: [buttons[0], buttons[1]],
            ..Default::default()
        }
    }

    /// The layout's SwapWeapon1 / SwapWeapon2 buttons from the record's `K` bytes (0xc-0x1e: six
    /// stick bytes, then the 13 functions' buttons) and Fire's.
    pub fn buttons_of(k: &[u8]) -> Option<[u8; 3]> {
        Some([*k.get(6 + 9)?, *k.get(6 + 10)?, *k.get(6 + 2)?])
    }

    fn wrap(&self, i: i32) -> i32 {
        let n = self.items.len() as i32;
        if n == 0 {
            return -1;
        }
        // (the kit's wrap: an index taken round its count)
        ((i % n) + n) % n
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
        for n in ["ThrowGrenade", "CrouchThrowGrenade", "ProneThrowGrenade", "TossGrenade", "PistolTossGrenade", "ProneTossGrenade", "PistolProneTossGrenade"] {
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
        if self.kit.fired {
            return Err("the kit's fire delay after a shot: not written");
        }
        let t = self.top_type()?;
        let names = [
            "RifleReload", "PistolReload", "RifleCrouchReload", "PistolCrouchReload", "RifleProneReload",
            "PistolProneReload", "RifleM203Reload", "F0B8", "F0C0", "F0C8", "F098", "F0A0", "F0A8",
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
        if self.overlay {
            return Err("IsReloading over the body's overlay (m_overlay's anim): not written");
        }
        Ok(false)
    }

    /// `IsChangingWeapons(kit)`.
    pub(crate) fn is_changing_weapons(&self, cx: &Ctx, kit: bool) -> R<bool> {
        if kit && self.kit.requested {
            return Ok(true);
        }
        for t in [53, 54, 55, Self::ty(cx, "F0E0")?, Self::ty(cx, "F0E8")?, Self::ty(cx, "F108")?, Self::ty(cx, "F110")?] {
            if self.is_current(cx, t) {
                return Ok(true);
            }
        }
        if self.overlay {
            return Err("IsChangingWeapons over the body's overlay (m_overlay's anim): not written");
        }
        Ok(false)
    }

    /// `CanFire(kit, timing)`.
    pub(crate) fn can_fire(&self, cx: &Ctx, kit: bool, timing: bool) -> R<bool> {
        if !matches!(self.stack.state, 0 | 1 | 2 | 3 | 6) {
            return Ok(false);
        }
        // (m_iszooming: the caller refuses a zoomed SEAL)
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
        let a = top.anims.first().ok_or("an empty blend")?;
        if !a.overlays.is_empty() {
            return Err("CanFire's fire point over an anim's overlays: not written");
        }
        let at = cx.common(a.script.ok_or("no script")?)?.tune.no_fire;
        Ok(if rev { tf < 1.0 - at } else { !(tf <= at) })
    }

    /// `func_005B4340(seal, 4)`: the change of an item.
    fn can_act_4(&self, cx: &Ctx) -> R<bool> {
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
        if self.stack.state == 5 || ts == 5 || self.is_current(cx, cx.t("EF08")) {
            return Ok(false);
        }
        // kinds 2-8
        if self.stack.state == 8 || ts == 8 || self.stack.state == 9 || self.stack.state == 10 || self.fall.carry {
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
        if self.stunned || self.animset & 4 != 0 {
            return Ok(false);
        }
        // kinds 3-8
        if self.stack.state == 4 || ts == 4 {
            return Ok(false);
        }
        // kind 4
        if self.stack.state == 3 || ts == 3 || self.airborne || self.stack.state == 6 {
            return Ok(false);
        }
        if self.f587f50(cx) || self.f587f10(cx) || !(self.fall.m_1340 <= 0.001) {
            return Ok(false);
        }
        Ok(true)
    }

    /// `CZSealBody::CanChangeItem()` (the network's test aside: a mission).
    fn can_change_item(&self, cx: &Ctx) -> R<bool> {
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
            if self.kit.fired {
                return Err("the kit's CanChangeItem after a shot (m_waiting_to_fire, m_firetime): not written");
            }
            let hs = self.kit.hotswap[k];
            let i = self.kit.wrap(hs as i32);
            let selectable = i >= 0 && self.kit.items[i as usize].1;
            if self.can_change_item(cx)? && selectable && hs <= self.kit.items.len() as f32 {
                self.set_cur_item(hs as i32)?;
            }
        }
        Ok(())
    }

    /// `CZKit::SetCurItemByIndex(index)`: the same item only checks its reticle; else the item
    /// selected and ChangeItemModel's request by the new item's fire class.
    fn set_cur_item(&mut self, index: i32) -> R<()> {
        let i = self.kit.wrap(index);
        if i == -1 || i == self.kit.selected {
            return Ok(());
        }
        self.kit.selected = i;
        let class = self.kit.items[i as usize].0;
        match class {
            1 | 2 => {
                if self.item != class {
                    self.kit.requested = true;
                    self.kit.bit13 = false;
                }
            }
            3 | 4 => return Err("a throwable's or a launcher's selection (ChangeItemModel 3, 4): not written"),
            _ => return Err("an item with no fire class (AttachItemNode): not written"),
        }
        Ok(())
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

    /// `ChangeToPistolMode(hand)` / `ChangeToRifleMode(holster)`: the parts' parenting and the
    /// item in hand.
    fn to_pistol_mode(&mut self) {
        self.item = ITEM_PISTOL;
    }
    fn to_rifle_mode(&mut self) {
        self.item = ITEM_RIFLE;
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
        if !from_hand || !to_hand {
            return Err("a change to or from no hand's item: not written");
        }
        let v = self.vel_m;
        let moving = v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > 400.0;
        match to {
            1 if from != 1 && from != 3 => match self.stack.state {
                0 | 1 if moving => return Err("a moving swap (MovingRifle2Pistol: the body's overlay): not written"),
                0 => {
                    self.to_pistol_mode();
                    self.push(cx, 53, 0, true)?;
                }
                1 => {
                    self.to_pistol_mode();
                    self.push(cx, 54, 1, true)?;
                }
                2 => {
                    self.to_pistol_mode();
                    self.push(cx, 55, 2, true)?;
                }
                _ => {
                    self.to_rifle_mode();
                    self.change_mode(cx, 1)?;
                }
            },
            1 => {
                self.to_rifle_mode();
                self.change_mode(cx, 1)?;
            }
            2 if from != 2 && from != 3 => match self.stack.state {
                0 | 1 if moving => return Err("a moving swap (MovingRifle2Pistol: the body's overlay): not written"),
                0 => {
                    self.to_pistol_mode();
                    self.take_over(cx, ITEM_PISTOL)?;
                    self.push(cx, 53, 0, false)?;
                }
                1 => {
                    self.to_pistol_mode();
                    self.take_over(cx, ITEM_PISTOL)?;
                    self.push(cx, 54, 1, false)?;
                }
                2 => {
                    self.to_pistol_mode();
                    self.take_over(cx, ITEM_PISTOL)?;
                    self.push(cx, 55, 2, false)?;
                }
                _ => {
                    self.to_pistol_mode();
                    self.take_over(cx, ITEM_PISTOL)?;
                    self.change_mode(cx, 2)?;
                }
            },
            2 => {
                self.to_pistol_mode();
                self.change_mode(cx, 2)?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    /// `func_005A60D0(item, 0)`: to the pistol the rifle stowed (parts only); to the rifle its
    /// mode, every blend taken over to it.
    pub(crate) fn change_mode(&mut self, cx: &Ctx, item: i32) -> R<()> {
        if item == ITEM_RIFLE {
            self.to_rifle_mode();
            self.take_over(cx, ITEM_RIFLE)?;
        }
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
    pub(crate) fn run_parenting(&mut self, _func: u32) -> R<()> {
        Ok(())
    }

    /// Tick_0's item overlays (`func_0058C9E0(type, m_item)` on each anim of the top blend): the
    /// item's own type where it differs -- its script hung on the anim as an overlay (AddOverlay:
    /// refused) -- else the anim's overlays cleared; with the top blend looping and the weapon-up's
    /// sequence weighing in, the first-person overlays (refused).
    pub(crate) fn item_overlays(&mut self, cx: &Ctx) -> R<()> {
        let looped = self.top()?.flags & crate::blend::flag::LOOPED != 0;
        let item = self.item;
        let n = self.top()?.anims.len();
        for k in 0..n {
            let id = self.top()?.anims[k].id as i32;
            let t = match item {
                1 => id,
                2 => {
                    let r = cx.sets.pistol_anim(cx.set, id)?;
                    if r < 0 { id } else { r }
                }
                _ => id,
            };
            let script = if t as i16 as i32 == id { None } else { cx.script(t, 0)? };
            if script.is_some() {
                return Err("an anim's item overlay (func_0058C9E0's type: AddOverlay): not written");
            }
            self.top_mut()?.anims[k].overlays.clear();
            if looped && self.wep_w > 0.0 && self.animset & 8 == 0 {
                return Err("the weapon-up's overlays (m_wep_seq's weight: func_0058C820 / func_0058C970): not written");
            }
        }
        Ok(())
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
pub fn item_variants(
    sets: &mut gamez::animset::AnimSets,
    zsealetc: &overlay::Overlay,
) -> R<std::collections::HashMap<String, i32>> {
    let vars = gamez::animset::anim_type_vars(&|a, n| zsealetc.at(a, n).map(|b| b.to_vec()))
        .ok_or("InitializeAnimNames' code is not of the shape read")?;
    sets.define_fp_anims(&vars)?;
    Ok(var_types(sets, &vars))
}
