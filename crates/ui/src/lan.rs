//! The multiplayer front end's LAN path (lane n7): the UI commands of dlgNetLogin, dlgLANPlayerName,
//! dlgLANConnect, dlgLANBriefingRoom, dlgCreateGame and dlgGameLobby (`zanim/zanim_menu.cpp`'s handlers),
//! and the state they keep -- the network configuration, the LAN lobby, the net game -- as far as the
//! scripts read it. Held to the port's front-end record of a LAN pair (`[fe]` lines of
//! `ZANIM=4 tools/lan_record.sh`, ~/.cache/socom-n7).
//!
//! What the IOP answers is the port's stand-in (socom-port platform/net.c): ONE network configuration
//! on memory card 1 (`Combination1`, "Port LAN (virtual)", "SCE/Ethernet (Network Adaptor)", the default),
//! one interface ("SCE" / "Ethernet (Network Adaptor)"). What the network answers -- the lobby's game list,
//! the session master, the connection's progress -- is [`Lan::net`]'s, which a caller fills (the replay:
//! from the record's `[net]` lines; a live client: from `net`).
use crate::equip::{UIVL_PERMANENT, UIVL_TEMPORARY, UiValue, UiVars};
use crate::exec::Zanim;
use gamez::rdr::{self, Data, Value};

pub mod session;

/// `UIVAR_SESSION` (zui.h: 1, as UIVL_TEMPORARY).
pub const UIVAR_SESSION: u8 = UIVL_TEMPORARY;

/// The port's netcnf stand-in's one combination: (name, interface, device).
pub const COMBINATION: (&[u8], &[u8], &[u8]) = (b"Combination1", b"Port LAN (virtual)", b"SCE/Ethernet (Network Adaptor)");
/// The port's inet stand-in's one interface: (vendor, product).
pub const INTERFACE: (&[u8], &[u8]) = (b"SCE", b"Ethernet (Network Adaptor)");

/// An rdr array of `items`.
pub fn array(items: Vec<Value>) -> Value {
    Value { ty: rdr::ARRAY, flags: 0, length: 0, data: Data::Array(items) }
}
pub fn int(i: i32) -> Value {
    Value { ty: rdr::INTEGER, flags: 0, length: 0, data: Data::Word(i as u32) }
}
pub fn string(s: &[u8]) -> Value {
    Value { ty: rdr::STRING, flags: 0, length: 0, data: Data::Str(s.to_vec()) }
}

/// The LAN front end's state (the game's globals the handlers keep).
#[derive(Clone, Debug, Default)]
pub struct Lan {
    /// `data_003DF360`: the netcnf file NetCnfOpen opened ("" after NetCnfClose).
    pub netcnf_file: Vec<u8>,
    /// `data_00457C40`'s count: the combinations NetCnfOpen read (the stand-in's: 1 on mc0:, else 0).
    pub combos: usize,
    /// The software keyboard GetTextInput opened (`g_pActiveSkb`): the variable the typed text goes to
    /// (`SkbGetText(false)`, the argument's name) and the one its shown text goes to (`SkbGetText(true)`,
    /// the command's UIVAR), until its shrink ends.
    pub skb: Option<(Vec<u8>, Vec<u8>)>,
    /// The keyboard's outcomes the caller gave for this frame ([`SkbEvent`]).
    pub skb_events: Vec<SkbEvent>,
    /// `data_00414EB8`: InitNetwork's machine (CSMInitNetwork) running.
    pub init_network: bool,
    /// Its state Finish (the link came up): done at the next call.
    pub init_finish: bool,
    /// What the network answers this frame ([`NetAnswer`]): the caller's.
    pub answers: Vec<NetAnswer>,
    /// The LAN lobby's room (`data_0044FE10.m_room` set by Connect).
    pub lobby: bool,
    /// The room's games (`data_0044FFC0`: what cbLANGameInfo keeps of each LanGameInfo heard), each
    /// with its `m_unchecked`.
    pub games: Vec<(net_game::RoomGame, bool)>,
    /// (lane n8) RefreshGameList's filters (`data_0044F528`..`50`: type, players, speed, password,
    /// friendly fire, lock).
    pub filters: [i32; 6],
    /// What the front end handed the network, in order ([`LanSend`]): the caller's to send.
    pub sent: Vec<LanSend>,
    /// (lane n12) How many of `sent` the frame's network update made (the callbacks DME runs inside `zNetUpdate`'s
    /// receive, before its object pass): the rest are the menus', after the update.
    pub sent_in_update: usize,
    /// (lane n8) `data_00441650`: CMission::Init's missionlist.rdr.
    pub missions: MissionList,
    /// (lane n8) `data_0044FE10.m_info` as `CZLANLobby::CreateGame` left it (the hosted game).
    pub host: Option<HostGame>,
    /// (lane n8) `theMission.m_pNetGame` (CMission::Init news it, its constructor Initializes it).
    pub net_game: NetGame,
    /// (lane n8) `theLobby.m_MissionSequence` and `m_curr_seq_idx` (SetMissionSequence).
    pub mission_seq: Option<([u8; 32], u8)>,
    /// (lane n8) `theNetwork.m_bJoined`, `m_bSessionMaster`.
    pub joined: bool,
    pub session_master: bool,
    /// (lane n8) The personas.
    pub personas: Personas,
    /// (lane n8) `theNetwork.m_bNetwork` (InitNetwork's zNetInit).
    pub network: bool,
    /// (lane n8) `data_0044FE10.m_info`: the room game JoinMPGame joined.
    pub joined_game: Option<net_game::RoomGame>,
    /// (lane n8) `theNetwork.m_net_time` (`zNetGetTime`): the frame's DME update's NetGetTime, the
    /// caller's ([`NetAnswer::Time`]).
    pub net_time: i32,
    /// (lane n9) `data_00440EC0`: each client's connect word kept by a console not the master (`| 0x100`),
    /// cleared at its join; `data_00440F20`, the last connect's arguments (client, word).
    pub client_words: [i32; 24],
    pub connect_args: Option<(u8, i32)>,
    /// (lane n9) The lobby's events the callbacks raise (`data_0044F3C8(name, 0)`: the menu's
    /// RunEventAnim), by code: run before the menus' tick.
    pub events: Vec<(u8, Option<Vec<u8>>)>,
    /// (lane n9) The remote objects the callbacks were handed (class, client, data), by index.
    pub objects: std::collections::BTreeMap<u16, (u8, i32, Vec<u8>)>,
    /// (lane n9) `m_game_object_index`: the session master's game object.
    pub game_object: Option<u16>,
    /// (lane n9) `theNetwork.m_e8`: a LAN game's key (the password's hash; 0 without one).
    pub password_key: i32,
    /// (lane n9) `data_004412D8`: the sides swapped.
    pub sides_swapped: bool,
    /// (lane n12) `theMission.m_pNetGame` made (CMission::Init's `new`; Initialize after keeps its other bytes).
    pub net_game_made: bool,
    /// (lane n9) `g_can_use_ready` set (UIReadyToLoad pressed once).
    pub ready_pressed: bool,
}

/// (lane n8) What `CZLANLobby::CreateGame` keeps of the menus in `m_info` (GetGameInfo brings the
/// players, the mission, the lock and the rules up to date at each send; these stay).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostGame {
    /// GAMENAMEVAR's text ("testgame" without one): CopyField's.
    pub name: Vec<u8>,
    /// MaxPlayersValve (8 without one) plus MaxSpectatorsValve.
    pub max_players: i32,
    /// MaxSpectatorsValve (the rules' byte 4 reads it at each send).
    pub flags: i32,
    /// `func_002EF9F0()`: respawns 2, friendly fire 1.
    pub game_type: i32,
}

/// (lane n12) `CZNetGame::m_cd` before the load writes it: neither the constructor nor Initialize (OVL1 0x2A76D0)
/// writes byte 0xcd (only CLoadState does), so it is whatever CMission::Init's `new CZNetGame` was handed. On the port
/// it is nonzero: gdb on the quiet pair's joiner (its binary socom-netjoin-4329005, replayed) has
/// RemoteGameCreationCallback call `func_002C2D50(0)` -- the `m_cd` arm, `m_11c` (the E3 round count) 0 -- and only
/// UISetMenuState's call write -1. So the joiner's persona carries 0 at 0x43 on every record until field 7957. A
/// console's heap may hold anything there: this is the port's.
pub const CD_HEAP: bool = true;

/// (lane n8) The net game (`CZNetGame`) as far as the menus read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetGame {
    /// `m_mp_major_game_state` (0 MP_MAJOR_UNKNOWN until the session's game object says).
    pub major_state: u8,
    /// `m_my_major_game_state`, `m_my_minor_game_state` (their valves beside them).
    pub my_major: u8,
    pub my_minor: u8,
    pub late_joiner: bool,
    /// `m_persona_created`.
    pub persona_created: bool,
    /// `m_ten_second_launch`.
    pub ten_second_launch: bool,
    /// `m_a8`.
    pub a8: bool,
    /// `m_chartype`: ChangeCharacterType's custom type (its number, from 1).
    pub chartype: i32,
    /// `m_c8`: AdvanceMPMission's end of the lobby's wait (net time, ms).
    pub c8: i32,
    /// `m_launch_time` (net time, ms).
    pub launch_time: i32,
    /// (lane n9) The clock: `m_clock_running` (Initialize's 1: `clock_stopped` false), `m_round_clock`
    /// (ms left), `m_max_game_time` (ms), its word `m_4` (func_002A6AC0's).
    pub clock_stopped: bool,
    pub round_clock: u32,
    pub max_game_time: u32,
    pub clock: i32,
    /// (lane n9) `m_net_start_flag`, `m_d4`, `m_game_type`, `m_e3_round_count`, `m_120`, `m_124`, `m_128`,
    /// `m_111`, `m_cd`, `m_respawn`.
    pub net_start_flag: u8,
    pub d4: u8,
    pub game_type: u8,
    pub e3_round_count: u8,
    pub m_120: u8,
    pub m_124: u8,
    pub m_128: u8,
    pub m_111: u8,
    pub cd: bool,
    pub respawn: bool,
}

/// `TEAM_SEALS`, `TEAM_TERRORISTS` (fts_net_persona.cpp), the spectators' bit.
pub const TEAM_SEALS: u32 = 0x8000_0100;
pub const TEAM_TERRORISTS: u32 = 0x4000_0001;
pub const TEAM_SPECTATORS: u32 = 0x10000;

