//! Abuse protection for a public server (brainstorm 1.26, `docs/port/backend.md` §3a): token buckets per key (an IP or an
//! account), and which address a request really came from.
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Instant;

/// Keys kept before idle ones are dropped (a full bucket is the same as no entry).
const MAX_KEYS: usize = 10_000;

/// A token bucket per key: `burst` requests at once, refilled at `per_s` a second.
pub struct Limiter {
    per_s: f64,
    burst: f64,
    buckets: Mutex<HashMap<String, (f64, Instant)>>,
}

impl Limiter {
    pub fn new(per_s: f64, burst: f64) -> Self {
        Self {
            per_s,
            burst,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Takes one token for `key`; `false`: over the limit.
    pub fn allow(&self, key: &str) -> bool {
        self.allow_at(key, Instant::now())
    }

    pub fn allow_at(&self, key: &str, now: Instant) -> bool {
        let mut b = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if b.len() >= MAX_KEYS && !b.contains_key(key) {
            let (per_s, burst) = (self.per_s, self.burst);
            b.retain(|_, (t, at)| {
                *t + now.saturating_duration_since(*at).as_secs_f64() * per_s < burst
            });
            if b.len() >= MAX_KEYS {
                // Every key is busy: a flood from many addresses. Refusing a newcomer beats growing without bound.
                return false;
            }
        }
        let (tokens, at) = b.entry(key.to_owned()).or_insert((self.burst, now));
        *tokens = (*tokens + now.saturating_duration_since(*at).as_secs_f64() * self.per_s)
            .min(self.burst);
        *at = now;
        if *tokens >= 1.0 {
            *tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// The proxies whose `CF-Connecting-IP` is believed (`--trust-proxy`): exact addresses, CIDR ranges, or `private`
/// (loopback and private ranges: Coolify's Traefik on its Docker network). Empty: the peer address is the client.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Proxies(Vec<(IpAddr, u8)>);

impl Proxies {
    /// `private,203.0.113.7,10.0.0.0/8,fd00::/8`.
    pub fn parse(s: &str) -> Result<Self, String> {
        let mut v = Vec::new();
        for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            if part == "private" {
                for p in [
                    "127.0.0.0/8",
                    "10.0.0.0/8",
                    "172.16.0.0/12",
                    "192.168.0.0/16",
                    "::1/128",
                    "fc00::/7",
                ] {
                    v.extend(Self::parse(p)?.0);
                }
                continue;
            }
            let (ip, bits) = part.split_once('/').unwrap_or((part, ""));
            let ip: IpAddr = ip
                .parse()
                .map_err(|_| format!("--trust-proxy {part:?}: not an address"))?;
            let max = if ip.is_ipv4() { 32 } else { 128 };
            let bits = if bits.is_empty() {
                max
            } else {
                bits.parse::<u8>()
                    .ok()
                    .filter(|b| *b <= max)
                    .ok_or_else(|| format!("--trust-proxy {part:?}: bad prefix length"))?
            };
            v.push((ip, bits));
        }
        Ok(Self(v))
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        self.0.iter().any(|&(net, bits)| same_prefix(net, ip, bits))
    }

    /// Who is asking: `CF-Connecting-IP` when the connection came from a trusted proxy (the tunnel), else the peer.
    pub fn client(&self, peer: IpAddr, cf_connecting_ip: &str) -> IpAddr {
        match cf_connecting_ip.trim().parse() {
            Ok(ip) if self.contains(peer) => ip,
            _ => peer,
        }
    }
}

fn same_prefix(a: IpAddr, b: IpAddr, bits: u8) -> bool {
    let (a, b, len) = match (a, b) {
        (IpAddr::V4(a), IpAddr::V4(b)) => (u32::from(a) as u128, u32::from(b) as u128, 32),
        (IpAddr::V6(a), IpAddr::V6(b)) => (u128::from(a), u128::from(b), 128),
        _ => return false,
    };
    let shift = len - u32::from(bits);
    shift >= len || a >> shift == b >> shift
}

/// The rate-limit key of an address: IPv4 as is, IPv6 by its /64 (one home or host gets a whole /64).
pub fn ip_key(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(a) => a.to_string(),
        IpAddr::V6(a) => format!("{:x}::/64", u128::from(a) >> 64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn buckets_refill() {
        let l = Limiter::new(1.0, 3.0);
        let t = Instant::now();
        assert!((0..3).all(|_| l.allow_at("a", t)));
        assert!(!l.allow_at("a", t), "burst used up");
        assert!(l.allow_at("b", t), "another key has its own bucket");
        assert!(!l.allow_at("a", t + Duration::from_millis(500)));
        assert!(
            l.allow_at("a", t + Duration::from_millis(1600)),
            "one token a second"
        );
    }

    #[test]
    fn many_keys_stay_bounded() {
        let l = Limiter::new(0.001, 1.0);
        let t = Instant::now();
        for i in 0..MAX_KEYS {
            assert!(l.allow_at(&i.to_string(), t));
        }
        assert!(!l.allow_at("new", t), "all busy: refused, not grown");
        let l = Limiter::new(1.0, 1.0);
        for i in 0..MAX_KEYS {
            l.allow_at(&i.to_string(), t);
        }
        assert!(
            l.allow_at("new", t + Duration::from_secs(2)),
            "idle keys are dropped"
        );
    }

    #[test]
    fn the_tunnels_header_only_from_a_trusted_proxy() {
        let p = Proxies::parse("private, 203.0.113.7").unwrap();
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(p.client(ip("10.0.1.5"), "198.51.100.9"), ip("198.51.100.9"));
        assert_eq!(
            p.client(ip("203.0.113.7"), "198.51.100.9"),
            ip("198.51.100.9")
        );
        assert_eq!(
            p.client(ip("198.51.100.1"), "1.2.3.4"),
            ip("198.51.100.1"),
            "spoofed from outside"
        );
        assert_eq!(p.client(ip("10.0.1.5"), "garbage"), ip("10.0.1.5"));
        assert_eq!(
            Proxies::default().client(ip("10.0.1.5"), "1.2.3.4"),
            ip("10.0.1.5")
        );
        assert!(
            p.contains(ip("::1")) && p.contains(ip("fd12::1")) && !p.contains(ip("2001:db8::1"))
        );
        assert!(Proxies::parse("10.0.0.0/33").is_err() && Proxies::parse("nope").is_err());
        assert!(Proxies::parse("0.0.0.0/0").unwrap().contains(ip("8.8.8.8")));
        assert_eq!(
            ip_key(ip("2001:db8:1:2:3:4:5:6")),
            ip_key(ip("2001:db8:1:2::9"))
        );
    }
}
