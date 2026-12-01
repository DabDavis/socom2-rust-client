//! (lane n9) The session's callbacks into the menus: DME's connect and join callbacks
//! (fts_remote.cpp's `zRemoteClientConnectsCallback`, `zRemoteClientJoinsCallback`), the remote game
//! object's (fts_net_game.cpp's `RemoteGameCreationCallback`, `RemoteGameUpdateCallback`,
//! `RemoteGamePostUpdateCallback`) and the remote personas' (fts_net_persona.cpp's
//! `RemotePersonaCreationCallback`, `RemotePersonaPostUpdateCallback`), with what they call that the
//! menus read: the pending slots (`data_00441580`), the sides' counts (func_002C4440/4500), each side's
//! first free slot (func_002C4940/4730), `UpdatePersonaLists`, `AllReadyToLoad`, `UpdateLocalGame`'s
//! object (`game_object`).
//!
//! The events are the network's ([`super::NetAnswer`]): a live client's receiving half, the replay's
//! `net::recv::Feed` over the record's datagrams.

use super::*;

/// `PendingSlot` (a byte: the slot in bits 0-2, the side bits 3-5, held bits 6-7: 1 in a game under
/// way, 2 in the menus).
pub fn pending_slot(slot: u8, side: u8, held: u8) -> u8 {
    (slot & 7) | (side & 7) << 3 | (held & 3) << 6
}

/// A persona's `PersonaData` (fts_net_persona.cpp) out of its object's bytes.
pub fn persona_from(client: i32, d: &[u8]) -> Persona {
    let s = |r: std::ops::Range<usize>| -> Vec<u8> {
        let b = &d[r];
        b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())].to_vec()
    };
    Persona {
        client,
        team: u32::from_le_bytes(d[0..4].try_into().unwrap()),
        name: s(0xe..0x2e),
        clan: s(0x2e..0x3e),
        slot: d[0x3e],
        major: d[0x40],
        minor: d[0x41],
        rank: d[0x42],
    }
}

/// `IsTerroristTeam`, `IsSealTeam` (func_002C3300), `IsFlaggedTeam`: the team word's masks.
pub fn is_terrorist(team: u32) -> bool {
    team & TEAM_TERRORISTS == TEAM_TERRORISTS
}
pub fn is_seal(team: u32) -> bool {
    team & TEAM_SEALS == TEAM_SEALS
}
pub fn is_flagged(team: u32) -> bool {
    team & TEAM_SPECTATORS != 0
}

/// `TypeGameObject` (fts_net_game.cpp, 92 bytes) as `CZGameState::UpdateLocalGame` builds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameObject {
    pub database: [u8; 5],
    pub round_time: i32,
    pub clock_secs: u32,
    pub clock: i32,
    pub version: u16,
    pub nodes: u16,
    pub flags: u32,
    pub round_count: u8,
    pub max_rounds: u8,
    pub winner: u8,
    pub m_1f: u8,
    pub m_20: u8,
    pub seq_idx: u8,
    pub seq: [u8; 32],
    pub pending: [u8; 24],
}

impl GameObject {
    pub fn bytes(&self) -> Vec<u8> {
        let mut b = vec![0u8; 92];
        b[0..5].copy_from_slice(&self.database);
        b[8..12].copy_from_slice(&self.round_time.to_le_bytes());
        b[12..16].copy_from_slice(&self.clock_secs.to_le_bytes());
        b[16..20].copy_from_slice(&self.clock.to_le_bytes());
        b[20..22].copy_from_slice(&self.version.to_le_bytes());
        b[22..24].copy_from_slice(&self.nodes.to_le_bytes());
        b[24..28].copy_from_slice(&self.flags.to_le_bytes());
        b[0x1c] = self.round_count;
        b[0x1d] = self.max_rounds;
        b[0x1e] = self.winner;
        b[0x1f] = self.m_1f;
        b[0x20] = self.m_20;
        b[0x21] = self.seq_idx;
        b[0x22..0x42].copy_from_slice(&self.seq);
        b[0x42..0x5a].copy_from_slice(&self.pending);
        b
    }
    pub fn from_bytes(b: &[u8]) -> GameObject {
        let w = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        GameObject {
            database: b[0..5].try_into().unwrap(),
            round_time: w(8) as i32,
            clock_secs: w(12),
            clock: w(16) as i32,
            version: u16::from_le_bytes([b[20], b[21]]),
            nodes: u16::from_le_bytes([b[22], b[23]]),
            flags: w(24),
            round_count: b[0x1c],
            max_rounds: b[0x1d],
            winner: b[0x1e],
            m_1f: b[0x1f],
            m_20: b[0x20],
            seq_idx: b[0x21],
            seq: b[0x22..0x42].try_into().unwrap(),
            pending: b[0x42..0x5a].try_into().unwrap(),
        }
    }
    /// The flags' bit fields (`m_18`: `(shift, width)`).
    pub fn bits(&self, shift: u32, width: u32) -> u32 {
        self.flags >> shift & ((1 << width) - 1)
    }
}