/// (lane n8) A persona (`CZPersonaState::m_PersonaList`'s entry, `PersonaData`) as the menus read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Persona {
    /// `m_44`: the client.
    pub client: i32,
    pub name: Vec<u8>,
    pub team: u32,
    /// `m_3e`: the slot.
    pub slot: u8,
    /// `m_40`, `m_41`: the persona's major and minor states.
    pub major: u8,
    pub minor: u8,
    /// (lane n9) `m_2e` the clan tag, `m_42` the rank (`GetRankLevel(-1)`).
    pub clan: Vec<u8>,
    pub rank: u8,
}

/// (lane n8) The personas and the sides' counts (`data_00441448` terrorists, `..50` SEALs, `..58`
/// flagged, `..60` the rest), this client's team and slot (`data_00441470`, `data_00441468`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Personas {
    pub list: Vec<Persona>,
    pub sides: [u32; 4],
    pub team: u32,
    pub slot: u8,
    /// `zNetGetMyGameClientIndex()`.
    pub my_client: i32,
    /// (lane n9) `data_00441580`: each client's slot held ahead of its persona ([`session::pending_slot`]).
    pub pending: [u8; 24],
    /// (lane n11) Our persona's byte 0x43 (`func_002C2D50`: UISetMenuState's -1, RemoteGameCreationCallback's).
    pub m43: u8,
}

/// (lane n7) What the LAN front end hands the network.
#[derive(Clone, Debug, PartialEq)]
pub enum LanSend {
    /// RefreshGameList's `func_00621EF8(cbLANInfoRequest)`: DME's LAN refresh (`func_00616DA0`), the
    /// broadcast asking every host for its game.
    Refresh,
    /// (lane n8) UIHostLANGame's `DMEConnectToGameServer`: the hosting console made the DME world
    /// (`func_0030D1B0` -> NetHostPeerToPeer, port 10075, the password's CRC in the flags).
    Host,
    /// (lane n8) UIJoinGameServer's `DMEJoinGameServer` (zNetJoin), then ftsNetworkGameInit: the
    /// game's object (the session master's) and the persona's made.
    Join,
    /// (lane n8) UIConnectToGameServer's `func_002B85C0`: zNetConnect to the game's server (the
    /// connection info JoinMPGame set: the host's address and port).
    Connect,
    /// (lane n8) `func_0030CB20`'s answer: `CZLANLobby::GetGameInfo` over the hosted game, the request's
    /// two words.
    GameInfo(Box<net::app::LanGameInfo>),
    /// (lane n8) `CZGameState::UpdateLocalGame`: the session master's game object written again (the
    /// database, the clock, the flags, the mission sequence). (lane n9) The object as Rust builds it, the
    /// node count 0 (`zdb::NodeUniverse`'s: the world's, not the menus').
    LocalGame(Box<session::GameObject>),
    /// (lane n9) `SendGameSignalMessage`: the session master's Game Signal to a client.
    GameSignal { to: u8, packet: net::app::GameSignal },
    /// (lane n11) `CreateLocalPersona`'s two objects as the game has filled them when its call returns (DME sends
    /// them whole at its next update): the persona (`PersonaData`'s 68 registered bytes, [`Scene::persona_object`])
    /// and the blather (`func_002C2800`: MPLOCALSOP1-5 and MPTAUNTMSG1-5, 46 bytes each). The persona's `m_c` is the
    /// blather's DME index (`func_002C2800`'s return: DME's next free index), left 0 here: the network's to fill.
    Objects { persona: Vec<u8>, blather: Vec<u8> },
    /// (lane n11) Our persona's bytes as `UpdateLocalPersona` leaves them ([`Scene::persona_object`], `m_c` 0): DME's
    /// field pass reads them at its next update.
    Persona(Vec<u8>),
}

/// The room's game as the menus read it (zNetMediusRoom.cpp's RoomGame: the info heard).
pub mod net_game {
    /// (lane n8) `RoomGame` (zonline.h): the info heard (`m_info`) and what `UpdateInfo` reads out of its
    /// rules (`func_002F7D90`, the 'D' version's bytes as they are).
    #[derive(Clone, Debug, PartialEq, Default)]
    pub struct RoomGame {
        /// `m_info.m_name` (the info's 64 bytes at 0x4c, to the NUL).
        pub name: Vec<u8>,
        /// `m_info.m_players`, `m_maxPlayers`.
        pub players: i32,
        pub max_players: i32,
        /// `m_info`'s words at 0x28-0x44 (the mission, the type `m_30`, `m_38`, `m_3c`, the flags, the lock).
        pub m_28: [i32; 8],
        /// The rules (`m_19a`..: version, rounds, time, `m_spectators`, `m_maxSpectators`, the equipment
        /// limit, the sort, `m_types`, the mission sequence).
        pub rules: Vec<u8>,
    }

    impl RoomGame {
        pub fn from_info(i: &net::app::LanGameInfo) -> RoomGame {
            let d = &i.desc.0;
            let mut g = RoomGame {
                name: d[..d.iter().position(|&c| c == 0).unwrap_or(d.len())].to_vec(),
                players: i.m_20 as i32,
                max_players: i.m_24 as i32,
                m_28: i.m_28,
                rules: i.text.0[..40].to_vec(),
            };
            // UpdateInfo: no mission, the sequence's first
            if g.m_28[0] == 0 {
                g.m_28[0] = g.rules[8] as i32;
            }
            g
        }
        pub fn spectators(&self) -> i32 {
            self.rules[3] as i32
        }
        pub fn max_spectators(&self) -> i32 {
            self.rules[4] as i32
        }
        /// `AllowsType(type)`: `m_types`' bit, or any when it names none.
        pub fn allows_type(&self, t: u32) -> bool {
            self.rules[7] == 0 || self.rules[7] & (1 << (t - 1)) != 0
        }
        /// `GetMissionSequence()`.
        pub fn missions(&self) -> &[u8] {
            &self.rules[8..40]
        }
    }
}

/// (lane n7) An answer of the network side the front end's commands wait on, the caller's for the
/// frame (a live client: its network's state; the replay: the record's). Each is consumed by the
/// command it answers.
#[derive(Clone, Debug, PartialEq)]
pub enum NetAnswer {
    /// CSMInitNetwork::WaitForNetwork's `func_0030BF20()`: the interface up (the IOP's ezNetCtl
    /// state reaching 3 -- the port's stand-in timing, eznetctl's status polls).
    LinkUp(bool),
    /// (lane n8) DMEJoinGameServer's zNetJoin: whether this console came out the session master.
    Joined { master: bool },
    /// (lane n8) The frame's net time (DME's NetGetTime in the network's update, before the menus).
    Time(i32),
    /// (lane n8) A host's game info heard (`cbLANGameInfo`, DME's handler of app message 27).
    GameInfo(Box<net::app::LanGameInfo>),
    /// (lane n8) The session master's Game Signal handed to `GameSignalPacketHandler`.
    GameSignal(net::app::GameSignal),
    /// (lane n8) A console's info request (`cbLANInfoRequest`: the asker's address word, the value):
    /// the host answers with its game's info ([`LanSend::GameInfo`]). (lane n32) With the session's datagrams,
    /// DME's valid clients then (`zNetGetValidGameClientCount`, GetGameInfo's `m_players`).
    InfoRequest(i32, i32, Option<u32>),
    /// (lane n9) DME's connect callback (`zRemoteClientConnectsCallback`): the client and its word
    /// (`ClientConnectArgs::m_10`: a spectator's bit 0, a clan game's side bit 1, a LAN game's password hash).
    ClientConnects { client: u8, flags: i32 },
    /// (lane n9) DME's join callback (`zRemoteClientJoinsCallback`): the client and the session's valid
    /// clients then (`zNetGetValidGameClientCount`).
    ClientJoins { client: u8, valid: u32 },
    /// (lane n9) A remote object made (`field` None: the class's creation callback) or updated (`field` -1
    /// every field, else that field's id: the update callback): its class, owner, index and data as DME holds it.
    Object { class: u8, client: i32, index: u16, field: Option<i32>, data: Vec<u8> },
    /// (lane n9) A remote object freed.
    Free { index: u16 },
    /// (lane n9) `zNetGetMyGameClientIndex()`: this console's DME client index (the host's 0, a joiner's the
    /// index the host's rt_p2p Info gave it).
    MyClient(u8),
}

/// (lane n7) What the software keyboard (`zui/zui_skb*.cpp`) hands the menu. Its keys, cursor, scaling
/// and drawing are not modelled: the typing is the player's -- a client's own text entry -- so the
/// outcome is the caller's (the replay: taken from the record's UI variables and `skb_done`).
#[derive(Clone, Debug, PartialEq)]
pub enum SkbEvent {
    /// `SkbTakeText` + `ShutdownBegin` (the enter key): the typed text, the shown text, whether
    /// ON_SKB_APPLY2 (func_00396EF0) rather than ON_SKB_APPLY.
    Apply { text: Vec<u8>, shown: Vec<u8>, second: bool },
    /// The shrink ended (`SkbScale`'s 2): `skb_done` set, the keyboard gone.
    Done,
}

impl UiVars {
    /// `CUIVarManager::Find(name)`: any case.
    pub fn find_ci(&self, name: &[u8]) -> Option<usize> {
        self.vars.iter().position(|v| v.0.eq_ignore_ascii_case(name))
    }
    /// `Add(name, value, longevity)` by any case (the game's Find): the variable's index.
    pub fn add_ci(&mut self, name: &[u8], value: Option<UiValue>, longevity: u8) -> usize {
        match self.find_ci(name) {
            Some(i) => {
                let v = &mut self.vars[i];
                if let Some(x) = value
                    && v.2 != crate::equip::UIVL_PERSISTENT
                    && v.2 != UIVL_PERMANENT
                {
                    v.1 = x;
                }
                v.2 = v.2.max(longevity);
                i
            }
            None => {
                self.vars.push((name.to_vec(), value.unwrap_or(UiValue::None), longevity));
                self.vars.len() - 1
            }
        }
    }
}

/// `UITestUIVar`'s truth of a value.
fn truth(v: &UiValue) -> bool {
    match v {
        UiValue::None => false,
        UiValue::Int(i) => *i != 0,
        UiValue::Real(r) => *r != 0.0,
        UiValue::Str(s) => !s.is_empty(),
        UiValue::List(l) => !l.is_empty(),
        UiValue::Rdr(r) => r.count() != 0,
    }
}

impl crate::fe::Scene {
    /// `CZLANLobby::IsActive`: the ComeFromLan valve on.
    pub(crate) fn lan_active(&self, z: &Zanim) -> bool {
        z.valve_by_name(b"ComeFromLan").is_some_and(|v| z.valves[v].value != 0)
    }

