//! (lane ai31) The SEALs' mission counters and the exit screen's ratings, offline.
//!
//! `CSealStats` (zseal.h: the SEAL's halfword counters at +0x58C; gamez/zseal/seal.cpp's events) and the stats
//! screen's numbers (Apps/FTS/st_exit.cpp: `func_001F38F0` the objectives counted, `func_001F21B0` --
//! SOCOM 1's SetRoundStatUiVars -- with its four ratings `func_001F3550` objectives, `func_001F3290` stealth,
//! `func_001F2E40` accuracy, `func_001F27C0` teamwork; `CCareerStats::AddMission` and fts_mission.cpp's
//! `CCareerStats::SetUIVars`, the UI command SetCareerStatsUIVars). Offline only: `StatCounts` is always true
//! there (`!theNetwork.m_9 || seal == player`), and the online arms (the sides' scores, func_00544D60's valves,
//! game mode 3) are not written.
//!
//! The counters by halfword offset (`count[off / 2]`), as the events step them:
//! 0x0 head shots, 0x2 a head hit taken (OnWeaponHit's first-head flag), 0x4 hits, 0x6 hits on a team-mate,
//! 0x8 shots, 0xa (the player's) shots by the other side, 0xc kills, 0xe kills in a squad of order 19,
//! 0x10 hits taken, 0x12 deaths, 0x14 suicides, 0x16 team-mates killed, 0x18 func_00545390's, 0x1e times
//! seen (IncrTimesSeen), 0x20 the stealth's penalty (seal_ai.cpp's +2 / +3), 0x22 stealth kills, 0x24 the
//! stealth's bonus, 0x28 captures (the teamwork's), 0x2a grenades, 0x2e / 0x30 primary / secondary rounds.

/// `CSealStats` (0x48 bytes: 30 counters, the MVP score, three more, the hit percentage).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SealStats {
    pub count: [u16; 30],
    pub score: i16,
    pub count2: [u16; 3],
    pub hit_percent: f32,
}

impl SealStats {
    fn update_hit_percent(&mut self) {
        let shots = self.count[4] as u32;
        self.hit_percent = if shots != 0 { self.count[2] as u32 as f32 / shots as f32 } else { 0.0 };
    }
    /// `CSealStats::Hit(seal, other)` (OVL2 0x5458A0): a hit scored, a second count when the two share a team.
    pub fn hit(&mut self, team: u32, other_team: u32) {
        self.count[2] = self.count[2].wrapping_add(1);
        if other_team & team != 0 {
            self.count[3] = self.count[3].wrapping_add(1);
        }
        self.update_hit_percent();
    }
    /// `CSealStats::WasHit` (0x544CF0).
    pub fn was_hit(&mut self) {
        self.count[8] = self.count[8].wrapping_add(1);
    }
    /// `CSealStats::HeadShot` (0x5459C0).
    pub fn head_shot(&mut self) {
        self.count[0] = self.count[0].wrapping_add(1);
    }
    /// `CSealStats::Death` (0x545D10).
    pub fn death(&mut self) {
        self.count[9] = self.count[9].wrapping_add(1);
    }
    /// CZKit::Fire's tally per projectile (seal_kit.cpp): a primary's round IncrPrimaryRoundsFired(1) (0x2e), else a
    /// secondary's IncrSecondaryRoundsFired(1) (0x30), else a grenade (id type 121) IncrGrenadesUsed(1) (0x2a) --
    /// `primary` / `secondary` CZWeapon::IsPrimaryType / IsSecondaryType of the item's type.
    pub fn round_fired(&mut self, primary: bool, secondary: bool, id_type: u8) {
        let k = if primary {
            23
        } else if secondary {
            24
        } else if id_type == 121 {
            21
        } else {
            return;
        };
        self.count[k] = self.count[k].wrapping_add(1);
    }
    /// `CSealStats::IncrTimesSeen` (0x5451E0).
    pub fn times_seen(&mut self, n: i32) {
        self.count[15] = self.count[15].wrapping_add(n as u16);
    }
}

