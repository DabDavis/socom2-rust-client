//! DME's records: what rt_p2p hands the application (`pfnData`) and what comes in unconnected (`pfnDatagram`).
//!
//! A payload is a run of records, each a row byte and a column byte, then the handler's data; the handler returns
//! the bytes it used and the dispatcher moves on by that much (rt_table.c's `func_0063C950`). Row 0 is DME's own
//! (`RegisterDMEmessages`, 0x61FBC8: the columns in the order it registers them, three of them empty slots); row 2
//! the application's ([`crate::app`]). The prefix is written by `func_00615660` (DME's UDP send): the kind and the
//! subtype (docs/lan-lane-scope.md 1.4). Each length below is the handler's return on its success path
//! (dmemessage.c); a record the handler would reject (an index out of range, a world not joined) is still parsed
//! by that length -- what the sender wrote is what this crate reads.

use crate::Error;
use crate::app;
use crate::schema;
use crate::wire::{Pad, Rd, Str, Wire, wire_struct};

wire_struct! {
    /// Column 1 (`func_0061E300`, `DmePingMsg`): a request (bRequest 1) answered with the answerer's time and the
    /// same slot. Its last two bytes are the struct's tail padding, never written (the reply is a stack local).
    Ping { time: i32, slot: u8, request: i8, pad6: Pad<2> }
}

/// Column 2 (`func_0061E510`; the header `DmeFragment`, dmelocal.c:3797, written by NetSendMessage 0x6158F8): a
/// piece of a message of 511 bytes or more, `length` bytes at `offset` of `total`; when every piece is in, the
/// whole goes to the handler at (`ty`, `subtype`). Bytes 9-11 are padding the sender never writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Fragment {
    pub ty: u8,
    pub subtype: u8,
    pub count: u16,
    pub index: u16,
    pub id: u8,
    pub pad9: Pad<3>,
    pub total: i32,
    pub offset: i32,
    pub piece: Vec<u8>,
}

/// One field of an object update: its id within the class and its `size * count` bytes as the owner holds them.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldValue {
    pub field: u8,
    pub data: Vec<u8>,
}

impl FieldValue {
    pub fn describe(&self, class: u8) -> Option<(&'static schema::Field, schema::Value)> {
        let f = schema::class(class)?.fields.get(self.field as usize)?;
        Some((f, schema::value(f, &self.data)))
    }
}

/// Column 3 (`func_0061ED48`): some fields of one object -- the class, the count, the object's index, then for
/// each its field id and data, each field's length the class's registration.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldUpdate {
    pub class: u8,
    pub index: u16,
    pub fields: Vec<FieldValue>,
}

wire_struct! {
    /// The head of column 4 (`func_0061E8B8`, `DmeFullUpdateMsg`, 36 bytes): an object made or wholly resent.
    /// Byte 5 and bytes 10-11 are struct padding.
    FullHead {
        creator: u8, class: u8, x02: u8, x03: u8, status: u8, pad5: Pad<1>, owner: i16, index: u16, pad0a: Pad<2>,
        x0c: i32, x10: i32, name: Str<16>,
    }
}

/// Column 4: the head, then every field of the class in order.
#[derive(Clone, Debug, PartialEq)]
pub struct FullUpdate {
    pub head: FullHead,
    pub data: Vec<u8>,
}

impl FullUpdate {
    /// The fields cut out of `data` by the class's registration.
    pub fn fields(&self) -> Vec<FieldValue> {
        let mut out = Vec::new();
        let mut o = 0;
        if let Some(c) = schema::class(self.head.class) {
            for (i, f) in c.fields.iter().enumerate() {
                out.push(FieldValue { field: i as u8, data: self.data[o..o + f.bytes()].to_vec() });
                o += f.bytes();
            }
        }
        out
    }
}