    /// The LAN path's UI commands (`v` the verb upper-cased, `arg` ArgName, `t` ArgText): `None` for a
    /// verb this module does not model.
    pub(crate) fn lan_command(&mut self, z: &mut Zanim, v: &[u8], arg: Option<&[u8]>, t: &[u8]) -> Option<bool> {
        let name = arg.unwrap_or_default();
        Some(match v {
            b"CLEARUIVAR" => {
                if let Some(i) = self.uivars.find_ci(name) {
                    let x = &mut self.uivars.vars[i].1;
                    *x = match x {
                        UiValue::Int(_) => UiValue::Int(0),
                        UiValue::Real(_) => UiValue::Real(0.0),
                        UiValue::Str(_) => UiValue::Str(vec![]),
                        UiValue::List(_) | UiValue::Rdr(_) => UiValue::Rdr(array(vec![])),
                        UiValue::None => UiValue::None,
                    };
                    let n = self.uivars.vars[i].0.clone();
                    self.var_changed(z, &n);
                }
                true
            }
            b"TESTUIVAR" => self.uivars.find_ci(name).is_some_and(|i| truth(&self.uivars.vars[i].1)),
            b"PRUNEUIVARSPACES" => {
                if let Some(i) = self.uivars.find_ci(t)
                    && let UiValue::Str(s) = &mut self.uivars.vars[i].1
                {
                    // sprintf into 800 bytes; trailing spaces cut, then leading ones
                    let mut x: &[u8] = s;
                    while x.last() == Some(&b' ') {
                        x = &x[..x.len() - 1];
                    }
                    while x.first() == Some(&b' ') {
                        x = &x[1..];
                    }
                    *s = x.to_vec();
                }
                true
            }
            // the IOP's network configuration (eznetcnf.irx's stand-in)
            b"NETCNFINIT" | b"NETCNFUNINIT" | b"REBOOTIOP" => true,
            b"NETGETINTERFACELIST" => {
                let mut s = INTERFACE.0.to_vec();
                s.push(b'/');
                s.extend_from_slice(INTERFACE.1);
                self.set_list(z, t, array(vec![string(&s)]), UIVAR_SESSION);
                true
            }
            b"NETCNFOPEN" => {
                self.lan.netcnf_file = t.iter().take(255).copied().collect();
                let n = usize::from(self.lan.netcnf_file.starts_with(b"mc0:"));
                self.lan.combos = n;
                let rows = (0..n)
                    .map(|i| array(vec![int(i as i32 + 1), string(COMBINATION.1), string(COMBINATION.2)]))
                    .collect();
                self.set_list(z, b"NETCNF_DB", array(rows), UIVAR_SESSION);
                true
            }
            b"NETCNFCLOSE" => {
                self.set_list(z, b"NETCNF_DB", array(vec![]), UIVAR_SESSION);
                self.lan.netcnf_file.clear();
                true
            }
            b"NETCNFCURRCOMBO" => {
                // the default's place among the valid entries: the stand-in's one, the default
                let x = z.valve_create(t, 2);
                if self.lan.combos > 0 {
                    z.set_valve(x, 0);
                }
                true
            }
            b"NETCNFSELECTCOMBO" => {
                // !HasChanged(0, 0): an unchanged card; the valve's entry read (the stand-in's one)
                let x = z.valve_create(t, 2);
                z.valves[x].value == 0 && self.lan.combos > 0 && self.lan.netcnf_file.starts_with(b"mc0:")
            }
            b"GETTEXTINPUT" => {
                // SkbOpen: SkbSetPurpose's names ("$1" the anim's first argument), the keyboard
                // shown, skb_done cleared (a keyboard found: the disc's KEYBOARD)
                let a = z.cur_anim?;
                let mut var = name.to_vec();
                if var.eq_ignore_ascii_case(b"$1") {
                    var = z.arg_str(a).unwrap_or_default().to_vec();
                }
                let rec = &z.ui_rec;
                let edit: Vec<u8> = rec.get(0x78..0x98).map(|b| b.iter().take_while(|&&c| c != 0).copied().collect()).unwrap_or_default();
                self.lan.skb = Some((var, edit));
                let x = z.valve_create(b"skb_done", 1);
                z.set_valve(x, 0);
                true
            }
            b"INITNETWORK" => {
                if !self.lan.init_network {
                    // new CSMInitNetwork(valve); Start: zNetInit, then WaitForNetwork's entry (zNetLoadIRX:
                    // the port's modules load)
                    z.valve_create(name, 2);
                    self.lan.init_network = true;
                    self.lan.network = true;
                    false
                } else if self.lan.init_finish {
                    // the machine finished last tick (CSimpleStateMachine::Finish): IsDone, deleted
                    self.lan.init_network = false;
                    self.lan.init_finish = false;
                    true
                } else {
                    let up = match self.lan.answers.iter().position(|a| matches!(a, NetAnswer::LinkUp(_))) {
                        Some(i) => matches!(self.lan.answers.remove(i), NetAnswer::LinkUp(true)),
                        None => {
                            z.refused.get_or_insert("InitNetwork: the link's state (no answer given)".into());
                            return Some(false);
                        }
                    };
                    if up {
                        // the valve 1, the state Finish: done at the next call
                        let x = z.valve_create(name, 2);
                        z.set_valve(x, 1);
                        self.lan.init_finish = true;
                    }
                    false
                }
            }
            b"DMEINIT" => {
                // theLobby.DMEInit (the RSA pair: the network's), zNetInitialize succeeding: the valve 1
                let x = z.valve_create(name, 2);
                z.set_valve(x, 1);
                true
            }
            b"LOBBYCONNECT" if self.lan_active(z) => {
                // PLAYERNAMEVAR (session) set from LANPLAYERNAMEVAR (persistent); CZLANLobby::Connect:
                // CreateUIResources, the game info's callback, the room
                let i = self.uivars.add_ci(b"LANPLAYERNAMEVAR", None, crate::equip::UIVL_PERSISTENT);
                let v = self.uivars.vars[i].1.clone();
                let j = self.uivars.add_ci(b"PLAYERNAMEVAR", None, UIVAR_SESSION);
                self.uivars.vars[j].1 = v;
                for n in [&b"GAMELISTVAR"[..], b"ROOMLISTVAR", b"ROOMPLAYERLISTVAR"] {
                    self.uivars.add_ci(n, None, UIVL_TEMPORARY);
                }
                self.uivars.add_ci(b"MEDIUS_CHAT_RECV_VAR", Some(UiValue::Rdr(array(vec![]))), UIVL_TEMPORARY);
                self.uivars.set_str_ci(b"MEDIUS_MOTD", b"", UIVL_TEMPORARY);
                self.uivars.set_str_ci(b"MEDIUS_CLAN_MESSAGES", b"", UIVL_TEMPORARY);
                for n in [&b"INVITED_PLAYERS"[..], b"CLAN_ROSTER", b"MY_CLAN_INVITES", b"LADDER_LEADERS", b"LADDER_RANKING", b"CLAN_LADDER_LEADERS", b"CLAN_LADDER_RANKING"] {
                    self.uivars.add_ci(n, None, UIVL_TEMPORARY);
                }
                self.lan.lobby = true;
                true
            }
            b"REFRESHGAMELIST" if self.lan_active(z) => {
                // CZLANLobby::RefreshGameList: the empty and unchecked games dropped, the list shown,
                // every game marked unchecked, the LAN asked
                self.lan.games.retain(|g| g.0.players != 0);
                self.lan.games.retain(|g| !g.1);
                self.update_game_list(z);
                for g in &mut self.lan.games {
                    g.1 = true;
                }
                self.lan.filters = [0, 0, 65000, 2, 2, 2];
                self.lan.sent.push(LanSend::Refresh);
                true
            }
            // (lane n8) UINetCensorText: Medius' censor, only off the LAN
            b"NETCENSORTEXT" if self.lan_active(z) => true,
            b"GETAVAILABLEMPMISSIONS" => {
                let x = z.valve_create(b"mp_allow_respawn", 1);
                let rows = self.lan.missions.available(z.valves[x].value == 1);
                self.set_list(z, t, array(rows), UIVAR_SESSION);
                true
            }
            // (lane n8) theNetwork.m_bNetwork (InitNetwork's) and m_bSessionMaster
            b"ISSESSIONMASTER" => self.lan.joined && self.lan.session_master,
            // (lane n8) dlgGameLobby
            b"SETMENUSTATE" => {
                // the voice chat's mode and channel (not modelled), our states MENUS and NOTREADY; the
                // master's game in the menus, its object written (no slot held: no Game Signal)
                // (lane n11) func_002C2D50(-1): the local persona's byte 0x43
                self.lan.personas.m43 = 0xff;
                self.my_major_state(z, 1);
                self.my_minor_state(z, 1);
                if self.lan.session_master {
                    self.lan.net_game.major_state = 1;
                    self.update_local_game(z);
                }
                self.update_local_persona(z);
                true
            }
            // (lane n9) UICheckTeamStatus: the net game there and, off the session master, a team given
            b"CHECKTEAMSTATUS" => self.lan.session_master || self.lan.personas.team != 0,
            // (lane n9) UIReadyToLoad: past g_can_use_ready (zNetGetLocalTime + 5 s after each press) a late
            // joiner loads, anyone else toggles ready (ToggleReady -> UpdateLocalPersona)
            b"READYTOLOAD" => {
                if self.lan.ready_pressed {
                    z.refused.get_or_insert("ReadyToLoad a second time (g_can_use_ready: zNetGetLocalTime, not modelled)".into());
                    return Some(true);
                }
                self.lan.ready_pressed = true;
                if self.lan.net_game.late_joiner {
                    self.my_major_state(z, 2);
                    self.my_minor_state(z, 1);
                } else {
                    let m = if self.lan.net_game.my_minor == 2 { 1 } else { 2 };
                    self.my_minor_state(z, m);
                    self.update_local_persona(z);
                }
                true
            }
            b"CHECKFORCEDLAUNCH" => {
                if self.lan.net_game.late_joiner {
                    return Some(true);
                }
                // the voice: nobody talking (not modelled: a receiving voice names its talker)
                self.uivars.set_str_ci(b"PLAYERTACOVAR", b" ", UIVAR_SESSION);
                let secs = |left: i32| if left > 0 { (0.001f32 * left as f32) as u32 as i32 } else { 0 };
                let v = z.valve_create(b"mp_45_sec_clock", 1);
                z.set_valve(v, secs(self.lan.net_game.c8.wrapping_sub(self.lan.net_time)));
                if self.lan.net_game.ten_second_launch {
                    let left = self.lan.net_game.launch_time.wrapping_sub(self.lan.net_time);
                    let v = z.valve_create(b"mp_x_sec_clock", 1);
                    z.set_valve(v, secs(left));
                    if self.lan.session_master && left <= 0 {
                        self.update_local_persona(z);
                    }
                }
                true
            }
            b"GETGAMEINFO" => {
                if t.eq_ignore_ascii_case(b"CurrentGame") {
                    z.refused.get_or_insert("GetGameInfo(CurrentGame)".into());
                } else {
                    self.room_game_info(z, t);
                }
                true
            }
            b"GAMEHASPASSWORD" if self.lan_active(z) => self.lan.games.iter().any(|g| g.0.name == t && g.0.m_28[6] & 1 != 0),
            b"JOINMPGAME" if self.lan_active(z) => self.lan_join_game(z, t),
            b"CONNECTTOGAMESERVER" => {
                self.net_game_initialize(z);
                // func_002B85C0: no session master yet, zNetConnect (the network's: no failure modelled)
                self.lan.session_master = false;
                self.lan.sent.push(LanSend::Connect);
                true
            }
            b"ISSWITCHTEAMSOK" => true, // no clan game: GetClanTeamSide 0
            b"FORCEMEDIUSSTATUSREPORT" => {
                // data_0066A5F8 = 1 (Medius' status report, not on the LAN); the master's game object
                if self.lan.network && self.lan.session_master {
                    self.update_local_game(z);
                }
                true
            }
            b"CHARACTERPROFILE" => {
                for n in [&b"primsel"[..], b"secsel", b"equip1sel", b"equip2sel", b"equip3sel", b"MpCharSet"] {
                    z.valve_create(n, 2);
                }
                self.uivars.add_ci(b"LOBBY_HOST", None, UIVL_PERMANENT);
                self.uivars.add_ci(b"LOBBY_PORT", None, UIVL_PERMANENT);
                self.uivars.add_ci(b"PLAYERNAMEVAR", None, UIVAR_SESSION);
                let op = z.ui_rec.get(0x10..0x14).map_or(0xFFFFFF, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
                match op {
                    // LOAD, SAVE, DELETE: the online lobby's only; EXISTS: false on the LAN
                    0 | 1 | 7 | 0xFFFFFF if self.lan_active(z) => true,
                    2 if self.lan_active(z) => false,
                    _ => {
                        z.refused.get_or_insert(format!("CharacterProfile op {op} (the online lobby's)"));
                        true
                    }
                }
            }
            b"CHANGECHARACTERTYPE" => {
                // the net game's m_chartype (the custom type's name) and the voice's figures: not read
                // by the menus
                self.lan.net_game.chartype = atoi(t);
                true
            }
            b"ADVANCEMPMISSION" => {
                if !self.lan.network {
                    return Some(true);
                }
                let over = z.valve_create(b"mp_game_over", 1);
                let wait = if z.valves[over].value != 0 { 45000 } else { 30000 };
                self.lan.net_game.c8 = wait + self.lan.net_time;
                if self.lan.session_master {
                    let Some((seq, idx)) = self.lan.mission_seq.as_mut() else {
                        z.refused.get_or_insert("AdvanceMPMission with no mission sequence".into());
                        return Some(true);
                    };
                    // AdvanceMissionSequence
                    let mut i = *idx as usize + 1;
                    if i >= 32 || seq[i] == 0 {
                        i = 0;
                    }
                    let mut index = seq[i] as i32;
                    if index > 0 {
                        *idx = i as u8;
                    }
                    let db = self.mission.clone().unwrap_or_default();
                    if index == 254 {
                        let cur = if db.len() > 2 { atoi(&db[2..]) } else { 0 };
                        index = self.lan.missions.get_next(cur, true).unwrap_or(0);
                    }
                    if index == 255 {
                        z.refused.get_or_insert("AdvanceMPMission: Random (GetRandom's draw)".into());
                        return Some(true);
                    }
                    if index > 0 {
                        self.mission = Some(format!("mp{index}").into_bytes());
                    }
                    self.update_local_game(z);
                }
                let db = self.mission.clone().unwrap_or_default();
                self.pre_open(z, &db);
                true
            }
            // (lane n8) dlgCreateGame
            b"CREATEMPGAME" if self.lan_active(z) => {
                self.lan_create_game(z);
                true
            }
            b"HOSTLANGAME" => {
                self.net_game_initialize(z);
                if self.lan_active(z) {
                    // DMEConnectToGameServer: the DME world ours (the network's: no failure modelled)
                    self.lan.sent.push(LanSend::Host);
                    true
                } else {
                    false
                }
            }
            b"SETMPMISSIONSEQ" => {
                let i = self.uivars.add_ci(t, None, UIVAR_SESSION);
                let twice = {
                    let c = z.valve_create(b"CreateClanAffiliation", 1);
                    z.valves[c].value == 4
                };
                let ids: Option<Vec<i32>> = match &self.uivars.vars[i].1 {
                    UiValue::Rdr(r) if r.is_array() => Some(
                        r.items()
                            .iter()
                            .map(|e| match &e.data {
                                Data::Array(a) => a.first().map_or(0, |x| x.int()),
                                _ => e.int(),
                            })
                            .collect(),
                    ),
                    _ => None,
                };
                let Some(ids) = ids else {
                    z.refused.get_or_insert("SetMPMissionSeq over a variable not an array (the stack's sequence)".into());
                    return Some(true);
                };
                let Some(seq) = self.lan.missions.sequence(&ids, twice) else {
                    z.refused.get_or_insert("SetMPMissionSeq: Random (GetRandom's draw)".into());
                    return Some(true);
                };
                // SetMissionSequence(0, seq), ResetMissionSequence: the index the last mission's
                let idx = (0..31).find(|&k| seq[k + 1] == 0).unwrap_or(0) as u8;
                self.lan.mission_seq = Some((seq, idx));
                true
            }
            b"JOINGAMESERVER" => {
                if !self.lan.net_game.late_joiner {
                    if !self.lan.joined {
                        // DMEJoinGameServer: zNetJoin, the session master decided -- the hosting
                        // console's DME world makes it the master (the joiner's: the network's)
                        // the session master: the DME world's (the hosting console's) own client
                        let master = match self.lan.answers.iter().position(|a| matches!(a, NetAnswer::Joined { .. })) {
                            Some(k) => match self.lan.answers.remove(k) {
                                NetAnswer::Joined { master } => master,
                                _ => unreachable!(),
                            },
                            None => self.lan.host.is_some(),
                        };
                        self.lan.joined = true;
                        self.lan.session_master = master;
                        self.lan.sent.push(LanSend::Join);
                    }
                    if !self.lan.session_master && self.lan.personas.team == 0 {
                        // no team yet: the master's Game Signal gives it
                        return Some(false);
                    }
                    self.network_game_init(z);
                }
                if self.lan.session_master {
                    self.update_local_game(z);
                }
                true
            }
            b"PASSWORDSECURITY" => {
                let x = z.valve_create(b"SecurePassword", 1);
                if z.valves[x].value == 0 {
                    let i = self.uivars.add_ci(b"PLAYERPASSWORD", None, UIVL_TEMPORARY);
                    self.uivars.vars[i].1 = UiValue::Str(vec![]);
                }
                true
            }
            _ => return None,
        })
    }
}

impl crate::fe::Scene {
    /// (lane n8) `CZLANLobby::CreateGame`: the hosted game's info from the menus (the connection info --
    /// our address, port 10075 -- is the network's).
    fn lan_create_game(&mut self, z: &mut Zanim) {
        let v = |z: &Zanim, n: &[u8]| z.valve_by_name(n).map(|i| z.valves[i].value as i32);
        let name = match self.uivars.find_ci(b"GAMENAMEVAR").map(|i| &self.uivars.vars[i].1) {
            Some(UiValue::Str(s)) => s.clone(),
            _ => b"testgame".to_vec(),
        };
        let password = if v(z, b"PasswordValve").unwrap_or(0) != 0 {
            self.uivars.string(b"PlayerGamePassword").map(<[u8]>::to_vec).unwrap_or_default()
        } else {
            self.uivars.set_str_ci(b"PlayerGamePassword", b"", UIVL_PERMANENT);
            vec![]
        };
        let mut max = v(z, b"MaxPlayersValve").unwrap_or(8);
        let spec = v(z, b"MaxSpectatorsValve").unwrap_or(0);
        let spec_password = if spec != 0 {
            max += spec;
            self.uivars.string(b"SpectatorGamePassword").map(<[u8]>::to_vec).unwrap_or_default()
        } else {
            self.uivars.set_str_ci(b"SpectatorGamePassword", b"", UIVL_PERMANENT);
            vec![]
        };
        let game_type = (if v(z, b"mp_allow_respawn").unwrap_or(0) != 0 { 2 } else { 0 }) | (if v(z, b"mp_friendly_fire").unwrap_or(0) != 0 { 1 } else { 0 });
        let flags = (if password.is_empty() { 0 } else { 1 }) | (if spec_password.is_empty() { 0 } else { 4 });
        z.valve_create(b"mp_locked_game", 1);
        self.lan.host = Some(HostGame { name, max_players: max, flags, game_type });
    }