/// The world's SEALs as the stats see them, in `CEntity::m_list`'s order.
#[derive(Clone, Debug, Default)]
pub struct StatSeal {
    /// `m_id` (the trace's)
    pub id: u32,
    pub team: u32,
    pub alive: bool,
    /// `m_health` (1 whole)
    pub health: f32,
    pub stats: SealStats,
    /// `m_control`'s unit's order is 19 (Kill's second counter): the caller's
    pub squad19: bool,
}

/// The mission's SEALs and their counters; `player` the index of `ftsGetPlayer()`.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub seals: Vec<StatSeal>,
    pub player: Option<usize>,
    /// Kill's `data_00437CE8->m_70` steps (a valve the game's kills step, its name not known here): counted, not set
    pub kill_valve_steps: u32,
}

impl Stats {
    /// `CSealStats::Shot(seal)` on the shooter's own stats (OVL2 0x544FC0: a weapon's fire, 0x5BE9A0): its shots
    /// counted, and offline a shot by someone off the player's team counted in the player's 0xa.
    pub fn shot(&mut self, shooter: usize) {
        let s = &mut self.seals[shooter].stats;
        s.count[4] = s.count[4].wrapping_add(1);
        let team = self.seals[shooter].team;
        if let Some(p) = self.player {
            if self.seals[p].team & team == 0 {
                let c = &mut self.seals[p].stats.count[5];
                *c = c.wrapping_add(1);
            }
        }
        self.seals[shooter].stats.update_hit_percent();
    }
    /// A projectile's first hit on a SEAL, offline (seal_env.cpp's weapon-hit arm, OVL2: `FirstHit(proj)` -- the
    /// shooter's Hit(shooter, victim) when the shooter is a SEAL, the victim's WasHit; the head-shot arm there is
    /// online only).
    pub fn first_hit(&mut self, shooter: Option<usize>, victim: usize) {
        let vt = self.seals[victim].team;
        if let Some(s) = shooter {
            let st = self.seals[s].team;
            self.seals[s].stats.hit(st, vt);
        }
        self.seals[victim].stats.was_hit();
    }
    /// `CZSealBody::HandleKiller(killer, b)`'s stats offline (OVL2 0x59EE20): a hostage's death (the victim's team
    /// 0x20000) func_00545390 on the killer, a suicide func_00545C90 on the victim, a team-mate's func_00545C10 on
    /// the killer, else -- unless the victim's anim set is data_0044D400's (`skipped`) -- the killer's Kill, its
    /// HeadShot when the death was one, and against an AI its tallies (`tally`); then the victim's Death. The caller
    /// tests `m_fc4 == killer || killer == 255` (no credit twice).
    pub fn killed(&mut self, victim: usize, killer: Option<usize>, skipped: bool, headshot: bool, tally: Tally) {
        if let Some(k) = killer {
            let vt = self.seals[victim].team;
            let kt = self.seals[k].team;
            let ks = &mut self.seals[k].stats;
            if vt & 0x20000 != 0 {
                ks.score = ks.score.wrapping_sub(2);
                ks.count[12] = ks.count[12].wrapping_add(1);
            } else if k == victim {
                let s = &mut self.seals[victim].stats;
                s.count[10] = s.count[10].wrapping_add(1);
                s.score = s.score.wrapping_sub(2);
            } else if kt & vt != 0 {
                ks.count[11] = ks.count[11].wrapping_add(1);
                ks.score = ks.score.wrapping_sub(2);
            } else if !skipped {
                self.kill(k);
                let ks = &mut self.seals[k].stats;
                if headshot {
                    ks.head_shot();
                }
                match tally {
                    Tally::None => {}
                    Tally::Marked { within10 } => {
                        if !within10 {
                            ks.count[17] = ks.count[17].wrapping_add(1);
                            ks.count[18] = ks.count[18].wrapping_add(3);
                        }
                    }
                    Tally::Band(b) => {
                        if b < 4 {
                            ks.count[18] = ks.count[18].wrapping_add(1);
                        }
                    }
                }
            }
        }
        self.death(victim);
    }
    /// `CSealStats::Kill(killer)` (OVL2 0x545290): counted, the score up two, the squad-19 counter for the player.
    pub fn kill(&mut self, killer: usize) {
        let k = &mut self.seals[killer];
        k.stats.count[6] = k.stats.count[6].wrapping_add(1);
        k.stats.score = k.stats.score.wrapping_add(2);
        if Some(killer) == self.player && k.squad19 {
            k.stats.count[7] = k.stats.count[7].wrapping_add(1);
        }
        self.kill_valve_steps += 1;
    }
    /// `CSealStats::Death(seal)` on the dead SEAL's stats.
    pub fn death(&mut self, seal: usize) {
        self.seals[seal].stats.death();
    }
}

