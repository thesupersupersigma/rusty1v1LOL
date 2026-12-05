//! WebSocket transport for native programs (the server, the native client, test clients): one
//! thread per connection moves whole binary messages between the socket and channels, so the
//! game loop never blocks. Plain `ws://` only; `wss://` through a tunnel is not done yet
//! (`docs/port/netcode.md`).
use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tungstenite::protocol::WebSocket;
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
    s.set_nonblocking(true).map_err(|e| e.to_string())?;
    Ok(spawn(ws))
}

/// Server side: the WebSocket handshake on an accepted connection (blocking, at most 5 s).
pub fn accept(stream: TcpStream) -> Result<WsTransport, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .and_then(|_| stream.set_nodelay(true))
        .map_err(|e| e.to_string())?;
    let ws = tungstenite::accept(stream).map_err(|e| e.to_string())?;
    ws.get_ref()
        .set_nonblocking(true)
        .map_err(|e| e.to_string())?;
    Ok(spawn(ws))
}

fn spawn<S: std::io::Read + std::io::Write + Send + 'static>(mut ws: WebSocket<S>) -> WsTransport {
    let (out, to_send) = channel::<Vec<u8>>();
    let (deliver, inbox) = channel();
    let closed = Arc::new(Mutex::new(None));
    let flag = closed.clone();
    thread::spawn(move || {
        let why = pump(&mut ws, &to_send, &deliver);
        *flag.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
    });
    WsTransport {
        out,
        inbox: Mutex::new(inbox),
        closed,
    }
}

/// Moves messages both ways until either side closes; returns why it stopped.
fn pump<S: std::io::Read + std::io::Write>(
    ws: &mut WebSocket<S>,
    to_send: &Receiver<Vec<u8>>,
    deliver: &Sender<Vec<u8>>,
) -> String {
    let would_block = |e: &Error| matches!(e, Error::Io(io) if io.kind() == ErrorKind::WouldBlock);
    loop {
        let mut idle = true;
        match ws.read() {
            Ok(Message::Binary(b)) => {
                idle = false;
                if deliver.send(b.into()).is_err() {
                    let _ = ws.close(None);
                }
            }
            Ok(Message::Close(f)) => {
                let _ = ws.flush();
                return f.map_or("closed".into(), |f| format!("closed: {}", f.reason));
            }
            Ok(_) => idle = false, // ping/pong/text: tungstenite answers pings itself
            Err(e) if would_block(&e) => {}
            Err(Error::ConnectionClosed) => return "closed".into(),
            Err(e) => return e.to_string(),
        }
        loop {
            match to_send.try_recv() {
                Ok(m) => {
                    idle = false;
                    match ws.write(Message::Binary(m.into())) {
                        Ok(()) => {}
                        Err(e) if would_block(&e) => {}
                        Err(e) => return e.to_string(),
                    }
                }
                Err(TryRecvError::Empty) => break,
                // Our side dropped the transport: say goodbye, then keep pumping to finish it.
                Err(TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    break;
                }
            }
        }
        match ws.flush() {
            Ok(()) => {}
            Err(e) if would_block(&e) => {}
            Err(Error::ConnectionClosed) => return "closed".into(),
            Err(e) => return e.to_string(),
        }
        if idle {
            thread::sleep(Duration::from_millis(1));
        }
    }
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