    /// (lane n8) `CZNetGame::Initialize` (CMission::Init's `new CZNetGame`, before global_valves.rdr;
    /// CMission::CreateNetGame): its lists' UI variables (the chat's emptied) and its valves, made and
    /// the most cleared.
    pub fn net_game_initialize(&mut self, z: &mut Zanim) {
        for n in [&b"BSEALLISTVAR"[..], b"BTERRLISTVAR", b"BSPECLISTVAR", b"BNONELISTVAR", b"BCHATLISTVAR"] {
            self.uivars.add_ci(n, None, UIVL_PERMANENT);
        }
        self.set_list(z, b"BCHATLISTVAR", array(vec![]), UIVL_PERMANENT);
        // (name, Create's value: None for Create(name, type), SetValveValue's after)
        let valves: [(&[u8], Option<i32>, Option<i32>); 24] = [
            (b"mp_major_game_state", Some(0), Some(0)),
            (b"mp_minor_game_state", Some(0), Some(0)),
            (b"mp_join_game", None, None),
            (b"player_team", None, Some(0)),
            (b"late_joiner", None, Some(0)),
            (b"mp_45_sec_clock", None, Some(0)),
            (b"mp_x_sec_clock", None, None),
            (b"mp_prog_timer1", Some(30), None),
            (b"mp_penalty", None, Some(0)),
            (b"player_join_count", None, Some(0)),
            (b"player_ready_count", None, Some(0)),
            (b"mp_persistent", None, None),
            (b"mp_bomb", None, Some(1)),
            (b"mp_game_over", Some(0), Some(0)),
            (b"bomb_owner", None, Some(0)),
            (b"mp_round_count", Some(0), Some(0)),
            (b"mp_team_unbalance", Some(0), None),
            (b"aiteam_00", Some(0), None),
            (b"aiteam_08", Some(0), None),
            (b"mp_teams_too_big", Some(0), None),
            (b"mp_spectator", Some(0), None),
            (b"skip_effects", Some(0), None),
            (b"mp_half_rounds", Some(0), None),
            (b"total_mp_kills", Some(0), None),
        ];
        for (n, create, set) in valves {
            let i = z.valve_create(n, 1);
            if let Some(x) = create {
                z.set_valve(i, x);
            }
            if let Some(x) = set {
                z.set_valve(i, x);
            }
        }
        // (lane n9) m_112, the start flag: Initialize's 1. (lane n12) m_cd is not Initialize's: the allocation's
        // byte ([`CD_HEAP`]) until CLoadState writes it
        let cd = if self.lan.net_game_made { self.lan.net_game.cd } else { CD_HEAP };
        self.lan.net_game_made = true;
        self.lan.net_game = NetGame { net_start_flag: 1, cd, ..NetGame::default() };
    }
}

impl crate::fe::Scene {
    /// (lane n8) `ftsNetworkGameInit`: the session master's game object (the network's), this client's
    /// persona made once (`CreateLocalPersona`) and brought up to date (`UpdateLocalPersona`).
    fn network_game_init(&mut self, z: &mut Zanim) {
        if self.lan.net_game.persona_created {
            return;
        }
        // CreateLocalPersona: the session master starts on the terrorists' side (no spectator's
        // flag, no clan game), its count one, its slot 0
        let p = &mut self.lan.personas;
        if self.lan.session_master {
            p.sides[0] = 1;
            p.slot = 0;
            self.set_team(z, TEAM_TERRORISTS);
        }
        let p = &mut self.lan.personas;
        let name = self.uivars.string(b"PLAYERNAMEVAR").map(<[u8]>::to_vec).unwrap_or_else(|| format!("Player{}", p.my_client).into_bytes());
        let name = name[..name.len().min(30)].to_vec();
        p.list.retain(|x| x.client != p.my_client);
        p.list.push(Persona { client: p.my_client, name, team: p.team, slot: p.slot, ..Default::default() });
        if p.team == 0 {
            z.refused.get_or_insert("CreateLocalPersona with no team (dlgNetError)".into());
        }
        self.lan.net_game.persona_created = true;
        self.update_local_persona(z);
        let (persona, blather) = (self.persona_object(), self.blather_object());
        self.lan.sent.push(LanSend::Objects { persona, blather });
    }

