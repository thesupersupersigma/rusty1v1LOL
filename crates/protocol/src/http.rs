//! A small blocking HTTP/1.0 client for the native side: the backend fetching Cloudflare Access's certificates
//! (`https://`) and talking to the sign-in providers (`oauth.rs`), and the native client calling the backend's API
//! (`http://` on the LAN). HTTP/1.0 keeps the answer simple (no chunks; the server closes when done). Not for the
//! browser, which uses `fetch`.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

/// The longest answer read (the certificates are ~3 KB, the API's answers less).
const MAX_ANSWER: u64 = 1 << 20;

/// `method url` with `headers` and an optional JSON `body`; the status and the body, or why it failed.
pub fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let (tls, rest) = match url.split_once("://") {
        Some(("https", r)) => (true, r),
        Some(("http", r)) => (false, r),
        _ => return Err(format!("{url}: not http(s)")),
    };
    let (host_port, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let path = if path.is_empty() { "/" } else { path };
    let host = host_port.split(':').next().unwrap_or(host_port);
    let addr = if host_port.contains(':') {
        host_port.to_owned()
    } else {
        format!("{host_port}:{}", if tls { 443 } else { 80 })
    };
    let tcp = TcpStream::connect(&addr).map_err(|e| format!("{url}: {e}"))?;
    let wait = Some(Duration::from_secs(10));
    tcp.set_read_timeout(wait)
        .and_then(|_| tcp.set_write_timeout(wait))
        .map_err(|e| e.to_string())?;
    let mut head = format!("{method} {path} HTTP/1.0\r\nHost: {host_port}\r\n");
    for (k, v) in headers {
        head += &format!("{k}: {v}\r\n");
    }
    if let Some(b) = body {
        // JSON unless the caller names its type (an OAuth token request is a form).
        if !headers
            .iter()
            .any(|h| h.0.eq_ignore_ascii_case("content-type"))
        {
            head += "Content-Type: application/json\r\n";
        }
        head += &format!("Content-Length: {}\r\n", b.len());
    }
    head += "\r\n";
    let mut answer = Vec::new();
    let mut talk = |s: &mut dyn ReadWrite| -> std::io::Result<()> {
        s.write_all(head.as_bytes())?;
        s.write_all(body.unwrap_or("").as_bytes())?;
        s.flush()?;
        // A TLS peer that closes without close_notify is the end of the answer too.
        match s.take(MAX_ANSWER).read_to_end(&mut answer) {
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(()),
            r => r.map(drop),
        }
    };
    if tls {
        let mut roots = rustls::RootCertStore::empty();
        // The one provider this build has, as in `ws::connect` (no post-quantum key exchange).
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(host.to_owned())
            .map_err(|e| format!("{url}: {e}"))?;
        let conn = rustls::ClientConnection::new(Arc::new(config), name)
            .map_err(|e| format!("{url}: {e}"))?;
        talk(&mut rustls::StreamOwned::new(conn, tcp))
    } else {
        talk(&mut { tcp })
    }
    .map_err(|e| format!("{url}: {e}"))?;
    let text = String::from_utf8_lossy(&answer);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| format!("{url}: no answer"))?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("{url}: bad status line"))?;
    Ok((status, body.to_owned()))
}

trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}
