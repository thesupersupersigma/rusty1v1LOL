//! What a session runs over: whole binary messages in, whole messages out. WebSocket is the
//! baseline (`ws`, and the web client's own); UDP or WebTransport can be added behind the same
//! trait. [`pair`] is the in-memory pipe of offline play, with an optional network simulator.
use rusty1v1_sim::rng::Rng;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A clock for the network simulator that tests move by hand: microseconds since the start.
pub type VirtualClock = Arc<AtomicU64>;

pub trait Transport: Send + Sync {
    /// Queues one message; never blocks. Sending on a closed transport does nothing.
    fn send(&mut self, msg: Vec<u8>);
    /// The next message that has arrived, if any; never blocks.
    fn recv(&mut self) -> Option<Vec<u8>>;
    /// Why the connection is gone, once it is (messages that arrived before can still be read).
    fn closed(&self) -> Option<String>;
    fn close(&mut self);
}

/// Simulated network for the in-memory pipe: every message waits `latency` ± `jitter` (one way)
/// and is lost with probability `loss`. Messages may overtake each other, as UDP datagrams do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetSim {
    pub latency: Duration,
    pub jitter: Duration,
    /// 0..=1.
    pub loss: f32,
}

impl NetSim {
    /// `latency=80ms,jitter=20ms,loss=2%` (any subset, any order).
    pub fn parse(s: &str) -> Result<Self, String> {
        let mut n = NetSim {
            latency: Duration::ZERO,
            jitter: Duration::ZERO,
            loss: 0.0,
        };
        for part in s.split(',').filter(|p| !p.is_empty()) {
            let (k, v) = part
                .split_once('=')
                .ok_or_else(|| format!("netsim {part:?}: expected key=value"))?;
            let ms = || {
                v.strip_suffix("ms")
                    .and_then(|x| x.parse::<u64>().ok())
                    .map(Duration::from_millis)
                    .ok_or_else(|| format!("netsim {k}={v:?}: expected milliseconds, e.g. 80ms"))
            };
            match k {
                "latency" => n.latency = ms()?,
                "jitter" => n.jitter = ms()?,
                "loss" => {
                    n.loss = v
                        .strip_suffix('%')
                        .and_then(|x| x.parse::<f32>().ok())
                        .filter(|p| (0.0..=100.0).contains(p))
                        .ok_or_else(|| {
                            format!("netsim loss={v:?}: expected a percentage, e.g. 2%")
                        })?
                        / 100.0
                }
                _ => return Err(format!("netsim: unknown key {k:?} (latency, jitter, loss)")),
            }
        }
        if n.jitter > n.latency {
            return Err("netsim: jitter larger than latency".into());
        }
        Ok(n)
    }
}

struct Pipe {
    /// Per direction: (deliver at, message). `None`: no network simulator, deliver now.
    queues: [Vec<(Option<Duration>, Vec<u8>)>; 2],
    closed: Option<String>,
    netsim: Option<(NetSim, Rng)>,
    /// Only with a network simulator: `Instant::now` panics in the browser (no clock in std there).
    start: Option<Instant>,
    clock: Option<VirtualClock>,
}

impl Pipe {
    fn now(&self) -> Duration {
        match &self.clock {
            Some(c) => Duration::from_micros(c.load(Ordering::Relaxed)),
            None => self.start.map_or(Duration::ZERO, |s| s.elapsed()),
        }
    }
}

/// One end of an in-memory pipe ([`pair`]).
pub struct MemEnd {
    pipe: Arc<Mutex<Pipe>>,
    /// The queue this end reads from; it writes to the other.
    side: usize,
}

/// Two connected ends. With `netsim`, delays are measured on the wall clock (native only).
pub fn pair(netsim: Option<NetSim>, seed: u64) -> (MemEnd, MemEnd) {
    pair_with_clock(netsim, seed, None)
}

