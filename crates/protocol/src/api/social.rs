//! The JSON shapes of friends, presence and party (Task 14 Part C.3), under `/api/v1` (`docs/port/backend.md` §9.3).
//! Players are named by their display name and an id the backend gives; never a login or an email.
use serde::{Deserialize, Serialize};

/// `GameProperties._partyMaxPlayers` (`EXP/Resources/GameProperties.asset`): a party room holds 16.
pub const PARTY_MAX_PLAYERS: usize = 16;

/// Another player, as the social screens show them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Player {
    pub id: u64,
    pub name: String,
    /// The equipped skin, for a party's members only (their characters in the lobby, `PartyMemberInfo.Skin`);
    /// a skin id the data knows, else none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<String>,
}

/// `FriendStatus` (`DEC/FriendStatus.cs`), as far as the screens use it (`FriendDisplayItem.GetStatusText`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Offline,
    /// "In lobby".
    Online,
    /// "In party": `PartyStatus` (the party's code and its players), what "Join" needs.
    Party {
        code: String,
        players: u32,
    },
    /// "Playing {0}": the mode.
    Playing {
        mode: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Friend {
    pub id: u64,
    pub name: String,
    pub status: Status,
    /// Seconds since the last poll (`FriendData.LastLogin`, "Last online: {0} ago"); `None`: never.
    pub last_online: Option<u64>,
}

/// The party's queue, set by the leader's Play (`PartyRoomConnector.StartGame` → `PartyStartGameMultiplayer`):
/// members queue for `mode` when `seq` changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Queue {
    pub mode: String,
    pub seq: u64,
}

/// The party I am in (`PartyInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Party {
    /// The code others join with (the original's party room name, `_partyRoomNameLength` 5 digits).
    pub code: String,
    pub leader: u64,
    /// In the order they joined.
    pub members: Vec<Player>,
    /// The leader's mode (the party room's `C0`, `PartyRoomConnector.OnGameModeChanged`).
    pub mode: String,
    pub queue: Option<Queue>,
}

/// A party invite to me (`PhotonChatMessageType.PartyInvite`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub code: String,
    pub from: Player,
}

/// `GET /social`: everything the friends and party screens show, polled every few seconds (the poll is also the
/// presence: online = polled within the last [`ONLINE_SECONDS`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Social {
    /// `UserFriends.Friends`.
    pub friends: Vec<Friend>,
    /// Friend requests to me (`UserFriends.PendingInvites`, the Invites tab).
    pub requests: Vec<Player>,
    /// Requests I sent (`UserFriends.SentInvites`).
    pub sent: Vec<Player>,
    pub party: Option<Party>,
    /// Party invites to me.
    pub invites: Vec<Invite>,
    /// Players who declined my party invites since the last poll (`PartyInviteDecline`).
    pub declined: Vec<Player>,
}

/// Seconds since the last poll for a player to count as online **(inferred**: the original had Photon Chat's
/// presence; the menus poll every 2 s here).
pub const ONLINE_SECONDS: u64 = 10;

/// `POST /friends/invite`: a friend request by display name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByName {
    pub name: String,
}

/// `POST /friends/{accept,reject,remove}`, `/party/{invite,kick}`: another player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ById {
    pub id: u64,
}

/// `POST /party/{join,decline}`: a party by its code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByCode {
    pub code: String,
}

/// `POST /party/{mode,play}`: the leader's mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByMode {
    pub mode: String,
}
