//! WebSocket transport for native programs (the server, the native client, test clients): per
//! connection a reader thread blocks on the socket and a writer thread on the outgoing channel,
//! so the game loop never blocks and nothing polls. `wss://` (a client through the Cloudflare Tunnel,
//! `docs/port/deploy.md`) uses rustls with the webpki roots and one thread for both directions,
//! because a TLS stream cannot be split between two threads.
use std::io::{Cursor, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tungstenite::protocol::{Role, WebSocket};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Error, Message};

use crate::transport::Transport;

pub struct WsTransport {
    out: Sender<Vec<u8>>,
    inbox: Mutex<Receiver<Vec<u8>>>,
    closed: Arc<Mutex<Option<String>>>,
}

/// Connects to `url` (`ws://host:port[/ws]` or `wss://host[/ws]`), blocking until the handshake is done.
pub fn connect(url: &str) -> Result<WsTransport, String> {
    if url.starts_with("wss://") {
        // The one provider this build has (aws-lc-rs would need cmake and nasm for every target);
        // a second call, or another crate's, is fine. No post-quantum key exchange: Cloudflare
        // falls back to X25519.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let (ws, _) = tungstenite::connect(url).map_err(|e| format!("{url}: {e}"))?;
    let s = match ws.get_ref() {
        MaybeTlsStream::Plain(s) => s,
        MaybeTlsStream::Rustls(t) => {
            t.sock.set_nodelay(true).map_err(|e| e.to_string())?;
            return Ok(spawn_tls(ws));
        }
        _ => return Err(format!("{url}: unsupported stream")),
    };
    s.set_nodelay(true).map_err(|e| e.to_string())?;
    let writer = s.try_clone().map_err(|e| e.to_string())?;
    // Same socket: the reader keeps the handshake's object (and whatever it has buffered).
    Ok(spawn(ws, writer, Role::Client))
}

/// Server side: the WebSocket handshake on an accepted connection (blocking, at most 5 s).
pub fn accept(stream: TcpStream) -> Result<WsTransport, String> {
    accept_after(stream, Vec::new())
}

/// [`accept`] when `head`, the start of the handshake request, was already read from `stream` (a
/// server that looked at the request to choose between the game and plain HTTP).
pub fn accept_after(stream: TcpStream, head: Vec<u8>) -> Result<WsTransport, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .and_then(|_| stream.set_nodelay(true))
        .map_err(|e| e.to_string())?;
    let writer = stream.try_clone().map_err(|e| e.to_string())?;
    let head = Cursor::new(head);
    // A client sends inputs of a few hundred bytes: anything near this is an attack, not a game.
    let limits = tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(crate::MAX_CLIENT_MSG))
        .max_frame_size(Some(crate::MAX_CLIENT_MSG));
    let ws = tungstenite::accept_with_config(Replay { head, stream }, Some(limits))
        .map_err(|e| e.to_string())?;
    ws.get_ref()
        .stream
        .set_read_timeout(None)
        .map_err(|e| e.to_string())?;
    Ok(spawn(ws, writer, Role::Server))
}

/// A socket that first gives back bytes already read from it.
struct Replay {
    head: Cursor<Vec<u8>>,
    stream: TcpStream,
}

impl Read for Replay {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if (self.head.position() as usize) < self.head.get_ref().len() {
            return self.head.read(buf);
        }
        self.stream.read(buf)
    }
}