/// [`pair`] whose network simulator reads `clock` instead of the wall clock (tests).
pub fn pair_with_clock(
    netsim: Option<NetSim>,
    seed: u64,
    clock: Option<VirtualClock>,
) -> (MemEnd, MemEnd) {
    let pipe = Arc::new(Mutex::new(Pipe {
        queues: [Vec::new(), Vec::new()],
        closed: None,
        netsim: netsim.map(|n| (n, Rng::new(seed))),
        start: netsim.is_some().then(Instant::now),
        clock,
    }));
    (
        MemEnd {
            pipe: pipe.clone(),
            side: 0,
        },
        MemEnd { pipe, side: 1 },
    )
}

impl MemEnd {
    fn pipe(&self) -> std::sync::MutexGuard<'_, Pipe> {
        self.pipe.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Transport for MemEnd {
    fn send(&mut self, msg: Vec<u8>) {
        let mut p = self.pipe();
        if p.closed.is_some() {
            return;
        }
        let now = p.netsim.is_some().then(|| p.now());
        let at = match (&mut p.netsim, now) {
            (Some((n, rng)), Some(now)) => {
                if rng.next_f32() < n.loss {
                    return;
                }
                // parse() keeps jitter <= latency, so the delay is never negative.
                let j = rng.range(n.jitter.as_secs_f32());
                Some(now + Duration::from_secs_f32(n.latency.as_secs_f32() + j))
            }
            _ => None,
        };
        p.queues[1 - self.side].push((at, msg));
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        let mut p = self.pipe();
        let now = p.netsim.is_some().then(|| p.now());
        let q = &mut p.queues[self.side];
        let i = q
            .iter()
            .enumerate()
            .filter(|(_, m)| m.0.is_none_or(|t| Some(t) <= now))
            .min_by_key(|(_, m)| m.0)
            .map(|(i, _)| i)?;
        Some(q.remove(i).1)
    }

    fn closed(&self) -> Option<String> {
        self.pipe().closed.clone()
    }

    fn close(&mut self) {
        let mut p = self.pipe();
        p.closed.get_or_insert_with(|| "closed".into());
    }
}

impl Drop for MemEnd {
    fn drop(&mut self) {
        self.close();
    }
}

/// Transports are boxed where the kind is chosen at run time.
impl Transport for Box<dyn Transport> {
    fn send(&mut self, msg: Vec<u8>) {
        (**self).send(msg)
    }
    fn recv(&mut self) -> Option<Vec<u8>> {
        (**self).recv()
    }
    fn closed(&self) -> Option<String> {
        (**self).closed()
    }
    fn close(&mut self) {
        (**self).close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn netsim_parses() {
        let n = NetSim::parse("latency=80ms,jitter=20ms,loss=2%").unwrap();
        assert_eq!(n.latency, Duration::from_millis(80));
        assert_eq!(n.jitter, Duration::from_millis(20));
        assert!((n.loss - 0.02).abs() < 1e-6);
        assert!(NetSim::parse("latency=80").is_err());
        assert!(NetSim::parse("loss=200%").is_err());
        assert!(NetSim::parse("speed=1ms").is_err());
        assert!(NetSim::parse("latency=10ms,jitter=20ms").is_err());
    }

    #[test]
    fn pipe_delivers_in_order_without_netsim_and_reports_close() {
        let (mut a, mut b) = pair(None, 0);
        a.send(vec![1]);
        a.send(vec![2]);
        b.send(vec![3]);
        assert_eq!(b.recv(), Some(vec![1]));
        assert_eq!(b.recv(), Some(vec![2]));
        assert_eq!(b.recv(), None);
        assert_eq!(a.recv(), Some(vec![3]));
        drop(a);
        assert!(b.closed().is_some());
    }

    #[test]
    fn netsim_delays_and_drops() {
        let n = NetSim::parse("latency=30ms,jitter=10ms,loss=50%").unwrap();
        let (mut a, mut b) = pair(Some(n), 1);
        for i in 0..200u8 {
            a.send(vec![i]);
        }
        assert_eq!(b.recv(), None, "arrived before the latency");
        std::thread::sleep(Duration::from_millis(45));
        let got = std::iter::from_fn(|| b.recv()).count();
        assert!((60..140).contains(&got), "{got} of 200 with 50% loss");
    }
}