wire_struct! {
    /// Column 9 (`func_0061E128`, `DmeJoinAccept`): the session's time and the joiner's object and stream blocks.
    JoinAccept { time: i32, objects: u16, streams: u16 }
}
wire_struct! {
    /// Column 12 (`func_0061E7F0`; RequestOwnershipPacketHandler's reply, `OwnershipMsg`): the new owner and the
    /// object. Byte 1 is padding.
    OwnershipGrant { client: u8, pad1: Pad<1>, index: u16 }
}
wire_struct! {
    /// Column 14 (`func_0061EFB0`, `DmeStreamMsg`): a data stream's message, `length` bytes after the head.
    StreamHead { stream: u8, to_host: u8, ty: u8, replace: u8, buffered: u8, pad5: Pad<1>, size: u16, pad8: Pad<2>, length: u16 }
}
wire_struct! {
    /// Column 15 (ClientUpdatePacketHandler, `ClientUpdateMsg`, 36 bytes): a client's record. Bytes 1-7 and
    /// 0x12-0x15 are padding the sender's struct never writes (the port's records show host pointers there).
    ClientUpdate { client: u8, pad1: Pad<7>, w: [u16; 5], pad12: Pad<4>, name: Str<14> }
}
wire_struct! {
    /// Column 16 (ClientConnectsPacketHandler, `ClientConnectsMsg`, 72 bytes): a client's address and public key.
    ClientConnects { same_world: i8, client: u8, ip: [u8; 4], pad6: Pad<2>, key: [u8; 64] }
}
wire_struct! {
    /// Column 20 (ServerResponsePacketHandler): a LAN host's port and address, the answer to column 19.
    ServerResponse { port: i32, ip: [u8; 4] }
}
wire_struct! {
    /// Column 21 (`func_0061F410`; the session master's reply `DmeClientStateReply`, dmemessage.c:383).
    StateReply { state: u8, client: u8, value1: u8, value2: u8 }
}
wire_struct! {
    /// Column 22 (`func_0061F518`, `DmeClientStateMsg`, 16 bytes): a client's state report. Bytes 6-7 padding.
    ClientState { state: u8, client: u8, value1: u8, value2: u8, value3: u16, pad6: Pad<2>, value: i32, data: i32 }
}
wire_struct! {
    /// Column 24 (`func_0061F8A0` -> StreamMedia's func_006448A0; the sender's `STREAM_ANNOUNCE`, 28 bytes).
    StreamAnnounce { world: i32, max_members: i32, info1: i32, info3: i32, info0: i32, info2: i32, info4: i32 }
}

/// A row-0 record, by column.
#[derive(Clone, Debug, PartialEq)]
pub enum Dme {
    /// 0: ServerVersionPacketHandler, 16 bytes.
    ServerVersion(Str<16>),
    Ping(Ping),
    Fragment(Fragment),
    FieldUpdate(FieldUpdate),
    FullUpdate(FullUpdate),
    /// 5: `func_0061F2B8`, a stream's end: its index.
    StreamEnd(u8),
    JoinAccept(JoinAccept),
    /// 10: `func_0061E6A8`, NetFreeLocalObject's message: the object freed.
    ObjectFree(u16),
    /// 11: RequestOwnershipPacketHandler: the object asked for.
    RequestOwnership(u16),
    OwnershipGrant(OwnershipGrant),
    /// 13: `func_0061E858`: the object's owner set to none.
    OwnershipRelease(u16),
    Stream(StreamHead, Vec<u8>),
    ClientUpdate(ClientUpdate),
    ClientConnects(Box<ClientConnects>),
    /// 18: ClientLeavesPacketHandler (returns 1): the leaver's client byte (dmelocal.c:3150), unread by the handler.
    ClientLeaves(u8),
    /// 19: RequestServersPacketHandler: the LAN refresh's word (`data_0067B7B0`, dmelocal.c:1347), compared there.
    RequestServers(i32),
    ServerResponse(ServerResponse),
    StateReply(StateReply),
    ClientState(ClientState),
    /// 23: `func_0061F7B0`: a value for this client's record.
    WorldValue(i32),
    StreamAnnounce(StreamAnnounce),
}

pub const DME_NAMES: [&str; 25] = [
    "ServerVersion", "Ping", "Fragment", "FieldUpdate", "FullUpdate", "StreamEnd", "-", "-", "-", "JoinAccept", "ObjectFree",
    "RequestOwnership", "OwnershipGrant", "OwnershipRelease", "Stream", "ClientUpdate", "ClientConnects", "-", "ClientLeaves",
    "RequestServers", "ServerResponse", "StateReply", "ClientState", "WorldValue", "StreamAnnounce",
];

