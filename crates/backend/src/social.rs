//! Friends, presence and party (Task 14 Part C.3, `docs/port/backend.md` §9.3), in place of the original's
//! `friends/*` cloud functions and Photon Chat (presence, invites) and party rooms (`DEC/FriendsManager.cs`,
//! `DEC/PartyRoomConnector.cs`). Friends are found by display name only. Live things are polled: `GET /social`
//! every few seconds is the whole state and also the player's presence. The party's queue is read by the game
//! server when a member's game connection comes in ([`queued`]), so the lobby can keep the party together.
use crate::{error, json, parse, Account, Backend, Reply, Request};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use rusty1v1_data::modes::ModeInfo;
use rusty1v1_protocol::api::social::{
    ByCode, ById, ByMode, ByName, Friend, Friendly, Invite, Party, Player, Queue, Social, Status,
    ONLINE_SECONDS, PARTY_MAX_PLAYERS,
};
use rusty1v1_protocol::api::PlayerResult;

/// This feature's tables, applied after the core ones (`db::migrate`); never edit a released one.
pub const MIGRATIONS: &[(&str, &str)] = &[
    (
        "0301_social",
        "CREATE TABLE friends (
        account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        friend  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        PRIMARY KEY (account, friend)
    );
    CREATE TABLE friend_requests (
        sender   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        receiver INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        PRIMARY KEY (sender, receiver)
    );
    -- The last poll: presence (online = polled lately) and 'Playing {mode}'.
    CREATE TABLE presence (
        account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        seen    INTEGER NOT NULL,
        playing TEXT
    );
    CREATE TABLE parties (
        id         INTEGER PRIMARY KEY,
        code       TEXT NOT NULL UNIQUE,
        leader     INTEGER NOT NULL,
        mode       TEXT NOT NULL DEFAULT '',
        -- The leader's Play: the mode, a counter members follow, and the members then.
        queue      TEXT,
        queue_seq  INTEGER NOT NULL DEFAULT 0,
        queue_size INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE party_members (
        account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        party   INTEGER NOT NULL REFERENCES parties(id) ON DELETE CASCADE,
        joined  INTEGER NOT NULL
    );
    CREATE TABLE party_invites (
        party    INTEGER NOT NULL REFERENCES parties(id) ON DELETE CASCADE,
        account  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        sender   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        declined INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (party, account)
    );",
    ),
    (
        // Task 20: the party room's `friendly`, `weaponLevel`, `armorLevel`, `champLevel` (`PartyInfo`: off, 10s).
        "0302_friendly",
        "ALTER TABLE parties ADD COLUMN friendly INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE parties ADD COLUMN weapon_level INTEGER NOT NULL DEFAULT 10;
     ALTER TABLE parties ADD COLUMN armor_level INTEGER NOT NULL DEFAULT 10;
     ALTER TABLE parties ADD COLUMN champ_level INTEGER NOT NULL DEFAULT 10;",
    ),
];

/// `FriendsSettings.MaxFriends` is remote config (`GeneralConfigV6.friends_settings`), not on disk **(inferred)**.
pub const MAX_FRIENDS: usize = 100;

/// `GameProperties._defaultPlayerName`: a friend without a name (`FriendsManager.FetchFriendsData`).
const NO_NAME: &str = "No Name";

// The original's messages (`FriendsManager` #InitialScene, `PartyPopup`, `PartyRoomConnector`, English tables).
const INVALID_ID: &str = "Invalid friend ID";
const REQUEST_SENT: &str = "Friend request sent";
const HAS_INVITE: &str = "You already have an invite from this player";
const ALREADY_FRIENDS: &str = "You are already friends";
const SELF: &str = "Can't add yourself to your friends list";
const MAX: &str = "Friends amount limit reached";
const NO_PARTY: &str = "No such party";
const PARTY_FULL: &str = "Party is full";
const TOO_MANY: &str = "Too many players!";
const NOT_ENOUGH: &str = "Not enough players!";

type Res = Result<(), Reply>;

fn db_err(e: rusqlite::Error) -> Reply {
    error(500, &e.to_string())
}

