//! The application messages (DME row 2): the game's 26 (fts_remote.cpp:2501-2622 and zNetVoice.cpp:446-451, ids
//! by registration order -- every record's `[net] msgtype` lines) and the LAN lobby's two (zNetDme.cpp:1039,
//! `func_0030CB90`, registered when the lobby connects: 26 and 27 in every record).
//!
//! A message's length on the wire is what its HANDLER returns (rt_table.c's dispatcher adds it to the offset), not
//! the size the registration describes ("Wep PU" is described without its own begin and registers 22 bytes; its
//! handler consumes 24). Layouts are the senders' structs (`NetMsg*`, fts_remote.cpp:2262-2441, and the handlers'
//! own views); members a struct holds but no one writes are `Pad`.

use crate::Error;
use crate::wire::{Pad, Rd, Str, Wire, wire_struct};

/// "Hit" (`HitPacket`, fts_remote.cpp:978-1061; docs/lan-lane-scope.md 1.4). Byte 7 is a bitfield: bits 0-3 the
/// body part, bit 4 the hit flag; bits 5-7 are never written (an uninitialised local's) -- carried in `junk`.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub shooter: u16,
    pub victim: u16,
    pub item: u8,
    pub damage: u8,
    /// The pierce value times 20 (the handler multiplies by 0.05).
    pub pierce: u8,
    pub part: u8,
    pub hit: bool,
    /// Byte 7's bits 5-7 (never written by the sender): opaque.
    pub junk: u8,
}

impl Wire for Hit {
    fn get(r: &mut Rd) -> Result<Self, Error> {
        let (shooter, victim, item, damage, pierce, b) = (r.u16()?, r.u16()?, r.u8()?, r.u8()?, r.u8()?, r.u8()?);
        Ok(Hit { shooter, victim, item, damage, pierce, part: b & 15, hit: b & 16 != 0, junk: b >> 5 })
    }
    fn put(&self, w: &mut Vec<u8>) {
        self.shooter.put(w);
        self.victim.put(w);
        w.extend_from_slice(&[self.item, self.damage, self.pierce, (self.part & 15) | ((self.hit as u8) << 4) | (self.junk << 5)]);
    }
    fn opaque(&self) -> usize {
        1 // three bits of byte 7
    }
}

wire_struct! {
    /// "Push Blend" (NetMsgPushBlend; handler 0x2BBA80 returns 8).
    PushBlend { m_0: u16, m_2: u16, m_4: u16, m_6: u8, m_7: u8 }
}
wire_struct! {
    /// "Action Anim" (NetMsgActionAnim; func_002BB310 returns 10).
    ActionAnim { m_0: u16, m_2: u16, m_4: u16, pad6: Pad<2>, m_8: u16 }
}
wire_struct! {
    /// "Action Points" (ActionAnimPacket: obj, action; returns 4).
    ActionPoints { obj: u16, action: u16 }
}
wire_struct! {
    /// "AI Orders" (NetMsgAIOrders; func_002BB8E0 returns 8: the struct's 5 bytes and its tail padding).
    AiOrders { m_0: u16, pad2: Pad<2>, m_4: u8, pad5: Pad<3> }
}
wire_struct! {
    /// "E3 Index" (NetMsgE3Index; returns 8).
    E3Index { m_0: i32, m_4: u8, pad5: Pad<3> }
}
wire_struct! {
    /// "Reject" (returns 4).
    Reject { m_0: i32 }
}
wire_struct! {
    /// "Message" (NetMsgMessage; func_002BAC40 returns 6).
    Message { m_0: u16, pad2: Pad<2>, m_4: u16 }
}
wire_struct! {
    /// "Wep PU" (NetMsgWepPU; WeaponPUPacketHandler returns 24).
    WepPu { m_0: i32, m_4: i32, m_8: i32, m_c: i32, m_10: i32, m_14: u16, pad16: Pad<2> }
}
wire_struct! {
    /// "Wep Ammo PU" (NetMsgWepAmmoPU; AmmoPUPacketHandler returns 52).
    WepAmmoPu { m_0: i32, m_4: [u16; 8], m_14: [u16; 8], m_24: i32, m_28: i32, m_2c: i32, m_30: u8, pad31: Pad<3> }
}
wire_struct! {
    /// "PU May I" (NetMsgPUMayI; returns 24).
    PuMayI { m_0: i32, m_4: [u16; 8], m_14: u16, m_16: u8, pad17: Pad<1> }
}
wire_struct! {
    /// "PU OK" (NetMsgPUOK; 0x2BA1A0 returns 8).
    PuOk { m_0: i32, m_4: u16, m_6: u8, m_7: u8 }
}
wire_struct! {
    /// "ClimbAsk" (returns 6).
    ClimbAsk { m_0: u16, m_2: u16, m_4: u16 }
}
wire_struct! {
    /// "ClimbOK" (returns 4).
    ClimbOk { m_0: u16, m_2: u16 }
}
wire_struct! {
    /// "Voter" / "Spec Vote" (returns 4: the 3-byte struct and its padding).
    Vote { m_0: u16, m_2: u8, pad3: Pad<1> }
}
wire_struct! {
    /// "Team Switch" / "All Switch" (returns 4).
    Switch { m_0: i32 }
}
wire_struct! {
    /// "Bomb" (NetMsgBomb; BombStatePacketHandler returns 16).
    Bomb { m_0: i32, m_4: i32, m_8: i32, m_c: u16, m_e: u8, pad_f: Pad<1> }
}
wire_struct! {
    /// "Alert" (returns 12).
    Alert { m_0: i32, m_4: i32, m_8: i32 }
}
wire_struct! {
    /// "Game Signal" (NetMsgGameSignal; GameSignalPacketHandler returns 20; m_10 the packet's flag, not described).
    GameSignal { m_0: [u8; 5], pad5: Pad<3>, m_8: i32, m_c: u8, m_d: u8, m_e: u8, m_f: u8, m_10: u8, pad11: Pad<3> }
}
wire_struct! {
    /// "Radio" (three bytes; func_0030E8E0 returns 3).
    Radio { m_0: u8, m_1: u8, m_2: u8 }
}
wire_struct! {
    /// "Channel Status" (twelve shorts; func_0030EB70 returns 24).
    ChannelStatus { status: [i16; 12] }
}
wire_struct! {
    /// The LAN lobby's info request (`LanInfoRequest`, func_0030CB20: the asker's address word and its value; the
    /// handler func_0030CA80 returns 8).
    LanInfoRequest { m_0: i32, m_4: i32 }
}
wire_struct! {
    /// The LAN lobby's game info (`LanGameInfo`, zNetDme.cpp:972, 0x190; `{0}`-initialised, then GetGameInfo).
    LanGameInfo {
        name: Str<21>, pad15: Pad<3>, m_18: i32, m_1c: i32, m_20: i16, m_22: i16, m_24: i16, pad26: Pad<2>,
        m_28: [i32; 8], m_48: i32, desc: Str<64>, text: Str<256>, m_18c: u8, pad18d: Pad<3>,
    }
}

