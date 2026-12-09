//! QUIC transport (encrypted UDP) for native clients joining a self-hosted server (`docs/port/netcode.md` §2a,
//! brainstorm 1.27). One connection carries one reliable, ordered stream for the control messages and unreliable
//! datagrams for what already tolerates loss: the client's inputs and the server's snapshots (resent or delta-coded
//! against what the other side confirmed, 1.22). A message that does not fit a datagram goes on the stream.
//!
//! The stream's first frame is the client's account token (empty without one), so a server signs QUIC players in
//! exactly like WebSocket ones. Frames on the stream: a little-endian `u32` length, then the message.
//!
//! The game loop stays synchronous: the connection's tasks run on a small tokio runtime of their own and hand
//! whole messages over through channels, like [`crate::ws`]'s threads.
use bytes::Bytes;
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::transport::Transport;

const ALPN: &[u8] = b"rusty1v1";
/// The longest token a client may send in its first frame (ours are 26 or 64 characters).
const MAX_TOKEN: usize = 256;
/// Largest message a client takes from a server (full snapshots of a 100-player match are well under this).
const MAX_SERVER_MSG: usize = 16 * 1024 * 1024;
/// How long a new connection may take to say who it is.
const HELLO_WAIT: Duration = Duration::from_secs(5);

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("quic")
            .enable_all()
            .build()
            .expect("a tokio runtime")
    })
}

fn transport_config() -> Arc<quinn::TransportConfig> {
    let mut t = quinn::TransportConfig::default();
    // A silent connection is gone after 10 s; keep-alives hold a quiet queue open through NATs.
    t.max_idle_timeout(Some(Duration::from_secs(10).try_into().expect("small")))
        .keep_alive_interval(Some(Duration::from_secs(2)))
        .max_concurrent_bidi_streams(1u8.into())
        .max_concurrent_uni_streams(0u8.into());
    Arc::new(t)
}

/// Whether a message may travel as a datagram: the server's snapshots and the client's inputs (`protocol` tests pin
/// the first byte, postcard's variant index).
pub fn droppable(msg: &[u8], from_server: bool) -> bool {
    msg.first() == Some(if from_server { &3 } else { &1 })
}

/// One QUIC connection, either end.
pub struct QuicTransport {
    conn: quinn::Connection,
    /// What we send: server messages (snapshots droppable) or client messages (inputs droppable).
    server_side: bool,
    out: UnboundedSender<Vec<u8>>,
    inbox: Mutex<Receiver<Vec<u8>>>,
    closed: Arc<Mutex<Option<String>>>,
}

impl QuicTransport {
    fn start(
        conn: quinn::Connection,
        send: quinn::SendStream,
        recv: quinn::RecvStream,
        server_side: bool,
    ) -> Self {
        let (out, mut to_send) = unbounded_channel::<Vec<u8>>();
        let (deliver, inbox) = channel();
        let closed = Arc::new(Mutex::new(None));
        let set = |flag: &Arc<Mutex<Option<String>>>, why: String| {
            flag.lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert(why);
        };
        let limit = if server_side {
            crate::MAX_CLIENT_MSG
        } else {
            MAX_SERVER_MSG
        };
        let rt = runtime();
        let mut send = send;
        let (flag, c) = (closed.clone(), conn.clone());
        rt.spawn(async move {
            while let Some(m) = to_send.recv().await {
                let len = (m.len() as u32).to_le_bytes();
                if let Err(e) = async {
                    send.write_all(&len).await?;
                    send.write_all(&m).await
                }
                .await
                {
                    set(&flag, e.to_string());
                    return;
                }
            }
            // Dropped: what was queued (a Rejected, a Bye) is written; the stream ends once the other side has read
            // it (or after 2 s), then the connection closes.
            let _ = send.finish();
            let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
            c.close(0u8.into(), b"bye");
        });
        let (flag, tx) = (closed.clone(), deliver.clone());
        rt.spawn(async move {
            let why = read_frames(recv, limit, &tx).await;
            set(&flag, why);
        });
        let (flag, c) = (closed.clone(), conn.clone());
        rt.spawn(async move {
            loop {
                match c.read_datagram().await {
                    Ok(d) if d.len() <= limit => {
                        if deliver.send(d.to_vec()).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        set(&flag, closed_why(&e));
                        return;
                    }
                }
            }
        });
        Self {
            conn,
            server_side,
            out,
            inbox: Mutex::new(inbox),
            closed,
        }
    }

    pub fn remote(&self) -> SocketAddr {
        self.conn.remote_address()
    }

    /// The round trip QUIC measures (for the netcode docs' numbers).
    pub fn rtt(&self) -> Duration {
        self.conn.rtt()
    }
}