impl crate::fe::Scene {
    fn valve_value(z: &Zanim, n: &[u8]) -> Option<i32> {
        z.valve_by_name(n).map(|i| z.valves[i].value as i32)
    }

    /// `CZGameState::UpdateLocalGame`'s object from the menus' state (the session master's: the
    /// database, the round time, the clock, the version 71, the node count, the flags bit by bit, the
    /// counts, the winner, the mission sequence and the pending slots). `nodes` is
    /// `zdb::NodeUniverse->size()` (the world's, not the menus': the caller's).
    pub fn game_object(&self, z: &Zanim, nodes: u16) -> GameObject {
        let g = &self.lan.net_game;
        let mut database = [0u8; 5];
        for (d, s) in database.iter_mut().zip(self.mission.as_deref().unwrap_or(b"").iter().take(5)) {
            *d = *s;
        }
        let v = |n: &[u8]| Self::valve_value(z, n).unwrap_or(0);
        let mut flags = u32::from(g.ten_second_launch);
        flags |= (g.net_start_flag as u32 & 3) << 1;
        flags |= (g.major_state as u32 & 0xf) << 3;
        flags |= (g.d4 as u32 & 1) << 7;
        flags |= (g.game_type as u32 & 7) << 8;
        flags |= (v(b"aiteam_00") as u32 & 0xf) << 17;
        flags |= (v(b"aiteam_08") as u32 & 0xf) << 21;
        flags |= (v(b"mp_allow_respawn") as u32 & 1) << 16;
        flags |= (self.lan.sides_swapped as u32) << 28;
        if v(b"mp_friendly_fire") != 0 {
            flags |= 1 << 13;
        }
        flags |= (v(b"EQlimit") as u32 & 7) << 25;
        if v(b"mp_locked_game") != 0 {
            flags |= 1 << 14;
        }
        flags |= (v(b"mp_persistent") as u32 & 1) << 15;
        let (seq, idx) = self.lan.mission_seq.unwrap_or(([0; 32], 0));
        GameObject {
            database,
            round_time: v(b"mp_max_round_time"),
            clock_secs: (g.max_game_time as f32 * 0.001) as u32,
            clock: g.clock,
            version: 71,
            nodes,
            flags,
            round_count: g.e3_round_count,
            max_rounds: v(b"mp_max_rounds") as u8,
            winner: v(b"mp_winner") as u8,
            m_1f: g.m_120,
            m_20: g.m_124,
            seq_idx: idx,
            seq,
            pending: self.lan.personas.pending,
        }
    }

    /// `CZGameState::UpdateLocalGame`: the session master's game object written (the network sends what
    /// changed: [`LanSend::LocalGame`]).
    pub(crate) fn update_local_game(&mut self, z: &Zanim) {
        if self.lan.network && self.lan.session_master {
            let g = self.game_object(z, 0);
            self.lan.sent.push(LanSend::LocalGame(Box::new(g)));
        }
    }

    /// `func_002C4500` (the sides counted from the personas, the team-full valve) and, with `pending`,
    /// `func_002C4440` (the slots held ahead of their personas added).
    pub(crate) fn count_sides(&mut self, z: &mut Zanim, pending: bool) {
        let p = &mut self.lan.personas;
        p.sides = [0; 4];
        for x in &p.list {
            let k = if is_terrorist(x.team) {
                0
            } else if is_seal(x.team) {
                1
            } else if is_flagged(x.team) {
                2
            } else {
                3
            };
            p.sides[k] += 1;
        }
        let full = z.valve_create(b"mp_teams_too_big", 1);
        z.set_valve(full, i32::from(p.sides[0] > 8 || p.sides[1] > 8));
        if p.sides[0] + p.sides[1] == 0 && (2..6).contains(&self.lan.net_game.major_state) && self.lan.session_master && p.sides[2] != 0 {
            z.refused.get_or_insert("the host left alone with flagged players (dlgNetAbandoned)".into());
        }
        if pending {
            for s in p.pending {
                if s >> 6 != 0 {
                    match s >> 3 & 7 {
                        1 => p.sides[0] += 1,
                        2 => p.sides[1] += 1,
                        3 => p.sides[2] += 1,
                        _ => {}
                    }
                }
            }
        }
    }

