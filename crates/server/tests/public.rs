//! Task 15: a public server (brainstorm 1.26 update, `docs/port/backend.md` §3a) and native clients over QUIC
//! (`docs/port/netcode.md` §2a). Per-address rate limits that believe `CF-Connecting-IP` only from a trusted proxy,
//! connection caps, a size limit on client messages, no account listing; and a 1v1 between a WebSocket and a QUIC
//! client on one server, both ending with the server's state.
use rusty1v1_data::DataPack;
use rusty1v1_protocol::bot::Role;
use rusty1v1_protocol::http::request;
use rusty1v1_server::{serve, spawn_bot, Options};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, LazyLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

fn data() -> DataPack {
    DataPack::load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original")).unwrap()
}

struct Server {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    join: JoinHandle<Result<rusty1v1_protocol::lobby::Lobby, String>>,
}

impl Server {
    fn start(opts: Options) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready, addr) = channel();
        let join = {
            let stop = stop.clone();
            std::thread::spawn(move || serve(&data(), &opts, stop, Some(ready)))
        };
        Self {
            addr: addr.recv().unwrap(),
            stop,
            join,
        }
    }

    fn stop(self) -> rusty1v1_protocol::lobby::Lobby {
        self.stop.store(true, Ordering::Relaxed);
        self.join.join().unwrap().unwrap()
    }
}

fn with_db(name: &str, proxy: &str) -> Options {
    let db = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../target/test-public/{name}.sqlite"));
    let _ = std::fs::remove_file(&db);
    Options {
        bind: ([127, 0, 0, 1], 0).into(),
        trust_proxy: rusty1v1_backend::limit::Proxies::parse(proxy).unwrap(),
        backend: Some(rusty1v1_backend::Config {
            db,
            guests: true,
            ..Default::default()
        }),
        ..Options::default()
    }
}

/// `method path` as the client at `ip` (sent in `CF-Connecting-IP`).
fn api(addr: SocketAddr, ip: &str, method: &str, path: &str) -> u16 {
    let url = format!("http://{addr}/api/v1{path}");
    request(method, &url, &[("CF-Connecting-IP", ip)], None)
        .unwrap()
        .0
}

/// A raw WebSocket upgrade as `ip` (signed in with `token` when not empty): the status, and the socket to keep it open.
fn upgrade(addr: SocketAddr, ip: &str, token: &str) -> (u16, TcpStream) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    write!(
        s,
        "GET /ws?token={token} HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nCF-Connecting-IP: {ip}\r\n\r\n"
    )
    .unwrap();
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") && s.read(&mut b).unwrap_or(0) == 1 {
        head.push(b[0]);
    }
    let status = String::from_utf8_lossy(&head)
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, s)
}

/// A named guest's token, made from an address of its own.
fn named_guest(addr: SocketAddr, ip: &str) -> String {
    let url = format!("http://{addr}/api/v1");
    let (_, body) = request(
        "POST",
        &format!("{url}/guest"),
        &[("CF-Connecting-IP", ip)],
        None,
    )
    .unwrap();
    let token = serde_json::from_str::<serde_json::Value>(&body).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        token.len(),
        26,
        "128 bits in base32: short enough to write down as the recovery code"
    );
    let auth = format!("Bearer {token}");
    let name = format!(r#"{{"name":"G{}"}}"#, &token[..8]);
    let (s, _) = request(
        "PUT",
        &format!("{url}/me/name"),
        &[("Authorization", &auth), ("CF-Connecting-IP", ip)],
        Some(&name),
    )
    .unwrap();
    assert_eq!(s, 200);
    token
}

