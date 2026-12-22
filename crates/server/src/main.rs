//! `rusty1v1-server [--bind <addr:port>] [--udp-bind <addr:port>] [--mode <name>] ...` (`--help`)
#![forbid(unsafe_code)]

use rusty1v1_data::DataPack;
use rusty1v1_server::{serve, Options};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const USAGE: &str =
    "usage: rusty1v1-server [--bind <addr:port>] [--udp-bind <addr:port>] [--mode <name>]
                       [--seed <n>] [--max-players <n>] [--tick-log] [--bots <n>] [--data <dir>]
                       [--web-root <dir>] [--db <file> [--access-team <t> --access-aud <a>]
                       [--guests] [--profanity <file>]] [--trust-proxy <list>]
                       [--max-connections <n>]
       rusty1v1-server --setup <game folder> [--data <dir>]

  --bind         TCP address for the web build, the game's WebSocket (/ws) and the API
                 (default 127.0.0.1:9800; 0.0.0.0:9800 to accept other machines)
  --udp-bind     also accept native clients over QUIC (encrypted UDP) on this address, e.g.
                 0.0.0.0:9800 (off by default; for self-hosted servers, docs/port/selfhost.md)
  --mode         the mode a client that names none queues for (default 1v1: the original's
                 match; Practice: respawns and no end, docs/port/netcode.md); clients pick
                 their mode in the menu and are matched per mode
  --seed         sim seed of the first room (room n gets seed + n; default 0)
  --max-players  players a room holds, for every mode (default: each mode's MaxPlayers)
  --tick-log     one log line per tick (tick, players, bytes sent, step time)
  --bots         scripted players that join like real clients (builder, shooter, ...)
  --data         data folder with modes.ron etc. (default: data/ next to the binary, else
                 data/original of the source tree)
  --web-root     also serve the web build (dist/web) over HTTP on the same port; the game's
                 WebSocket is on /ws (and on / for older clients). It ships the original
                 game's assets (docs/port/deploy.md, docs/port/selfhost.md)
  --db           our backend (docs/port/backend.md) with its SQLite file (made if missing):
                 accounts, profiles, stats, under /api/v1 on the same port; players get device
                 guest accounts (a token on the device that is also their recovery code)
  --access-team  gate the server with Cloudflare Access (yourteam.cloudflareaccess.com):
                 accounts from Access's signed token instead of guests; needs --access-aud
  --access-certs where Access's certificates are (default: the team's; a file for tests)
  --guests       guest accounts even with Access (they are on by default without it)
  --profanity    the original's word list for display names (a missing file: no filter)
  --trust-proxy  proxies whose CF-Connecting-IP header names the real client, for the rate
                 limits: addresses, CIDR ranges or `private` (behind Coolify + Cloudflare
                 Tunnel). Default: none, the connecting address is the client
  --max-connections  game connections at once, queues and rooms included (default 256)
  --setup        make the game data from your own copy of 1v1.LOL (the Steam build is free; give
                 its folder, the one with 1v1_LOL.exe) into --data (default: data/ next to this
                 program), then stop. Downloads its tools first (pinned, checksum-checked, about
                 120 MB), needs about 7 GB of temporary space next to the data folder and takes
                 up to half an hour (docs/port/datapack.md)
