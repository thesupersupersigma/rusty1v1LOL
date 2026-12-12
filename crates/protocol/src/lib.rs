//! The network protocol of rusty1v1LOL (`docs/port/netcode.md`): engine-free, shared by the
//! server, the Bevy client and headless test clients.
//!
//! - [`ClientMsg`] / [`ServerMsg`]: every message, encoded with postcard ([`encode`], [`decode`]).
//! - [`snapshot`]: world snapshots, full or as a delta against a state the client confirmed.
//! - [`transport`]: the byte pipe a session runs over (in-memory with a network simulator here,
//!   WebSocket in [`ws`] and in the web client).
//! - [`room`]: the authoritative server side, one match; [`session`]: the client side, with
//!   prediction, reconciliation and interpolation. Offline Practice runs both in one process.
#![forbid(unsafe_code)]

pub mod api;
pub mod bot;
#[cfg(not(target_arch = "wasm32"))]
pub mod http;
pub mod lobby;
#[cfg(not(target_arch = "wasm32"))]
pub mod quic;
pub mod record;
pub mod room;
pub mod session;
pub mod snapshot;
pub mod transport;
#[cfg(not(target_arch = "wasm32"))]
pub mod ws;

use rusty1v1_sim::{EntityId, PlayerInput};
use serde::{Deserialize, Serialize};

pub use snapshot::Snapshot;

/// A game connection to `url`, blocking until it is up: `ws://host:port[/ws]`, `wss://host/ws`, or `udp://host:port`
/// (QUIC, [`quic`]). A `?token=` in the address signs in (the WebSocket sends it in its URL, QUIC in its first frame).
#[cfg(not(target_arch = "wasm32"))]
pub fn connect(url: &str) -> Result<Box<dyn transport::Transport>, String> {
    if url.starts_with("udp://") {
        let token = url
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("token=")));
        Ok(Box::new(quic::connect(url, token)?))
    } else {
        Ok(Box::new(ws::connect(url)?))
    }
}

/// Bumped on every change to a message or to anything a message carries (sim state included).
pub const PROTOCOL_VERSION: u16 = 9;
/// Default server port (`rusty1v1-server --bind`).
pub const DEFAULT_PORT: u16 = 9800;
/// Most inputs one [`ClientMsg::Input`] carries (the oldest unconfirmed first).
pub const MAX_INPUTS: usize = 32;
/// Longest player name, in characters, everywhere (name fields, the backend, the lobby): **21**, Super's decision
/// (2026-12-09, play test 5), a deliberate deviation from the original's 12 (`TMP_InputField.m_CharacterLimit: 12`
/// on every name field, `ProfilePanelHandler.TruncateName`; `docs/port/backend.md` §4).
pub const MAX_NAME: usize = 21;
/// Largest message a server accepts from a client, on any transport (a full `Input` is about 1.5 KiB).
pub const MAX_CLIENT_MSG: usize = 16 * 1024;

/// Client to server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClientMsg {
    /// First message: joins the matchmaking queue of `mode` (empty: the server's default mode). The
    /// server answers [`ServerMsg::Queued`] while it looks for opponents, then
    /// [`ServerMsg::Welcome`] when a room starts, or [`ServerMsg::Rejected`]. `skin` is the skin the
    /// player wears, an id of `skins.ron` (the original sends the same string in `ChangeSkinsRPC`);
    /// an id the server does not know becomes the default skin.
    Hello {
        version: u16,
        name: String,
        skin: String,
        mode: String,
        /// The team picked in the lobby (`CanSelectTeamInLobby` modes; since 6).
        team: Option<u8>,
        /// The pickaxe held, an id of `locker.ron` (the original's `EquippedWeaponSkins` player property;
        /// since 7); unknown or empty is the default pickaxe.
        pickaxe: String,
        /// The champion played, an id of `abilities.ron` (the original's `ChampionID` player property; since 9);
        /// unknown or empty is the default champion. The level is the server's (`abilities::DEFAULT_LEVEL`).
        champion: String,
    },
    /// Commands for consecutive ticks starting at `first`: `inputs[i]` is for the step that
    /// starts at world tick `first + i`. Every unconfirmed command is sent again each tick, so a
    /// lost message costs nothing while the next one arrives in time. `PlayerInput::player` is
    /// ignored: the server knows who is talking.
    Input {
        /// Newest snapshot tick the client holds: the server's delta baseline. `None` asks for a
        /// full snapshot.
        ack: Option<u64>,
        first: u64,
        inputs: Vec<PlayerInput>,
    },
    /// Leaving on purpose.
    Bye,
}

/// Server to client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ServerMsg {
    /// Joined. The client builds the same world (`World::new(data, mode, seed)`, the server's
    /// data pack) and waits for the first snapshot.
    Welcome {
        version: u16,
        player: EntityId,
        mode: String,
        seed: u64,
        /// The server's tick when it said hello.
        tick: u64,
    },
    /// Not joined (version, room full, bad name, unknown mode); the server closes the connection.
    Rejected {
        reason: String,
    },
    /// Waiting in the queue: `players` of the `max` a room needs (the original's matchmaking screen
    /// shows them as `players/max`, `LoaderUI.UpdateRoomInfo`). Sent again whenever it changes.
    Queued {
        players: u32,
        max: u32,
    },
    Snapshot(Box<Snapshot>),
}