    /// (lane n11) This client's `PersonaData` as CreateLocalPersona and UpdateLocalPersona leave it (fts_net_persona.cpp
    /// :529-617): the team, `m_4` = `GetAccountID()` (`AccountInfo.AccountID`: the Medius login's, never made on a
    /// LAN: 0), `m_8` = the career stats' word (`func_002F98F0`, `data_0066A750`: 0 here -- no stats are modelled), `m_c`
    /// the blather's index (0: [`LanSend::Objects`]), the name (`sprintf "%s"`, byte 30 cleared), the clan
    /// (`Clan_Description`, 16 bytes, byte 15 cleared), the slot, 0, the game's major and minor states, the rank
    /// (`GetRankLevel(-1)`; 4 for the name "oop9"), 0.
    pub fn persona_object(&self) -> Vec<u8> {
        let p = &self.lan.personas;
        let me = p.list.iter().find(|x| x.client == p.my_client).cloned().unwrap_or_default();
        let mut d = vec![0u8; 0x44];
        d[0..4].copy_from_slice(&p.team.to_le_bytes());
        let n = me.name.len().min(30);
        d[0xe..0xe + n].copy_from_slice(&me.name[..n]);
        let clan = self.uivars.string(b"Clan_Description").unwrap_or(b"");
        let c = clan.iter().position(|&b| b == 0).unwrap_or(clan.len()).min(15);
        d[0x2e..0x2e + c].copy_from_slice(&clan[..c]);
        d[0x3e] = p.slot;
        d[0x40] = self.lan.net_game.my_major;
        d[0x41] = self.lan.net_game.my_minor;
        d[0x42] = if me.name == b"oop9" { 4 } else { me.rank };
        d[0x43] = p.m43;
        d
    }

    /// (lane n11) The blather object (`func_002C2800`): each of MPLOCALSOP1-5, then MPTAUNTMSG1-5 that is a string,
    /// `strncpy`'d into 46 bytes.
    pub fn blather_object(&self) -> Vec<u8> {
        let mut d = vec![0u8; 460];
        for (i, k) in ["MPLOCALSOP", "MPTAUNTMSG"].iter().flat_map(|k| (1..=5).map(move |n| format!("{k}{n}"))).enumerate() {
            if let Some(v) = self.uivars.string(k.as_bytes()) {
                let n = v.iter().position(|&b| b == 0).unwrap_or(v.len()).min(46);
                d[i * 46..i * 46 + n].copy_from_slice(&v[..n]);
            }
        }
        d
    }

    /// (lane n8) `func_002C3330(team)`: this client's team and the player_team valve.
    fn set_team(&mut self, z: &mut Zanim, team: u32) {
        self.lan.personas.team = team;
        let v = z.valve_create(b"player_team", 1);
        z.set_valve(v, match team {
            TEAM_TERRORISTS => 0,
            TEAM_SEALS => 8,
            t if t & TEAM_SPECTATORS != 0 => 16,
            _ => 0,
        });
    }

    /// (lane n8) `CZPersonaState::UpdateLocalPersona`: the state switch checked, our persona's states,
    /// team and slot.
    pub(crate) fn update_local_persona(&mut self, z: &mut Zanim) {
        self.check_state_switch(z);
        let g = self.lan.net_game.clone();
        let p = &mut self.lan.personas;
        let (team, slot, me) = (p.team, p.slot, p.my_client);
        if let Some(x) = p.list.iter_mut().find(|x| x.client == me) {
            x.major = g.my_major;
            x.minor = g.my_minor;
            x.team = team;
            x.slot = slot;
            // (lane n9) the lists rebuilt
            self.update_persona_lists(z);
            if self.lan.net_game.persona_created {
                let b = self.persona_object();
                self.lan.sent.push(LanSend::Persona(b));
            }
        }
    }

    /// `CZPersonaState::CheckStateSwitch` (OVL1 0x2C3CF0; lanes n8, n9): the sides counted (func_002C4500: the
    /// team-full valve), the empty-side valve (mp_team_unbalance), then the session's major state's moves -- in
    /// the menus the master copies its states into its persona and starts the loading when everyone is ready
    /// (AllReadyToLoad) and no side is empty; loading, this client follows once ready (or the ten-second
    /// launch); in play a ready client from the menus loads; at the game's end a client not in the menus ends.
    fn check_state_switch(&mut self, z: &mut Zanim) {
        self.count_sides(z, false);
        let p = &self.lan.personas;
        let full = z.valve_create(b"mp_teams_too_big", 1);
        let manned = p.sides[0] != 0 && p.sides[1] != 0 || self.lan.net_game.a8 || z.valves[full].value != 0;
        let u = z.valve_create(b"mp_team_unbalance", 1);
        z.set_valve(u, i32::from(!manned && !self.lan.net_game.ten_second_launch));
        let g = self.lan.net_game.clone();
        match g.major_state {
            0 => {}
            1 => {
                if self.lan.session_master {
                    let me = self.lan.personas.my_client;
                    if let Some(x) = self.lan.personas.list.iter_mut().find(|x| x.client == me) {
                        x.major = g.my_major;
                        x.minor = g.my_minor;
                        if self.all_ready_to_load(z) && z.valves[u].value == 0 {
                            self.lan.net_game.major_state = 2;
                            self.my_major_state(z, 2);
                            self.update_local_game(z);
                        }
                    }
                }
            }
            // (JoinAsSpectator: no spectators on these records' path)
            2 => {
                if g.my_major == 1 && (g.my_minor == 2 || g.ten_second_launch) {
                    self.my_major_state(z, 2);
                }
            }
            3 => {
                if g.my_major == 1 && g.my_minor == 2 {
                    self.my_major_state(z, 2);
                    self.my_minor_state(z, 1);
                }
            }
            6 => {
                if g.my_major != 1 {
                    self.my_major_state(z, 6);
                }
            }
            m => {
                self.my_major_state(z, m);
                self.my_minor_state(z, 1);
            }
        }
    }

    /// (lane n8) `CZNetGame::MyMajorGameState`, `MyMinorGameState`: the state and its valve.
    pub(crate) fn my_major_state(&mut self, z: &mut Zanim, s: u8) {
        self.lan.net_game.my_major = s;
        let v = z.valve_create(b"mp_major_game_state", 1);
        z.set_valve(v, s as i32);
    }
    pub(crate) fn my_minor_state(&mut self, z: &mut Zanim, s: u8) {
        self.lan.net_game.my_minor = s;
        let v = z.valve_create(b"mp_minor_game_state", 1);
        z.set_valve(v, s as i32);
    }
}

impl crate::fe::Scene {
    /// (lane n8) `cbLANInfoRequest` on the hosting console: `CZLANLobby::GetGameInfo` (the players, the
    /// mission, the lock and the rules brought up to date over what CreateGame kept) sent back. The players are
    /// DME's valid clients (`zNetGetValidGameClientCount`: a joiner connected counts before its persona exists --
    /// lane n32, ctc4's 9242); without the session's datagrams, the personas.
    pub(crate) fn lan_info_request(&mut self, z: &Zanim, request: (i32, i32), valid: Option<u32>) {
        let Some(h) = self.lan.host.clone() else { return };
        let valve = |n: &[u8]| z.valve_by_name(n).map(|i| z.valves[i].value as i32);
        let var = |n: &[u8]| self.uivars.string(n).map(<[u8]>::to_vec);
        let x = InfoIn {
            players: valid.map_or(self.lan.personas.list.len().max(1) as u16, |v| v as u16),
            major_state: self.lan.net_game.major_state,
            side: self.lan.personas.sides[2] as u8,
            missions: self.lan.mission_seq.map(|m| m.0).unwrap_or([0; 32]),
            request,
        };
        let db = self.mission.clone().unwrap_or_default();
        let mut info = game_info(&valve, &var, &db, &x);
        // what CreateGame kept: the name, the most players, the password flags, the type
        let mut desc = [0u8; 64];
        for (d, s) in desc.iter_mut().zip(h.name.iter().take(63)) {
            *d = *s;
        }
        info.desc = net::wire::Str(desc);
        info.m_24 = (h.max_players & 0xFFFF) as i16;
        info.m_28[6] = h.flags;
        info.m_28[2] = h.game_type;
        self.lan.sent.push(LanSend::GameInfo(Box::new(info)));
    }