/// HandleKiller's AI tallies: the victim no AI (`None`); with the flag `b`, whether func_00564CF0(ai, 10) -- within
/// ten seconds of its mark -- holds (`Marked`: not within, the killer's 0x22 up one and 0x24 three); without it the
/// AI's m_5c4 (`Band`: under 4, 0x24 up one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tally {
    None,
    Marked { within10: bool },
    Band(u8),
}

/// `CObjectiveCount`: the fraction complete, complete, total.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ObjCount {
    pub fraction: f32,
    pub complete: i32,
    pub total: i32,
}

/// The primaries, the secondaries and the bonus ("third") kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ObjCounts {
    pub primary: ObjCount,
    pub secondary: ObjCount,
    pub third: ObjCount,
}

/// One HUD_OBJECTIVES entry as func_001F38F0 reads it: IsComplete (its VALVE set), IsDisplayOn (its
/// DISPLAY_VALVE set, or none), ISSECONDARY, ISBONUS.
#[derive(Clone, Copy, Debug)]
pub struct Objective {
    pub complete: bool,
    pub display_on: bool,
    pub secondary: bool,
    pub bonus: bool,
}

fn fraction(c: &mut ObjCount) {
    c.fraction = if c.total > 0 { c.complete as f32 / c.total as f32 } else { 0.0 };
}

/// `func_001F38F0` (OVL1): the objectives counted -- a bonus one counts as the third kind, else one shown as a
/// secondary or a primary -- then each kind's fraction.
pub fn count_objectives(objs: &[Objective]) -> ObjCounts {
    let mut c = ObjCounts::default();
    for o in objs {
        let k = if o.bonus {
            &mut c.third
        } else if o.display_on {
            if o.secondary { &mut c.secondary } else { &mut c.primary }
        } else {
            continue;
        };
        k.total += 1;
        if o.complete {
            k.complete += 1;
        }
    }
    fraction(&mut c.third);
    fraction(&mut c.secondary);
    fraction(&mut c.primary);
    c
}

/// A value the stats screen shows (`UIVar(name) = int` / `= const char *`).
#[derive(Clone, Debug, PartialEq)]
pub enum Var {
    Int(i32),
    Str(Vec<u8>),
}

/// The single-player career (theMission +0x1950): the missions counted, five percentages averaged, seven sums.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Career {
    pub missions: i32,
    pub avg: [i32; 5],
    pub sum: [i32; 7],
}

fn round(f: f32) -> i32 {
    (0.5f32 + f) as i32
}
fn percent(f: f32) -> i32 {
    round(100.0f32 * f)
}

