//! Smoothness harness: the client's per-frame logic with simulated frame timings, offline and
//! through the loopback (a second, scripted player on the same in-process server), measuring what
//! a player would see: how evenly the own player, the camera and the other player move per frame.
use super::*;
use rusty1v1_protocol::room::{Host, Room};
use rusty1v1_protocol::session::Session;
use rusty1v1_protocol::transport::{pair_with_clock, NetSim, VirtualClock};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Frame timings to drive the client with.
#[derive(Debug, Clone, Copy)]
pub enum Frames {
    Hz(f64),
    /// Each frame 1/90..1/30 s, pseudo-random.
    Uneven,
}

impl Frames {
    fn dt(self, i: u64) -> f64 {
        match self {
            Frames::Hz(hz) => 1.0 / hz,
            Frames::Uneven => {
                let x = (i
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407)
                    >> 33) as f64
                    / f64::from(1u32 << 31);
                1.0 / 90.0 + x * (1.0 / 30.0 - 1.0 / 90.0)
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Net {
    Offline,
    /// In-process server with a second player; the own connection through this simulator.
    Loopback(Option<NetSim>),
}

/// The players' champion: one whose passive leaves the walk alone (the default, Quick, runs 45 % faster from 6 s out
/// of combat, On The Run, and the walk measured here must keep one speed).
const CHAMPION: &str = "lol.1v1.champions.sentinel";

/// Seconds measured: walking straight, then walking and turning.
const MEASURE_FROM: f64 = 3.0;
const TURN_FROM: f64 = 5.0;
const END: f64 = 9.0;
/// Mouse turn while turning, radians per second.
const TURN_RATE: f32 = 1.5;
/// When the server moves the own player by itself (`run_nudged`).
const NUDGE_AT: f64 = 4.0;

#[derive(Debug, Default)]
pub struct Report {
    pub frames: usize,
    /// Own player, drawn: horizontal speed per frame, its mean and spread (std / mean).
    pub local_speed_mean: f32,
    pub local_speed_cv: f32,
    pub local_backwards: usize,
    pub local_still: usize,
    /// The largest horizontal step of the drawn own player in one frame (m).
    pub local_max_step: f32,
    /// Camera: frames with mouse input where the view did not turn.
    pub camera_unturned: usize,
    /// Snapshots whose state of the own player differed from what was predicted for that tick.
    pub snapshots: usize,
    pub corrections: usize,
    pub max_error: f32,
    /// Other player, drawn.
    pub remote_speed_mean: f32,
    pub remote_speed_cv: f32,
    pub remote_backwards: usize,
    pub remote_pops: usize,
}

fn spread(v: &[f32]) -> (f32, f32) {
    let n = v.len().max(1) as f32;
    let mean = v.iter().sum::<f32>() / n;
    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n;
    (mean, var.sqrt() / mean.max(1e-6))
}

/// What the renderer drew in one frame.
struct Drawn {
    t: f64,
    dt: f64,
    local: Vec3,
    camera_yaw: f32,
    remote: Option<Vec3>,
    turning: bool,
}

fn walk(yaw: f32) -> PlayerInput {
    PlayerInput {
        move_y: 1.0,
        yaw,
        ..default()
    }
}

/// The client's frame logic (`Sim::advance`, then `Sim::feet` and `Sim::camera` drawn) with
/// simulated frame timings, the own player walking straight and then turning with the mouse.
pub fn run(frames: Frames, net: Net) -> Report {
    run_nudged(frames, net, None)
}

/// [`run`], and at [`NUDGE_AT`] the server moves the own player by `nudge` (loopback only): a
/// correction the client could not predict.
pub fn run_nudged(frames: Frames, net: Net, mut nudge: Option<Vec3>) -> Report {
    let data = tests::data();
    let clock: VirtualClock = Default::default();
    let mut host = None;
    let mut remote: Option<Session> = None;
    let mut sim = match net {
        Net::Offline => {
            let skin = data.skins.default.clone();
            let mut j = Joining::offline(
                &data,
                "Practice",
                1,
                None,
                None,
                "Player",
                (&skin, "", CHAMPION),
            )
            .unwrap();
            assert!(j.poll());
            j.into_sim()
        }
        Net::Loopback(netsim) => {
            let mut h = Host::new(Room::new(&data, "Practice", 1, 2).unwrap());
            let (server_end, client_end) = pair_with_clock(netsim, 1, Some(clock.clone()));
            h.add(Box::new(server_end));
            let (rs, rc) = pair_with_clock(None, 2, Some(clock.clone()));
            h.add(Box::new(rs));
            let mut j = Joining {
                session: Session::queue(
                    Box::new(client_end),
                    data.clone(),
                    "me",
                    (&data.skins.default, "", CHAMPION),
                    "",
                    None,
                    1,
                ),
                local: None,
                script: None,
                server: Some("loopback".into()),
            };
            let mut r = Session::queue(
                Box::new(rc),
                data.clone(),
                "them",
                (&data.skins.default, "", CHAMPION),
                "",
                None,
                0,
            );
            let mut waited = 0;
            while !j.poll() {
                h.exchange();
                r.update();
                waited += 1;
                clock.fetch_add(10_000, Ordering::Relaxed);
                assert!(waited < 100, "never joined");
            }
            h.exchange();
            r.update();
            host = Some(h);
            remote = Some(r);
            j.into_sim()
        }
    };
    let me = sim.me;
    // Nobody walks into a body (players block each other since Task 18). The two spawn at (40, -50) and (60, -50) in
    // join order; the Practice dummies stand east of them (`practice.ron`: (60, -55), (60, -45), (67.68, -55..-45)).
    // The own player walks west (-X) along z = -50, the other north-west, 3.5 m clear of the dummy at (60, -45) and
    // off the own player's line from either spawn.
    let mut look = std::f32::consts::FRAC_PI_2;
    let mut remote_yaw = 3.0 * std::f32::consts::FRAC_PI_4;
    // Two machines: the server's ticks are out of phase with the client's frames and its clock
    // runs 0.05 % slow.
    let (mut t, mut server_next) = (0.0f64, 0.023f64);
    let dt_tick = f64::from(sim.world().cfg.dt);
    let mut drawn = Vec::new();
    let mut report = Report::default();
    sim.probe.recording = true;
    let mut i = 0;
    while t < END {
        let dt = frames.dt(i);
        i += 1;
        t += dt;
        clock.store((t * 1e6) as u64, Ordering::Relaxed);
        // The server keeps its own 20 Hz; the other player sends right before each step.
        if let (Some(h), Some(r)) = (&mut host, &mut remote) {
            while server_next <= t {
                r.update();
                r.take_events();
                if t >= TURN_FROM {
                    remote_yaw += TURN_RATE * dt_tick as f32;
                }
                for _ in 0..r.commands_due() {
                    r.send(walk(remote_yaw));
                }
                if let Some(n) = nudge.filter(|_| server_next >= NUDGE_AT) {
                    let at = h.room.world().avatars[me as usize].pos;
                    h.room.teleport(me, at + n);
                    nudge = None;
                }
                h.tick();
                server_next += dt_tick * 1.0005;
            }
        }
        let turning = t >= TURN_FROM;
        if turning {
            look += TURN_RATE * dt as f32;
        }
        sim.set_now(t);
        // Bevy's virtual clock caps a frame at 250 ms offline, 1 s online (`main.rs`).
        sim.advance(Duration::from_secs_f64(dt), None, || walk(look));
        for r in std::mem::take(&mut sim.probe.records) {
            if let (
                Record::Snapshot {
                    server,
                    predicted: Some(p),
                    ..
                },
                true,
            ) = (r, t >= MEASURE_FROM)
            {
                let err = p.distance(server);
                report.snapshots += 1;
                report.corrections += usize::from(err > 0.0);
                report.max_error = report.max_error.max(err);
            }
        }
        let alpha = sim.alpha();
        let local = sim.feet(me, alpha);
        let pivot = local + Vec3::Y * 1.5;
        let cam = sim.camera(pivot, look, 0.0, alpha);
        let other = sim
            .world()
            .avatars
            .iter()
            .find(|a| a.id != me && a.kind == rusty1v1_sim::player::AvatarKind::Human);
        drawn.push(Drawn {
            t,
            dt,
            local,
            camera_yaw: rusty1v1_sim::camera::angles(cam.forward).0,
            remote: other.map(|a| sim.feet(a.id, alpha)),
            turning,
        });
    }
    measure(&drawn, &mut report);
    report
}

fn measure(drawn: &[Drawn], r: &mut Report) {
    let (mut local, mut remote) = (Vec::new(), Vec::new());
    for w in drawn.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if a.t < MEASURE_FROM {
            continue;
        }
        r.frames += 1;
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
        let step = flat(b.local - a.local);
        local.push(step.length() / b.dt as f32);
        r.local_max_step = r.local_max_step.max(step.length());
        r.local_still += usize::from(step.length() < 1e-5);
        if b.turning && (b.camera_yaw - a.camera_yaw).abs() < 1e-6 {
            r.camera_unturned += 1;
        }
        if let (Some(ra), Some(rb)) = (a.remote, b.remote) {
            remote.push(flat(rb - ra).length() / b.dt as f32);
        }
    }
    for w in drawn.windows(3) {
        if w[0].t < MEASURE_FROM {
            continue;
        }
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
        let back = |p: [Vec3; 3]| flat(p[1] - p[0]).dot(flat(p[2] - p[1])) < 0.0;
        r.local_backwards += usize::from(back([w[0].local, w[1].local, w[2].local]));
        if let (Some(a), Some(b), Some(c)) = (w[0].remote, w[1].remote, w[2].remote) {
            r.remote_backwards += usize::from(back([a, b, c]));
        }
    }
    (r.local_speed_mean, r.local_speed_cv) = spread(&local);
    if !remote.is_empty() {
        (r.remote_speed_mean, r.remote_speed_cv) = spread(&remote);
        // A pop: a frame where the other player moved twice as fast as walking, or stood still.
        r.remote_pops = remote
            .iter()
            .filter(|&&s| s > 2.0 * r.remote_speed_mean || s < 0.05 * r.remote_speed_mean)
            .count();
    }
}

#[test]
#[ignore = "prints the numbers; run with --ignored --nocapture"]
fn print_smoothness() {
    let nets = [
        ("offline", Net::Offline),
        ("loopback 0ms", Net::Loopback(None)),
        (
            "loopback LAN 3+-2ms",
            Net::Loopback(Some(NetSim {
                latency: Duration::from_millis(3),
                jitter: Duration::from_millis(2),
                loss: 0.0,
            })),
        ),
        (
            "loopback 80+-20ms 2%",
            Net::Loopback(Some(NetSim {
                latency: Duration::from_millis(80),
                jitter: Duration::from_millis(20),
                loss: 0.02,
            })),
        ),
    ];
    for (fname, f) in [
        ("60Hz", Frames::Hz(60.0)),
        ("144Hz", Frames::Hz(144.0)),
        ("30-90Hz", Frames::Uneven),
    ] {
        for (nname, n) in nets {
            eprintln!("{fname:8} {nname:22} {:?}", run(f, n));
        }
        let lan = Net::Loopback(Some(NetSim {
            latency: Duration::from_millis(3),
            jitter: Duration::from_millis(2),
            loss: 0.0,
        }));
        let r = run_nudged(f, lan, Some(Vec3::new(0.3, 0.0, 0.0)));
        eprintln!("{fname:8} {:22} {r:?}", "LAN, nudged 0.3 m");
    }
}

/// Per-frame speed spread (std / mean) allowed for a walking player, own or other: 2 %. Steering
/// the clock (98-109 % speed for a while) and fitting the remote delay stay under 1 %; v0.6.0
/// had 9 % (own, 80 ms) and 35-110 % (other player, with jitter).
const MAX_SPREAD: f32 = 0.02;

fn lossy() -> NetSim {
    NetSim {
        latency: Duration::from_millis(80),
        jitter: Duration::from_millis(20),
        loss: 0.02,
    }
}

const FRAMES: [Frames; 3] = [Frames::Hz(60.0), Frames::Hz(144.0), Frames::Uneven];

fn assert_smooth(net: Net, mispredictions: usize) {
    for f in FRAMES {
        let r = run(f, net);
        let at = format!("{f:?} {net:?}: {r:?}");
        assert!(r.frames > 200, "{at}");
        assert_eq!((r.local_backwards, r.local_still), (0, 0), "{at}");
        assert!(r.local_speed_cv < MAX_SPREAD, "{at}");
        assert_eq!(r.camera_unturned, 0, "camera missed mouse input: {at}");
        assert!(r.corrections <= mispredictions, "{at}");
        if let Net::Loopback(_) = net {
            assert!(r.snapshots > 100, "{at}");
            assert_eq!((r.remote_backwards, r.remote_pops), (0, 0), "{at}");
            assert!(r.remote_speed_cv < MAX_SPREAD, "{at}");
        }
    }
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn offline_is_smooth() {
    assert_smooth(Net::Offline, 0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn loopback_is_smooth_and_predicted_exactly() {
    assert_smooth(Net::Loopback(None), 0);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn loopback_with_latency_jitter_and_loss_is_smooth() {
    assert_smooth(Net::Loopback(Some(lossy())), 2);
}

#[test]
#[cfg_attr(not(game_data), ignore = "needs data/original: make it with tools/gen-data.sh")]
fn a_correction_fades_instead_of_jumping() {
    let lan = Net::Loopback(Some(NetSim {
        latency: Duration::from_millis(3),
        jitter: Duration::from_millis(2),
        loss: 0.0,
    }));
    let nudge = 0.3;
    for f in FRAMES {
        let calm = run(f, lan);
        let r = run_nudged(f, lan, Some(Vec3::new(nudge, 0.0, 0.0)));
        assert!(r.corrections > 0, "the nudge was predicted? {r:?}");
        // No frame moves the own player further than a normal frame's walk plus 1.5 times its
        // share of a 100 ms fade of the correction (a snap would add all 0.3 m to one frame).
        let longest = match f {
            Frames::Hz(hz) => 1.0 / hz,
            Frames::Uneven => 1.0 / 30.0,
        } as f32;
        let allowed = calm.local_max_step + 1.5 * nudge * longest / 0.1;
        assert!(
            r.local_max_step < allowed,
            "{f:?}: {} m in one frame, allowed {allowed} m",
            r.local_max_step
        );
    }
}