/// Answers the requests that are this feature's (`None`: not ours).
pub fn route(b: &Backend, me: &Account, req: &Request) -> Option<Reply> {
    let ours = req.path == "/social"
        || req.path.starts_with("/friends/")
        || req.path.starts_with("/party/");
    if !ours {
        return None;
    }
    let mut db = b.db();
    let now = crate::db::now();
    let me = me.id;
    let tx = match db.transaction() {
        Ok(t) => t,
        Err(e) => return Some(db_err(e)),
    };
    let r = (|| -> Res {
        // Any of these requests is the player being here; the poll also says what they play.
        tx.execute(
            "INSERT INTO presence (account, seen) VALUES (?1, ?2)
             ON CONFLICT (account) DO UPDATE SET seen = excluded.seen",
            params![me, now],
        )
        .map_err(db_err)?;
        let body = req.body;
        match (req.method, req.path) {
            ("GET", "/social") => {
                let playing = crate::query_value(req.query, "playing").filter(|m| !m.is_empty());
                tx.execute(
                    "UPDATE presence SET playing = ?1 WHERE account = ?2",
                    params![playing, me],
                )
                .map_err(db_err)?;
                tidy(&tx, now).map_err(db_err)
            }
            ("POST", "/friends/invite") => invite_friend(&tx, me, &parse::<ByName>(body)?.name),
            ("POST", "/friends/accept") => accept(&tx, me, parse::<ById>(body)?.id),
            ("POST", "/friends/reject") => reject(&tx, me, parse::<ById>(body)?.id),
            ("POST", "/friends/remove") => remove(&tx, me, parse::<ById>(body)?.id),
            ("POST", "/party/create") => create(&tx, me, &parse::<ByMode>(body)?.mode).map(drop),
            ("POST", "/party/join") => join(&tx, me, &parse::<ByCode>(body)?.code),
            ("POST", "/party/leave") => leave(&tx, me).map_err(db_err),
            ("POST", "/party/kick") => kick(&tx, me, parse::<ById>(body)?.id),
            ("POST", "/party/invite") => invite_to_party(&tx, me, parse::<ById>(body)?.id),
            ("POST", "/party/decline") => {
                let code = parse::<ByCode>(body)?.code;
                tx.execute(
                    "UPDATE party_invites SET declined = 1
                     WHERE account = ?1 AND party = (SELECT id FROM parties WHERE code = ?2)",
                    params![me, code],
                )
                .map(drop)
                .map_err(db_err)
            }
            ("POST", "/party/mode") => {
                let mode = parse::<ByMode>(body)?.mode;
                let p = led(&tx, me)?;
                tx.execute(
                    "UPDATE parties SET mode = ?1 WHERE id = ?2",
                    params![mode, p],
                )
                .map(drop)
                .map_err(db_err)
            }
            // `PartyFriendlyBattleUI`: only the room's master may change them (`interactable = isMaster`); the
            // values are clamped here whatever the client sent.
            ("POST", "/party/friendly") => {
                let f = parse::<Friendly>(body)?.clamped();
                let p = led(&tx, me)?;
                tx.execute(
                    "UPDATE parties SET friendly = ?1, weapon_level = ?2, armor_level = ?3, champ_level = ?4
                     WHERE id = ?5",
                    params![f.on, f.weapon, f.armor, f.champion, p],
                )
                .map(drop)
                .map_err(db_err)
            }
            ("POST", "/party/play") => play(&tx, b, me, &parse::<ByMode>(body)?.mode),
            ("POST", "/party/cancel") => {
                let p = led(&tx, me)?;
                tx.execute("UPDATE parties SET queue = NULL WHERE id = ?1", [p])
                    .map(drop)
                    .map_err(db_err)
            }
            _ => Err(error(404, "no such endpoint")),
        }
    })();
    let r = r.and_then(|()| {
        let mut v = view(&tx, me, now, req.method == "GET").map_err(db_err)?;
        // Checked on the way in (`PUT /me/profile`) and again on the way out: only skins the data knows.
        for m in v.party.iter_mut().flat_map(|p| &mut p.members) {
            m.skin = m.skin.take().filter(|s| b.data.skins.find(s).is_some());
        }
        tx.commit().map_err(db_err)?;
        Ok(v)
    });
    Some(match r {
        Ok(v) => json(200, &v),
        Err(e) => e,
    })
}

/// A signed-in player's decided match of a mode that counts, in the game server's transaction (`Backend::record`).
pub fn on_result(_tx: &Transaction, _mode: &ModeInfo, _r: &PlayerResult) -> rusqlite::Result<()> {
    Ok(())
}

/// The party `account` queues with, as the game server sees a new game connection: (party, members the lobby
/// waits for) while the party's leader has pressed Play (`PartyGameConnector`: the party goes into one room).
pub fn queued(b: &Backend, account: u64) -> Option<(u64, usize)> {
    b.db()
        .query_row(
            "SELECT p.id, p.queue_size FROM party_members m JOIN parties p ON p.id = m.party
             WHERE m.account = ?1 AND p.queue IS NOT NULL",
            [account],
            |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)),
        )
        .ok()
}