    /// (lane n8) `CZLANLobby::JoinGame(name)`: refused without every mission of its sequence; the menus'
    /// valves from its rules, the connection info its address (the network's), its info ours, the
    /// passwords it does not ask for emptied, its mission sequence ours and the database its current
    /// mission's; GAMENAMEVAR the name.
    fn lan_join_game(&mut self, z: &mut Zanim, name: &[u8]) -> bool {
        let Some((g, _)) = self.lan.games.iter().find(|g| g.0.name == name).cloned() else { return true };
        let seq: Vec<u8> = g.missions().iter().take_while(|&&m| m != 0).copied().collect();
        if !seq.iter().all(|&m| self.lan.missions.0.iter().any(|x| x.1 == m as i32 && x.3)) {
            return false;
        }
        for (n, v) in [
            (&b"MaxPlayersValve"[..], g.max_players),
            (b"MaxSpectatorsValve", g.max_spectators()),
            (b"mp_friendly_fire", g.m_28[2] & 1),
            (b"mp_allow_respawn", (g.m_28[2] >> 1) & 1),
            (b"EQlimit", g.rules[5] as i32),
            (b"mp_max_rounds", g.rules[1] as i32),
            (b"mp_max_round_time", g.rules[2] as i32),
        ] {
            let x = z.valve_create(n, 1);
            z.set_valve(x, v);
        }
        // JoinAsSpectator: the lobby's flag (not set on this path)
        if g.m_28[6] & 1 == 0 {
            self.uivars.set_str_ci(b"PlayerGamePassword", b"", UIVL_PERMANENT);
        }
        if g.m_28[6] & 4 == 0 {
            self.uivars.set_str_ci(b"SpectatorGamePassword", b"", UIVL_PERMANENT);
        }
        let mut s32 = [0u8; 32];
        s32.copy_from_slice(g.missions());
        let idx = (0..31).find(|&k| s32[k + 1] == 0).unwrap_or(0) as u8;
        self.lan.mission_seq = Some((s32, idx));
        if s32[idx as usize] == 0 {
            return false;
        }
        // SetDatabase("mpN"): the database's name (no PreOpen)
        self.mission = Some(format!("mp{}", s32[idx as usize]).into_bytes());
        self.uivars.set_str_ci(b"GAMENAMEVAR", name, UIVL_TEMPORARY);
        self.lan.joined_game = Some(g);
        true
    }

    /// (lane n8) `GameSignalPacketHandler` for a signal in the menus (a 0 or 1): not a late joiner, the
    /// database, the side's team and the slot, mp_join_game 10.
    pub(crate) fn lan_game_signal(&mut self, z: &mut Zanim, p: &net::app::GameSignal) {
        if p.m_d == 4 || p.m_c > 1 {
            z.refused.get_or_insert(format!("a Game Signal {} side {} (late join, ejection)", p.m_c, p.m_d));
            return;
        }
        self.lan.net_game.late_joiner = false;
        let lj = z.valve_create(b"late_joiner", 1);
        z.set_valve(lj, 0);
        let db: Vec<u8> = p.m_0.iter().take_while(|&&c| c != 0).copied().collect();
        self.mission = Some(db);
        if p.m_f != 0 {
            z.refused.get_or_insert("a Game Signal with the sides swapped (func_002C0040)".into());
        }
        match p.m_d {
            1 => self.set_team(z, TEAM_TERRORISTS),
            2 => self.set_team(z, TEAM_SEALS),
            3 => self.set_team(z, TEAM_SPECTATORS),
            _ => {}
        }
        self.lan.personas.slot = p.m_e;
        let j = z.valve_create(b"mp_join_game", 1);
        z.set_valve(j, 10);
    }

    /// (lane n8) `CZOnlineLobby::GetGameInfo(name)` on the LAN room: GAME_INFO_DETAILS (the mission's
    /// name, its type or MEDLEY, the rounds, the time, friendly fire, respawns, the equipment limit, a
    /// line each) and MISSION_AVAILABLE when we have every mission of its sequence.
    fn room_game_info(&mut self, z: &mut Zanim, name: &[u8]) {
        self.uivars.set_str_ci(b"GAME_INFO_DETAILS", b"", UIVL_TEMPORARY);
        let avail = z.valve_create(b"MISSION_AVAILABLE", 2);
        if !self.lan.lobby {
            return;
        }
        let Some((g, _)) = self.lan.games.iter().find(|g| g.0.name == name).cloned() else { return };
        let ms = &self.lan.missions;
        let seq: Vec<u8> = g.missions().iter().take_while(|&&m| m != 0).copied().collect();
        let has = seq.iter().all(|&m| ms.0.iter().any(|x| x.1 == m as i32 && x.3));
        let mut out: Vec<Vec<u8>> = vec![];
        if has {
            z.set_valve(avail, 1);
            out.push(ms.name(g.m_28[0], true).to_vec());
            out.push(b"\n".to_vec());
            let ty = ms.multi_value(*seq.first().unwrap_or(&0) as i32);
            let medley = seq.iter().skip(1).any(|&m| ms.multi_value(m as i32) != ty);
            out.push(if medley {
                b"MEDLEY".to_vec()
            } else {
                match ms.multi_value(g.m_28[0]) {
                    2 => b"DEMOLITION".to_vec(),
                    4 => b"EXTRACTION".to_vec(),
                    5 => b"SUPPRESSION".to_vec(),
                    1 => b"BREACH".to_vec(),
                    3 => b"ESCORT".to_vec(),
                    _ => b"UNKNOWN".to_vec(),
                }
            });
            out.push(b"\n".to_vec());
            out.push(b"ROUND COUNT:".to_vec());
            out.push(g.rules[1].to_string().into_bytes());
            out.push(b"\n".to_vec());
            out.push(b"ROUND TIME:".to_vec());
            out.push(g.rules[2].to_string().into_bytes());
            out.push(b"\n".to_vec());
            if g.m_28[2] & 1 != 0 {
                out.push(b"FRIENDLY FIRE".to_vec());
                out.push(b"\n".to_vec());
            }
            if g.m_28[2] & 2 != 0 {
                out.push(b"RESPAWN".to_vec());
                out.push(b"\n".to_vec());
            }
            if g.rules[5] != 0 {
                match g.rules[5] {
                    1 => out.push(b"PISTOLS ONLY".to_vec()),
                    2 => out.push(b"SHOTGUNS ONLY".to_vec()),
                    3 => out.push(b"SNIPERS ONLY".to_vec()),
                    _ => {}
                }
                out.push(b"\n".to_vec());
            }
            let r = z.valve_create(b"game_info_rank_restrictions", 2);
            z.set_valve(r, g.rules[7] as i32);
        } else {
            z.set_valve(avail, 0);
            out.push(b"UNAVAILABLE".to_vec());
        }
        self.set_list(z, b"GAME_INFO_DETAILS", array(out.iter().map(|x| string(x)).collect()), UIVL_TEMPORARY);
    }

    /// (lane n8) `cbLANGameInfo`: the game heard into the room (found by name, else added), checked,
    /// its info taken; the list shown again.
    pub(crate) fn lan_game_info(&mut self, z: &mut Zanim, info: &net::app::LanGameInfo) {
        if !self.lan.lobby {
            return;
        }
        let g = net_game::RoomGame::from_info(info);
        match self.lan.games.iter_mut().find(|x| x.0.name == g.name) {
            Some(x) => *x = (g, false),
            None => self.lan.games.push((g, false)),
        }
        self.update_game_list(z);
    }

    /// (lane n8) `UpdateGameListDisplay`: the room's games that pass the filters, a row each -- the
    /// name, players, the most, spectators, the most, the speed, open, `m_3c`, the types allowed.
    fn update_game_list(&mut self, z: &mut Zanim) {
        if self.lan.games.len() > 1 {
            z.refused.get_or_insert("SortGames over two games (GameLess)".into());
        }
        let f = self.lan.filters;
        let mut rows = vec![];
        for (g, _) in &self.lan.games {
            let (flags, ty, speed, m_3c, lock) = (g.m_28[6], g.m_28[2], g.m_28[4], g.m_28[5], g.m_28[7]);
            // GamePassesFilters
            if f[0] != 0 {
                z.refused.get_or_insert("the game list's type filter".into());
            }
            let pass = (flags == -1 || f[3] == 2 || !(flags & 1 != 0 && f[3] == 0 || flags & 1 == 0 && f[3] == 1))
                && g.players >= f[1]
                && speed <= f[2]
                && (f[4] == 2 || (f[4] == 1) == (ty & 1 != 0))
                && (f[5] == 2 || !(f[5] == 0 && lock != 3 || lock == 3));
            if flags == -1 || !pass {
                continue;
            }
            let mut spec = g.spectators().min(g.players);
            let max = (g.max_players - g.max_spectators()).min(16);
            let players = (g.players - spec).min(max);
            spec = spec.min(g.max_spectators());
            let mut row = vec![string(&g.name), int(players), int(max), int(spec), int(g.max_spectators())];
            row.push(int(if g.players == 0 {
                0
            } else if speed < 300 {
                1
            } else if speed < 600 {
                2
            } else {
                3
            }));
            row.push(int(if flags & 1 != 0 { 0 } else { 1 }));
            row.push(int(if m_3c != 0 { 0 } else { 1 }));
            for t in 1..=4 {
                if g.allows_type(t) {
                    row.push(int(t as i32));
                }
            }
            rows.push(array(row));
        }
        self.set_list(z, b"GAMELISTVAR", array(rows), UIVL_TEMPORARY);
    }
}

/// A check box's ONCHECK (`m_action0`) or ONUNCHECK (`m_action1`): its ANIMATION and ARGUMENT.
fn check_action(m: &crate::menu::Menu, o: usize, tag: &[u8]) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    let raw = m.objs[o].obj.as_ref()?.raw.as_ref()?;
    let a = rdr::findtag(raw, tag)?.value()?;
    let anim = crate::design::findstring(a, b"ANIMATION")?.to_vec();
    Some((anim, crate::design::findstring(a, b"ARGUMENT").map(<[u8]>::to_vec)))
}