fn closed_why(e: &quinn::ConnectionError) -> String {
    match e {
        quinn::ConnectionError::ApplicationClosed(c) => {
            let r = String::from_utf8_lossy(&c.reason);
            if r.is_empty() {
                "closed".into()
            } else {
                format!("closed: {r}")
            }
        }
        quinn::ConnectionError::LocallyClosed => "closed".into(),
        e => e.to_string(),
    }
}

async fn read_frames(mut recv: quinn::RecvStream, limit: usize, tx: &Sender<Vec<u8>>) -> String {
    loop {
        let mut len = [0u8; 4];
        if let Err(e) = recv.read_exact(&mut len).await {
            return match e {
                quinn::ReadExactError::FinishedEarly(_) => "closed".into(),
                quinn::ReadExactError::ReadError(quinn::ReadError::ConnectionLost(c)) => {
                    closed_why(&c)
                }
                e => e.to_string(),
            };
        }
        let len = u32::from_le_bytes(len) as usize;
        if len > limit {
            return format!("message of {len} bytes, more than {limit}");
        }
        let mut m = vec![0u8; len];
        if let Err(e) = recv.read_exact(&mut m).await {
            return e.to_string();
        }
        if tx.send(m).is_err() {
            return "closed".into();
        }
    }
}

impl Transport for QuicTransport {
    fn send(&mut self, msg: Vec<u8>) {
        let fits = self
            .conn
            .max_datagram_size()
            .is_some_and(|max| msg.len() <= max);
        if fits && droppable(&msg, self.server_side) {
            // A full send buffer drops the oldest datagrams, which is what a newer snapshot wants anyway.
            let _ = self.conn.send_datagram(Bytes::from(msg));
        } else {
            let _ = self.out.send(msg);
        }
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        self.inbox
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .try_recv()
            .ok()
    }

    fn closed(&self) -> Option<String> {
        self.closed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn close(&mut self) {
        self.conn.close(0u8.into(), b"bye");
        self.closed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(|| "closed".into());
    }
}

impl Drop for QuicTransport {
    fn drop(&mut self) {
        // The writer task sees its queue end, sends what is left and closes the connection.
        drop(std::mem::replace(&mut self.out, unbounded_channel().0));
    }
}

/// The server's certificate is not checked: a self-hosted server makes its own at every start and there is no
/// authority to ask. The connection is encrypted, not authenticated.
/// shortcut: a man in the middle could read a token meant for that self-hosted server (tokens are per server, so
/// never ours); pin a certificate fingerprint (`udp://host:port?pin=...` + `--udp-cert`) if self-hosters need it.
#[derive(Debug)]
struct AnyCert(Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for AnyCert {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    // The one provider this build has (see `ws::connect`).
    #[allow(deprecated)]
    Arc::new(rustls::crypto::ring::default_provider())
}

/// `host:port` of a `udp://host:port[/...]` address.
pub fn host_port(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("udp://")?;
    let hp = rest.split(['/', '?', '#']).next()?;
    (!hp.is_empty()).then_some(hp)
}

/// Connects to `udp://host:port` (blocking until the handshake is done), signed in with `token` if any.
pub fn connect(url: &str, token: Option<&str>) -> Result<QuicTransport, String> {
    let hp = host_port(url).ok_or_else(|| format!("{url}: expected udp://host:port"))?;
    let addr = hp
        .to_socket_addrs()
        .map_err(|e| format!("{hp}: {e}"))?
        .next()
        .ok_or_else(|| format!("{hp}: no address"))?;
    let host = hp
        .rsplit_once(':')
        .map_or(hp, |h| h.0)
        .trim_matches(['[', ']']);
    let p = provider();
    let mut tls = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCert(p)))
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let crypto = QuicClientConfig::try_from(tls).map_err(|e| e.to_string())?;
    let mut cfg = quinn::ClientConfig::new(Arc::new(crypto));
    cfg.transport_config(transport_config());
    let token = token.unwrap_or("").as_bytes().to_vec();
    let rt = runtime();
    let _guard = rt.enter();
    let local: SocketAddr = if addr.is_ipv4() {
        ([0, 0, 0, 0], 0).into()
    } else {
        ([0u16; 8], 0).into()
    };
    let endpoint = quinn::Endpoint::client(local).map_err(|e| format!("UDP socket: {e}"))?;
    // Any name: the certificate is not checked; SNI must be a valid DNS name or address.
    let name = if host.parse::<std::net::IpAddr>().is_ok() || host.contains('.') {
        host
    } else {
        "rusty1v1"
    };
    rt.block_on(async move {
        let connecting = endpoint
            .connect_with(cfg, addr, name)
            .map_err(|e| format!("{url}: {e}"))?;
        let conn = tokio::time::timeout(HELLO_WAIT, connecting)
            .await
            .map_err(|_| format!("{url}: no answer (is UDP open on that port?)"))?
            .map_err(|e| format!("{url}: {e}"))?;
        let (mut send, recv) = conn.open_bi().await.map_err(|e| format!("{url}: {e}"))?;
        // The stream exists for the server once something is written: the token frame.
        send.write_all(&(token.len() as u32).to_le_bytes())
            .await
            .map_err(|e| e.to_string())?;
        send.write_all(&token).await.map_err(|e| e.to_string())?;
        // The endpoint lives as long as its connections hold it.
        drop(endpoint);
        Ok(QuicTransport::start(conn, send, recv, false))
    })
}

