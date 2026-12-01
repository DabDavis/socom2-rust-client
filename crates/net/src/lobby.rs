//! The LAN lobby's datagrams (lane n7), made from what the front end hands the network: the refresh's
//! broadcast, a host's answer, the info request, a host's game info. All four are unconnected (RT's
//! header with no flags, session or sequence: rt_comm_send_to of DME's `func_00615558`/`func_00621178`),
//! one DME record each.
//!
//! - **The refresh** (`CZLANLobby::RefreshGameList` -> `func_00621EF8` -> `func_00616DA0`, dmelocal.c:1331):
//!   column 19 (RequestServers) with `data_0067B7B0`, NetInitialize's `nSoftwareID` -- zNetDme.cpp:185's
//!   10472 -- to the subnet's broadcast address (`func_00633108`, the second address).
//! - **A host's answer** (RequestServersPacketHandler, dmemessage.c:225): column 20 (ServerResponse), its
//!   port and its address, to the asker.
//! - **The info request** (the asker's DME hands the answer to `cbLANInfoRequest`, which sends
//!   `func_0030CB20`'s LanInfoRequest, app message 26): the host's address word and the value DME gave.
//! - **A host's game info** (`func_0030CA80`, app message 27): `CZLANLobby::GetGameInfo` over the info
//!   `CZLANLobby::CreateGame` made from the menus, `m_1c` and `m_28[3]` the request's two words.
use crate::app::{self, LanGameInfo, LanInfoRequest};
use crate::dme::{Dme, Record, ServerResponse};
use crate::rt::{Body, Datagram, Seal};
use crate::{Error, rt};

/// NetInitialize's `nSoftwareID` (zNetDme.cpp:185): the refresh's word, compared by every host.
pub const SOFTWARE_ID: i32 = 10472;

fn unconnected(recs: Vec<Record>) -> Datagram {
    Datagram { flags: 0, shared: 0, id: 0, seq: 0, seal: Seal::Clear, body: Body::Dme(recs) }
}

fn bytes(d: &Datagram) -> Result<Vec<u8>, Error> {
    // an unconnected datagram is never sealed: no key is asked for
    let s = rt::Session::new(crate::crypt::KeyPair { modulus: [0; 64], private: [0; 64] });
    s.encode(d)
}

/// The refresh's broadcast.
pub fn refresh() -> Result<Vec<u8>, Error> {
    bytes(&unconnected(vec![Record::Dme(Dme::RequestServers(SOFTWARE_ID))]))
}

/// A host's answer to a refresh: its game port and address.
pub fn server_response(port: i32, ip: [u8; 4]) -> Result<Vec<u8>, Error> {
    bytes(&unconnected(vec![Record::Dme(Dme::ServerResponse(ServerResponse { port, ip }))]))
}

/// The info request (`func_0030CB20`): the host's address word, the value.
pub fn info_request(m_0: i32, m_4: i32) -> Result<Vec<u8>, Error> {
    bytes(&unconnected(vec![Record::App(app::Msg::LanInfoRequest(LanInfoRequest { m_0, m_4 }))]))
}

/// A host's game info (`func_0030CA80`).
pub fn game_info(info: LanGameInfo) -> Result<Vec<u8>, Error> {
    bytes(&unconnected(vec![Record::App(app::Msg::LanGameInfo(Box::new(info)))]))
}