/// Everything the server sends until it closes (or 30 s pass without a byte), as text where it is text.
fn rest(mut s: TcpStream) -> String {
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut all = Vec::new();
    let _ = s.read_to_end(&mut all);
    String::from_utf8_lossy(&all).into_owned()
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn rate_limits_believe_the_tunnel_only_from_a_trusted_proxy() {
    // The buckets' clock stands still: a slow machine refills nothing between two requests.
    static FROZEN: LazyLock<Instant> = LazyLock::new(Instant::now);
    let s = Server::start(Options {
        clock: || *FROZEN,
        ..with_db("limits", "127.0.0.1")
    });
    let t = named_guest(s.addr, "203.0.113.1");
    // Guest accounts: 5 at once from one address, then 429; another address has its own.
    for _ in 0..5 {
        assert_eq!(api(s.addr, "198.51.100.1", "POST", "/guest"), 200);
    }
    assert_eq!(api(s.addr, "198.51.100.1", "POST", "/guest"), 429);
    assert_eq!(api(s.addr, "198.51.100.2", "POST", "/guest"), 200);
    // API requests: a burst of 60 per address.
    let codes: Vec<u16> = (0..61)
        .map(|_| api(s.addr, "198.51.100.3", "GET", "/me"))
        .collect();
    assert!(codes[..60].iter().all(|&c| c == 401), "{codes:?}");
    assert_eq!(codes[60], 429);
    // Nothing lists accounts.
    for p in ["/accounts", "/users", "/players", "/friends", "/me/all"] {
        assert_eq!(
            api(s.addr, "198.51.100.4", "GET", p),
            401,
            "{p}: not even its existence without signing in"
        );
    }
    // Game connections: 8 open at once per address; the 9th is told why and closed; the connect rate (10 at once)
    // turns the 11th away before the handshake.
    let held: Vec<_> = (0..8)
        .map(|_| upgrade(s.addr, "198.51.100.5", &t))
        .collect();
    assert!(held.iter().all(|(c, _)| *c == 101));
    let (c, ninth) = upgrade(s.addr, "198.51.100.5", &t);
    assert_eq!(c, 101);
    assert!(rest(ninth).contains("too many connections from your address"));
    assert_eq!(
        upgrade(s.addr, "198.51.100.5", &t).0,
        101,
        "the 10th connect is within the rate"
    );
    assert_eq!(upgrade(s.addr, "198.51.100.5", &t).0, 429);
    assert_eq!(
        upgrade(s.addr, "198.51.100.6", &t).0,
        101,
        "another address is not affected"
    );
    assert_eq!(
        upgrade(s.addr, "198.51.100.7", "").0,
        401,
        "signing in is still required"
    );
    drop(held);
    s.stop();
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_spoofed_header_from_outside_changes_nothing() {
    // No trusted proxy: the header is ignored and the peer (this machine, never limited per address) counts.
    let s = Server::start(with_db("spoof", ""));
    for _ in 0..8 {
        assert_eq!(api(s.addr, "198.51.100.1", "POST", "/guest"), 200);
    }
    let t = named_guest(s.addr, "203.0.113.1");
    let held: Vec<_> = (0..12)
        .map(|i| upgrade(s.addr, &format!("198.51.100.{i}"), &t))
        .collect();
    assert!(held.iter().all(|(c, _)| *c == 101));
    drop(held);
    s.stop();
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_full_server_says_so_and_big_messages_close_the_connection() {
    let s = Server::start(Options {
        bind: ([127, 0, 0, 1], 0).into(),
        max_connections: 2,
        ..Options::default()
    });
    let held = [upgrade(s.addr, "", ""), upgrade(s.addr, "", "")];
    assert!(held.iter().all(|(c, _)| *c == 101));
    let (c, third) = upgrade(s.addr, "", "");
    assert_eq!(c, 101);
    assert!(rest(third).contains("the server is full"));
    drop(held);
    std::thread::sleep(Duration::from_millis(300));
    // A 20 KB frame (masked, as clients send them): the server closes rather than read it.
    let (c, mut big) = upgrade(s.addr, "", "");
    assert_eq!(c, 101);
    let len = 20_000u64;
    let mut frame = vec![0x82, 0xFF];
    frame.extend(len.to_be_bytes());
    frame.extend([1, 2, 3, 4]);
    frame.extend(vec![0u8; len as usize]);
    let _ = big.write_all(&frame);
    big.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut buf = [0u8; 256];
    let mut closed = false;
    for _ in 0..20 {
        match big.read(&mut buf) {
            Ok(0) | Err(_) => {
                closed = true;
                break;
            }
            // A close frame (0x88) is the end too.
            Ok(n) if buf[..n].contains(&0x88) => {
                closed = true;
                break;
            }
            Ok(_) => {}
        }
    }
    assert!(closed, "a 20 KB message was taken");
    s.stop();
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_websocket_and_a_quic_client_play_one_match() {
    let data = data();
    // A free UDP port (the TCP one is chosen when the server binds).
    let udp = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let s = Server::start(Options {
        bind: ([127, 0, 0, 1], 0).into(),
        udp_bind: Some(udp),
        mode: "Practice".into(),
        seed: 5,
        max_players: 2,
        ..Options::default()
    });
    let builder = spawn_bot(
        format!("ws://{}/ws", s.addr),
        data.clone(),
        Role::Builder,
        "ws".into(),
    );
    let shooter = spawn_bot(
        format!("udp://{udp}"),
        data.clone(),
        Role::Shooter,
        "quic".into(),
    );
    std::thread::sleep(Duration::from_secs(10));
    builder.idle();
    shooter.idle();
    std::thread::sleep(Duration::from_secs(2));
    let clients = [builder.stop().unwrap(), shooter.stop().unwrap()];
    let lobby = s.stop();
    let room = &lobby
        .rooms()
        .first()
        .or(lobby.closed_rooms().last())
        .unwrap()
        .host
        .room;
    let names: Vec<_> = room.roster().iter().map(|r| r.name.clone()).collect();
    assert_eq!(names, ["ws", "quic"]);
    assert!(
        room.roster()
            .iter()
            .find(|r| r.name == "quic")
            .unwrap()
            .kills
            >= 1,
        "{:?}",
        room.roster()
    );
    for c in &clients {
        let auth = c.authoritative().unwrap();
        assert_eq!(
            Some(auth),
            room.state_at(auth.tick),
            "authoritative state differs"
        );
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn quic_signs_in_like_the_websocket() {
    use rusty1v1_protocol::{decode, encode, ClientMsg, ServerMsg, PROTOCOL_VERSION};
    let udp = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut opts = with_db("quic", "");
    opts.udp_bind = Some(udp);
    let s = Server::start(opts);
    let t = named_guest(s.addr, "203.0.113.1");
    let first = |url: &str| {
        let mut c = rusty1v1_protocol::connect(url).unwrap();
        c.send(encode(&ClientMsg::Hello {
            version: PROTOCOL_VERSION,
            name: "x".into(),
            skin: String::new(),
            mode: "1v1".into(),
            team: None,
            pickaxe: String::new(),
            champion: String::new(),
        }));
        for _ in 0..500 {
            if let Some(m) = c.recv() {
                return decode::<ServerMsg>(&m).unwrap();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no answer from {url}");
    };
    let ServerMsg::Rejected { reason } = first(&format!("udp://{udp}")) else {
        panic!("played without signing in")
    };
    assert!(reason.contains("not signed in"), "{reason}");
    let ServerMsg::Rejected { .. } = first(&format!("udp://{udp}?token=nope")) else {
        panic!("a bad token played")
    };
    assert!(matches!(
        first(&format!("udp://{udp}?token={t}")),
        ServerMsg::Queued { players: 1, .. }
    ));
    s.stop();
}

/// A raw `GET` as `ip`: the status and the `Location` (`http::request` does not return headers).
fn get_location(addr: &str, path: &str, ip: &str) -> (u16, String) {
    let mut s = TcpStream::connect(addr).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nCF-Connecting-IP: {ip}\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let status = out
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let to = out
        .lines()
        .find_map(|l| l.strip_prefix("Location: "))
        .unwrap_or("")
        .to_owned();
    (status, to)
}

/// Task 25 (`docs/port/backend.md` §3b): a sign-in through the server's own HTTP routes and the local mock provider,
/// the browser's legs redirects and the start under the per-address API limit.
#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
fn a_provider_sign_in_goes_through_the_server_and_is_rate_limited() {
    static FROZEN: LazyLock<Instant> = LazyLock::new(Instant::now);
    let mock =
        rusty1v1_backend::oauth_mock::start("127.0.0.1:0", "mock-id", "mock-secret").unwrap();
    let mut opts = with_db("oauth", "127.0.0.1");
    let public = "http://public.example";
    opts.backend.as_mut().unwrap().oauth = Some(rusty1v1_backend::oauth::Config {
        public: public.into(),
        providers: vec![rusty1v1_backend::oauth::ProviderConfig {
            name: "github".into(),
            client_id: "mock-id".into(),
            client_secret: "mock-secret".into(),
            auth_url: format!("{}/authorize", mock.base),
            token_url: format!("{}/token", mock.base),
            user_url: format!("{}/user", mock.base),
            issuer: String::new(),
        }],
    });
    let s = Server::start(Options {
        clock: || *FROZEN,
        ..opts
    });
    let addr = s.addr.to_string();
    let verifier = "a".repeat(43);
    let challenge = rusty1v1_backend::oauth::challenge(&verifier);
    let start = format!(
        "/api/v1/oauth/github/start?challenge={challenge}&return=http%3A%2F%2F127.0.0.1%3A5%2Foauth"
    );
    let (status, to) = get_location(&addr, &start, "198.51.100.20");
    assert_eq!(status, 302);
    assert!(to.starts_with(&format!("{}/authorize?", mock.base)), "{to}");
    // The mock approves and sends the browser to our callback (the public address is this server).
    let (host, rest) = to.strip_prefix("http://").unwrap().split_once('/').unwrap();
    let (_, back) = get_location(host, &format!("/{rest}"), "x");
    let path = back.strip_prefix(public).unwrap();
    let (status, to) = get_location(&addr, path, "198.51.100.20");
    assert_eq!(status, 302);
    let code = to.strip_prefix("http://127.0.0.1:5/oauth?login=").unwrap();
    let body = format!(r#"{{"code":"{code}","verifier":"{verifier}"}}"#);
    let url = format!("http://{addr}/api/v1/oauth/redeem");
    let (status, answer) = request(
        "POST",
        &url,
        &[("CF-Connecting-IP", "198.51.100.20")],
        Some(&body),
    )
    .unwrap();
    assert_eq!(status, 200, "{answer}");
    let token = serde_json::from_str::<serde_json::Value>(&answer).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let auth = format!("Bearer {token}");
    let (status, me) = request(
        "GET",
        &format!("http://{addr}/api/v1/me"),
        &[("Authorization", &auth)],
        None,
    )
    .unwrap();
    assert_eq!(status, 200);
    assert!(me.contains(r#""links":["github"]"#), "{me}");
    // A bad state is a page, not a redirect; an off provider 404s.
    assert_eq!(
        get_location(
            &addr,
            "/api/v1/oauth/github/callback?code=x&state=y",
            "198.51.100.21"
        )
        .0,
        400
    );
    assert_eq!(
        get_location(&addr, "/api/v1/oauth/google/start", "198.51.100.21").0,
        404
    );
    // The start is an API request like any other: a burst of 60 per address.
    let codes: Vec<u16> = (0..61)
        .map(|_| get_location(&addr, &start, "198.51.100.22").0)
        .collect();
    assert!(codes[..60].iter().all(|&c| c == 302), "{codes:?}");
    assert_eq!(codes[60], 429);
    s.stop();
}