/// The champion level of `account`'s queued party's friendly battle, if it is one (`PhotonUtils.
/// GetCustomChampionLevel`: the game room's `friendly` and `champLevel`, copied from the party's when the leader
/// starts the game, `PartyGameConnector.cs:139-171`). The lobby applies it in custom games only
/// (`PhotonUtils.IsFriendlyBattle`).
pub fn friendly(b: &Backend, account: u64) -> Option<u8> {
    b.db()
        .query_row(
            "SELECT p.champ_level FROM party_members m JOIN parties p ON p.id = m.party
             WHERE m.account = ?1 AND p.queue IS NOT NULL AND p.friendly = 1",
            [account],
            |r| r.get(0),
        )
        .ok()
}

/// Members not seen for [`ONLINE_SECONDS`] leave their party (a Photon party room is left on disconnect,
/// `PartyRoomConnector.OnDisconnected`); empty parties close and a party whose leader left gets the member who
/// joined first (the room's next master client, **inferred**).
pub(crate) fn tidy(db: &Connection, now: u64) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM party_members WHERE account NOT IN (SELECT account FROM presence WHERE seen >= ?1)",
        [now.saturating_sub(ONLINE_SECONDS)],
    )?;
    db.execute_batch(
        "DELETE FROM parties WHERE id NOT IN (SELECT party FROM party_members);
         UPDATE parties SET leader = (SELECT account FROM party_members WHERE party = parties.id ORDER BY joined LIMIT 1)
         WHERE leader NOT IN (SELECT account FROM party_members WHERE party = parties.id);",
    )
}

fn exists(db: &Connection, sql: &str, a: u64, b: u64) -> Result<bool, Reply> {
    db.query_row(sql, params![a, b], |r| r.get(0))
        .map_err(db_err)
}

fn friends_count(db: &Connection, me: u64) -> Result<usize, Reply> {
    db.query_row(
        "SELECT COUNT(*) FROM friends WHERE account = ?1",
        [me],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n as usize)
    .map_err(db_err)
}

const IS_FRIEND: &str = "SELECT EXISTS (SELECT 1 FROM friends WHERE account = ?1 AND friend = ?2)";
const IS_REQUEST: &str =
    "SELECT EXISTS (SELECT 1 FROM friend_requests WHERE sender = ?1 AND receiver = ?2)";

/// `FriendsManager.SendFriendInvite` (`DEC/FriendsManager.cs:408-445`), by display name instead of a user id.
fn invite_friend(db: &Connection, me: u64, name: &str) -> Res {
    let to: Option<u64> = db
        .query_row(
            "SELECT id FROM accounts WHERE name = ?1",
            [name.trim()],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;
    let Some(to) = to.filter(|_| !name.trim().is_empty()) else {
        return Err(error(404, INVALID_ID));
    };
    if to == me {
        return Err(error(400, SELF));
    }
    if exists(db, IS_REQUEST, me, to)? {
        return Err(error(409, REQUEST_SENT));
    }
    if exists(db, IS_REQUEST, to, me)? {
        return Err(error(409, HAS_INVITE));
    }
    if exists(db, IS_FRIEND, me, to)? {
        return Err(error(409, ALREADY_FRIENDS));
    }
    if friends_count(db, me)? >= MAX_FRIENDS {
        return Err(error(409, MAX));
    }
    db.execute(
        "INSERT INTO friend_requests (sender, receiver) VALUES (?1, ?2)",
        params![me, to],
    )
    .map(drop)
    .map_err(db_err)
}

/// `FriendsManager.AcceptInvite` (`:480-506`): both become friends.
fn accept(db: &Connection, me: u64, from: u64) -> Res {
    if !exists(db, IS_REQUEST, from, me)? {
        return Err(error(404, INVALID_ID));
    }
    if friends_count(db, me)? >= MAX_FRIENDS {
        return Err(error(409, MAX));
    }
    db.execute(
        "DELETE FROM friend_requests WHERE (sender = ?1 AND receiver = ?2) OR (sender = ?2 AND receiver = ?1)",
        params![from, me],
    )
    .map_err(db_err)?;
    db.execute(
        "INSERT OR IGNORE INTO friends (account, friend) VALUES (?1, ?2), (?2, ?1)",
        params![me, from],
    )
    .map(drop)
    .map_err(db_err)
}

/// `FriendsManager.RejectInvite` (`:508-523`).
fn reject(db: &Connection, me: u64, from: u64) -> Res {
    let n = db
        .execute(
            "DELETE FROM friend_requests WHERE sender = ?1 AND receiver = ?2",
            params![from, me],
        )
        .map_err(db_err)?;
    if n == 0 {
        return Err(error(404, INVALID_ID));
    }
    Ok(())
}

/// `FriendsManager.RemoveFriend` (`:525-544`): gone for both.
fn remove(db: &Connection, me: u64, friend: u64) -> Res {
    let n = db
        .execute(
            "DELETE FROM friends WHERE (account = ?1 AND friend = ?2) OR (account = ?2 AND friend = ?1)",
            params![me, friend],
        )
        .map_err(db_err)?;
    if n == 0 {
        return Err(error(404, INVALID_ID));
    }
    Ok(())
}

fn party_of(db: &Connection, me: u64) -> Result<Option<u64>, Reply> {
    db.query_row(
        "SELECT party FROM party_members WHERE account = ?1",
        [me],
        |r| r.get(0),
    )
    .optional()
    .map_err(db_err)
}

/// My party, if I lead it (only the leader changes the mode, plays and kicks: `PartyInfo.IsPartyLeader`).
fn led(db: &Connection, me: u64) -> Result<u64, Reply> {
    db.query_row("SELECT id FROM parties WHERE leader = ?1", [me], |r| {
        r.get(0)
    })
    .optional()
    .map_err(db_err)?
    .ok_or_else(|| error(403, "only the party leader can do that"))
}

fn members(db: &Connection, party: u64) -> Result<usize, Reply> {
    db.query_row(
        "SELECT COUNT(*) FROM party_members WHERE party = ?1",
        [party],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n as usize)
    .map_err(db_err)
}

fn add_member(db: &Connection, party: u64, me: u64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO party_members (account, party, joined)
         VALUES (?1, ?2, (SELECT COALESCE(MAX(joined), 0) + 1 FROM party_members))",
        params![me, party],
    )?;
    db.execute(
        "DELETE FROM party_invites WHERE account = ?1 AND party = ?2",
        params![me, party],
    )
    .map(drop)
}

