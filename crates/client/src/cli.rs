//! Command line of the native client. The web build gets no arguments and takes the defaults.
use rusty1v1_protocol::transport::NetSim;
use std::path::PathBuf;

pub const USAGE: &str =
    "usage: rusty1v1 [--mode <name>] [--seed <n>] [--assets <dir>] [--windowed <W>x<H>]
                [--script <scenario.ron>] [--screenshot <file.png> --screenshot-at <tick>]...
                [--exit-at <tick>] [--connect ws://<host>:<port> [--name <name>]]
                [--netsim latency=80ms,jitter=20ms,loss=2%] [--record <file.jsonl>]
                [--capsules]

  --mode            mode from modes.ron (default: Practice, or the script's)
  --seed            sim seed (default: 0, or the script's)
  --assets          asset folder with manifest.ron (default: assets/ next to the binary,
                    else ignored/assets)
  --windowed        window size (default 1280x720)
  --script          drive the player from a simcli scenario instead of keyboard and mouse
  --screenshot      save the frame of the tick given by the following --screenshot-at; repeatable
  --exit-at         quit after this tick (once screenshots are saved)
  --connect         play online on a rusty1v1-server (web build: ?connect=ws://... in the URL)
  --name            your name online (default Player; web: &name=...)
  --netsim          offline only: delay and drop messages between the game and its in-process
                    server, to try the online prediction locally
  --record          write a session recording for tools/session-report (web build: F4)
  --capsules        draw players as capsules instead of the character (debugging)
With --screenshot or --exit-at the sim runs in lockstep, one tick per frame (offline only: online
the server keeps time, and their ticks count the commands sent since joining).";

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Cli {
    pub mode: Option<String>,
    pub seed: Option<u64>,
    pub assets: Option<PathBuf>,
    pub window: Option<(u32, u32)>,
    pub script: Option<PathBuf>,
    /// (file, tick) pairs.
    pub screenshots: Vec<(PathBuf, u64)>,
    pub exit_at: Option<u64>,
    pub connect: Option<String>,
    pub name: Option<String>,
    pub netsim: Option<NetSim>,
    pub record: Option<PathBuf>,
    pub capsules: bool,
    pub help: bool,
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
        if !matches!(
            flag.as_str(),
            "--mode"
                | "--seed"
                | "--assets"
                | "--windowed"
                | "--script"
                | "--screenshot"
                | "--screenshot-at"
                | "--exit-at"
                | "--connect"
                | "--name"
                | "--netsim"
                | "--record"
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
                    return Err(format!("--connect {value:?}: expected ws://host:port"));
                }
                cli.connect = Some(value)
            }
            "--name" => cli.name = Some(value),
            "--netsim" => cli.netsim = Some(NetSim::parse(&value)?),
            "--record" => cli.record = Some(value.into()),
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

fn size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once(['x', 'X'])?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    (w > 0 && h > 0).then_some((w, h))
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
        let c = p("--mode Arena --seed 7 --assets /a --windowed 800x600 --script s.ron --screenshot a.png --screenshot-at 5 --screenshot b.png --screenshot-at 9 --exit-at 9").unwrap();
        assert_eq!(c.mode.as_deref(), Some("Arena"));
        assert_eq!(
            (c.seed, c.window, c.exit_at),
            (Some(7), Some((800, 600)), Some(9))
        );
        assert_eq!(
            c.screenshots,
            vec![("a.png".into(), 5), ("b.png".into(), 9)]
        );
        assert!(c.lockstep());
        let c = p("--connect ws://100.101.174.125:9800 --name Super").unwrap();
        assert_eq!(c.connect.as_deref(), Some("ws://100.101.174.125:9800"));
        assert_eq!(c.name.as_deref(), Some("Super"));
        assert_eq!(
            p("--record s.jsonl").unwrap().record,
            Some(PathBuf::from("s.jsonl"))
        );
        assert!(p("--netsim latency=80ms,jitter=20ms,loss=2%")
            .unwrap()
            .netsim
            .is_some());
    }

    #[test]
    fn mistakes_are_refused() {
        for bad in [
            "--nope",
            "--seed",
            "--seed x",
            "--windowed 800",
            "--windowed 0x600",
            "--screenshot a.png",
            "--screenshot-at 3",
            "--screenshot a.png --screenshot-at 0",
            "--screenshot a.png --screenshot-at 10 --exit-at 9",
            "--connect localhost:9800",
            "--netsim latency=80",
            "--connect ws://h:1 --netsim latency=80ms",
        ] {
            assert!(p(bad).is_err(), "{bad} was accepted");
        }
    }
}

/// Web build: `?connect=ws://host:port&name=Super` in the page's URL.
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
            _ => {}
        }
    }
    cli
}