/// A message whose length is its own first halfword (ChatPacketHandler returns `p->size`, func_002B9B20 -- "Names"
/// -- `*(u16 *)data`): the rest is carried as the body (Chat: `channel` u16 then the text).
#[derive(Clone, Debug, PartialEq)]
pub struct Sized {
    pub size: u16,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Hit(Hit),
    PushBlend(PushBlend),
    ActionAnim(ActionAnim),
    ActionPoints(ActionPoints),
    AiOrders(AiOrders),
    E3Index(E3Index),
    Reject(Reject),
    Message(Message),
    Chat(Sized),
    WepPu(WepPu),
    WepAmmoPu(WepAmmoPu),
    PuMayI(PuMayI),
    PuOk(PuOk),
    ClimbAsk(ClimbAsk),
    ClimbOk(ClimbOk),
    Names(Sized),
    Voter(Vote),
    SpecVote(Vote),
    TeamSwitch(Switch),
    AllSwitch(Switch),
    Bomb(Bomb),
    Alert(Alert),
    GameSignal(GameSignal),
    Radio(Radio),
    ChannelStatus(ChannelStatus),
    LanInfoRequest(LanInfoRequest),
    LanGameInfo(Box<LanGameInfo>),
}

pub const NAMES: [&str; 28] = [
    "Hit", "Anim", "Push Blend", "Action Anim", "Action Points", "AI Orders", "E3 Index", "Reject", "Message", "Chat", "Wep PU",
    "Wep Ammo PU", "PU May I", "PU OK", "ClimbAsk", "ClimbOK", "Names", "Voter", "Spec Vote", "Team Switch", "All Switch", "Bomb",
    "Alert", "Game Signal", "Radio", "Channel Status", "LAN info request", "LAN game info",
];

impl Msg {
    pub fn id(&self) -> u8 {
        match self {
            Msg::Hit(_) => 0,
            Msg::PushBlend(_) => 2,
            Msg::ActionAnim(_) => 3,
            Msg::ActionPoints(_) => 4,
            Msg::AiOrders(_) => 5,
            Msg::E3Index(_) => 6,
            Msg::Reject(_) => 7,
            Msg::Message(_) => 8,
            Msg::Chat(_) => 9,
            Msg::WepPu(_) => 10,
            Msg::WepAmmoPu(_) => 11,
            Msg::PuMayI(_) => 12,
            Msg::PuOk(_) => 13,
            Msg::ClimbAsk(_) => 14,
            Msg::ClimbOk(_) => 15,
            Msg::Names(_) => 16,
            Msg::Voter(_) => 17,
            Msg::SpecVote(_) => 18,
            Msg::TeamSwitch(_) => 19,
            Msg::AllSwitch(_) => 20,
            Msg::Bomb(_) => 21,
            Msg::Alert(_) => 22,
            Msg::GameSignal(_) => 23,
            Msg::Radio(_) => 24,
            Msg::ChannelStatus(_) => 25,
            Msg::LanInfoRequest(_) => 26,
            Msg::LanGameInfo(_) => 27,
        }
    }

