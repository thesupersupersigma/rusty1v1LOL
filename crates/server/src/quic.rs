//! Native clients over QUIC (`--udp-bind`, `docs/port/netcode.md` §2a): the same lobby, the same sign-in (the
//! token the client sends first, checked like the WebSocket's `?token=`), the same per-address limits.
use rusty1v1_backend::Backend;
use rusty1v1_protocol::quic::Listener;
use rusty1v1_protocol::transport::Transport;
use rusty1v1_protocol::{encode, ServerMsg};
use std::net::SocketAddr;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Instant;

use crate::http::{identify, Game};
use crate::Guard;

pub fn listen(
    addr: SocketAddr,
    start: Instant,
    backend: Option<Arc<Backend>>,
    guard: Arc<Guard>,
    new_conn: Sender<(String, Result<Game, String>)>,
) -> Result<Listener, String> {
    Listener::bind(addr, move |(mut t, peer, token)| {
        // No proxy in front of UDP: the address is the client's.
        let (client, limited) = guard.client(peer.ip(), "");
        let mut refuse = |why: &str| {
            t.send(encode(&ServerMsg::Rejected { reason: why.into() }));
            Err(why.to_owned())
        };
        let r = if limited && !guard.connects.allow_at(&client, (guard.clock)()) {
            refuse("too many connections, wait a little")
        } else {
            let auth = format!("Bearer {token}");
            let header = |name: &str| {
                if name == "authorization" && !token.is_empty() {
                    auth.clone()
                } else {
                    String::new()
                }
            };
            match backend.as_deref().map(|b| identify(b, &header, "")) {
                Some(Err(e)) => refuse(&format!("not signed in: {e}")),
                who => {
                    let who = who.and_then(Result::ok).flatten();
                    guard
                        .admit(Box::new(t), client.clone(), limited)
                        .map(|t| (t, who))
                }
            }
        };
        if r.is_err() {
            crate::log!(
                start,
                "info",
                "quic_refused",
                client = &client,
                peer = peer.to_string()
            );
        }
        let _ = new_conn.send((format!("udp:{client}"), r));
    })
}
