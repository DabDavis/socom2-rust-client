//! (lane n35) A LAN round's `CZNetGame` as the round's end needs it (gamez/zfts/fts_mission.cpp, fts_net_game.cpp).
//!
//! The session master: `CMission::Tick`'s outcome valves -> `OnMissionComplete`'s network arm (the first call sets
//! `m_delay = m_timer + 3`; a later one past it copies `mp_score00` / `mp_score08` / `mp_winner` into the game, steps the
//! round count, sets the major state MP_MAJOR_ROUNDOVER (4) -- MP_MAJOR_GAMEOVER (6) with `mp_game_over` set -- and
//! pushes the exit state, CMPExitState) and `UpdateLocalGame`'s round fields ([`NetGame::state`]). A client:
//! `RemoteGameUpdateCallback` on the game object received (the team valves aiteam_00 / aiteam_08, `mp_winner`, the major
//! state) and `CMission::Tick`'s client arm (a major state 4 or 6 ends its round). Not written: the round's clock
//! (`m_time_in_round`, `mp_timer`), the bomb, the penalty, the mission sequence.

/// The major game states (`CZNetGame::MP_MAJOR_GAME_STATE`).
pub const MAJOR_PLAY: u8 = 3;
pub const MAJOR_ROUNDOVER: u8 = 4;
pub const MAJOR_GAMEOVER: u8 = 6;

#[derive(Clone, Debug, Default)]
pub struct NetGame {
    /// `theNetwork.m_bSessionMaster`
    pub master: bool,
    /// `m_net_start_flag` (`m_112`): the front end's load leaves 2 (st_load: 1 -> 2, then UpdateLocalGame); CMission::Tick
    /// sets 1 right AFTER its UpdateLocalGame, so the play's first update still sends 2 ([`NetGame::ticked`])
    pub start: u8,
    /// `m_mp_major_game_state`
    pub major: u8,
    /// `m_e3_round_count` (the object's `m_1c`)
    pub round_count: u8,
    /// `m_120`, `m_124`: the sides' scores as the round ended (the object's `m_1f`, `m_20`)
    pub scores: [u8; 2],
    /// CMission's `m_timer` (each tick's dT) and `m_delay` (-1: none)
    pub timer: f32,
    pub delay: f32,
    /// a client's: the game object last taken (RemoteGameUpdateCallback compares nothing: each field the update carried is
    /// applied; a field whose bytes did not change sets what it set before)
    pub rx_last: Option<Vec<u8>>,
    /// the frame the round ended (OnMissionComplete's Push of CMPExitState, or the client's)
    pub over_at: Option<usize>,
}

/// A valve's value by name, if the mission has it.
pub fn valve(z: &ui::exec::Zanim, name: &[u8]) -> Option<u16> {
    z.valves.iter().find(|v| v.name == name).map(|v| v.value)
}

pub fn set_valve(z: &mut ui::exec::Zanim, name: &[u8], value: i32) {
    let v = z.valve_create(name, 2);
    z.set_valve(v, value);
    // (lane n37) the value is the game object's now: on a client RefreshTeamValves returns at once (`m_bNetwork &&
    // !m_bSessionMaster`), so aiteam_00 / aiteam_08 are RemoteGameUpdateCallback's alone and the load's "turrets and
    // vehicles not counted" mark (`mzfree::load_valves`) no longer applies -- left, every script test of aiteam_08 on
    // the joiner refused (ckl1: 1,537 frame-anims)
    z.unknown_valves.retain(|u| u.0 != v);
}

impl NetGame {
    pub fn new(master: bool, round_count: u8, scores: [u8; 2]) -> Self {
        NetGame { master, start: 2, major: MAJOR_PLAY, round_count, scores, delay: -1.0, ..Default::default() }
    }