impl Career {
    /// `CCareerStats::AddMission` (OVL1 0x1F1FB0): each percentage averaged in, the count up, the player's
    /// counters added.
    pub fn add_mission(&mut self, p: [f32; 5], player: &SealStats) {
        let n = self.missions;
        let n1 = (n + 1) as f32;
        for (i, f) in p.iter().enumerate() {
            self.avg[i] = round((percent(*f) + n * self.avg[i]) as f32 / n1);
        }
        self.missions += 1;
        let c = &player.count;
        self.sum[1] += c[6] as i32;
        self.sum[0] += c[20] as i32;
        self.sum[2] += c[11] as i32;
        self.sum[3] += c[17] as i32;
        self.sum[4] += c[22] as i32;
        self.sum[5] += c[4] as i32;
        self.sum[6] += c[0] as i32;
    }
    /// `CCareerStats::SetUIVars` (OVL1 0x2A3BC0): SPCareerStats, the thirteen words as strings in its order
    /// (m_0 .. m_14, m_kills, m_18, m_2c, m_30, m_24, m_28, m_20), and the valve sp_career_kills = m_kills.
    pub fn ui_strings(&self) -> Vec<String> {
        let w = self.words();
        [0, 1, 2, 3, 4, 5, 7, 6, 11, 12, 9, 10, 8].iter().map(|&i| format!("{}", w[i])).collect()
    }
    /// The thirteen words in memory order (m_0 .. m_30).
    pub fn words(&self) -> [i32; 13] {
        let mut w = [0; 13];
        w[0] = self.missions;
        w[1..6].copy_from_slice(&self.avg);
        w[6..13].copy_from_slice(&self.sum);
        w
    }
    /// The valve sp_career_kills (m_kills: the sums' [1]).
    pub fn kills(&self) -> i32 {
        self.sum[1]
    }
}

/// func_001F21B0's inputs.
#[derive(Clone, Debug)]
pub struct ExitIn<'a> {
    pub stats: &'a Stats,
    pub counts: ObjCounts,
    /// theMission.m_timer
    pub timer: f32,
    /// theMission.m_18 (2 a single-player game, 4 online)
    pub m18: u8,
    /// CValve::GetByName("scoring_alarm")'s value, None no valve
    pub alarm: Option<u16>,
}