Every option can also come from the environment (a container's settings): RUSTY1V1_BIND,
RUSTY1V1_UDP_BIND, RUSTY1V1_MODE, RUSTY1V1_DATA, RUSTY1V1_WEB_ROOT, RUSTY1V1_DB,
RUSTY1V1_ACCESS_TEAM, RUSTY1V1_ACCESS_AUD, RUSTY1V1_ACCESS_CERTS, RUSTY1V1_GUESTS (1 = on),
RUSTY1V1_PROFANITY, RUSTY1V1_TRUST_PROXY, RUSTY1V1_MAX_CONNECTIONS; flags win.
Sign in with Google, Discord, GitHub (with guests; docs/port/deploy.md), environment only:
RUSTY1V1_PUBLIC_URL (https://your.host) and RUSTY1V1_OAUTH_{GOOGLE,DISCORD,GITHUB}_CLIENT_ID and
_CLIENT_SECRET; a provider is on with both of its variables and the public URL.
Stops cleanly on Ctrl-C and SIGTERM. GET /healthz answers 200 \"ok\" while it runs.
Moderation on the host (never over the network): rusty1v1-server admin --help";

/// Environment variables read as the flag next to them.
const ENV: [(&str, &str); 13] = [
    ("RUSTY1V1_BIND", "--bind"),
    ("RUSTY1V1_UDP_BIND", "--udp-bind"),
    ("RUSTY1V1_TRUST_PROXY", "--trust-proxy"),
    ("RUSTY1V1_MAX_CONNECTIONS", "--max-connections"),
    ("RUSTY1V1_MODE", "--mode"),
    ("RUSTY1V1_DATA", "--data"),
    ("RUSTY1V1_WEB_ROOT", "--web-root"),
    ("RUSTY1V1_DB", "--db"),
    ("RUSTY1V1_ACCESS_TEAM", "--access-team"),
    ("RUSTY1V1_ACCESS_AUD", "--access-aud"),
    ("RUSTY1V1_ACCESS_CERTS", "--access-certs"),
    ("RUSTY1V1_GUESTS", "--guests"),
    ("RUSTY1V1_PROFANITY", "--profanity"),
];

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rusty1v1-server: {e}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<(), String> {
    if std::env::args().nth(1).as_deref() == Some("admin") {
        return admin(std::env::args().skip(2).collect());
    }
    let mut opts = Options::default();
    let mut data_dir = None;
    // `RUSTY1V1_*` variables (a container's settings) come first, so a flag on the command line wins.
    let from_env = ENV.iter().flat_map(|(var, flag)| match std::env::var(var) {
        // The one switch: on with 1/true, off with anything else.
        Ok(v) if *flag == "--guests" => {
            if matches!(v.as_str(), "1" | "true") {
                vec![flag.to_string()]
            } else {
                vec![]
            }
        }
        Ok(v) if !v.is_empty() => vec![flag.to_string(), v],
        _ => vec![],
    });
    let mut db = None;
    let mut setup = None;
    let (mut team, mut aud, mut certs, mut dev, mut profanity) = (None, None, None, false, None);
    let mut args = from_env.chain(std::env::args().skip(1));
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        let number = |v: String| v.parse::<u64>().map_err(|e| format!("{flag} {v:?}: {e}"));
        match flag.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--bind" => {
                let v = value()?;
                opts.bind = v.parse().map_err(|e| format!("--bind {v:?}: {e}"))?;
            }
            "--udp-bind" => {
                let v = value()?;
                opts.udp_bind = Some(v.parse().map_err(|e| format!("--udp-bind {v:?}: {e}"))?);
            }
            "--trust-proxy" => {
                opts.trust_proxy = rusty1v1_backend::limit::Proxies::parse(&value()?)?
            }
            "--max-connections" => opts.max_connections = number(value()?)? as usize,
            "--mode" => opts.mode = value()?,
            "--seed" => opts.seed = number(value()?)?,
            "--max-players" => opts.max_players = number(value()?)? as usize,
            "--tick-log" => opts.tick_log = true,
            "--bots" => opts.bots = number(value()?)? as usize,
            "--data" => data_dir = Some(PathBuf::from(value()?)),
            "--setup" => setup = Some(PathBuf::from(value()?)),
            "--web-root" => {
                let dir = PathBuf::from(value()?);
                if !dir.join("index.html").is_file() {
                    return Err(format!(
                        "--web-root {}: no index.html (build it with tools/build-web.sh)",
                        dir.display()
                    ));
                }
                opts.web_root = Some(dir);
            }
            "--db" => db = Some(PathBuf::from(value()?)),
            "--access-team" => team = Some(value()?),
            "--access-aud" => aud = Some(value()?),
            "--access-certs" => certs = Some(value()?),
            // `--dev-accounts`: Task 14's name for guests.
            "--guests" | "--dev-accounts" => dev = true,
            "--profanity" => profanity = Some(PathBuf::from(value()?)),
            _ => return Err(format!("unknown argument {flag:?}\n{USAGE}")),
        }
    }
    if let Some(game) = setup {
        return make_data(&game, data_dir);
    }
    let access = match (team, aud) {
        (Some(team), Some(aud)) => Some(rusty1v1_backend::access::Config { team, aud, certs }),
        (None, None) => None,
        _ => return Err("--access-team and --access-aud go together".into()),
    };
    if let Some(db) = db {
        // A missing word list (no mount) is no filter, not a server that does not start.
        let profanity = profanity.filter(|p| {
            let there = p.is_file();
            if !there {
                eprintln!(
                    "rusty1v1-server: --profanity {}: no such file; names are not filtered",
                    p.display()
                );
            }
            there
        });
        opts.backend = Some(rusty1v1_backend::Config {
            db,
            // Guests unless Access gates the server (then only with --guests).
            guests: dev || access.is_none(),
            access,
            profanity,
            // Secrets stay in the environment (never flags: `ps` would show them).
            oauth: rusty1v1_backend::oauth::Config::from_env(|k| std::env::var(k).ok()),
        });
    } else if access.is_some() || dev {
        return Err("--access-team / --guests need --db".into());
    }
    let dir = data_dir.unwrap_or_else(default_data);
    let data = DataPack::load_dir(&dir).map_err(|e| {
        format!(
            "no game data in {}: {e}\nMake it from your copy of the game with tools/gen-data.sh (docs/port/datapack.md), \
             then give its folder with --data <dir> or RUSTY1V1_DATA",
            dir.display()
        )
    })?;
    data.validate().map_err(|e| e.to_string())?;
    data.share();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed)).map_err(|e| e.to_string())?;
    serve(&data, &opts, stop, None).map(drop)
}

