//! Sign in with Google, Discord or GitHub (`docs/port/backend.md` §3b): our server is the OAuth client, the game only
//! ever holds its own PKCE pair and our server's login code. The client opens `<api>/oauth/<p>/start` in a browser
//! with its challenge and where to come back to, then redeems the login code it brings back with its verifier.
//!
//! * **Native:** the system browser and a loopback listener on `127.0.0.1:<any port>/oauth` (RFC 8252 §7.3) that takes
//!   one request (5 minutes at most), answers "you can close this tab" and closes; then the redeem.
//! * **Web:** the tab itself goes there and comes back to `/play/app/?login=<code>`; the verifier waits in
//!   `sessionStorage` and [`resume`] redeems on the next page load (the code leaves the address bar at once).
//!
//! A link (the device is signed in) first gets a one-use ticket (`POST /oauth/link-ticket`) for the browser, which
//! carries no Bearer.
use crate::account::Pending;
use data_encoding::BASE64URL_NOPAD;

/// `param`'s value in a query string (the server's codes and reasons need no decoding).
fn param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .trim_start_matches('?')
        .split('&')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

/// Percent-encoding for a query value.
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Where the browser starts: `<api>/oauth/<p>/start?challenge&return[&link]`.
fn start_url(
    base: &str,
    provider: &str,
    challenge: &str,
    ret: &str,
    ticket: Option<&str>,
) -> String {
    let link = ticket.map_or(String::new(), |t| format!("&link={t}"));
    format!(
        "{base}/oauth/{provider}/start?challenge={challenge}&return={}{link}",
        enc(ret)
    )
}

/// What a `login_error` the server sent back means for the player.
pub fn reason(code: &str) -> String {
    match code {
        "cancelled" => "Sign-in cancelled.".into(),
        "provider" => "The provider did not confirm who you are. Try again.".into(),
        _ => "The server is busy. Try again in a minute.".into(),
    }
}

/// The body of `POST /oauth/redeem`.
pub fn redeem_body(code: &str, verifier: &str) -> String {
    serde_json::to_string(&rusty1v1_protocol::api::OAuthRedeem {
        code: code.to_owned(),
        verifier: verifier.to_owned(),
    })
    .unwrap_or_default()
}

/// PKCE `S256` of a verifier.
#[cfg(not(target_arch = "wasm32"))]
fn challenge(verifier: &str) -> String {
    BASE64URL_NOPAD
        .encode(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref())
}

/// A sign-in with `provider` on the backend at `base` (a link when `token`, the device's, is given): the redeem's
/// answer lands in the `Pending`; the verifier is kept for a conflict's login code.
#[cfg(not(target_arch = "wasm32"))]
pub fn start(base: &str, provider: &str, token: Option<String>) -> Option<(Pending, String)> {
    let mut b = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).ok()?;
    let verifier = BASE64URL_NOPAD.encode(&b);
    let slot = Pending::default();
    let (out, base, provider, v) = (
        slot.clone(),
        base.to_owned(),
        provider.to_owned(),
        verifier.clone(),
    );
    std::thread::spawn(move || out.fill(native(&base, &provider, token, &v)));
    Some((slot, verifier))
}

#[cfg(not(target_arch = "wasm32"))]
fn native(
    base: &str,
    provider: &str,
    token: Option<String>,
    verifier: &str,
) -> crate::account::Answer {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let ticket = match token {
        Some(t) => {
            let auth = format!("Bearer {t}");
            let (s, body) = rusty1v1_protocol::http::request(
                "POST",
                &format!("{base}/oauth/link-ticket"),
                &[("Authorization", &auth)],
                None,
            )?;
            let t = serde_json::from_str::<rusty1v1_protocol::api::LinkTicket>(&body)
                .ok()
                .filter(|_| s == 200)
                .ok_or_else(|| format!("no link ticket (HTTP {s})"))?;
            Some(t.ticket)
        }
        None => None,
    };
    let ret = format!("http://127.0.0.1:{port}/oauth");
    let url = start_url(
        base,
        provider,
        &challenge(verifier),
        &ret,
        ticket.as_deref(),
    );
    open_browser(&url)?;
    let code = wait(&listener, std::time::Duration::from_secs(300))??;
    rusty1v1_protocol::http::request(
        "POST",
        &format!("{base}/oauth/redeem"),
        &[],
        Some(&redeem_body(&code, verifier)),
    )
}