/// One row of the scoreboard. Players stay listed after leaving (`connected` false).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterEntry {
    pub player: EntityId,
    pub name: String,
    /// The skin id the room accepted for the player (always a known one).
    pub skin: String,
    /// The pickaxe id the room accepted (always a known one; bots hold the default, since 7).
    pub pickaxe: String,
    /// The champion id the room gave the player (since 9); empty for bots, which have none.
    pub champion: String,
    pub kills: u32,
    pub deaths: u32,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProtocolError {
    /// Bytes that are not a message of this protocol version.
    Decode(String),
    /// A delta against a state the client does not hold.
    MissingBaseline(u64),
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode(e) => write!(f, "bad message: {e}"),
            Self::MissingBaseline(t) => write!(f, "delta against tick {t}, which is gone"),
        }
    }
}

impl std::error::Error for ProtocolError {}

pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    postcard::to_stdvec(msg).expect("protocol messages always serialize")
}

/// Decodes one whole message; trailing bytes are an error.
pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, ProtocolError> {
    match postcard::take_from_bytes(bytes) {
        Ok((msg, [])) => Ok(msg),
        Ok((_, rest)) => Err(ProtocolError::Decode(format!(
            "{} trailing bytes",
            rest.len()
        ))),
        Err(e) => Err(ProtocolError::Decode(e.to_string())),
    }
}

/// A name as the server keeps it: trimmed, control characters dropped, at most [`MAX_NAME`]
/// characters; `None` if nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let s: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME)
        .collect();
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_sim::data::building::BuildingType;

    #[test]
    fn messages_round_trip() {
        let input = PlayerInput {
            player: 1,
            move_x: -0.5,
            move_y: 1.0,
            yaw: 2.5,
            pitch: -0.3,
            jump: true,
            build: Some(BuildingType::Ramp),
            edit: Some(493),
            slot: Some(3),
            ..PlayerInput::default()
        };
        let msgs = [
            ClientMsg::Hello {
                version: PROTOCOL_VERSION,
                name: "Super".into(),
                skin: "lol.1v1.playerskins.pack.quick.cyber".into(),
                mode: "1v1".into(),
                team: Some(2),
                pickaxe: "lol.1v1.weaponskins.melee.pickaxe.fang".into(),
                champion: "lol.1v1.champions.fang".into(),
            },
            ClientMsg::Input {
                ack: Some(77),
                first: 80,
                inputs: vec![input; 3],
            },
            ClientMsg::Input {
                ack: None,
                first: 0,
                inputs: vec![],
            },
            ClientMsg::Bye,
        ];
        for m in msgs {
            assert_eq!(decode::<ClientMsg>(&encode(&m)).unwrap(), m);
        }
        let s = ServerMsg::Welcome {
            version: PROTOCOL_VERSION,
            player: 0,
            mode: "1v1".into(),
            seed: 9,
            tick: 1234,
        };
        assert_eq!(decode::<ServerMsg>(&encode(&s)).unwrap(), s);
        let q = ServerMsg::Queued { players: 1, max: 2 };
        assert_eq!(decode::<ServerMsg>(&encode(&q)).unwrap(), q);
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        // Fuzz-ish: every prefix of real messages, and pseudo-random bytes.
        let full = encode(&ClientMsg::Input {
            ack: Some(5),
            first: 6,
            inputs: vec![PlayerInput::default(); 4],
        });
        for n in 0..full.len() {
            assert!(decode::<ClientMsg>(&full[..n]).is_err(), "prefix {n}");
        }
        let mut extra = full.clone();
        extra.push(0);
        assert!(decode::<ClientMsg>(&extra).is_err());
        let mut x = 0x2545_f491_4f6c_dd1du64;
        for len in 0..400 {
            let bytes: Vec<u8> = (0..len)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    x as u8
                })
                .collect();
            let _ = decode::<ClientMsg>(&bytes);
            let _ = decode::<ServerMsg>(&bytes);
        }
    }

    /// QUIC sends these as datagrams by their first byte (`quic::droppable`): the variant order is pinned here.
    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
    fn droppable_messages_are_recognised() {
        let input = encode(&ClientMsg::Input {
            ack: None,
            first: 0,
            inputs: vec![PlayerInput::default(); MAX_INPUTS],
        });
        assert_eq!(input[0], 1);
        assert!(
            input.len() < MAX_CLIENT_MSG / 4,
            "a full Input is {} bytes",
            input.len()
        );
        let data = rusty1v1_data::DataPack::load_dir(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original"),
        )
        .unwrap();
        let w = rusty1v1_sim::World::new(&data, "1v1", 0).unwrap();
        let snap = encode(&ServerMsg::Snapshot(Box::new(Snapshot::of(
            &w.state(),
            None,
        ))));
        assert_eq!(snap[0], 3);
        let hello = encode(&ClientMsg::Bye);
        assert_ne!(hello[0], 1);
        let q = encode(&ServerMsg::Queued { players: 1, max: 2 });
        assert_ne!(q[0], 3);
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  Su\u{7}per \n").as_deref(), Some("Super"));
        assert_eq!(clean_name(" \t "), None);
        assert_eq!(clean_name(&"x".repeat(100)).unwrap().len(), MAX_NAME);
    }
}