/// `rusty1v1-server admin [--db f] [--profanity f] <command>`: moderation on the host only (`admin.rs`); the database
/// and word list default to the server's own settings (`RUSTY1V1_DB`, `RUSTY1V1_PROFANITY`).
fn admin(mut args: Vec<String>) -> Result<(), String> {
    use rusty1v1_backend::admin;
    let mut flag = |name: &str, var: &str| -> Result<Option<PathBuf>, String> {
        match args.iter().position(|a| a == name) {
            Some(i) if i + 1 < args.len() => Ok(Some(PathBuf::from(
                args.drain(i..=i + 1).nth(1).unwrap_or_default(),
            ))),
            Some(_) => Err(format!("{name} needs a value")),
            None => Ok(std::env::var(var)
                .ok()
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)),
        }
    };
    let db = flag("--db", "RUSTY1V1_DB")?;
    let profanity = flag("--profanity", "RUSTY1V1_PROFANITY")?;
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        println!("{}", admin::USAGE);
        return Ok(());
    }
    let db =
        db.ok_or_else(|| format!("no database: --db <file> or RUSTY1V1_DB\n{}", admin::USAGE))?;
    println!("{}", admin::run(&db, profanity.as_deref(), &args)?);
    Ok(())
}

/// `--setup <game>`: the data (no art) into `data` (default: `data/` next to the binary), the temporary files in a
/// folder next to it, deleted at the end.
fn make_data(game: &std::path::Path, data: Option<PathBuf>) -> Result<(), String> {
    use rusty1v1_setup::Found;
    let game = match rusty1v1_setup::check(game) {
        Found::Game(dir) => dir,
        Found::WrongBuild { dir, found } => {
            return Err(format!(
                "{} is 1v1.LOL built with Unity {found}; the setup was made for the Steam build's (Unity {})",
                dir.display(),
                rusty1v1_setup::UNITY
            ))
        }
        Found::NotFound => {
            return Err(format!(
                "no 1v1.LOL in {}: give the folder with 1v1_LOL.exe and 1v1_LOL_Data/",
                game.display()
            ))
        }
    };
    let data = match data {
        Some(d) => d,
        None => std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("data"),
    };
    let data = std::path::absolute(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    let mut name = data.file_name().unwrap_or_default().to_os_string();
    name.push("-setup-temp");
    let work = data.with_file_name(name);
    rusty1v1_setup::estimate(false)?;
    println!(
        "making the game data from {} into {} (temporary files: {})",
        game.display(),
        data.display(),
        work.display()
    );
    rusty1v1_setup::run_headless(rusty1v1_setup::Options {
        game,
        data,
        assets: None,
        work,
        keep: false,
        fresh: false,
    })
}

/// `data/` next to the binary (a package), else the source tree's `data/original`.
fn default_data() -> PathBuf {
    let packaged = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.join("data")));
    packaged
        .filter(|d| d.join("modes.ron").is_file())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/original"))
}