/// A server's QUIC endpoint (`rusty1v1-server --udp-bind`).
pub struct Listener {
    endpoint: quinn::Endpoint,
    pub addr: SocketAddr,
}

/// A connection that said who it is: the transport, the client's address and its token (`""`: none).
pub type Incoming = (QuicTransport, SocketAddr, String);

impl Listener {
    /// Binds `addr` with a fresh self-signed certificate; every connection that sends its token frame in time is
    /// handed to `on_conn` (on a blocking thread: it may sign in against the database).
    pub fn bind(
        addr: SocketAddr,
        on_conn: impl Fn(Incoming) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let cert = rcgen::generate_simple_self_signed(vec!["rusty1v1".into()])
            .map_err(|e| e.to_string())?;
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(cert.signing_key.serialize_der().into());
        let mut tls = rustls::ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(vec![cert.cert.der().clone()], key)
            .map_err(|e| e.to_string())?;
        tls.alpn_protocols = vec![ALPN.to_vec()];
        let crypto = QuicServerConfig::try_from(tls).map_err(|e| e.to_string())?;
        let mut cfg = quinn::ServerConfig::with_crypto(Arc::new(crypto));
        cfg.transport_config(transport_config());
        let rt = runtime();
        let _guard = rt.enter();
        let endpoint =
            quinn::Endpoint::server(cfg, addr).map_err(|e| format!("--udp-bind {addr}: {e}"))?;
        let addr = endpoint.local_addr().map_err(|e| e.to_string())?;
        let on_conn = Arc::new(on_conn);
        let ep = endpoint.clone();
        rt.spawn(async move {
            while let Some(incoming) = ep.accept().await {
                let on_conn = on_conn.clone();
                tokio::spawn(async move {
                    let Ok(Some((t, peer, token))) =
                        tokio::time::timeout(HELLO_WAIT, hello(incoming)).await
                    else {
                        return;
                    };
                    let _ = tokio::task::spawn_blocking(move || on_conn((t, peer, token))).await;
                });
            }
        });
        Ok(Self { endpoint, addr })
    }

    /// Closes every connection and the socket.
    pub fn stop(&self) {
        self.endpoint.close(0u8.into(), b"server stopping");
    }
}