/// "Create party" (`PartyRoomConnector.CreateParty`): a new party with me as its leader, its code five digits
/// like the original's room names (`PhotonUtils.GenerateRandomRoomName`, `_partyRoomNameLength` 5).
fn create(db: &Connection, me: u64, mode: &str) -> Result<u64, Reply> {
    leave(db, me).map_err(db_err)?;
    let mut bytes = [0u8; 4];
    let code = loop {
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
            .map_err(|_| error(500, "no randomness"))?;
        let code = format!("{:05}", u32::from_le_bytes(bytes) % 100_000);
        let taken: bool = db
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM parties WHERE code = ?1)",
                [&code],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if !taken {
            break code;
        }
    };
    db.execute(
        "INSERT INTO parties (code, leader, mode) VALUES (?1, ?2, ?3)",
        params![code, me, mode],
    )
    .map_err(db_err)?;
    let id = db.last_insert_rowid() as u64;
    add_member(db, id, me).map_err(db_err)?;
    Ok(id)
}

/// "Join with code" / a friend's "Join" / an accepted invite (`PartyRoomConnector.JoinParty`, the room's
/// `MaxPlayers` = `_partyMaxPlayers`; `PartyPopup`: "No such party", "Party is full").
fn join(db: &Connection, me: u64, code: &str) -> Res {
    let party: Option<u64> = db
        .query_row(
            "SELECT id FROM parties WHERE code = ?1",
            [code.trim()],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;
    let Some(party) = party else {
        return Err(error(404, NO_PARTY));
    };
    if party_of(db, me)? == Some(party) {
        return Ok(());
    }
    if members(db, party)? >= PARTY_MAX_PLAYERS {
        return Err(error(409, PARTY_FULL));
    }
    leave(db, me).map_err(db_err)?;
    add_member(db, party, me).map_err(db_err)
}

/// "Leave" (`PartyRoomConnector.LeaveParty`); the party closes when empty, or gets a new leader.
fn leave(db: &Connection, me: u64) -> rusqlite::Result<()> {
    db.execute("DELETE FROM party_members WHERE account = ?1", [me])?;
    tidy(db, 0)
}

/// "KICK" on a member (`PlayerPressedUiManager` → `PartyRoomConnector.KickPlayer`, leader only).
fn kick(db: &Connection, me: u64, id: u64) -> Res {
    let p = led(db, me)?;
    if id == me || party_of(db, id)? != Some(p) {
        return Err(error(404, "not in your party"));
    }
    leave(db, id).map_err(db_err)
}

/// A friend's "Invite" (`FriendsManager.InviteToParty`, `:591-609`): makes a party first when I have none; the
/// party must have room. The invited side accepts only invites from friends (`OnPartyInviteReceived`).
fn invite_to_party(db: &Connection, me: u64, id: u64) -> Res {
    if !exists(db, IS_FRIEND, me, id)? {
        return Err(error(404, INVALID_ID));
    }
    let party = match party_of(db, me)? {
        Some(p) => p,
        None => create(db, me, "")?,
    };
    if members(db, party)? >= PARTY_MAX_PLAYERS {
        return Err(error(409, PARTY_FULL));
    }
    db.execute(
        "INSERT OR REPLACE INTO party_invites (party, account, sender) VALUES (?1, ?2, ?3)",
        params![party, id, me],
    )
    .map(drop)
    .map_err(db_err)
}

/// The leader's Play (`PartyRoomConnector.HandlePartyPlayButton`, `:250-283`, then `StartGame`): the party's size
/// must suit the mode (`MaxPlayersForParty`; a custom game needs `MinPlayers` to `MaxPlayers`). Offline modes are
/// played alone here (the original's private party room for them is left out).
fn play(db: &Connection, b: &Backend, me: u64, mode: &str) -> Res {
    let p = led(db, me)?;
    let m = b
        .data
        .modes
        .mode(mode)
        .ok_or_else(|| error(400, &format!("no mode {mode:?}")))?;
    if m.is_offline {
        return Err(error(400, &format!("{mode} is played offline")));
    }
    let size = members(db, p)?;
    let too_many = if m.is_custom_game {
        size > m.max_players as usize
    } else {
        size > m.max_players_for_party.max(0) as usize
    };
    if too_many {
        return Err(error(409, TOO_MANY));
    }
    if m.is_custom_game && size < m.min_players as usize {
        return Err(error(409, NOT_ENOUGH));
    }
    db.execute(
        "UPDATE parties SET mode = ?1, queue = ?1, queue_seq = queue_seq + 1, queue_size = ?2 WHERE id = ?3",
        params![mode, size as i64, p],
    )
    .map(drop)
    .map_err(db_err)
}

fn player(id: u64, name: Option<String>) -> Player {
    Player {
        id,
        name: name.unwrap_or_else(|| NO_NAME.to_owned()),
        skin: None,
    }
}

/// Everything `me` sees (`GET /social`); `drain`: the declined invites are shown once.
fn view(db: &Connection, me: u64, now: u64, drain: bool) -> rusqlite::Result<Social> {
    let mut s = Social::default();
    let online = |seen: Option<u64>| seen.is_some_and(|t| t + ONLINE_SECONDS >= now);
    let mut q = db.prepare(
        "SELECT a.id, a.name, p.seen, p.playing, x.code,
                (SELECT COUNT(*) FROM party_members WHERE party = x.id)
         FROM friends f JOIN accounts a ON a.id = f.friend
         LEFT JOIN presence p ON p.account = a.id
         LEFT JOIN party_members m ON m.account = a.id
         LEFT JOIN parties x ON x.id = m.party
         WHERE f.account = ?1",
    )?;
    s.friends = q
        .query_map([me], |r| {
            let seen: Option<u64> = r.get(2)?;
            let playing: Option<String> = r.get(3)?;
            let code: Option<String> = r.get(4)?;
            let status = match (online(seen), playing, code) {
                (false, _, _) => Status::Offline,
                (true, Some(mode), _) => Status::Playing { mode },
                (true, None, Some(code)) => Status::Party {
                    code,
                    players: r.get::<_, i64>(5)? as u32,
                },
                (true, None, None) => Status::Online,
            };
            Ok(Friend {
                id: r.get(0)?,
                name: r
                    .get::<_, Option<String>>(1)?
                    .unwrap_or_else(|| NO_NAME.into()),
                status,
                last_online: seen.map(|t| now.saturating_sub(t)),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    // `FriendsScreen.InitList`: online first, then by last login.
    s.friends.sort_by_key(|f| {
        (
            f.status == Status::Offline,
            f.last_online.unwrap_or(u64::MAX),
        )
    });
    let players = |sql: &str| -> rusqlite::Result<Vec<Player>> {
        db.prepare(sql)?
            .query_map([me], |r| Ok(player(r.get(0)?, r.get(1)?)))?
            .collect()
    };
    s.requests = players(
        "SELECT a.id, a.name FROM friend_requests r JOIN accounts a ON a.id = r.sender WHERE r.receiver = ?1",
    )?;
    s.sent = players(
        "SELECT a.id, a.name FROM friend_requests r JOIN accounts a ON a.id = r.receiver WHERE r.sender = ?1",
    )?;
    s.declined = players(
        "SELECT a.id, a.name FROM party_invites i JOIN accounts a ON a.id = i.account
         WHERE i.sender = ?1 AND i.declined = 1",
    )?;
    if drain {
        db.execute(
            "DELETE FROM party_invites WHERE sender = ?1 AND declined = 1",
            [me],
        )?;
    }
    s.invites = db
        .prepare(
            "SELECT x.code, a.id, a.name FROM party_invites i JOIN parties x ON x.id = i.party
             JOIN accounts a ON a.id = i.sender WHERE i.account = ?1 AND i.declined = 0",
        )?
        .query_map([me], |r| {
            Ok(Invite {
                code: r.get(0)?,
                from: player(r.get(1)?, r.get(2)?),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let party = db
        .query_row(
            "SELECT x.id, x.code, x.leader, x.mode, x.queue, x.queue_seq,
                    x.friendly, x.weapon_level, x.armor_level, x.champ_level
             FROM party_members m JOIN parties x ON x.id = m.party WHERE m.account = ?1",
            [me],
            |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    Party {
                        code: r.get(1)?,
                        leader: r.get(2)?,
                        members: Vec::new(),
                        mode: r.get(3)?,
                        queue: r
                            .get::<_, Option<String>>(4)?
                            .map(|mode| -> rusqlite::Result<Queue> {
                                Ok(Queue {
                                    mode,
                                    seq: r.get(5)?,
                                })
                            })
                            .transpose()?,
                        friendly: Friendly {
                            on: r.get(6)?,
                            weapon: r.get(7)?,
                            armor: r.get(8)?,
                            champion: r.get(9)?,
                        },
                    },
                ))
            },
        )
        .optional()?;
    if let Some((id, mut p)) = party {
        p.members = db
            .prepare(
                "SELECT a.id, a.name, json_extract(a.cosmetics, '$.skin') FROM party_members m
                 JOIN accounts a ON a.id = m.account WHERE m.party = ?1 ORDER BY m.joined",
            )?
            .query_map([id], |r| {
                Ok(Player {
                    skin: r.get::<_, Option<String>>(2).ok().flatten(),
                    ..player(r.get(0)?, r.get(1)?)
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        s.party = Some(p);
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use crate::tests::{call, dev, guest};
    use crate::{Backend, Request};

    /// `GET /social?<query>`.
    fn poll(b: &Backend, token: &str, query: &str) -> serde_json::Value {
        let auth = format!("Bearer {token}");
        let header = |n: &str| {
            if n == "authorization" {
                auth.clone()
            } else {
                String::new()
            }
        };
        let (s, text) = b.handle(&Request {
            method: "GET",
            path: "/social",
            query,
            header: &header,
            body: b"",
        });
        assert_eq!(s, 200, "{text}");
        serde_json::from_str(&text).unwrap()
    }

    fn named(b: &Backend, name: &str) -> (String, u64) {
        let t = guest(b);
        let (s, v) = call(b, &t, "PUT", "/me/name", &format!(r#"{{"name":"{name}"}}"#));
        assert_eq!(s, 200, "{v}");
        (t, v["id"].as_u64().unwrap())
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn friends_by_display_name() {
        let b = dev("social_friends");
        let (a, a_id) = named(&b, "Alpha");
        let (z, z_id) = named(&b, "Zulu");
        let req = |t: &str, path: &str, body: &str| call(&b, t, "POST", path, body);
        assert_eq!(req(&a, "/friends/invite", r#"{"name":"Nobody"}"#).0, 404);
        assert_eq!(req(&a, "/friends/invite", r#"{"name":"alpha"}"#).0, 400);
        let (s, v) = req(&a, "/friends/invite", r#"{"name":"zulu"}"#);
        assert_eq!((s, v["sent"][0]["name"].as_str()), (200, Some("Zulu")));
        let (s, v) = req(&a, "/friends/invite", r#"{"name":"Zulu"}"#);
        assert_eq!((s, v["error"].as_str()), (409, Some("Friend request sent")));
        assert_eq!(req(&z, "/friends/invite", r#"{"name":"Alpha"}"#).0, 409);
        // Zulu sees the request with Alpha's name and nothing else about Alpha.
        let (_, v) = call(&b, &z, "GET", "/social", "");
        assert_eq!(
            v["requests"][0],
            serde_json::json!({"id": a_id, "name": "Alpha"})
        );
        assert!(!v.to_string().contains("guest:"), "{v}");
        let (s, v) = req(&z, "/friends/accept", &format!(r#"{{"id":{a_id}}}"#));
        assert_eq!(s, 200, "{v}");
        assert_eq!(v["friends"][0]["name"], "Alpha");
        assert_eq!(v["friends"][0]["status"], "Online", "Alpha just asked");
        assert_eq!(req(&a, "/friends/invite", r#"{"name":"Zulu"}"#).0, 409);
        // Removing is for both.
        let (s, v) = req(&a, "/friends/remove", &format!(r#"{{"id":{z_id}}}"#));
        assert_eq!((s, v["friends"].as_array().unwrap().len()), (200, 0));
        let (_, v) = call(&b, &z, "GET", "/social", "");
        assert_eq!(v["friends"].as_array().unwrap().len(), 0);
        // A rejected request is gone.
        req(&a, "/friends/invite", r#"{"name":"Zulu"}"#);
        assert_eq!(
            req(&z, "/friends/reject", &format!(r#"{{"id":{a_id}}}"#)).0,
            200
        );
        assert_eq!(
            req(&z, "/friends/accept", &format!(r#"{{"id":{a_id}}}"#)).0,
            404
        );
    }

    fn befriend(b: &Backend, a: &str, z: &str, z_name: &str, a_id: u64) {
        call(
            b,
            a,
            "POST",
            "/friends/invite",
            &format!(r#"{{"name":"{z_name}"}}"#),
        );
        let (s, v) = call(
            b,
            z,
            "POST",
            "/friends/accept",
            &format!(r#"{{"id":{a_id}}}"#),
        );
        assert_eq!(s, 200, "{v}");
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn a_party_invites_joins_plays_and_kicks() {
        let b = dev("social_party");
        let (a, a_id) = named(&b, "Alpha");
        let (z, z_id) = named(&b, "Zulu");
        let (x, x_id) = named(&b, "Xray");
        befriend(&b, &a, &z, "Zulu", a_id);
        // Only friends are invited; inviting without a party makes one.
        assert_eq!(
            call(
                &b,
                &a,
                "POST",
                "/party/invite",
                &format!(r#"{{"id":{x_id}}}"#)
            )
            .0,
            404
        );
        let (s, v) = call(
            &b,
            &a,
            "POST",
            "/party/invite",
            &format!(r#"{{"id":{z_id}}}"#),
        );
        assert_eq!(s, 200, "{v}");
        let code = v["party"]["code"].as_str().unwrap().to_owned();
        assert_eq!(code.len(), 5);
        let (_, v) = call(&b, &z, "GET", "/social", "");
        assert_eq!(v["invites"][0]["code"], code.as_str());
        assert_eq!(v["invites"][0]["from"]["name"], "Alpha");
        assert_eq!(
            call(&b, &z, "POST", "/party/join", r#"{"code":"x"}"#).0,
            404
        );
        let (s, v) = call(
            &b,
            &z,
            "POST",
            "/party/join",
            &format!(r#"{{"code":"{code}"}}"#),
        );
        assert_eq!(s, 200, "{v}");
        assert_eq!(v["party"]["members"].as_array().unwrap().len(), 2);
        // The members' skins, for their characters in the lobby: a known one is shown, an unknown one (left in
        // the database by older data) is not, and nobody else's list carries skins.
        let skin = "lol.1v1.playerskins.pack.quick.cyber";
        call(
            &b,
            &a,
            "PUT",
            "/me/profile",
            &format!(r#"{{"cosmetics":{{"skin":"{skin}"}},"settings":null}}"#),
        );
        b.db()
            .execute(
                r#"UPDATE accounts SET cosmetics = '{"skin":"gone.skin"}' WHERE id = ?1"#,
                [z_id],
            )
            .unwrap();
        let (_, v) = call(&b, &z, "GET", "/social", "");
        assert_eq!(v["party"]["members"][0]["skin"], skin);
        assert!(v["party"]["members"][1].get("skin").is_none(), "{v}");
        assert!(v["friends"][0].get("skin").is_none(), "{v}");
        assert_eq!(v["invites"].as_array().unwrap().len(), 0);
        // Alpha sees Zulu in the party.
        let (_, v) = call(&b, &a, "GET", "/social", "");
        assert_eq!(v["friends"][0]["status"]["Party"]["players"], 2, "{v}");
        // Only the leader plays; the size must suit the mode.
        assert_eq!(
            call(&b, &z, "POST", "/party/play", r#"{"mode":"2v2"}"#).0,
            403
        );
        let (s, v) = call(
            &b,
            &a,
            "POST",
            "/party/play",
            r#"{"mode":"1v1_Competitive"}"#,
        );
        assert_eq!((s, v["error"].as_str()), (409, Some("Too many players!")));
        assert_eq!(
            call(&b, &a, "POST", "/party/play", r#"{"mode":"Practice"}"#).0,
            400
        );
        assert_eq!(super::queued(&b, z_id), None);
        let (s, v) = call(&b, &a, "POST", "/party/play", r#"{"mode":"2v2"}"#);
        assert_eq!(s, 200, "{v}");
        assert_eq!(
            v["party"]["queue"],
            serde_json::json!({"mode": "2v2", "seq": 1})
        );
        let (party, size) = super::queued(&b, z_id).unwrap();
        assert_eq!((super::queued(&b, a_id), size), (Some((party, 2)), 2));
        assert_eq!(super::queued(&b, x_id), None);
        // The friendly battle (`PartyFriendlyBattleUI`): off and 10s at first (`PartyInfo`), the leader's alone
        // to change, clamped (weapon and armour 1..50, champion 0..10), and the game server's only while queued.
        let off = serde_json::json!({"on": false, "weapon": 10, "armor": 10, "champion": 10});
        assert_eq!(v["party"]["friendly"], off);
        assert_eq!(super::friendly(&b, a_id), None, "queued, not friendly");
        let set = r#"{"on":true,"weapon":0,"armor":77,"champion":12}"#;
        assert_eq!(call(&b, &z, "POST", "/party/friendly", set).0, 403);
        let (s, v) = call(&b, &a, "POST", "/party/friendly", set);
        assert_eq!(s, 200, "{v}");
        let on = serde_json::json!({"on": true, "weapon": 1, "armor": 50, "champion": 10});
        assert_eq!(v["party"]["friendly"], on);
        call(
            &b,
            &a,
            "POST",
            "/party/friendly",
            r#"{"on":true,"weapon":10,"armor":10,"champion":3}"#,
        );
        let (_, v) = call(&b, &z, "GET", "/social", "");
        assert_eq!(v["party"]["friendly"]["champion"], 3, "the member sees it");
        assert_eq!(
            (super::friendly(&b, a_id), super::friendly(&b, z_id)),
            (Some(3), Some(3))
        );
        assert_eq!(super::friendly(&b, x_id), None);
        assert_eq!(
            call(&b, &a, "POST", "/party/friendly", r#"{"on":"yes"}"#).0,
            400
        );
        call(&b, &a, "POST", "/party/cancel", "");
        assert_eq!(super::queued(&b, z_id), None);
        assert_eq!(super::friendly(&b, z_id), None, "not queued");
        // A third joins with the code; the leader kicks them; Zulu can't kick.
        call(
            &b,
            &x,
            "POST",
            "/party/join",
            &format!(r#"{{"code":"{code}"}}"#),
        );
        assert_eq!(
            call(
                &b,
                &z,
                "POST",
                "/party/kick",
                &format!(r#"{{"id":{x_id}}}"#)
            )
            .0,
            403
        );
        let (s, v) = call(
            &b,
            &a,
            "POST",
            "/party/kick",
            &format!(r#"{{"id":{x_id}}}"#),
        );
        assert_eq!(
            (s, v["party"]["members"].as_array().unwrap().len()),
            (200, 2)
        );
        // The leader leaves: Zulu leads; Zulu leaves: the party is gone.
        call(&b, &a, "POST", "/party/leave", "");
        let (_, v) = call(&b, &z, "GET", "/social", "");
        assert_eq!(v["party"]["leader"], z_id);
        call(&b, &z, "POST", "/party/leave", "");
        assert_eq!(
            call(
                &b,
                &x,
                "POST",
                "/party/join",
                &format!(r#"{{"code":"{code}"}}"#)
            )
            .0,
            404
        );
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn declined_invites_are_told_once_and_absent_members_leave() {
        let b = dev("social_presence");
        let (a, a_id) = named(&b, "Alpha");
        let (z, z_id) = named(&b, "Zulu");
        befriend(&b, &a, &z, "Zulu", a_id);
        let (_, v) = call(
            &b,
            &a,
            "POST",
            "/party/invite",
            &format!(r#"{{"id":{z_id}}}"#),
        );
        let code = v["party"]["code"].as_str().unwrap().to_owned();
        call(
            &b,
            &z,
            "POST",
            "/party/decline",
            &format!(r#"{{"code":"{code}"}}"#),
        );
        let (_, v) = call(&b, &a, "GET", "/social", "");
        assert_eq!(v["declined"][0]["name"], "Zulu");
        let (_, v) = call(&b, &a, "GET", "/social", "");
        assert_eq!(v["declined"].as_array().unwrap().len(), 0);
        call(
            &b,
            &z,
            "POST",
            "/party/join",
            &format!(r#"{{"code":"{code}"}}"#),
        );
        // Alpha stops polling (left the game): after the presence window, Alpha is out and Zulu leads.
        b.db()
            .execute(
                "UPDATE presence SET seen = seen - 60 WHERE account = ?1",
                [a_id],
            )
            .unwrap();
        let v = poll(&b, &z, "playing=2v2");
        assert_eq!(v["party"]["members"].as_array().unwrap().len(), 1);
        assert_eq!(v["party"]["leader"], z_id);
        assert_eq!(v["friends"][0]["status"], "Offline");
        assert!(v["friends"][0]["last_online"].as_u64().unwrap() >= 60);
        // Zulu plays: Alpha sees it.
        let v = poll(&b, &a, "");
        assert_eq!(v["friends"][0]["status"]["Playing"]["mode"], "2v2", "{v}");
    }
}
