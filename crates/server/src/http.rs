//! One port for everything (`docs/port/deploy.md`): a connection is either the game's WebSocket (an
//! upgrade on `/ws`, or on `/` for older clients) or plain HTTP for the web build's files under
//! `--web-root`. HTTP/1.1 with keep-alive, `GET`/`HEAD` only, `ETag` revalidation, and a `.br`/`.gz`
//! file next to the original served when the browser accepts it (`tools/build-web.sh` makes them).
//! Since Task 14 also `/healthz` and the backend's JSON API under `/api/v1` (`docs/port/backend.md`), the only
//! requests with a body. Since Task 15 every API request and game connect is rate limited per address ([`Guard`]).
use rusty1v1_backend::{Account, Backend, Request};
use rusty1v1_protocol::api::PREFIX;
use rusty1v1_protocol::transport::Transport;
use rusty1v1_protocol::ws;
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::Guard;

/// The longest request head we read; a browser's is well under 2 KiB.
const MAX_HEAD: usize = 16 * 1024;
/// How long a fresh connection may take to send its request (the WebSocket handshake's old limit).
const FIRST_WAIT: Duration = Duration::from_secs(5);
/// How long an idle keep-alive connection is kept for the browser's next request.
const IDLE_WAIT: Duration = Duration::from_secs(30);
/// The largest API request body (a profile with its settings is ~2 KiB).
const MAX_BODY: usize = 64 * 1024;

/// A game connection and who it is (with a backend that knows them).
pub type Game = (Box<dyn Transport>, Option<Account>);

/// Serves `stream` until it closes; returns the game connection if it asked for one, with the client's address.
pub fn handle(
    mut stream: TcpStream,
    root: Option<&Path>,
    start: Instant,
    peer: SocketAddr,
    backend: Option<&Backend>,
    guard: &Guard,
) -> Option<(String, Result<Game, String>)> {
    let peer_text = peer.to_string();
    let r = serve(&mut stream, root, start, peer, backend, guard);
    r.map(|(who, g)| (who.unwrap_or(peer_text), g))
}