/// func_001F21B0's outputs: the UI variables in their order, the valves it makes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExitOut {
    pub vars: Vec<(&'static str, Var)>,
    pub valves: Vec<(&'static str, i32)>,
}

impl ExitOut {
    fn int(&mut self, n: &'static str, v: i32) {
        self.vars.push((n, Var::Int(v)));
    }
    pub fn get(&self, n: &str) -> Option<&Var> {
        self.vars.iter().rev().find(|v| v.0 == n).map(|v| &v.1)
    }
}

const NONE: SealStats = SealStats { count: [0; 30], score: 0, count2: [0; 3], hit_percent: 0.0 };

/// `func_001F21B0` (OVL1, SOCOM 1's SetRoundStatUiVars, single-player): the player and his team (bit 2) gathered,
/// up to four, the ratings, the career taken up in a single-player game, the overall rating, the time.
pub fn exit_stats(i: &ExitIn, career: &mut Career) -> ExitOut {
    let st = i.stats;
    let mut seals: [Option<usize>; 4] = [None; 4];
    let mut stats: [&SealStats; 4] = [&NONE; 4];
    let mut count = 0;
    for (k, s) in st.seals.iter().enumerate() {
        if count >= 4 {
            break;
        }
        if Some(k) == st.player || s.team & 2 != 0 {
            seals[count] = Some(k);
            stats[count] = &s.stats;
            count += 1;
        }
    }
    let n = count;
    let mut o = ExitOut::default();
    let objectives = objectives_rating(&i.counts, &mut o);
    let stealth = stealth_rating(&stats, i, &mut o);
    let player = st.player.map(|p| &st.seals[p]);
    let accuracy = accuracy_rating(player, &stats, n, &mut o);
    let teamwork = teamwork_rating(st, &seals, &stats, n, i.m18, &mut o);
    if i.m18 == 2 {
        let p = player.map_or(&NONE, |p| &p.stats);
        let (hit, fired) = (p.count[2] as i32, p.count[4] as i32);
        let acc = if fired > 0 { 100.0f32 * (hit as f32 / fired as f32) } else { 0.0 };
        career.add_mission([0.01f32 * round(acc) as f32, accuracy, stealth, teamwork, objectives], p);
    }
    let mut total = round(100.0f32 * (0.45f32 * objectives + 0.2f32 * stealth + 0.1f32 * accuracy + 0.25f32 * teamwork));
    if i.m18 == 2 {
        total = total.max(60);
    }
    o.int("StatOverallPct", total);
    o.valves.push(("StatOverallPct", total));
    o.vars.push(("TimeInGame", Var::Str(time_string(i.timer))));
    o
}

/// The time as "hhh:mm:ss" (the hundreds of hours a space when 0), "999:59:59" from 1000 hours.
pub fn time_string(timer: f32) -> Vec<u8> {
    let mut s = *b"000:00:00";
    let mut sec = timer as i32;
    if sec < 3_600_000 {
        let h = sec / 360_000;
        s[0] = if h > 0 { b'0' + h as u8 } else { b' ' };
        sec -= h * 360_000;
        let th = sec / 36_000;
        s[1] = b'0' + th as u8;
        sec -= th * 36_000;
        let hr = sec / 3600;
        s[2] = b'0' + hr as u8;
        sec -= hr * 3600;
        let tm = sec / 600;
        s[4] = b'0' + tm as u8;
        sec -= tm * 600;
        let mn = sec / 60;
        s[5] = b'0' + mn as u8;
        sec -= mn * 60;
        let ts = sec / 10;
        s[7] = b'0' + ts as u8;
        sec -= ts * 10;
        s[8] = b'0' + sec as u8;
    } else {
        s = *b"999:59:59";
    }
    s.to_vec()
}

/// `func_001F3550`: the counts shown, the primaries 0.7 (plus a missing kind's share), 0.23, 0.07.
fn objectives_rating(c: &ObjCounts, o: &mut ExitOut) -> f32 {
    o.int("StatPrimaryObjectivesComplete", c.primary.complete);
    o.int("StatPrimaryObjectivesTotal", c.primary.total);
    o.int("StatSecondaryObjectivesComplete", c.secondary.complete);
    o.int("StatSecondaryObjectivesTotal", c.secondary.total);
    o.int("StatHiddenObjectivesComplete", c.third.complete);
    o.int("StatHiddenObjectivesTotal", c.third.total);
    let mut primary = 0.7f32;
    if c.secondary.total == 0 {
        primary += 0.23f32;
    }
    if c.third.total == 0 {
        primary += 0.07f32;
    }
    let pct = primary * c.primary.fraction + 0.23f32 * c.secondary.fraction + 0.07f32 * c.third.fraction;
    let shown = percent(pct);
    o.int("StatObjectivesPct", shown);
    o.valves.push(("StatObjectivesPct", shown));
    pct
}

/// `func_001F3290`: 35 less the player's 0x20, his 0x24 up to 30, 35 less 35 per alarm; none under 45 s.
fn stealth_rating(stats: &[&SealStats; 4], i: &ExitIn, o: &mut ExitOut) -> f32 {
    let p = stats[0];
    let score = (35 - p.count[16] as i32).max(0);
    let kills = (p.count[18] as i32).clamp(0, 30);
    let alarms = match i.alarm {
        Some(a) => (35 - 35 * a as i32).max(0),
        None => 35,
    };
    let mut pct = alarms + (score + kills);
    if i.timer < 45.0 {
        pct = 0;
    }
    let pct = pct.clamp(0, 100);
    o.int("StatStealthKills", p.count[17] as i32);
    o.int("StatAlarmsTriggered", i.alarm.map_or(0, |a| a as i32));
    o.int("StatEnemyShotsFired", p.count[5] as i32);
    o.int("StatStealthPct", pct);
    0.01f32 * pct as f32
}

/// `func_001F2E40`: the player's accuracy; the team's hits over shots weighed 1.3, less 1.5 per team-mate hit,
/// plus 1.5 per head shot (the player's).
fn accuracy_rating(player: Option<&StatSeal>, stats: &[&SealStats; 4], n: usize, o: &mut ExitOut) -> f32 {
    let p = player.map_or(&NONE, |p| &p.stats);
    let (hit, fired) = (p.count[2] as i32, p.count[4] as i32);
    let acc = if fired > 0 { 100.0f32 * (hit as f32 / fired as f32) } else { 0.0 };
    let accuracy = round(acc);
    let (mut hits, mut shots, mut kills) = (0i32, 0i32, 0i32);
    for s in &stats[..n] {
        hits += s.count[2] as i32;
        shots += s.count[4] as i32;
        kills += s.count[6] as i32;
    }
    let mut team = 0.0f32;
    if shots > 0 {
        team = 100.0f32 * (hits as f32 / shots as f32);
    }
    let (c3, c0) = (stats[0].count[3] as i32, stats[0].count[0] as i32);
    team *= 1.3f32;
    team -= 1.5f32 * c3 as f32;
    team += 1.5f32 * c0 as f32;
    let pct = round(team).clamp(0, 100);
    o.int("StatPlayerAccuracy", accuracy);
    o.int("StatPlayerKills", stats[0].count[6] as i32);
    o.int("StatTeamKills", kills);
    o.int("StatAccuracyPct", pct);
    0.01f32 * pct as f32
}

/// `func_001F27C0`: with fewer than three team-mates down, the kills' balance (25), the team's health (50) and the
/// enemy's state (25, the captures added); none online.
fn teamwork_rating(st: &Stats, seals: &[Option<usize>; 4], stats: &[&SealStats; 4], n: usize, m18: u8, o: &mut ExitOut) -> f32 {
    let down = |k: usize| seals[k].is_some_and(|i| st.seals[i].health <= 0.0) as i32;
    let downed = down(1) + down(2) + down(3);
    let mut wounded = 0;
    let pct = if downed < 3 {
        let a = 0.5f32 * (stats[0].count[6] as i32 + stats[1].count[6] as i32) as f32;
        let b = 0.5f32 * (stats[2].count[6] as i32 + stats[3].count[6] as i32) as f32;
        let sum = a + b;
        let diff = (a - b).abs();
        let mut pen = 0.0f32;
        if sum > 0.0 {
            pen = 25.0f32 * ((100.0f32 * (diff / sum) - 25.0f32) / 75.0f32);
        }
        let lag = (2 * stats[0].count[7] as i32).min(15);
        pen -= lag as f32;
        if pen < 0.0 {
            pen = 0.0;
        }
        let balance = (25 - round(pen)).max(0);
        let mut health = 50 - 20 * downed;
        for k in 1..n {
            let h = seals[k].map_or(0.0, |i| st.seals[i].health);
            if h > 0.0 {
                if h < 1.0 {
                    wounded += 1;
                    health -= 3;
                }
                if h < 0.2 {
                    health -= 10;
                } else if h < 0.5 {
                    health -= 5;
                }
            }
        }
        let health = health.max(0);
        let mut enemy = 25;
        for s in &st.seals {
            if s.team & 0x20000 != 0 {
                if !s.alive {
                    enemy -= 10;
                } else if s.health < 0.2 {
                    enemy -= 4;
                } else if s.health < 0.5 {
                    enemy -= 2;
                }
            }
        }
        enemy += 10 * stats[0].count[20] as i32;
        let enemy = enemy.max(0);
        let mut pct = enemy + (balance + health);
        if m18 == 4 {
            pct = 0;
        }
        pct.clamp(0, 100)
    } else {
        0
    };
    o.int("StatTeammembersWounded", wounded);
    o.int("StatTeammembersDowned", downed);
    o.int("StatEnemiesCaptured", stats[0].count[20] as i32);
    o.int("StatTeamworkPct", pct);
    0.01f32 * pct as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time() {
        assert_eq!(time_string(53.9), b" 00:00:53");
        assert_eq!(time_string(3_600_000.0), b"999:59:59");
        assert_eq!(time_string(360_000.0 + 3661.0), b"101:01:01");
    }
}