    /// `CMission::Tick` on the session master at frame `k` (dT `dt`): its timer, then the outcome valves as the last
    /// frame's scripts left them (complete, failure, abort, timeout: any but the abort runs OnMissionComplete's master
    /// arm). True when the round ends here.
    pub fn master_tick(&mut self, z: &ui::exec::Zanim, k: usize, dt: f32) -> bool {
        self.timer += dt;
        if !self.master || self.over_at.is_some() {
            return false;
        }
        let ended = [&b"mission_complete"[..], b"mission_failure", b"mission_timeout"].iter().any(|n| valve(z, n).is_some_and(|v| v != 0));
        if !ended {
            return false;
        }
        if self.delay == -1.0 {
            self.delay = self.timer + 3.0;
            eprintln!("[n35] frame {k}: OnMissionComplete (the session master): the round ends at m_timer {}", self.delay);
            return false;
        }
        if self.timer <= self.delay {
            return false;
        }
        let over = valve(z, b"mp_game_over").is_some_and(|v| v != 0);
        self.scores = [valve(z, b"mp_score00").unwrap_or(0) as u8, valve(z, b"mp_score08").unwrap_or(0) as u8];
        self.round_count = self.round_count.wrapping_add(1);
        self.major = if over { MAJOR_GAMEOVER } else { MAJOR_ROUNDOVER };
        self.over_at = Some(k);
        eprintln!(
            "[n35] frame {k}: OnMissionComplete past its delay: major {}, round count {}, scores {:?} -- CMPExitState pushed",
            self.major, self.round_count, self.scores
        );
        true
    }

    /// `UpdateLocalGame`'s round fields as they stand.
    pub fn state(&self, z: &ui::exec::Zanim) -> crate::vlan_join::GameState {
        crate::vlan_join::GameState {
            start: self.start,
            major: self.major,
            teams: [valve(z, b"aiteam_00").unwrap_or(0) as u8, valve(z, b"aiteam_08").unwrap_or(0) as u8],
            round_count: self.round_count,
            winner: valve(z, b"mp_winner").unwrap_or(0) as u8,
            scores: self.scores,
            launch: false,
        }
    }

    /// CMission::Tick past its UpdateLocalGame: `if (m_112 != 1) m_112 = 1`.
    pub fn ticked(&mut self) {
        self.start = 1;
    }

    /// A client's `RemoteGameUpdateCallback` on the object `data` (the fields that changed since the last taken), then
    /// `CMission::Tick`'s client arm at frame `k`. True when the round ends here.
    pub fn client_take(&mut self, z: &mut ui::exec::Zanim, data: &[u8], k: usize) -> bool {
        let changed = |id: u8| -> Option<std::ops::Range<usize>> {
            let r = net::recv::field_range(4, id)?;
            (self.rx_last.as_ref().is_none_or(|o| o.get(r.clone()) != data.get(r.clone()))).then_some(r)
        };
        if let Some(r) = changed(4) {
            let f = u32::from_le_bytes(data[r].try_into().unwrap());
            let state = (f >> 3 & 0xf) as u8;
            if state != self.major {
                eprintln!("[n35] frame {k}: the game object's major state {} -> {state} (MPMajorGameState)", self.major);
                self.major = state;
                // (lane n35) the master's ReplayMission (5) or the next round (3): this side's round no longer over
                if state != MAJOR_ROUNDOVER && state != MAJOR_GAMEOVER {
                    self.over_at = None;
                }
            }
            set_valve(z, b"aiteam_00", (f >> 17 & 0xf) as i32);
            set_valve(z, b"aiteam_08", (f >> 21 & 0xf) as i32);
        }
        if let Some(r) = changed(7) {
            self.round_count = data[r.start];
        }
        if let Some(r) = changed(9) {
            set_valve(z, b"mp_winner", data[r.start] as i32);
        }
        if let Some(r) = changed(10) {
            self.scores[0] = data[r.start];
        }
        if let Some(r) = changed(11) {
            self.scores[1] = data[r.start];
        }
        self.rx_last = Some(data.to_vec());
        if self.over_at.is_none() && (self.major == MAJOR_ROUNDOVER || self.major == MAJOR_GAMEOVER) {
            self.over_at = Some(k);
            eprintln!("[n35] frame {k}: CMission::Tick (a client): major {} -- OnMissionComplete, CMPExitState pushed", self.major);
            return true;
        }
        false
    }
}