/// The system's browser at `url` (no crate for three commands).
#[cfg(not(target_arch = "wasm32"))]
pub fn open_browser(url: &str) -> Result<(), String> {
    use std::process::Command;
    #[cfg(target_os = "windows")]
    let child = Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let child = Command::new("open").arg(url).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let child = Command::new("xdg-open").arg(url).spawn();
    let mut child = child.map_err(|e| format!("could not open a browser: {e}"))?;
    // Reaped in the background: the opener may wait for the browser.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The loopback leg: the browser's `GET /oauth?login=<code>` (or `?login_error=`), answered and closed; other paths
/// (a favicon) get a 404 and the wait goes on. `Ok(Err(why))`: the server said why there is no code.
#[cfg(not(target_arch = "wasm32"))]
fn wait(
    listener: &std::net::TcpListener,
    patience: std::time::Duration,
) -> Result<Result<String, String>, String> {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let until = Instant::now() + patience;
    loop {
        let mut s = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() > until {
                    return Err("no answer from the browser in 5 minutes".into());
                }
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap_or(0);
        let head = String::from_utf8_lossy(&buf[..n]);
        let target = head.split_whitespace().nth(1).unwrap_or("");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let answer = match (path, param(query, "login"), param(query, "login_error")) {
            ("/oauth", Some(c), _) => Ok(c.to_owned()),
            ("/oauth", None, Some(e)) => Err(reason(e)),
            _ => {
                let _ = s.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
        };
        let text = match &answer {
            Ok(_) => "Signed in. You can close this tab and go back to the game.".to_owned(),
            Err(why) => format!("{why} You can close this tab and go back to the game."),
        };
        let page = format!(
            "<!DOCTYPE html><meta charset=utf-8><title>rusty1v1LOL</title><p style=\"font:20px sans-serif\">{text}</p>"
        );
        let _ = write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        return Ok(answer);
    }
}

#[cfg(target_arch = "wasm32")]
const SAVED: &str = "rusty1v1LOL.oauth";

/// Web: the tab goes to the provider (after a link ticket, for a link); the `Pending` only ever gets an error, as the
/// page is gone when all goes well. The verifier waits in `sessionStorage` for [`resume`].
#[cfg(target_arch = "wasm32")]
pub fn start(base: &str, provider: &str, token: Option<String>) -> Option<(Pending, String)> {
    let slot = Pending::default();
    let (out, base, provider) = (slot.clone(), base.to_owned(), provider.to_owned());
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(e) = navigate(&base, &provider, token).await {
            out.fill(Err(format!("{e:?}")));
        }
    });
    Some((slot, String::new()))
}

#[cfg(target_arch = "wasm32")]
async fn navigate(
    base: &str,
    provider: &str,
    token: Option<String>,
) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen_futures::JsFuture;
    let window = web_sys::window().ok_or("no window")?;
    let crypto = window.crypto()?;
    let mut b = [0u8; 32];
    crypto.get_random_values_with_u8_array(&mut b)?;
    let verifier = BASE64URL_NOPAD.encode(&b);
    let digest = JsFuture::from(
        crypto
            .subtle()
            .digest_with_str_and_u8_array("SHA-256", verifier.as_bytes())?,
    )
    .await?;
    let challenge = BASE64URL_NOPAD.encode(&js_sys::Uint8Array::new(&digest).to_vec());
    let ticket = match token {
        Some(t) => {
            let (s, body) =
                crate::account::fetch("POST", &format!("{base}/oauth/link-ticket"), Some(t), None)
                    .await?;
            let t = serde_json::from_str::<rusty1v1_protocol::api::LinkTicket>(&body)
                .ok()
                .filter(|_| s == 200)
                .ok_or_else(|| format!("no link ticket (HTTP {s})"))?;
            Some(t.ticket)
        }
        None => None,
    };
    window
        .session_storage()?
        .ok_or("no sessionStorage")?
        .set_item(SAVED, &verifier)?;
    let ret = format!("{}/play/app/", window.location().origin()?);
    let url = start_url(base, provider, &challenge, &ret, ticket.as_deref());
    window.location().set_href(&url)
}

/// Web, on the page load the provider sent back: the login code (or why there is none) out of the address bar, and
/// its redeem with the saved verifier. `None`: this load is not a sign-in's.
#[cfg(target_arch = "wasm32")]
pub fn resume(base: &str) -> Option<(Pending, String)> {
    let window = web_sys::window()?;
    let search = window.location().search().ok()?;
    let (login, error) = (param(&search, "login"), param(&search, "login_error"));
    if login.is_none() && error.is_none() {
        return None;
    }
    // A used code is worthless, but it does not belong in the address bar, the history or a screenshot.
    let path = window.location().pathname().ok()?;
    let _ = window
        .history()
        .and_then(|h| h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&path)));
    let storage = window.session_storage().ok()??;
    let verifier = storage.get_item(SAVED).ok()?.unwrap_or_default();
    let _ = storage.remove_item(SAVED);
    let slot = match (login, error) {
        (Some(code), _) => crate::account::send(
            "POST",
            format!("{base}/oauth/redeem"),
            None,
            Some(redeem_body(code, &verifier)),
        ),
        (None, e) => {
            let p = Pending::default();
            p.fill(Err(reason(e.unwrap_or(""))));
            p
        }
    };
    Some((slot, verifier))
}

/// Opens `url` (the privacy page) beside the game: the system browser, or a new tab.
pub fn open_page(url: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    let _ = open_browser(url);
    #[cfg(target_arch = "wasm32")]
    if let Some(w) = web_sys::window() {
        let _ = w.open_with_url_and_target(url, "_blank");
    }
}

// Native: the PKCE hash and the loopback are native code.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn the_start_address_carries_the_challenge_and_the_way_back() {
        let u = start_url(
            "https://h/api/v1",
            "google",
            "abc",
            "http://127.0.0.1:5000/oauth",
            Some("t1"),
        );
        assert_eq!(
            u,
            "https://h/api/v1/oauth/google/start?challenge=abc&return=http%3A%2F%2F127.0.0.1%3A5000%2Foauth&link=t1"
        );
        // RFC 7636 appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(param("?login=abc&x=1", "login"), Some("abc"));
        assert_eq!(param("login_error=cancelled", "login"), None);
    }

    #[test]
    fn the_loopback_takes_one_sign_in_and_ignores_the_rest() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let browser = std::thread::spawn(move || {
            let get = |path: &str| {
                let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
                let mut out = String::new();
                s.read_to_string(&mut out).unwrap();
                out
            };
            assert!(get("/favicon.ico").starts_with("HTTP/1.1 404"));
            get("/oauth?login=code1")
        });
        let got = wait(&l, std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(got, Ok("code1".into()));
        assert!(browser.join().unwrap().contains("close this tab"));
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        assert!(
            wait(&l, std::time::Duration::from_millis(200)).is_err(),
            "times out"
        );
    }
}