    /// func_002C4940 (`side` 1, the terrorists) / func_002C4730 (2, the SEALs): the side's first slot no
    /// persona and no held slot takes, -1 when all eight are.
    fn free_slot(&self, side: u8) -> i32 {
        let mut n = [0u32; 8];
        for x in &self.lan.personas.list {
            let on = if side == 1 { is_terrorist(x.team) } else { is_seal(x.team) };
            if on && (x.slot as i8) > -1 && (x.slot as i8) < 8 {
                n[x.slot as usize] += 1;
            }
        }
        for s in self.lan.personas.pending {
            let slot = s & 7;
            if s >> 6 != 0 && s >> 3 & 7 == side && slot < 8 {
                n[slot as usize] += 1;
            }
        }
        n.iter().position(|&c| c == 0).map_or(-1, |i| i as i32)
    }

    /// `SendGameSignalMessage(to, signal, side, c, arg)` (the session master's).
    fn send_game_signal(&mut self, to: u8, signal: u8, side: u8, c: u8, arg: i32) {
        let db = self.mission.clone().unwrap_or_default();
        let p = game_signal(&db, signal, side, c, arg, self.lan.sides_swapped as u8, self.lan.net_game.m_111);
        self.lan.sent.push(LanSend::GameSignal { to, packet: p });
    }

    /// `zRemoteClientConnectsCallback` (OVL1 0x2BC620; no Medius connection on the LAN): the session
    /// master gives a connecting client a side and a slot -- the smaller side while the players are
    /// under MaxPlayersValve, a spectator while they are under MaxSpectatorsValve -- or turns it away
    /// with the reason; the slot held until its persona arrives, the game's object written. Another
    /// console keeps the client's word for when it becomes the master.
    pub(crate) fn lan_client_connects(&mut self, z: &mut Zanim, client: u8, flags: i32) {
        // func_0030E580: the voice radio told (not modelled)
        if client as i32 == self.lan.personas.my_client {
            return;
        }
        let spectator = flags & 1 != 0;
        if !self.lan.session_master {
            if client < 24 {
                self.lan.client_words[client as usize] = flags | 0x100;
                self.lan.connect_args = Some((client, flags));
            }
            return;
        }
        let state = self.lan.net_game.my_major;
        self.count_sides(z, true);
        if client >= 24 {
            return self.send_game_signal(client, state, 0, 3, 0);
        }
        if self.lan.lobby {
            // a LAN game's key: the password's hash (theNetwork.m_e8)
            if (flags as u32 & 0x7F00_00FE) as i32 != self.lan.password_key {
                return self.send_game_signal(client, state, 0, 1, 0);
            }
        }
        // (no clan team on the LAN: IsOnClanTeam)
        let [terrs, seals, flagged, _] = self.lan.personas.sides;
        let (side, index);
        if spectator {
            if flagged as i32 >= Self::valve_value(z, b"MaxSpectatorsValve").unwrap_or(8) {
                return self.send_game_signal(client, state, 0, 2, 0);
            }
            side = 3;
            index = 0;
        } else {
            if (terrs + seals) as i32 >= Self::valve_value(z, b"MaxPlayersValve").unwrap_or(16) {
                return self.send_game_signal(client, state, 0, 3, 0);
            }
            if seals >= terrs && terrs < 8 && terrs + seals > 0 {
                side = 1;
                index = self.free_slot(1);
            } else if seals < 8 {
                side = 2;
                index = self.free_slot(2);
            } else {
                return self.send_game_signal(client, state, 0, 3, 0);
            }
        }
        let g = &self.lan.net_game;
        // GetTimeLeft (0.001 * the round's clock) while the clock runs, else the game's time in seconds
        let time = if !g.clock_stopped { (0.001f32 * g.round_clock as f32) as u32 } else { (g.max_game_time as f32 * 0.001) as u32 };
        self.send_game_signal(client, state, side, index as u8, time as i32);
        let held = if self.lan.net_game.major_state > 1 {
            if self.lan.lobby {
                z.refused.get_or_insert("a late join's func_002C4B50".into());
            }
            1
        } else {
            2
        };
        self.lan.personas.pending[client as usize] = pending_slot(index as u8, side, held);
        self.update_local_game(z);
    }

