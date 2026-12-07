//! WebSocket transport for native programs (the server, the native client, test clients): per
//! connection a reader thread blocks on the socket and a writer thread on the outgoing channel,
//! so the game loop never blocks and nothing polls. Plain `ws://` only; `wss://` through a tunnel
//! is not done yet (`docs/port/netcode.md`).
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tungstenite::protocol::{Role, WebSocket};
use tungstenite::{Error, Message};

use crate::transport::Transport;

pub struct WsTransport {
    out: Sender<Vec<u8>>,
    inbox: Mutex<Receiver<Vec<u8>>>,
    closed: Arc<Mutex<Option<String>>>,
}

/// Connects to `url` (`ws://host:port`), blocking until the handshake is done.
pub fn connect(url: &str) -> Result<WsTransport, String> {
    let (ws, _) = tungstenite::connect(url).map_err(|e| format!("{url}: {e}"))?;
    let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_ref() else {
        return Err(format!("{url}: only ws:// is supported"));
    };
    s.set_nodelay(true).map_err(|e| e.to_string())?;
    let writer = s.try_clone().map_err(|e| e.to_string())?;
    // Same socket: the reader keeps the handshake's object (and whatever it has buffered).
    Ok(spawn(ws, writer, Role::Client))
}

/// Server side: the WebSocket handshake on an accepted connection (blocking, at most 5 s).
pub fn accept(stream: TcpStream) -> Result<WsTransport, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .and_then(|_| stream.set_nodelay(true))
        .map_err(|e| e.to_string())?;
    let ws = tungstenite::accept(stream).map_err(|e| e.to_string())?;
    ws.get_ref()
        .set_read_timeout(None)
        .map_err(|e| e.to_string())?;
    let writer = ws.get_ref().try_clone().map_err(|e| e.to_string())?;
    Ok(spawn(ws, writer, Role::Server))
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
        let _ = tx.send(connect(&url));
    });
    Pending {
        rx: Mutex::new(rx),
        state: State::Waiting(Vec::new()),
    }
}

pub struct Pending {
    rx: Mutex<Receiver<Result<WsTransport, String>>>,
    state: State,
}

enum State {
    /// With the messages sent meanwhile.
    Waiting(Vec<Vec<u8>>),
    Ready(WsTransport),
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