/// The handshake and the token frame.
async fn hello(incoming: quinn::Incoming) -> Option<(QuicTransport, SocketAddr, String)> {
    let conn = incoming.await.ok()?;
    let (send, mut recv) = conn.accept_bi().await.ok()?;
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await.ok()?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_TOKEN {
        conn.close(1u8.into(), b"bad token");
        return None;
    }
    let mut token = vec![0u8; len];
    recv.read_exact(&mut token).await.ok()?;
    let token = String::from_utf8(token).ok()?;
    let peer = conn.remote_address();
    Some((QuicTransport::start(conn, send, recv, true), peer, token))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::NetSim;
    use std::net::UdpSocket;
    use std::time::Instant;

    fn wait_for(t: &mut QuicTransport, what: &str) -> Vec<u8> {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(m) = t.recv() {
                return m;
            }
            assert!(Instant::now() < end, "no {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn server() -> (Listener, Receiver<Incoming>) {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let l = Listener::bind("127.0.0.1:0".parse().unwrap(), move |c| {
            let _ = tx.lock().unwrap().send(c);
        })
        .unwrap();
        (l, rx)
    }

    #[test]
    fn messages_and_the_token_both_ways() {
        let (l, rx) = server();
        let mut c = connect(&format!("udp://{}", l.addr), Some("abc")).unwrap();
        let (mut s, peer, token) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(token, "abc");
        assert_eq!(peer.ip(), l.addr.ip());
        // Control on the stream, in order; inputs as datagrams; a big one falls back to the stream.
        c.send(vec![0, 1, 2]);
        c.send(vec![1; 100]);
        c.send(vec![1; 5000]);
        // A datagram may overtake the stream (no order between the two; only the stream is ordered).
        let mut got: Vec<_> = ["hello", "input", "big input"]
            .map(|w| wait_for(&mut s, w))
            .into();
        got.sort_by_key(Vec::len);
        assert_eq!(got, vec![vec![0, 1, 2], vec![1; 100], vec![1; 5000]]);
        s.send(vec![3; 200]);
        s.send(vec![2, 9]);
        let mut got = vec![wait_for(&mut c, "snapshot"), wait_for(&mut c, "queued")];
        got.sort();
        assert_eq!(got, vec![vec![2, 9], vec![3; 200]]);
        // Rejected, then the server drops it: the client reads it, then sees the close.
        s.send(vec![1, 7]);
        drop(s);
        assert_eq!(wait_for(&mut c, "rejected"), vec![1, 7]);
        let end = Instant::now() + Duration::from_secs(5);
        while c.closed().is_none() {
            assert!(Instant::now() < end, "never closed");
            std::thread::sleep(Duration::from_millis(5));
        }
        l.stop();
    }

    #[test]
    fn oversized_messages_and_tokens_are_refused() {
        let (l, rx) = server();
        let mut c = connect(&format!("udp://{}", l.addr), None).unwrap();
        let (mut s, _, token) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(token, "");
        c.send(vec![0; crate::MAX_CLIENT_MSG + 1]);
        let end = Instant::now() + Duration::from_secs(5);
        while s.closed().is_none() {
            assert!(Instant::now() < end, "a huge message was taken");
            assert!(s.recv().is_none());
            std::thread::sleep(Duration::from_millis(5));
        }
        let long = "x".repeat(MAX_TOKEN + 1);
        let _c2 = connect(&format!("udp://{}", l.addr), Some(&long)).unwrap();
        assert!(
            rx.recv_timeout(Duration::from_secs(1)).is_err(),
            "a long token is no hello"
        );
        assert!(connect("udp://", None).is_err() && host_port("ws://x").is_none());
        l.stop();
    }

    /// A UDP relay between client and server that delays and drops datagrams (real sockets both ways).
    fn relay(to: SocketAddr, n: NetSim) -> SocketAddr {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = sock.local_addr().unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(1)))
            .unwrap();
        std::thread::spawn(move || {
            let mut rng = rusty1v1_sim::rng::Rng::new(7);
            let mut client = None;
            let mut queue: Vec<(Instant, SocketAddr, Vec<u8>)> = Vec::new();
            let mut buf = [0u8; 2048];
            loop {
                if let Ok((len, from)) = sock.recv_from(&mut buf) {
                    let dest = if from == to {
                        match client {
                            Some(c) => c,
                            None => continue,
                        }
                    } else {
                        client = Some(from);
                        to
                    };
                    if rng.next_f32() >= n.loss {
                        let j = rng.range(n.jitter.as_secs_f32());
                        let at =
                            Instant::now() + Duration::from_secs_f32(n.latency.as_secs_f32() + j);
                        queue.push((at, dest, buf[..len].to_vec()));
                    }
                }
                let now = Instant::now();
                queue.retain(|(at, dest, m)| {
                    let due = *at <= now;
                    if due {
                        let _ = sock.send_to(m, dest);
                    }
                    !due
                });
            }
        });
        addr
    }

    #[test]
    fn datagrams_survive_latency_and_loss_and_the_stream_stays_whole() {
        let (l, rx) = server();
        let n = NetSim::parse("latency=40ms,jitter=10ms,loss=10%").unwrap();
        let via = relay(l.addr, n);
        let t0 = Instant::now();
        let mut c = connect(&format!("udp://{via}"), None).unwrap();
        let (mut s, _, _) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let handshake = t0.elapsed();
        assert!(
            handshake >= Duration::from_millis(80),
            "a round trip at least: {handshake:?}"
        );
        // 100 reliable and 100 droppable messages: every reliable one arrives in order, most datagrams do.
        // Paced like ticks: datagrams queued together share a packet, and one lost packet takes them all (seen at
        // 30-60 % loss in a burst under CPU load), which is QUIC, not the relay's 10 %.
        for i in 0..100u8 {
            c.send(vec![0, i]);
            c.send(vec![1, i]);
            std::thread::sleep(Duration::from_millis(5));
        }
        let (mut reliable, mut datagrams) = (Vec::new(), 0);
        let end = Instant::now() + Duration::from_secs(10);
        while reliable.len() < 100 && Instant::now() < end {
            match s.recv() {
                Some(m) if m[0] == 0 => reliable.push(m[1]),
                Some(_) => datagrams += 1,
                None => std::thread::sleep(Duration::from_millis(2)),
            }
        }
        std::thread::sleep(Duration::from_millis(200));
        datagrams += std::iter::from_fn(|| s.recv()).count();
        assert_eq!(
            reliable,
            (0..100).collect::<Vec<_>>(),
            "the stream is whole and in order"
        );
        assert!(
            (60..=100).contains(&datagrams),
            "{datagrams} of 100 datagrams through 10% loss"
        );
        assert!(c.rtt() >= Duration::from_millis(60), "rtt {:?}", c.rtt());
        l.stop();
    }
}