    /// `zRemoteClientJoinsCallback` (OVL1 0x2BC490): the client's word cleared, the join count's valve
    /// the session's valid clients.
    pub(crate) fn lan_client_joins(&mut self, z: &mut Zanim, client: u8, valid: u32) {
        if let Some(w) = self.lan.client_words.get_mut(client as usize) {
            *w = 0;
        }
        let v = z.valve_create(b"player_join_count", 1);
        z.set_valve(v, valid as i32);
    }

    /// A remote object made or updated: the game's (class 4) and the personas' (class 1) callbacks.
    pub(crate) fn lan_object(&mut self, z: &mut Zanim, class: u8, client: i32, index: u16, field: Option<i32>, data: &[u8]) {
        self.lan.objects.insert(index, (class, client, data.to_vec()));
        match (class, field) {
            (4, None) => {
                // RemoteGameCreationCallback: the game's state unknown, its object kept, its fields taken
                // up, our persona's m_43 the game's 0x11c (m_cd) or -1
                self.lan.net_game.major_state = 0;
                self.lan.game_object = Some(index);
                self.remote_game_update(z, data, -1);
                self.remote_game_post_update(z, data);
                // (lane n12) func_002C2D50 on GetPersona(zNetGetMyGameClientIndex()): our persona, made before the
                // game object reaches a joiner (ftsNetworkGameInit at JoinGameServer). m_cd is the allocation's
                // ([`crate::lan::CD_HEAP`]: nonzero on the port), so m_11c (the round count, 0) -- why the record
                // keeps 0 at 0x43 until UISetMenuState's -1
                let p = &mut self.lan.personas;
                if p.list.iter().any(|x| x.client == p.my_client) {
                    let m43 = if self.lan.net_game.cd { self.lan.net_game.e3_round_count } else { 0xff };
                    // written into the object's bytes: DME's next pass reads them
                    if std::mem::replace(&mut p.m43, m43) != m43 && self.lan.net_game.persona_created {
                        let b = self.persona_object();
                        self.lan.sent.push(crate::lan::LanSend::Persona(b));
                    }
                }
            }
            (4, Some(f)) => {
                self.remote_game_update(z, data, f);
                self.remote_game_post_update(z, data);
            }
            (1, None) => self.remote_persona_created(z, client, data),
            (1, Some(_)) => {
                // RemotePersonaUpdateCallback does nothing; the post-update callback: the lists, our persona
                if let Some(x) = self.lan.personas.list.iter_mut().find(|x| x.client == client) {
                    *x = persona_from(client, data);
                }
                self.update_persona_lists(z);
                self.update_local_persona(z);
            }
            _ => {}
        }
    }