impl Dme {
    pub fn column(&self) -> u8 {
        match self {
            Dme::ServerVersion(_) => 0,
            Dme::Ping(_) => 1,
            Dme::Fragment(_) => 2,
            Dme::FieldUpdate(_) => 3,
            Dme::FullUpdate(_) => 4,
            Dme::StreamEnd(_) => 5,
            Dme::JoinAccept(_) => 9,
            Dme::ObjectFree(_) => 10,
            Dme::RequestOwnership(_) => 11,
            Dme::OwnershipGrant(_) => 12,
            Dme::OwnershipRelease(_) => 13,
            Dme::Stream(..) => 14,
            Dme::ClientUpdate(_) => 15,
            Dme::ClientConnects(_) => 16,
            Dme::ClientLeaves(_) => 18,
            Dme::RequestServers(_) => 19,
            Dme::ServerResponse(_) => 20,
            Dme::StateReply(_) => 21,
            Dme::ClientState(_) => 22,
            Dme::WorldValue(_) => 23,
            Dme::StreamAnnounce(_) => 24,
        }
    }

    fn get(col: u8, r: &mut Rd) -> Result<Dme, Error> {
        Ok(match col {
            0 => Dme::ServerVersion(Str::get(r)?),
            1 => Dme::Ping(Ping::get(r)?),
            2 => {
                let (ty, subtype, length, count, index, id) = (r.u8()?, r.u8()?, r.u16()?, r.u16()?, r.u16()?, r.u8()?);
                let pad9 = Pad::get(r)?;
                let (total, offset) = (i32::get(r)?, i32::get(r)?);
                let piece = r.take(length as usize, "fragment piece")?.to_vec();
                Dme::Fragment(Fragment { ty, subtype, count, index, id, pad9, total, offset, piece })
            }
            3 => {
                let (class, n, index) = (r.u8()?, r.u8()?, r.u16()?);
                let c = schema::class(class).ok_or_else(|| Error(format!("field update: class {class} not registered")))?;
                let mut fields = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    let field = r.u8()?;
                    let f = c.fields.get(field as usize).ok_or_else(|| Error(format!("{}: field {field} not registered", c.name)))?;
                    fields.push(FieldValue { field, data: r.take(f.bytes(), "field data")?.to_vec() });
                }
                Dme::FieldUpdate(FieldUpdate { class, index, fields })
            }
            4 => {
                let head = FullHead::get(r)?;
                let c = schema::class(head.class).ok_or_else(|| Error(format!("full update: class {} not registered", head.class)))?;
                let data = r.take(c.data_bytes(), "full update data")?.to_vec();
                Dme::FullUpdate(FullUpdate { head, data })
            }
            5 => Dme::StreamEnd(r.u8()?),
            9 => Dme::JoinAccept(JoinAccept::get(r)?),
            10 => Dme::ObjectFree(r.u16()?),
            11 => Dme::RequestOwnership(r.u16()?),
            12 => Dme::OwnershipGrant(OwnershipGrant::get(r)?),
            13 => Dme::OwnershipRelease(r.u16()?),
            14 => {
                let h = StreamHead::get(r)?;
                let data = r.take(h.length as usize, "stream data")?.to_vec();
                Dme::Stream(h, data)
            }
            15 => Dme::ClientUpdate(ClientUpdate::get(r)?),
            16 => Dme::ClientConnects(Box::new(ClientConnects::get(r)?)),
            18 => Dme::ClientLeaves(r.u8()?),
            19 => Dme::RequestServers(i32::get(r)?),
            20 => Dme::ServerResponse(ServerResponse::get(r)?),
            21 => Dme::StateReply(StateReply::get(r)?),
            22 => Dme::ClientState(ClientState::get(r)?),
            23 => Dme::WorldValue(i32::get(r)?),
            24 => Dme::StreamAnnounce(StreamAnnounce::get(r)?),
            _ => return Err(Error(format!("DME column {col}: no handler registered"))),
        })
    }

    fn put(&self, w: &mut Vec<u8>) -> Result<(), Error> {
        match self {
            Dme::ServerVersion(s) => s.put(w),
            Dme::Ping(m) => m.put(w),
            Dme::Fragment(f) => {
                w.extend_from_slice(&[f.ty, f.subtype]);
                len16(f.piece.len(), "fragment")?.put(w);
                f.count.put(w);
                f.index.put(w);
                w.push(f.id);
                f.pad9.put(w);
                f.total.put(w);
                f.offset.put(w);
                w.extend_from_slice(&f.piece);
            }
            Dme::FieldUpdate(u) => {
                let c = schema::class(u.class).ok_or_else(|| Error("field update: class".into()))?;
                w.push(u.class);
                w.push(u8::try_from(u.fields.len()).map_err(|_| Error("field update: too many fields".into()))?);
                u.index.put(w);
                for f in &u.fields {
                    let def = c.fields.get(f.field as usize).ok_or_else(|| Error("field update: field".into()))?;
                    if f.data.len() != def.bytes() {
                        return Err(Error(format!("{} field {}: {} bytes, not {}", c.name, f.field, f.data.len(), def.bytes())));
                    }
                    w.push(f.field);
                    w.extend_from_slice(&f.data);
                }
            }
            Dme::FullUpdate(u) => {
                let c = schema::class(u.head.class).ok_or_else(|| Error("full update: class".into()))?;
                if u.data.len() != c.data_bytes() {
                    return Err(Error(format!("{} full update: {} bytes, not {}", c.name, u.data.len(), c.data_bytes())));
                }
                u.head.put(w);
                w.extend_from_slice(&u.data);
            }
            Dme::StreamEnd(s) => w.push(*s),
            Dme::JoinAccept(m) => m.put(w),
            Dme::ObjectFree(i) | Dme::RequestOwnership(i) | Dme::OwnershipRelease(i) => i.put(w),
            Dme::OwnershipGrant(m) => m.put(w),
            Dme::Stream(h, d) => {
                if h.length as usize != d.len() {
                    return Err(Error("stream: length".into()));
                }
                h.put(w);
                w.extend_from_slice(d);
            }
            Dme::ClientUpdate(m) => m.put(w),
            Dme::ClientConnects(m) => m.put(w),
            Dme::ClientLeaves(b) => w.push(*b),
            Dme::RequestServers(v) | Dme::WorldValue(v) => v.put(w),
            Dme::ServerResponse(m) => m.put(w),
            Dme::StateReply(m) => m.put(w),
            Dme::ClientState(m) => m.put(w),
            Dme::StreamAnnounce(m) => m.put(w),
        }
        Ok(())
    }

    pub fn opaque(&self) -> usize {
        match self {
            Dme::Ping(m) => m.opaque(),
            Dme::Fragment(f) => f.pad9.opaque(),
            Dme::FullUpdate(u) => u.head.opaque(),
            Dme::OwnershipGrant(m) => m.opaque(),
            Dme::Stream(h, _) => h.opaque(),
            Dme::ClientUpdate(m) => m.opaque(),
            Dme::ClientConnects(m) => m.opaque(),
            Dme::ClientState(m) => m.opaque(),
            _ => 0,
        }
    }
}