fn serve(
    stream: &mut TcpStream,
    root: Option<&Path>,
    start: Instant,
    peer: SocketAddr,
    backend: Option<&Backend>,
    guard: &Guard,
) -> Option<(Option<String>, Result<Game, String>)> {
    let mut buf = Vec::new();
    let mut wait = FIRST_WAIT;
    loop {
        let end = match read_head(stream, &mut buf, wait) {
            Ok(Some(end)) => end,
            Ok(None) => return None,
            // Only a connection that never sent a full request is a failed handshake worth a line.
            Err(e) if wait == FIRST_WAIT => return Some((None, Err(e))),
            Err(_) => return None,
        };
        wait = IDLE_WAIT;
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers);
        let parsed = req.parse(&buf[..end]);
        let (Ok(httparse::Status::Complete(_)), Some(method), Some(target)) =
            (parsed, req.method, req.path)
        else {
            let _ = respond(stream, 400, "text/plain", b"bad request\n", false);
            return Some((None, Err("not an HTTP request".into())));
        };
        // Owned, so the API can read the request's body into `buf` after the head.
        let (method, target) = (method.to_owned(), target.to_owned());
        let (method, target) = (method.as_str(), target.as_str());
        let fields: Vec<(String, String)> = req
            .headers
            .iter()
            .map(|h| {
                let value = String::from_utf8_lossy(h.value).into_owned();
                (h.name.to_ascii_lowercase(), value)
            })
            .collect();
        // `name` in lowercase.
        let header = |name: &str| {
            fields
                .iter()
                .find(|h| h.0 == name)
                .map_or("", |h| h.1.as_str())
        };
        let path = target.split(['?', '#']).next().unwrap_or("/");
        let query = target.split_once('?').map_or("", |q| q.1);
        let owned = |name: &str| header(name).to_owned();
        let (client, limited) = guard.client(peer.ip(), header("cf-connecting-ip"));
        let some = |r: Result<Game, String>| Some((Some(client.clone()), r));
        if header("upgrade").eq_ignore_ascii_case("websocket") {
            if path != "/" && path != "/ws" {
                let _ = respond(stream, 404, "text/plain", b"not found\n", false);
                return some(Err(format!("WebSocket on {path:?}: only /ws")));
            }
            if limited && !guard.connects.allow_at(&client, (guard.clock)()) {
                let _ = respond(
                    stream,
                    429,
                    "text/plain",
                    b"too many connections, wait a little\n",
                    false,
                );
                return some(Err("connects rate limited".into()));
            }
            // The game connection is the identity's too (`docs/port/backend.md` §3).
            let who = match backend.map(|b| identify(b, &owned, query)) {
                None => None,
                Some(Ok(a)) => a,
                Some(Err(e)) => return some(refuse(stream, e)),
            };
            let Ok(s) = stream.try_clone() else {
                return None;
            };
            // tungstenite reads the request again from what we already took off the socket.
            let t = ws::accept_after(s, buf)
                .and_then(|t| guard.admit(Box::new(t), client.clone(), limited));
            return some(t.map(|t| (t, who)));
        }
        let keep = req.version == Some(1) && !header("connection").eq_ignore_ascii_case("close");
        let length: usize = header("content-length").trim().parse().unwrap_or(0);
        let api = path
            .strip_prefix(PREFIX)
            .filter(|r| r.is_empty() || r.starts_with('/'));
        // Bodies only for the API, and only announced by their length.
        if !header("transfer-encoding").is_empty()
            || length > 0 && api.is_none()
            || length > MAX_BODY
        {
            let _ = respond(stream, 400, "text/plain", b"bad body\n", false);
            return None;
        }
        let over = api.is_some() && limited && !guard.api.allow_at(&client, (guard.clock)())
            // A new guest and a new recovery code both mint a token: one budget per address.
            || matches!((method, api), ("POST", Some("/guest" | "/me/recovery")))
                && limited
                && !guard.guests.allow_at(&client, (guard.clock)());
        if over {
            crate::log!(start, "info", "rate_limited", client = &client, path = path);
            let body = b"{\"error\":\"too many requests, wait a little\"}";
            let _ = respond(stream, 429, "application/json", body, false);
            return None;
        }
        // Sign in with a provider (`docs/port/backend.md` §3b): the browser's own requests, answered with a redirect
        // (or a short page saying what went wrong); never logged with their query (a state, a code).
        if let Some(r) = api
            .zip(backend)
            .and_then(|(rest, b)| b.oauth_browser(method, rest, query))
        {
            let status = match r {
                Ok(to) => redirect(stream, &to, false),
                Err((s, why)) => respond(
                    stream,
                    s,
                    "text/plain; charset=utf-8",
                    format!("{why}\n").as_bytes(),
                    false,
                ),
            };
            crate::log!(
                start,
                "info",
                "oauth",
                client = &client,
                path = path,
                status = status.unwrap_or(0)
            );
            return None;
        }
        if let (Some(rest), Some(b)) = (api, backend) {
            while buf.len() < end + length {
                let mut chunk = [0u8; 4096];
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => return None,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
            }
            let (status, json) = b.handle(&Request {
                method,
                path: rest,
                query,
                header: &owned,
                body: &buf[end..end + length],
            });
            if status >= 400 {
                crate::log!(
                    start,
                    "info",
                    "api",
                    client = &client,
                    method = method,
                    path = path,
                    status = status,
                    // `{"error": "..."}`: which check failed (Access's audience, an expired token...).
                    answer = json
                );
            }
            if respond(stream, status, "application/json", json.as_bytes(), keep).is_err() || !keep
            {
                return None;
            }
            buf.drain(..end + length);
            continue;
        }
        if api.is_some() {
            // No backend (no --db): an answer, then close (a body may still be on its way).
            let _ = respond(
                stream,
                404,
                "application/json",
                b"{\"error\":\"no backend (--db)\"}",
                false,
            );
            return None;
        }
        let head_only = method == "HEAD";
        let status = if method != "GET" && !head_only {
            respond(stream, 405, "text/plain", b"GET only\n", keep)
        } else if path == "/healthz" {
            // The container's health check (deploy/Dockerfile): answering at all means the accept loop runs.
            respond(stream, 200, "text/plain", b"ok\n", keep)
        } else if let Some(to) = root.and_then(|r| moved(r, path, query)) {
            redirect(stream, &to, keep)
        } else if let Some(root) = root {
            serve_file(
                stream,
                root,
                path,
                (header("if-none-match"), header("accept-encoding")),
                head_only,
                keep,
            )
        } else {
            let body = b"rusty1v1-server: the game's WebSocket is on /ws (no --web-root)\n";
            respond(stream, 404, "text/plain; charset=utf-8", body, keep)
        };
        let Ok(status) = status else { return None };
        // A page load and anything that went wrong; not every asset.
        if status >= 400 || path == "/" || path.ends_with(".html") {
            crate::log!(
                start,
                "info",
                "http",
                client = &client,
                path = path,
                status = status
            );
        }
        buf.drain(..end);
        if !keep {
            return None;
        }
    }
}