impl Write for Replay {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.stream.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

/// `wss://`: one thread reads with a short timeout and sends what is queued in between.
/// shortcut: up to [`TLS_POLL`] extra delay on a send and a wake-up per poll while idle; fine for
/// a client through the tunnel, the server never uses TLS (cloudflared terminates it). Split the
/// TLS session (e.g. a non-blocking event loop) if a native client ever plays through it a lot.
fn spawn_tls(mut ws: WebSocket<MaybeTlsStream<TcpStream>>) -> WsTransport {
    let (out, to_send) = channel::<Vec<u8>>();
    let (deliver, inbox) = channel();
    let closed = Arc::new(Mutex::new(None));
    let flag = closed.clone();
    thread::spawn(move || {
        let why = pump_tls(&mut ws, &to_send, &deliver);
        flag.lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(why);
    });
    WsTransport {
        out,
        inbox: Mutex::new(inbox),
        closed,
    }
}

const TLS_POLL: Duration = Duration::from_millis(5);

fn pump_tls(
    ws: &mut WebSocket<MaybeTlsStream<TcpStream>>,
    to_send: &Receiver<Vec<u8>>,
    deliver: &Sender<Vec<u8>>,
) -> String {
    if let MaybeTlsStream::Rustls(t) = ws.get_ref() {
        if let Err(e) = t.sock.set_read_timeout(Some(TLS_POLL)) {
            return e.to_string();
        }
    }
    loop {
        loop {
            match to_send.try_recv() {
                Ok(m) => {
                    if let Err(e) = ws.write(Message::Binary(m.into())) {
                        return e.to_string();
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    let _ = ws.flush();
                    return "closed".into();
                }
            }
        }
        match ws.flush() {
            Ok(()) => {}
            Err(Error::Io(e)) if timed_out(&e) => {}
            Err(e) => return e.to_string(),
        }
        match ws.read() {
            Ok(Message::Binary(b)) => {
                if deliver.send(b.into()).is_err() {
                    return "closed".into();
                }
            }
            Ok(Message::Close(f)) => {
                return f.map_or("closed".into(), |f| format!("closed: {}", f.reason));
            }
            Ok(_) => {}
            Err(Error::Io(e)) if timed_out(&e) => {}
            Err(Error::ConnectionClosed | Error::AlreadyClosed) => return "closed".into(),
            Err(e) => return e.to_string(),
        }
    }
}

fn timed_out(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

fn spawn<S: std::io::Read + std::io::Write + Send + 'static>(
    mut reader: WebSocket<S>,
    socket: TcpStream,
    role: Role,
) -> WsTransport {
    let (out, to_send) = channel::<Vec<u8>>();
    let (deliver, inbox) = channel();
    let closed = Arc::new(Mutex::new(None));
    let flag = closed.clone();
    let mut writer = WebSocket::from_raw_socket(socket, role, None);
    thread::spawn(move || {
        let why = read(&mut reader, &deliver);
        flag.lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(why);
    });
    let flag = closed.clone();
    thread::spawn(move || {
        if let Some(why) = write(&mut writer, &to_send) {
            flag.lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert(why);
        }
        let _ = writer.get_ref().shutdown(Shutdown::Write);
    });
    WsTransport {
        out,
        inbox: Mutex::new(inbox),
        closed,
    }
}

/// Hands every message that arrives to `deliver` until the connection ends; returns why.
/// shortcut: tungstenite answers a ping or a close from this thread while the writer may be
/// writing on the same socket; neither side pings, and a close ends the connection anyway. Give
/// the reader the writer's channel if pings are ever used.
fn read<S: std::io::Read + std::io::Write>(
    ws: &mut WebSocket<S>,
    deliver: &Sender<Vec<u8>>,
) -> String {
    loop {
        match ws.read() {
            Ok(Message::Binary(b)) => {
                if deliver.send(b.into()).is_err() {
                    return "closed".into();
                }
            }
            Ok(Message::Close(f)) => {
                return f.map_or("closed".into(), |f| format!("closed: {}", f.reason));
            }
            Ok(_) => {} // ping/pong/text
            Err(Error::ConnectionClosed | Error::AlreadyClosed) => return "closed".into(),
            Err(e) => return e.to_string(),
        }
    }
}

/// Sends what the game queues until our side drops the transport (then says goodbye), or the
/// socket fails (returns why).
fn write(ws: &mut WebSocket<TcpStream>, to_send: &Receiver<Vec<u8>>) -> Option<String> {
    while let Ok(m) = to_send.recv() {
        if let Err(e) = ws.send(Message::Binary(m.into())) {
            return Some(e.to_string());
        }
    }
    let _ = ws.close(None);
    let _ = ws.flush();
    None
}

impl Transport for WsTransport {
    fn send(&mut self, msg: Vec<u8>) {
        let _ = self.out.send(msg);
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        self.inbox
            .lock()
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
        // Dropping the sender tells the pump thread to close the socket.
        let (dead, _) = channel();
        self.out = dead;
    }
}

/// [`connect`] on a background thread: usable at once; messages sent before the connection is
/// up wait for it, and a failure shows up as [`Transport::closed`].
pub fn connect_in_background(url: &str) -> Pending {
    let (tx, rx) = channel();
    let url = url.to_owned();
    thread::spawn(move || {
        let _ = tx.send(crate::connect(&url));
    });
    Pending {
        rx: Mutex::new(rx),
        state: State::Waiting(Vec::new()),
    }
}

pub struct Pending {
    rx: Mutex<Receiver<Result<Box<dyn Transport>, String>>>,
    state: State,
}

enum State {
    /// With the messages sent meanwhile.
    Waiting(Vec<Vec<u8>>),
    Ready(Box<dyn Transport>),
    Failed(String),
}

impl Pending {
    fn settle(&mut self) {
        let State::Waiting(queued) = &mut self.state else {
            return;
        };
        let got = self.rx.lock().unwrap_or_else(|e| e.into_inner()).try_recv();
        self.state = match got {
            Ok(Ok(mut t)) => {
                for m in queued.drain(..) {
                    t.send(m);
                }
                State::Ready(t)
            }
            Ok(Err(e)) => State::Failed(e),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => State::Failed("connection failed".into()),
        };
    }
}

impl Transport for Pending {
    fn send(&mut self, msg: Vec<u8>) {
        match &mut self.state {
            State::Ready(t) => t.send(msg),
            State::Waiting(q) => q.push(msg),
            State::Failed(_) => {}
        }
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        self.settle();
        match &mut self.state {
            State::Ready(t) => t.recv(),
            _ => None,
        }
    }

    fn closed(&self) -> Option<String> {
        match &self.state {
            State::Ready(t) => t.closed(),
            State::Failed(e) => Some(e.clone()),
            State::Waiting(_) => None,
        }
    }

    fn close(&mut self) {
        match &mut self.state {
            State::Ready(t) => t.close(),
            _ => self.state = State::Failed("closed".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// `wss://` through a TLS endpoint like cloudflared's: messages both ways on one thread.
    #[test]
    fn wss_carries_messages_both_ways() {
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let der = cert.cert.der().clone();
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(cert.signing_key.serialize_der().into());
        let server = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![der.clone()], key)
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let echo = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let tls = rustls::ServerConnection::new(Arc::new(server)).unwrap();
            let mut ws = tungstenite::accept(rustls::StreamOwned::new(tls, tcp)).unwrap();
            let got = ws.read().unwrap();
            ws.send(Message::Binary(
                [&b"echo:"[..], &got.into_data()].concat().into(),
            ))
            .unwrap();
            let _ = ws.read(); // until the client closes
        });
        let mut roots = rustls::RootCertStore::empty();
        roots.add(der).unwrap();
        let client = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let connector = tungstenite::Connector::Rustls(Arc::new(client));
        let url = format!("wss://localhost:{port}/ws");
        let (ws, _) = tungstenite::client_tls_with_config(url, tcp, None, Some(connector)).unwrap();
        let mut t = spawn_tls(ws);
        t.send(b"hello".to_vec());
        let start = std::time::Instant::now();
        let got = loop {
            if let Some(m) = t.recv() {
                break m;
            }
            assert!(t.closed().is_none(), "{:?}", t.closed());
            assert!(start.elapsed() < Duration::from_secs(5), "no echo");
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(got, b"echo:hello");
        t.close();
        echo.join().unwrap();
    }
}
