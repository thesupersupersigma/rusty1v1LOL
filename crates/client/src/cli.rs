//! Command line of the native client. The web build gets no arguments and takes the defaults.
use rusty1v1_protocol::transport::NetSim;
use std::path::PathBuf;

pub const USAGE: &str =
    "usage: rusty1v1 [--mode <name>] [--seed <n>] [--assets <dir>] [--data <dir>] [--windowed <W>x<H>]
                [--script <scenario.ron>] [--screenshot <file.png> --screenshot-at <tick>]...
                [--exit-at <tick>] [--connect ws://<host>:<port> [--name <name>]]
                [--netsim latency=80ms,jitter=20ms,loss=2%] [--record <file.jsonl>]
                [--skin <id>] [--champion <id>] [--champion-level <0..10>]
                [--camera <x,y,z,yaw,pitch>] [--capsules]
                [--server <host:port>] [--menu] [--auto <steps>] [--without <visual,...>]
                [--repair] [--setup <game folder or zip>] [--save-zip <file.zip>]

  --mode            mode from modes.ron (default: Practice, or the script's)
  --seed            sim seed (default: 0, or the script's)
  --assets          asset folder with manifest.ron (default: assets/ next to the binary,
                    else ignored/assets)
  --data            data folder with modes.ron (default: data/ next to the binary, else data/original)
  --windowed        window size (default 1280x720)
  --script          drive the player from a simcli scenario instead of keyboard and mouse
  --screenshot      save the frame of the tick given by the following --screenshot-at; repeatable
  --exit-at         quit after this tick (once screenshots are saved)
  --connect         play online on a rusty1v1-server: ws://host:port, or wss://host/ws through
                    the Cloudflare Tunnel (web build: ?connect=... in the URL; by default
                    the page's own server)
  --name            your name online (default Player; web: &name=...)
  --skin            the skin you wear: an id of skins.ron, an id without its lol.1v1.playerskins.pack.
                    start (quick.cyber, 68) or its name (\"Cyber Quick\"); default: the original's, Quick (web: &skin=...)
  --champion        the champion you play: an id of abilities.ron, an id without its lol.1v1.champions.
                    start (violet, tron) or its name (\"Jade Dragon\"); default: the one chosen in the
                    champion screens, else Quick (web: &champion=...)
  --champion-level  offline only: the champion's level (default the server's, 0; the passive comes at 3),
                    for tests and screenshots
  --netsim          offline only: delay and drop messages between the game and its in-process
                    server, to try the online prediction locally
  --record          write a session recording for tools/session-report (web build: F4)
  --camera          hold the camera at x,y,z (world metres) looking along yaw,pitch (degrees, the
                    game's convention: yaw 0 faces -Z and grows to the left) (screenshots)
  --capsules        draw players as capsules instead of the character (debugging)
  --server          the game server the menus play online on: host:port, ws://host:port or
                    udp://host:port (QUIC, a self-hosted server; docs/port/selfhost.md). Default: the
                    one set in the settings, else our server (the web build: the page's own)
  --menu            show the menus even with --screenshot or --exit-at
  --auto            drive the menus and the match unattended, for tests and screenshots
                    (steps separated by ';', docs/port/ui.md \u{a7}9; web: &auto=...)
  --without         switch visuals off, to compare with and without them (web: &without=...):
                    shadows, skybox, post, foot-ik, storm, building-fx, skin-fx, ability-fx,
                    weapon-fx, hud-fx, transitions (docs/port/client.md \"Visual switches\")
  --repair          show the setup screens first: make the game's data and art again, or choose
                    another 1v1.LOL folder (Settings, \"Game files\")
  --setup           no window: make the game's data and art from the 1v1.LOL in <game folder> (the one
                    that holds 1v1_LOL_Data) in your data folder, then quit with 0, or 1 and why
                    (for scripts and self-hosters; with --repair, every step again). A zip made by
                    --save-zip instead of a folder: its files, checked first
  --save-zip        no window: save your finished game files as a zip (Settings, \"Game files\"), to
                    skip the setup on another computer of yours. It holds the original game's art:
                    keep it private
Without --connect, --mode, --script, --screenshot or --exit-at the game starts in the original's
menus (docs/port/ui.md); those flags are developer overrides that start a match straight away.
With --screenshot or --exit-at the sim runs in lockstep, one tick per frame (offline only: online
the server keeps time, and their ticks count the commands sent since joining).";

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Cli {
    pub mode: Option<String>,
    pub seed: Option<u64>,
    pub assets: Option<PathBuf>,
    pub data: Option<PathBuf>,
    pub window: Option<(u32, u32)>,
    pub script: Option<PathBuf>,
    /// (file, tick) pairs.
    pub screenshots: Vec<(PathBuf, u64)>,
    pub exit_at: Option<u64>,
    pub connect: Option<String>,
    pub name: Option<String>,
    /// What the player typed after `--skin`; `skins.ron` turns it into an id (boot).
    pub skin: Option<String>,
    /// What the player typed after `--champion`; `abilities.ron` turns it into an id (boot).
    pub champion: Option<String>,
    /// `--champion-level`: offline, the champion's level in the in-process room (Task 17, for screenshots).
    pub champion_level: Option<u8>,
    pub netsim: Option<NetSim>,
    pub record: Option<PathBuf>,
    /// Position, yaw and pitch (degrees) of a camera held in place, for screenshots.
    pub camera: Option<([f32; 3], f32, f32)>,
    pub capsules: bool,
    pub help: bool,
    /// The server the menus play online on.
    pub server: Option<String>,
    pub menu: bool,
    pub auto: Option<String>,
    pub without: Without,
    /// `--repair`: the setup screens first (`setup.rs`).
    pub repair: bool,
    /// `--setup <game folder>`: the setup without a window.
    pub setup: Option<PathBuf>,
    /// `--save-zip <file>`: the finished files as a zip, without a window.
    pub save_zip: Option<PathBuf>,
}

/// The visuals `--without` can switch off (Task 20): each is on unless named, so the real-GPU pass can
/// compare a scene with and without it. One name per system; the system's plugin asks `Without::on`.
pub const VISUALS: [&str; 11] = [
    "shadows",
    "skybox",
    "post",
    "foot-ik",
    "storm",
    "building-fx",
    "skin-fx",
    "ability-fx",
    "weapon-fx",
    "hud-fx",
    "transitions",
];

/// `--without a,b`: the visuals switched off. A resource, so any system can ask.
#[derive(bevy::prelude::Resource, Debug, Default, Clone, PartialEq)]
pub struct Without(Vec<String>);

impl Without {
    pub fn parse(list: &str) -> Result<Self, String> {
        let names: Vec<String> = list.split(',').map(|n| n.trim().to_owned()).collect();
        match names.iter().find(|n| !VISUALS.contains(&n.as_str())) {
            Some(bad) => Err(format!(
                "--without {bad:?}: expected some of {}",
                VISUALS.join(",")
            )),
            None => Ok(Self(names)),
        }
    }

    /// Is this visual on? `what` is one of `VISUALS`.
    pub fn on(&self, what: &str) -> bool {
        debug_assert!(VISUALS.contains(&what), "{what} is not in cli::VISUALS");
        !self.0.iter().any(|n| n == what)
    }
}

impl Cli {
    /// Automated capture: one sim tick per rendered frame, so tick numbers name exact pictures.
    pub fn lockstep(&self) -> bool {
        self.capturing() && self.connect.is_none()
    }

    /// An unattended run that takes screenshots or quits by itself.
    pub fn capturing(&self) -> bool {
        !self.screenshots.is_empty() || self.exit_at.is_some()
    }

    /// The original's menus, unless a developer override already says what to play.
    pub fn menus(&self) -> bool {
        self.menu
            || self.auto.is_some()
            || !(self.connect.is_some()
                || self.mode.is_some()
                || self.script.is_some()
                || self.capturing())
    }
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Cli, String> {
    let mut args = args.into_iter();
    let mut cli = Cli::default();
    let (mut files, mut ticks) = (Vec::new(), Vec::new());
    while let Some(flag) = args.next() {
        if matches!(flag.as_str(), "--help" | "-h") {
            cli.help = true;
            continue;
        }
        if flag == "--capsules" {
            cli.capsules = true;
            continue;
        }
        if flag == "--menu" {
            cli.menu = true;
            continue;
        }
        if flag == "--repair" {
            cli.repair = true;
            continue;
        }
        if !matches!(
            flag.as_str(),
            "--mode"
                | "--seed"
                | "--assets"
                | "--data"
                | "--windowed"
                | "--script"
                | "--screenshot"
                | "--screenshot-at"
                | "--exit-at"
                | "--connect"
                | "--name"
                | "--skin"
                | "--champion"
                | "--champion-level"
                | "--netsim"
                | "--record"
                | "--camera"
                | "--server"
                | "--auto"
                | "--without"
                | "--setup"
                | "--save-zip"
        ) {
            return Err(format!("unknown argument {flag:?}"));
        }
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let number = || {
            value
                .parse::<u64>()
                .map_err(|e| format!("{flag} {value:?}: {e}"))
        };
        match flag.as_str() {
            "--mode" => cli.mode = Some(value),
            "--seed" => cli.seed = Some(number()?),
            "--assets" => cli.assets = Some(value.into()),
            "--data" => cli.data = Some(value.into()),
            "--windowed" => {
                cli.window =
                    Some(size(&value).ok_or_else(|| {
                        format!("--windowed {value:?}: expected WxH, e.g. 1280x720")
                    })?)
            }
            "--script" => cli.script = Some(value.into()),
            "--screenshot" => files.push(PathBuf::from(value)),
            "--screenshot-at" => ticks.push(number()?),
            "--connect" => {
                if !value.starts_with("ws://") && !value.starts_with("wss://") {
                    return Err(format!(
                        "--connect {value:?}: expected ws://host:port or wss://host/ws"
                    ));
                }
                cli.connect = Some(value)
            }
            "--name" => cli.name = Some(value),
            "--skin" => cli.skin = Some(value),
            "--champion" => cli.champion = Some(value),
            "--champion-level" => {
                cli.champion_level = Some(
                    value
                        .parse()
                        .ok()
                        .filter(|l| *l <= 10)
                        .ok_or(format!("--champion-level {value:?}: expected 0..10"))?,
                )
            }
            "--netsim" => cli.netsim = Some(NetSim::parse(&value)?),
            "--record" => cli.record = Some(value.into()),
            "--server" => cli.server = Some(value),
            "--auto" => cli.auto = Some(value),
            "--without" => cli.without = Without::parse(&value)?,
            "--setup" => cli.setup = Some(value.into()),
            "--save-zip" => cli.save_zip = Some(value.into()),
            "--camera" => {
                cli.camera = Some(camera(&value).ok_or_else(|| {
                    format!("--camera {value:?}: expected x,y,z,yaw,pitch, e.g. 42,1.2,-50,90,-5")
                })?)
            }
            _ => cli.exit_at = Some(number()?),
        }
    }
    if files.len() != ticks.len() {
        return Err(format!(
            "{} --screenshot but {} --screenshot-at: they come in pairs",
            files.len(),
            ticks.len()
        ));
    }
    cli.screenshots = files.into_iter().zip(ticks).collect();
    if let Some(end) = cli.exit_at {
        if let Some((f, t)) = cli.screenshots.iter().find(|s| s.1 > end) {
            return Err(format!(
                "screenshot {} at tick {t} is after --exit-at {end}",
                f.display()
            ));
        }
    }
    if cli.connect.is_some() && cli.netsim.is_some() {
        return Err("--netsim is for offline play; online, the network is real".into());
    }
    if cli.screenshots.iter().any(|s| s.1 == 0) || cli.exit_at == Some(0) {
        return Err("ticks start at 1".into());
    }
    Ok(cli)
}

fn camera(s: &str) -> Option<([f32; 3], f32, f32)> {
    let v: Vec<f32> = s
        .split(',')
        .map(|n| n.trim().parse().ok())
        .collect::<Option<_>>()?;
    let [x, y, z, yaw, pitch] = v[..] else {
        return None;
    };
    v.iter()
        .all(|n| n.is_finite())
        .then_some(([x, y, z], yaw, pitch))
}

fn size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once(['x', 'X'])?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

/// Web build: `?connect=ws://host:port&name=Super&skin=quick.cyber&champion=violet` in the page's URL.
#[cfg(target_arch = "wasm32")]
pub fn from_page(mut cli: Cli) -> Cli {
    let search = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    for pair in search.trim_start_matches('?').split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let v = js_sys::decode_uri_component(v)
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_else(|| v.to_owned());
        match k {
            "connect" => cli.connect = Some(v),
            "name" => cli.name = Some(v),
            "skin" => cli.skin = Some(v),
            "champion" => cli.champion = Some(v),
            "server" => cli.server = Some(v),
            "auto" => cli.auto = Some(v),
            // A typo in the page's URL switches nothing off.
            "without" => cli.without = Without::parse(&v).unwrap_or_default(),
            _ => {}
        }
    }
    cli
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<Cli, String> {
        parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn defaults_and_all_flags() {
        assert_eq!(p("").unwrap(), Cli::default());
        assert!(!p("").unwrap().lockstep());
        let c = p("--mode Arena --seed 7 --assets /a --data /d --windowed 800x600 --script s.ron --screenshot a.png --screenshot-at 5 --screenshot b.png --screenshot-at 9 --exit-at 9").unwrap();
        assert_eq!(c.mode.as_deref(), Some("Arena"));
        assert_eq!(c.data, Some(PathBuf::from("/d")));
        assert_eq!(
            (c.seed, c.window, c.exit_at),
            (Some(7), Some((800, 600)), Some(9))
        );
        assert_eq!(
            c.screenshots,
            vec![("a.png".into(), 5), ("b.png".into(), 9)]
        );
        assert!(c.lockstep());
        let c =
            p("--connect ws://100.64.0.1:9800 --name Super --skin quick.cyber --champion violet")
                .unwrap();
        assert_eq!(c.champion.as_deref(), Some("violet"));
        assert_eq!(c.connect.as_deref(), Some("ws://100.64.0.1:9800"));
        assert_eq!(c.name.as_deref(), Some("Super"));
        assert_eq!(c.skin.as_deref(), Some("quick.cyber"));
        assert_eq!(
            p("--record s.jsonl").unwrap().record,
            Some(PathBuf::from("s.jsonl"))
        );
        assert_eq!(
            p("--camera 42,1.2,-50,90,-5").unwrap().camera,
            Some(([42.0, 1.2, -50.0], 90.0, -5.0))
        );
        assert!(p("--netsim latency=80ms,jitter=20ms,loss=2%")
            .unwrap()
            .netsim
            .is_some());
        let w = p("--without shadows,post").unwrap().without;
        assert!(!w.on("shadows") && !w.on("post") && w.on("skybox"));
        assert!(VISUALS.iter().all(|v| Without::default().on(v)));
        let c = p("--repair --setup /games/1v1.LOL").unwrap();
        assert!(c.repair && c.setup == Some(PathBuf::from("/games/1v1.LOL")));
    }

    #[test]
    fn mistakes_are_refused() {
        for bad in [
            "--nope",
            "--seed",
            "--seed x",
            "--data",
            "--skin",
            "--champion",
            "--camera 1,2,3",
            "--camera 1,2,3,x,5",
            "--windowed 800",
            "--windowed 0x600",
            "--screenshot a.png",
            "--screenshot-at 3",
            "--screenshot a.png --screenshot-at 0",
            "--screenshot a.png --screenshot-at 10 --exit-at 9",
            "--connect localhost:9800",
            "--netsim latency=80",
            "--connect ws://h:1 --netsim latency=80ms",
            "--without",
            "--without shadow",
            "--setup",
        ] {
            assert!(p(bad).is_err(), "{bad} was accepted");
        }
    }
}