/// Reads until `buf` holds a whole request head; returns where it ends. `None`: closed cleanly
/// between requests.
fn read_head(
    s: &mut TcpStream,
    buf: &mut Vec<u8>,
    wait: Duration,
) -> Result<Option<usize>, String> {
    s.set_read_timeout(Some(wait)).map_err(|e| e.to_string())?;
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Ok(Some(i + 4));
        }
        if buf.len() > MAX_HEAD {
            return Err("request head too long".into());
        }
        match s.read(&mut chunk) {
            Ok(0) if buf.is_empty() => return Ok(None),
            Ok(0) => return Err("closed mid-request".into()),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Who a game connection is (`Ok(None)`: nobody, where nobody needs to sign in), the WebSocket's and QUIC's rule.
pub fn identify(
    b: &Backend,
    header: &dyn Fn(&str) -> String,
    query: &str,
) -> Result<Option<Account>, String> {
    match (b.login_required(), b.identify(header, query)) {
        (_, Ok(Some(a))) => Ok(Some(a)),
        (false, Ok(None)) => Ok(None),
        (true, Ok(None)) => Err("not signed in".into()),
        (_, Err(e)) => Err(e),
    }
}

/// A WebSocket upgrade without a valid identity, where one is required.
fn refuse(stream: &mut TcpStream, why: String) -> Result<Game, String> {
    let _ = respond(
        stream,
        401,
        "text/plain",
        format!("{why}\n").as_bytes(),
        false,
    );
    Err(format!("not signed in: {why}"))
}

fn respond(s: &mut TcpStream, status: u16, kind: &str, body: &[u8], keep: bool) -> io::Result<u16> {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\n{}\r\n",
        reason(status),
        body.len(),
        connection(keep)
    );
    s.write_all(head.as_bytes())?;
    s.write_all(body)?;
    Ok(status)
}

/// A 302 to `to`; not permanent, so a site that later serves the game at `/` again is not held by a browser's cache.
fn redirect(s: &mut TcpStream, to: &str, keep: bool) -> io::Result<u16> {
    let head = format!(
        "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nCache-Control: no-cache\r\n{}\r\n",
        connection(keep)
    );
    s.write_all(head.as_bytes())?;
    Ok(302)
}

/// The page's own query keys (the client's `cli::from_page`, the loader's `gpu`): a link to `/` carrying one is a link
/// to the game.
const GAME_QUERY: [&str; 8] = [
    "connect", "name", "skin", "champion", "server", "auto", "without", "gpu",
];

/// Where a request belongs instead, if elsewhere. With the full site (`tools/build-site.sh`: the landing page at `/`,
/// the game at `/play/app/`), `/play` and an old game link `/?connect=…` go to the game, query kept; and a folder
/// asked for without its slash gets it, or the page's relative URLs would resolve one level up.
fn moved(root: &Path, path: &str, query: &str) -> Option<String> {
    let q = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    let game_query = query
        .split('&')
        .any(|kv| GAME_QUERY.contains(&kv.split('=').next().unwrap_or("")));
    if root.join("play/app/index.html").is_file()
        && (matches!(path, "/play" | "/play/") || path == "/" && game_query)
    {
        return Some(format!("/play/app/{q}"));
    }
    // `//host` in a Location would leave this site.
    let bare = !path.ends_with('/') && !path.starts_with("//");
    (bare && resolve(root, path)?.is_dir()).then(|| format!("{path}/{q}"))
}