fn len16(n: usize, what: &str) -> Result<u16, Error> {
    u16::try_from(n).map_err(|_| Error(format!("{what}: {n} bytes")))
}

/// One record.
#[derive(Clone, Debug, PartialEq)]
pub enum Record {
    Dme(Dme),
    App(app::Msg),
}

impl Record {
    pub fn opaque(&self) -> usize {
        match self {
            Record::Dme(d) => d.opaque(),
            Record::App(m) => m.opaque(),
        }
    }

    pub fn kind(&self) -> String {
        match self {
            Record::Dme(d) => format!("dme {}", DME_NAMES[d.column() as usize]),
            Record::App(m) => format!("app {}", m.name()),
        }
    }
}

/// A payload's records, every byte consumed (a record running past the end, or a row with no handlers, refused).
pub fn parse(b: &[u8]) -> Result<Vec<Record>, Error> {
    let mut r = Rd::new(b);
    let mut out = Vec::new();
    while r.left() > 0 {
        let (row, col) = (r.u8()?, r.u8()?);
        let rec = match row {
            0 => Record::Dme(Dme::get(col, &mut r)?),
            2 => Record::App(app::Msg::get(col, &mut r)?),
            _ => return Err(Error(format!("record row {row}: not DME's (0) nor the application's (2)"))),
        };
        out.push(rec);
    }
    Ok(out)
}

pub fn write(recs: &[Record], w: &mut Vec<u8>) -> Result<(), Error> {
    for rec in recs {
        match rec {
            Record::Dme(d) => {
                w.extend_from_slice(&[0, d.column()]);
                d.put(w)?;
            }
            Record::App(m) => {
                w.extend_from_slice(&[2, m.id()]);
                m.put(w);
            }
        }
    }
    Ok(())
}