impl crate::fe::Frontend {
    /// `ActionItem::Run`: the animation activated, handed its argument (`ActivateArg(1, 8, arg)`).
    fn run_item(&mut self, item: Option<(Vec<u8>, Option<Vec<u8>>)>) {
        let Some((anim, arg)) = item else { return };
        if let Some(an) = self.z.get_anim(&anim) {
            let args = arg.map(|s| vec![crate::exec::Arg::Str(s)]);
            self.z.activate(&mut self.s, an, args);
        }
    }

    /// `CRadioStrip::ShowChoice`: the chosen box active (its ONACTIVATE run), the others normal.
    pub(crate) fn radio_show(&mut self, r: usize) {
        let x = self.s.menu.radios[r].clone();
        for (n, &b) in x.boxes.iter().enumerate() {
            if n == x.choice {
                self.s.menu.set_active(b);
                self.run_activated_pub();
            } else {
                self.s.menu.set_normal(b);
            }
        }
    }

    /// `CRadioStrip::PressActive`: every other checked box unchecked (its ONUNCHECK run), then the chosen
    /// one checked (its ONCHECK run).
    pub(crate) fn radio_press(&mut self, r: usize) {
        let n = self.s.menu.radios[r].boxes.len();
        for i in 0..n {
            let x = &self.s.menu.radios[r];
            if x.checked[i] && i != x.choice {
                let b = x.boxes[i];
                self.s.menu.radios[r].checked[i] = false;
                let it = check_action(&self.s.menu, b, b"ONUNCHECK");
                self.run_item(it);
            }
        }
        for i in 0..n {
            let x = &self.s.menu.radios[r];
            if !x.checked[i] && i == x.choice {
                let b = x.boxes[i];
                self.s.menu.radios[r].checked[i] = true;
                let it = check_action(&self.s.menu, b, b"ONCHECK");
                self.run_item(it);
            }
        }
    }
}

impl crate::fe::Frontend {
    /// The list boxes' and radio strips' anims run (`ActivateArg(1, 8, arg)` or `Activate(0)`).
    pub(crate) fn run_runs(&mut self, runs: Vec<crate::listbox::Run>) {
        for r in runs {
            self.run_item(Some(r));
        }
    }
}

impl crate::fe::Scene {
    /// The list boxes' anims run from inside a command (the scene as the host).
    pub(crate) fn run_runs_z(&mut self, z: &mut Zanim, runs: Vec<crate::listbox::Run>) {
        for (anim, arg) in runs {
            if let Some(an) = z.get_anim(&anim) {
                let args = arg.map(|s| vec![crate::exec::Arg::Str(s)]);
                z.activate(self, an, args);
            }
        }
    }

    /// `CUIVariable::UpdateDependents`: each list box watching the variable `name` made again from it.
    pub(crate) fn var_changed(&mut self, z: &mut Zanim, name: &[u8]) {
        let Some(i) = self.uivars.find_ci(name) else { return };
        let rows = crate::listbox::rows(&self.uivars.vars[i].1);
        let mut runs = vec![];
        for l in self.menu.lists.iter_mut().filter(|l| l.var.as_ref().is_some_and(|v| v.eq_ignore_ascii_case(name))) {
            runs.extend(l.update(rows.as_deref()));
        }
        self.run_runs_z(z, runs);
    }

    /// `*Add(name, 0, longevity)` set to an rdr (`Set(&rdr)`), its watchers told.
    pub(crate) fn set_list(&mut self, z: &mut Zanim, name: &[u8], v: Value, longevity: u8) {
        let i = self.uivars.add_ci(name, None, longevity);
        // (lane n8) CUIVariable::Set: an equal value (zrdr_equal) changes nothing, no watcher told
        if let UiValue::Rdr(old) = &self.uivars.vars[i].1
            && zrdr_equal(old, &v)
        {
            return;
        }
        self.uivars.vars[i].1 = UiValue::Rdr(v);
        let n = self.uivars.vars[i].0.clone();
        self.var_changed(z, &n);
    }
}

/// (lane n8) `zrdr_equal`: the same type and value -- an array equal only when it has items, as many,
/// each equal (two empty arrays are not).
pub fn zrdr_equal(a: &Value, b: &Value) -> bool {
    if a.ty != b.ty {
        return false;
    }
    match (&a.data, &b.data) {
        (Data::Word(x), Data::Word(y)) if a.ty == rdr::REAL => f32::from_bits(*x) == f32::from_bits(*y),
        (Data::Word(x), Data::Word(y)) => x == y,
        (Data::Str(x), Data::Str(y)) => x == y,
        (Data::Array(x), Data::Array(y)) => !x.is_empty() && x.len() == y.len() && x.iter().zip(y).all(|(p, q)| zrdr_equal(p, q)),
        _ => false,
    }
}

/// A spec's UIVAR block as `GetUIVar` adds it: the name, the value (a one-item array's item), the
/// LONGEVITY (temporary unless PERMANENT or PERSISTENT).
pub fn spec_var(raw: &Value) -> Option<(Vec<u8>, Option<UiValue>, u8)> {
    let b = rdr::findtag(raw, b"UIVAR")?.value()?;
    let name = crate::design::findstring(b, b"NAME")?.to_vec();
    let value = rdr::findtag(b, b"VALUE").and_then(|f| f.value()).map(|v| {
        let v = match &v.data {
            Data::Array(a) if a.len() == 1 => a[0].clone(),
            _ => v.clone(),
        };
        spec_value(v)
    });
    let l = match crate::design::findstring(b, b"LONGEVITY") {
        Some(x) if x.eq_ignore_ascii_case(b"PERSISTENT") => crate::equip::UIVL_PERSISTENT,
        Some(x) if x.eq_ignore_ascii_case(b"PERMANENT") => UIVL_PERMANENT,
        _ => UIVL_TEMPORARY,
    };
    Some((name, value, l))
}

/// A UIVAR's VALUE (its one-item array's item already taken) as `CUIVariable`'s value.
pub fn spec_value(v: Value) -> UiValue {
    match (v.ty, &v.data) {
        (rdr::STRING, Data::Str(s)) => UiValue::Str(s.clone()),
        (rdr::INTEGER, Data::Word(w)) => UiValue::Int(*w as i32),
        (rdr::REAL, Data::Word(w)) => UiValue::Real(f32::from_bits(*w)),
        _ => UiValue::Rdr(v),
    }
}

impl crate::fe::Scene {
    /// `CUIListBox::TickZAnimCmd` (`rel` the type less C2DCmdType(0)): `None` not taken (on to
    /// RunUICommand), else done.
    pub(crate) fn listbox_command(&mut self, z: &mut Zanim, o: usize, rel: i32, rec: &[u8]) -> Option<bool> {
        let a = z.cur_anim?;
        let arg = rec.get(8..10).map_or(0, |b| u16::from_le_bytes([b[0], b[1]])) as usize;
        let var = rec.get(0x10).copied().unwrap_or(0) as usize;
        let l = self.menu.lists.iter().position(|l| l.obj == o)?;
        let name = |z: &Zanim, i: usize| z.name(a, i).map(<[u8]>::to_vec).unwrap_or_default();
        match rel {
            1 => Some(true),
            2 | 3 => {
                self.menu.lists[l].no_highlight = rel == 3;
                Some(true)
            }
            4 => Some(!self.menu.lists[l].items.is_empty()),
            5 | 6 => {
                let v = z.valve_create(&name(z, arg), 2);
                let x = if rel == 5 { self.menu.lists[l].items.len() as i32 } else { self.menu.lists[l].highlighted };
                z.set_valve(v, x);
                Some(true)
            }
            7 => {
                if let Some(v) = z.valve_by_name(&name(z, arg)) {
                    let x = z.valves[v].value as i32;
                    self.menu.lists[l].highlight(x);
                }
                Some(true)
            }
            8 => {
                let (vn, un) = (name(z, arg), name(z, var));
                if let (Some(v), Some(i)) = (z.valve_by_name(&vn), self.uivars.find_ci(&un)) {
                    let k = z.valves[v].value as usize;
                    let Some(e) = crate::listbox::rows(&self.uivars.vars[i].1).and_then(|r| r.get(k).cloned()) else {
                        z.refused.get_or_insert(format!("AddItem past the end of {:?}", String::from_utf8_lossy(&un)));
                        return Some(true);
                    };
                    let lb = &mut self.menu.lists[l];
                    let it = lb.item(&e);
                    lb.items.push(it);
                    if lb.follow_end {
                        let n = lb.items.len() as i32 - 1;
                        lb.highlight(n);
                    }
                }
                Some(true)
            }
            9 => {
                if let Some(v) = z.valve_by_name(&name(z, arg)) {
                    let k = z.valves[v].value as usize;
                    if k < self.menu.lists[l].items.len() {
                        self.menu.lists[l].items.remove(k);
                    } else {
                        z.refused.get_or_insert("RemoveItem past the end (the list's end node)".into());
                    }
                }
                Some(true)
            }
            10 => {
                let un = name(z, var);
                if self.uivars.find_ci(&un).is_some() {
                    let mut rows = vec![];
                    for it in &self.menu.lists[l].items {
                        match &it.value {
                            Some(v) => rows.push(v.clone()),
                            None => {
                                z.refused.get_or_insert("GetContents of a spec's row".into());
                                return Some(true);
                            }
                        }
                    }
                    self.set_list(z, &un, array(rows), UIVL_TEMPORARY);
                }
                Some(true)
            }
            11 => {
                self.menu.lists[l].items.clear();
                Some(true)
            }
            _ => None,
        }
    }
}

impl crate::fe::Frontend {
    /// The keyboard's turn at the pad (func_0038DC00): whether it took the pad (it does while it
    /// shows), the caller's outcomes for the frame applied first.
    pub(crate) fn skb_pad(&mut self) -> bool {
        let Some((var, edit)) = self.s.lan.skb.clone() else { return false };
        for e in std::mem::take(&mut self.s.lan.skb_events) {
            match e {
                SkbEvent::Apply { text, shown, second } => {
                    self.s.uivars.set_str_ci(&var, &text, UIVL_TEMPORARY);
                    self.s.uivars.set_str_ci(&edit, &shown, UIVL_TEMPORARY);
                    self.run_event(if second { 15 } else { 14 }, Some(&text));
                }
                SkbEvent::Done => self.s.lan.skb_events.push(SkbEvent::Done),
            }
        }
        true
    }

    /// SkbTick's end of the shrink (CGameMenu's tick): `skb_done` set, the keyboard gone.
    pub(crate) fn skb_tick(&mut self) {
        if self.s.lan.skb_events.contains(&SkbEvent::Done) {
            self.s.lan.skb_events.clear();
            if let Some(v) = self.z.valve_by_name(b"skb_done") {
                self.z.set_valve(v, 1);
            }
            self.s.lan.skb = None;
        }
    }
}