fn connection(keep: bool) -> &'static str {
    if keep {
        "Connection: keep-alive\r\n"
    } else {
        "Connection: close\r\n"
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

fn serve_file(
    s: &mut TcpStream,
    root: &Path,
    path: &str,
    (if_none_match, accepts): (&str, &str),
    head_only: bool,
    keep: bool,
) -> io::Result<u16> {
    let Some(mut file) = resolve(root, path) else {
        return respond(s, 404, "text/plain", b"not found\n", keep);
    };
    if file.is_dir() {
        file.push("index.html");
    }
    let Some(meta) = std::fs::metadata(&file).ok().filter(|m| m.is_file()) else {
        return respond(s, 404, "text/plain", b"not found\n", keep);
    };
    let kind = mime(&file);
    // File names are not hashed, so a rebuild must be picked up: always revalidate, cheaply.
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let etag = format!("\"{:x}-{mtime:x}\"", meta.len());
    let common = format!(
        "Content-Type: {kind}\r\nCache-Control: no-cache\r\nETag: {etag}\r\nVary: Accept-Encoding\r\n{}",
        connection(keep)
    );
    if if_none_match.split(',').any(|t| t.trim() == etag) {
        s.write_all(format!("HTTP/1.1 304 Not Modified\r\n{common}\r\n").as_bytes())?;
        return Ok(304);
    }
    let (body, encoding) = precompressed(&file, &meta, accepts).unwrap_or((file, None));
    let mut f = File::open(&body)?;
    let len = f.metadata()?.len();
    let encoding = encoding.map_or(String::new(), |e| format!("Content-Encoding: {e}\r\n"));
    s.write_all(
        format!("HTTP/1.1 200 OK\r\n{common}{encoding}Content-Length: {len}\r\n\r\n").as_bytes(),
    )?;
    if !head_only {
        io::copy(&mut f, s)?;
    }
    Ok(200)
}

/// `file.br` or `file.gz`, if the browser takes it and it is not older than `file`.
fn precompressed(
    file: &Path,
    meta: &std::fs::Metadata,
    accepts: &str,
) -> Option<(PathBuf, Option<&'static str>)> {
    let takes = |e: &str| {
        accepts.split(',').any(|t| {
            t.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case(e)
        })
    };
    [("br", "br"), ("gzip", "gz")]
        .into_iter()
        .find_map(|(enc, ext)| {
            if !takes(enc) {
                return None;
            }
            let mut name = file.as_os_str().to_owned();
            name.push(format!(".{ext}"));
            let p = PathBuf::from(name);
            let m = std::fs::metadata(&p).ok()?;
            (m.modified().ok()? >= meta.modified().ok()?).then_some((p, Some(enc)))
        })
}

/// The file under `root` for a URL path, percent-decoded; `None` for anything that could leave
/// `root` (`..`, a hidden name, a backslash or a NUL).
pub fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let decoded = percent_decode(path)?;
    let mut out = root.to_path_buf();
    for seg in decoded.split('/').filter(|s| !s.is_empty()) {
        if seg.starts_with('.') || seg.contains(['\\', '\0']) {
            return None;
        }
        out.push(seg);
    }
    Some(out)
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The web build's file types (`application/wasm` lets the browser compile while it downloads).
pub fn mime(file: &Path) -> &'static str {
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("");
    match ext.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript",
        "wasm" => "application/wasm",
        "css" => "text/css",
        "json" => "application/json",
        "ron" | "txt" | "csv" => "text/plain; charset=utf-8",
        "glb" => "model/gltf-binary",
        "gltf" => "model/gltf+json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ktx2" => "image/ktx2",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_under_the_root() {
        let r = Path::new("/srv/web");
        assert_eq!(resolve(r, "/"), Some(r.to_path_buf()));
        assert_eq!(
            resolve(r, "/assets/audio/Bullet%20Hit%20Building%202.ogg"),
            Some(r.join("assets/audio/Bullet Hit Building 2.ogg"))
        );
        for bad in [
            "/../etc/passwd",
            "/a/%2e%2e/b",
            "/.git/config",
            "/a\\b",
            "/%00",
            "/%zz",
        ] {
            assert_eq!(resolve(r, bad), None, "{bad}");
        }
    }

    #[test]
    fn the_site_sends_old_and_short_addresses_to_the_game() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-site-root");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("play/app/assets")).unwrap();
        std::fs::write(root.join("index.html"), "landing").unwrap();
        std::fs::write(root.join("play/app/index.html"), "game").unwrap();
        let to = |path, query| moved(&root, path, query);
        assert_eq!(to("/play", ""), Some("/play/app/".into()));
        assert_eq!(to("/play/", ""), Some("/play/app/".into()));
        assert_eq!(to("/play/app", ""), Some("/play/app/".into()));
        assert_eq!(
            to("/play/app", "without=bots"),
            Some("/play/app/?without=bots".into())
        );
        assert_eq!(
            to("/", "connect=ws://127.0.0.1:9800/ws&name=A"),
            Some("/play/app/?connect=ws://127.0.0.1:9800/ws&name=A".into())
        );
        assert_eq!(
            to("/", "without=bots"),
            Some("/play/app/?without=bots".into())
        );
        assert_eq!(to("/", "gpu=webgl2"), Some("/play/app/?gpu=webgl2".into()));
        assert_eq!(to("/play/app/assets", ""), Some("/play/app/assets/".into()));
        // The landing page itself, a query that is not the game's, files, unknown paths and other hosts stay.
        for (path, query) in [
            ("/", ""),
            ("/", "ref=discord"),
            ("/play/app/", "connect=x"),
            ("/play/app/index.html", ""),
            ("/missing", ""),
            ("//play/app", ""),
        ] {
            assert_eq!(to(path, query), None, "{path}?{query}");
        }
        // Only the game at `/`: `/?connect=` is the game's own page, so nothing moves.
        std::fs::remove_dir_all(root.join("play")).unwrap();
        assert_eq!(to("/", "connect=x"), None);
        assert_eq!(to("/play", ""), None);
    }

    #[test]
    fn the_web_builds_types() {
        assert_eq!(mime(Path::new("x/rusty1v1_bg.wasm")), "application/wasm");
        assert_eq!(mime(Path::new("index.html")), "text/html; charset=utf-8");
        assert_eq!(mime(Path::new("a/b.GLB")), "model/gltf-binary");
        assert_eq!(mime(Path::new("noext")), "application/octet-stream");
    }
}