    /// `CZGameState::RemoteGameUpdateCallback` (OVL1 0x2C0850): the game object's fields taken up -- each
    /// that changed, or all at -1 (the field ids are the registration's, 0-14).
    fn remote_game_update(&mut self, z: &mut Zanim, data: &[u8], field: i32) {
        let o = GameObject::from_bytes(data);
        let all = field == -1;
        let is = |f: i32| all || field == f;
        if is(0) {
            let db: Vec<u8> = o.database.iter().take_while(|&&c| c != 0).copied().collect();
            self.mission = Some(db.clone());
            // theMission.m_1c: the mission PreOpen opened (DBNAME)
            if self.uivars.string(b"DBNAME") != Some(&db[..]) {
                self.lan.events.push((19, None));
            }
        }
        if is(1) {
            // the game's m_8: GetByName("mp_max_round_time") at Initialize
            if let Some(v) = z.valve_by_name(b"mp_max_round_time") {
                z.set_valve(v, o.round_time);
            }
        }
        if is(2) {
            self.lan.net_game.max_game_time = o.clock_secs.wrapping_mul(1000);
        }
        if is(3) {
            // func_002A6AC0(&m_clock, m_10, true): the clock set
            self.lan.net_game.clock = o.clock;
        }
        if is(5) && o.version != 71 {
            self.lan.events.push((25, None));
        }
        if is(4) {
            let state = o.bits(3, 4) as u8;
            let g = &mut self.lan.net_game;
            if state != g.major_state {
                if g.major_state == 6 && state == 5 {
                    z.refused.get_or_insert("RecoverFromNetError(754)".into());
                } else {
                    g.major_state = state;
                    self.update_local_persona(z);
                }
            }
            let g = &mut self.lan.net_game;
            g.d4 = o.bits(7, 1) as u8;
            g.game_type = o.bits(8, 3) as u8;
            if o.bits(0, 1) != 0 && !g.ten_second_launch {
                g.clock = o.clock;
            }
            let launch = o.bits(0, 1) != 0;
            self.ten_second_launch(z, launch);
            let v = z.valve_create(b"mp_friendly_fire", 1);
            z.set_valve(v, o.bits(13, 1) as i32);
            let v = z.valve_create(b"mp_locked_game", 1);
            z.set_valve(v, o.bits(14, 1) as i32);
            let v = z.valve_create(b"mp_persistent", 1);
            z.set_valve(v, o.bits(15, 1) as i32);
            if let Some(v) = z.valve_by_name(b"mp_allow_respawn") {
                z.set_valve(v, o.bits(16, 1) as i32);
            }
            self.lan.net_game.net_start_flag = o.bits(1, 2) as u8;
            let v = z.valve_create(b"aiteam_00", 1);
            z.set_valve(v, o.bits(17, 4) as i32);
            let v = z.valve_create(b"aiteam_08", 1);
            z.set_valve(v, o.bits(21, 4) as i32);
            if let Some(v) = z.valve_by_name(b"EQlimit") {
                z.set_valve(v, o.bits(25, 3) as i32);
            }
            if (o.bits(28, 1) != 0) != self.lan.sides_swapped {
                z.refused.get_or_insert("the sides swapped (func_002C0040)".into());
            }
        }
        if is(7) {
            self.lan.net_game.e3_round_count = o.round_count;
            let v = z.valve_create(b"mp_round_count", 1);
            z.set_valve(v, o.round_count as i32);
        }
        if is(8) {
            if let Some(v) = z.valve_by_name(b"mp_max_rounds") {
                z.set_valve(v, o.max_rounds as i32);
            }
        }
        if is(9) {
            self.lan.net_game.m_128 = o.winner;
            if let Some(v) = z.valve_by_name(b"mp_winner") {
                z.set_valve(v, o.winner as i32);
            }
        }
        if is(10) {
            self.lan.net_game.m_120 = o.m_1f;
        }
        if is(11) {
            self.lan.net_game.m_124 = o.m_20;
        }
        if is(12) || is(13) {
            self.lan.mission_seq = Some((o.seq, o.seq_idx));
        }
        if is(14) {
            self.lan.personas.pending = o.pending;
        }
    }

    /// `RemoteGamePostUpdateCallback` (OVL1 0x2C07B0): mp_allow_respawn from the flags (func_002A7560:
    /// the respawn's switch, not modelled past its valve).
    fn remote_game_post_update(&mut self, z: &mut Zanim, data: &[u8]) {
        let o = GameObject::from_bytes(data);
        if let Some(v) = z.valve_by_name(b"mp_allow_respawn") {
            z.set_valve(v, o.bits(16, 1) as i32);
        }
        self.lan.net_game.respawn = o.bits(16, 1) != 0;
    }

    /// `CZNetGame::TenSecondLaunch(launch)` (OVL1 0x2A6B90).
    pub(crate) fn ten_second_launch(&mut self, z: &mut Zanim, launch: bool) {
        let secs = Self::valve_value(z, b"mp_x_sec_clock").unwrap_or(0);
        let g = &mut self.lan.net_game;
        if launch && !g.ten_second_launch && self.lan.session_master {
            g.launch_time = self.lan.net_time.wrapping_add(secs.wrapping_mul(1000));
        }
        if !launch && g.ten_second_launch && self.lan.session_master {
            g.launch_time = 0;
        }
        g.ten_second_launch = launch;
    }