impl UiVars {
    /// `*Add(name, 0, longevity) = s` by any case.
    pub fn set_str_ci(&mut self, name: &[u8], s: &[u8], longevity: u8) {
        let i = self.add_ci(name, None, longevity);
        self.vars[i].1 = UiValue::Str(s.to_vec());
    }
}

/// (lane n7) `CMultiMissionList` as `Read` leaves it from missionlist.rdr's first item: each mission's
/// NAME, NUMBER, VERSION, MULTIPLAYER and (lane n8) its TYPE's game type (`m_14`: MISSION_TYPE, 0 none,
/// BREACH 1, DEMOLITION 2, ESCORT 3, EXTRACTION 4, SUPPRESSION 5), in order.
#[derive(Clone, Debug, Default)]
pub struct MissionList(pub Vec<(Vec<u8>, i32, i32, bool, u8)>);

impl MissionList {
    pub fn read(rdr: Option<&Value>) -> MissionList {
        let Some(list) = rdr.and_then(|r| r.item(0)) else { return MissionList::default() };
        MissionList(
            list.items()
                .iter()
                .map(|m| {
                    let name = rdr::find_string(m, b"NAME").flatten().unwrap_or(b"").to_vec();
                    let (mut id, mut v) = ([0i32], [0i32]);
                    rdr::find_int(m, b"NUMBER", &mut id);
                    rdr::find_int(m, b"VERSION", &mut v);
                    let ty = rdr::find_string(m, b"TYPE").flatten().unwrap_or(b"");
                    let kind = [&b"BREACH"[..], b"DEMOLITION", b"ESCORT", b"EXTRACTION", b"SUPPRESSION"]
                        .iter()
                        .position(|k| ty.eq_ignore_ascii_case(k))
                        .map_or(0, |k| k as u8 + 1);
                    (name, id[0], v[0], rdr::findtag(m, b"MULTIPLAYER").is_some(), kind)
                })
                .collect(),
        )
    }

    /// `IsNewestVersion`: `Find(name)` -- the first of the highest VERSION -- answers it.
    fn newest(&self, i: usize) -> bool {
        let name = &self.0[i].0;
        let mut best: Option<usize> = None;
        for (k, m) in self.0.iter().enumerate() {
            if &m.0 == name && best.is_none_or(|b| m.2 > self.0[b].2) {
                best = Some(k);
            }
        }
        best == Some(i)
    }

    /// (lane n8) `UIGetAvailableMPMissions`' rows: Medley (254) and Random (255) unless respawns are
    /// allowed, then each multiplayer mission (of SUPPRESSION's kind with respawns) that is its name's
    /// newest, by number and name.
    pub fn available(&self, respawn: bool) -> Vec<Value> {
        let mut rows = vec![];
        if !respawn {
            rows.push(array(vec![int(254), string(b"Medley")]));
            rows.push(array(vec![int(255), string(b"Random")]));
        }
        for (i, m) in self.0.iter().enumerate() {
            if m.3 && (!respawn || m.4 == 5) && self.newest(i) {
                rows.push(array(vec![int(m.1), string(&m.0)]));
            }
        }
        rows
    }

    /// `GetMultiValue(id)`: the first multiplayer mission of the id's game type, 0 none.
    pub fn multi_value(&self, id: i32) -> u8 {
        self.0.iter().find(|m| m.1 == id && m.3).map_or(0, |m| m.4)
    }

    /// `GetName(id, multi)`: "unknown" for none.
    pub fn name(&self, id: i32, multi: bool) -> &[u8] {
        self.0.iter().find(|m| m.1 == id && m.3 == multi).map_or(b"unknown", |m| &m.0)
    }

    /// `GetNext(id, multi)`: the next newest mission of the kind after the one of that id, round from
    /// the end; the first such when none has the id. Its NUMBER.
    pub fn get_next(&self, id: i32, multi: bool) -> Option<i32> {
        let ok = |i: usize| self.0[i].3 == multi && self.newest(i);
        let n = self.0.len();
        match self.0.iter().position(|m| m.1 == id && m.3 == multi) {
            Some(at) => {
                let from = if at + 1 == n { 0 } else { at + 1 };
                (from..n).chain(0..at).find(|&i| ok(i)).map(|i| self.0[i].1)
            }
            None => (0..n).find(|&i| ok(i)).map(|i| self.0[i].1),
        }
    }

    /// `UISetMPMissionSeq` over a playlist's ids (the rows' first items): 254 the medley (29 of
    /// GetNext's in turn, from 254), 255 a random one (refused: GetRandom's draw), else the id; `twice`
    /// (CreateClanAffiliation 4) each one twice. `None` where the game's walk is refused.
    pub fn sequence(&self, playlist: &[i32], twice: bool) -> Option<[u8; 32]> {
        let mut seq = [0u8; 32];
        let mut n = 0;
        for &id in playlist {
            if n >= 29 {
                break;
            }
            match id {
                254 => {
                    let mut x = id;
                    n = 0;
                    while n < 29 {
                        x = self.get_next(x, true)?;
                        seq[n] = x as u8;
                        n += 1;
                        if twice {
                            seq[n] = x as u8;
                            n += 1;
                        }
                    }
                    seq[n] = 0;
                    break;
                }
                255 => return None,
                _ => {
                    seq[n] = id as u8;
                    n += 1;
                    if twice {
                        seq[n] = id as u8;
                        n += 1;
                    }
                    seq[n] = 0;
                }
            }
        }
        Some(seq)
    }
}

/// (lane n7) What `CZLANLobby::GetGameInfo` reads that the menus do not hold: the network's.
#[derive(Clone, Debug, Default)]
pub struct InfoIn {
    /// `zNetGetValidGameClientCount()`.
    pub players: u16,
    /// The net game's `m_mp_major_game_state` (`data_00437CE8->m_113`): 1 (the menus) gives lock 1.
    pub major_state: u8,
    /// `data_00441458` (the rules' side byte).
    pub side: u8,
    /// `theLobby.m_MissionSequence` (SetMPMissionSeq's).
    pub missions: [u8; 32],
    /// The request's two words (`func_0030CA80`: `m_1c`, `m_28[3]`).
    pub request: (i32, i32),
}

/// `CZLANLobby::CreateGame` then `GetGameInfo` then `func_0030CA80`'s two words: the info a host
/// answers with, from the menus' valves (`valve(name)`: `None` none such), its UI variables
/// (`var(name)`: a string's text) and the mission's database (`mpNN`). `m_name`'s 64 bytes are
/// CopyField's -- the bytes past the name's NUL are the UI variables' string pool (CSTable's
/// neighbours), not modelled: zero here.
pub fn game_info(valve: &dyn Fn(&[u8]) -> Option<i32>, var: &dyn Fn(&[u8]) -> Option<Vec<u8>>, database: &[u8], x: &InfoIn) -> net::app::LanGameInfo {
    let v = |n: &[u8]| valve(n).unwrap_or(0);
    let name = var(b"GAMENAMEVAR").unwrap_or(b"testgame".to_vec());
    let password = if v(b"PasswordValve") != 0 { var(b"PlayerGamePassword").unwrap_or_default() } else { vec![] };
    let mut max = valve(b"MaxPlayersValve").unwrap_or(8);
    let spec = v(b"MaxSpectatorsValve");
    let spec_password = if spec != 0 {
        max += spec;
        var(b"SpectatorGamePassword").unwrap_or_default()
    } else {
        vec![]
    };
    // func_002EF9F0: respawns 2, friendly fire 1
    let ty = (if v(b"mp_allow_respawn") != 0 { 2 } else { 0 }) | (if v(b"mp_friendly_fire") != 0 { 1 } else { 0 });
    let flags = (if password.is_empty() { 0 } else { 1 }) | (if spec_password.is_empty() { 0 } else { 4 });
    let mission = if database.len() > 2 { atoi(&database[2..]) } else { 0 };
    let lock = if v(b"mp_locked_game") != 0 {
        3
    } else if x.major_state == 1 {
        1
    } else {
        2
    };
    // func_002F7C40: the rules
    let mut rules = [0u8; 256];
    rules[0] = b'D';
    rules[1] = v(b"mp_max_rounds") as u8;
    rules[2] = ((v(b"mp_max_round_time") as u32 & 0xFFFF) / 60) as u8;
    rules[3] = x.side;
    rules[4] = spec as u8;
    rules[5] = v(b"EQlimit") as u8;
    rules[6] = v(b"mp_game_sort_order") as u8;
    rules[7] = v(b"mp_rank_restrictions") as u8;
    rules[8..40].copy_from_slice(&x.missions);
    let mut desc = [0u8; 64];
    for (d, s) in desc.iter_mut().zip(name.iter().take(63)) {
        *d = *s;
    }
    let mut m_28 = [0i32; 8];
    m_28[0] = mission;
    m_28[2] = ty;
    m_28[3] = x.request.1;
    m_28[6] = flags;
    m_28[7] = lock;
    net::app::LanGameInfo {
        name: net::wire::Str([0; 21]),
        pad15: net::wire::Pad([0; 3]),
        m_18: 0,
        m_1c: x.request.0,
        m_20: x.players as i16,
        m_22: 2,
        m_24: (max & 0xFFFF) as i16,
        pad26: net::wire::Pad([0; 2]),
        m_28,
        m_48: 2,
        desc: net::wire::Str(desc),
        text: net::wire::Str(rules),
        m_18c: 0,
        pad18d: net::wire::Pad([0; 3]),
    }
}

fn atoi(s: &[u8]) -> i32 {
    let mut n = 0i32;
    for &c in s.iter().take_while(|c| c.is_ascii_digit()) {
        n = n * 10 + (c - b'0') as i32;
    }
    n
}

/// (lane n7) `SendGameSignalMessage(to, a, b, c, arg)`'s packet (fts_remote.cpp:2089; the session
/// master's): the signal, the side, the reason, the argument, `data_004412D8`, the net game's `m_111`,
/// and the database (`GetDatabase()`, strcpy'd into its 5 bytes -- "mpNN" and the NUL).
pub fn game_signal(database: &[u8], a: u8, b: u8, c: u8, arg: i32, flag: u8, game_type: u8) -> net::app::GameSignal {
    let mut m_0 = [0u8; 5];
    for (d, s) in m_0.iter_mut().zip(database.iter().take(4)) {
        *d = *s;
    }
    net::app::GameSignal { m_0, pad5: net::wire::Pad([0; 3]), m_8: arg, m_c: a, m_d: b, m_e: c, m_f: flag, m_10: game_type, pad11: net::wire::Pad([0; 3]) }
}