    pub fn name(&self) -> &'static str {
        NAMES[self.id() as usize]
    }

    /// Message `id`'s body at the reader. "Anim" (1) is refused: its length is the ZAnim packet's own
    /// (func_00273950), not modelled here.
    pub fn get(id: u8, r: &mut Rd) -> Result<Msg, Error> {
        Ok(match id {
            0 => Msg::Hit(Hit::get(r)?),
            2 => Msg::PushBlend(PushBlend::get(r)?),
            3 => Msg::ActionAnim(ActionAnim::get(r)?),
            4 => Msg::ActionPoints(ActionPoints::get(r)?),
            5 => Msg::AiOrders(AiOrders::get(r)?),
            6 => Msg::E3Index(E3Index::get(r)?),
            7 => Msg::Reject(Reject::get(r)?),
            8 => Msg::Message(Message::get(r)?),
            9 | 16 => {
                let size = r.u16()?;
                if size < 2 {
                    return Err(Error(format!("{}: size {size}", NAMES[id as usize])));
                }
                let body = r.take(size as usize - 2, "sized message")?.to_vec();
                let s = Sized { size, body };
                if id == 9 { Msg::Chat(s) } else { Msg::Names(s) }
            }
            10 => Msg::WepPu(WepPu::get(r)?),
            11 => Msg::WepAmmoPu(WepAmmoPu::get(r)?),
            12 => Msg::PuMayI(PuMayI::get(r)?),
            13 => Msg::PuOk(PuOk::get(r)?),
            14 => Msg::ClimbAsk(ClimbAsk::get(r)?),
            15 => Msg::ClimbOk(ClimbOk::get(r)?),
            17 => Msg::Voter(Vote::get(r)?),
            18 => Msg::SpecVote(Vote::get(r)?),
            19 => Msg::TeamSwitch(Switch::get(r)?),
            20 => Msg::AllSwitch(Switch::get(r)?),
            21 => Msg::Bomb(Bomb::get(r)?),
            22 => Msg::Alert(Alert::get(r)?),
            23 => Msg::GameSignal(GameSignal::get(r)?),
            24 => Msg::Radio(Radio::get(r)?),
            25 => Msg::ChannelStatus(ChannelStatus::get(r)?),
            26 => Msg::LanInfoRequest(LanInfoRequest::get(r)?),
            27 => Msg::LanGameInfo(Box::new(LanGameInfo::get(r)?)),
            1 => return Err(Error("Anim: its length is the ZAnim packet's (func_00273950), not modelled".into())),
            _ => return Err(Error(format!("application message {id}: not registered"))),
        })
    }

    pub fn put(&self, w: &mut Vec<u8>) {
        match self {
            Msg::Hit(m) => m.put(w),
            Msg::PushBlend(m) => m.put(w),
            Msg::ActionAnim(m) => m.put(w),
            Msg::ActionPoints(m) => m.put(w),
            Msg::AiOrders(m) => m.put(w),
            Msg::E3Index(m) => m.put(w),
            Msg::Reject(m) => m.put(w),
            Msg::Message(m) => m.put(w),
            Msg::Chat(s) | Msg::Names(s) => {
                s.size.put(w);
                w.extend_from_slice(&s.body);
            }
            Msg::WepPu(m) => m.put(w),
            Msg::WepAmmoPu(m) => m.put(w),
            Msg::PuMayI(m) => m.put(w),
            Msg::PuOk(m) => m.put(w),
            Msg::ClimbAsk(m) => m.put(w),
            Msg::ClimbOk(m) => m.put(w),
            Msg::Voter(m) | Msg::SpecVote(m) => m.put(w),
            Msg::TeamSwitch(m) | Msg::AllSwitch(m) => m.put(w),
            Msg::Bomb(m) => m.put(w),
            Msg::Alert(m) => m.put(w),
            Msg::GameSignal(m) => m.put(w),
            Msg::Radio(m) => m.put(w),
            Msg::ChannelStatus(m) => m.put(w),
            Msg::LanInfoRequest(m) => m.put(w),
            Msg::LanGameInfo(m) => m.put(w),
        }
    }

    pub fn opaque(&self) -> usize {
        match self {
            Msg::Hit(m) => m.opaque(),
            Msg::ActionAnim(m) => m.opaque(),
            Msg::AiOrders(m) => m.opaque(),
            Msg::E3Index(m) => m.opaque(),
            Msg::Message(m) => m.opaque(),
            Msg::WepPu(m) => m.opaque(),
            Msg::WepAmmoPu(m) => m.opaque(),
            Msg::PuMayI(m) => m.opaque(),
            Msg::Voter(m) | Msg::SpecVote(m) => m.opaque(),
            Msg::Bomb(m) => m.opaque(),
            Msg::GameSignal(m) => m.opaque(),
            Msg::LanGameInfo(m) => m.opaque(),
            _ => 0,
        }
    }
}