    /// `RemotePersonaCreationCallback` (fts_net_persona.cpp): the session master frees the client's held
    /// slot (or turns away a persona with no side: NetSendE3Index, refused here) and writes the game's
    /// object; the persona listed, the lists rebuilt, our persona brought up to date.
    fn remote_persona_created(&mut self, z: &mut Zanim, client: i32, data: &[u8]) {
        let p = persona_from(client, data);
        if self.lan.session_master {
            let s = self.lan.personas.pending.get(client as usize).copied().unwrap_or(0);
            let side = s >> 3 & 7;
            if side == 0 || p.team == 0 || (s >> 6 != 1 && !(1..=3).contains(&side)) {
                z.refused.get_or_insert("a persona with no side (NetSendE3Index 4, 5)".into());
            }
            if let Some(x) = self.lan.personas.pending.get_mut(client as usize) {
                *x = 0;
            }
            self.update_local_game(z);
        }
        if !self.lan.personas.list.iter().any(|x| x.client == client) {
            self.lan.personas.list.push(p);
        }
        self.update_persona_lists(z);
        self.update_persona_lists(z);
        self.update_local_persona(z);
    }

    /// `CZPersonaState::UpdatePersonaLists` (OVL1 0x2C5010): in the menus, each side's players (the name,
    /// the rank, 2 ready or 1, the clan tag and its colour), the flagged and the rest by name -- the
    /// terrorists into BSEALLISTVAR, the SEALs into BTERRLISTVAR (the game's own crossing), the flagged
    /// BSPECLISTVAR, the rest BNONELISTVAR; by client.
    pub(crate) fn update_persona_lists(&mut self, z: &mut Zanim) {
        if self.lan.net_game.my_major != 1 {
            return;
        }
        let mut list = self.lan.personas.list.clone();
        list.sort_by_key(|p| p.client);
        let (mut terrs, mut seals, mut flagged, mut rest) = (vec![], vec![], vec![], vec![]);
        for p in &list {
            let tag = if p.clan.is_empty() { vec![] } else { [&b"["[..], &p.clan, b"]"].concat() };
            let row = || {
                array(vec![
                    string(&p.name),
                    int(p.rank as i32),
                    int(if p.minor == 2 { 2 } else { 1 }),
                    array(vec![string(b"VALUE"), string(&tag), string(b"COLOR"), pnt3d([128.0, 64.0, 32.0])]),
                ])
            };
            if is_terrorist(p.team) {
                terrs.push(row());
            } else if is_seal(p.team) {
                seals.push(row());
            } else if is_flagged(p.team) {
                flagged.push(string(&p.name));
            } else {
                rest.push(string(&p.name));
            }
        }
        self.set_list(z, b"BSEALLISTVAR", array(terrs), UIVL_PERMANENT);
        self.set_list(z, b"BTERRLISTVAR", array(seals), UIVL_PERMANENT);
        self.set_list(z, b"BSPECLISTVAR", array(flagged), UIVL_PERMANENT);
        self.set_list(z, b"BNONELISTVAR", array(rest), UIVL_PERMANENT);
    }

    /// `CZPersonaState::AllReadyToLoad` (OVL1 0x2C40C0): every persona not flagged ready -- at once when
    /// the ten-second launch ran out --, the ready count's valve, MP_EIGHTY_READY told at four in five.
    pub(crate) fn all_ready_to_load(&mut self, z: &mut Zanim) -> bool {
        let g = &self.lan.net_game;
        if g.ten_second_launch && !(self.lan.net_time < g.launch_time) {
            return true;
        }
        let (mut ready, mut count) = (true, 0);
        for p in self.lan.personas.list.iter().filter(|p| !is_flagged(p.team)) {
            if p.minor != 2 {
                ready = false;
            } else {
                count += 1;
            }
        }
        let v = z.valve_create(b"player_ready_count", 1);
        z.set_valve(v, count);
        let [t, s, ..] = self.lan.personas.sides;
        if !g.ten_second_launch && !ready && t != 0 && s != 0 && !((count as f32) < 0.8 * (t + s) as f32) {
            self.lan.events.push((52, None));
        }
        ready
    }
}

/// A PNT3D node (`addPNT3D`'s value: three reals).
fn pnt3d(p: [f32; 3]) -> Value {
    array(p.iter().map(|x| Value { ty: rdr::REAL, flags: 0, length: 0, data: Data::Word(x.to_bits()) }).collect())
}
