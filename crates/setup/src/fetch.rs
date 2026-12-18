//! Downloads over https (the TLS setup of `rusty1v1_protocol::http`), streamed to a file, redirects followed,
//! checked against a pinned SHA-256 before anything is unpacked.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Downloads `url` to `dest` (through `dest.part`), calling `progress` with the bytes so far; `Err` if `cancel` is
/// set, the connection fails, or the file is not the one pinned (`dest` is then not written).
pub fn download(
    url: &str,
    sha256: &str,
    dest: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), String> {
    let part = dest.with_extension("part");
    let mut url = url.to_owned();
    for _ in 0..8 {
        let (status, location, mut body) = get(&url)?;
        if (300..400).contains(&status) {
            url = location.ok_or_else(|| format!("{url}: redirect without a Location"))?;
            continue;
        }
        if status != 200 {
            return Err(format!("{url}: HTTP {status}"));
        }
        let mut file =
            std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buf = vec![0u8; 1 << 16];
        let mut done = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                drop(file);
                let _ = std::fs::remove_file(&part);
                return Err("cancelled".into());
            }
            let n = match body.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                // A TLS peer that closes without close_notify is the end of the answer too.
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(format!("{url}: {e}")),
            };
            hash.update(&buf[..n]);
            file.write_all(&buf[..n])
                .map_err(|e| format!("{}: {e}", part.display()))?;
            done += n as u64;
            progress(done);
        }
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        let got = hex(hash.finish().as_ref());
        if got != sha256 {
            let _ = std::fs::remove_file(&part);
            return Err(format!(
                "{url}: SHA-256 {got}, pinned {sha256} ({done} bytes): not the expected file"
            ));
        }
        return std::fs::rename(&part, dest).map_err(|e| format!("{}: {e}", dest.display()));
    }
    Err(format!("{url}: too many redirects"))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `GET url` over HTTP/1.0 (no chunks; the server closes when done): the status, the `Location` and the body.
type Body = Box<dyn Read + Send>;

fn get(url: &str) -> Result<(u16, Option<String>, Body), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("{url}: not https"))?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let path = if path.is_empty() { "/" } else { path };
    let addr = (host, 443)
        .to_socket_addrs()
        .map_err(|e| format!("{host}: {e}"))?
        .next()
        .ok_or_else(|| format!("{host}: no address"))?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(20))
        .map_err(|e| format!("{host}: {e}"))?;
    // Short enough that a cancel is seen soon even on a stalled connection (the read fails, the step stops).
    let wait = Some(Duration::from_secs(30));
    tcp.set_read_timeout(wait)
        .and_then(|_| tcp.set_write_timeout(wait))
        .map_err(|e| e.to_string())?;
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // The one provider this build has, as in `rusty1v1_protocol::http`.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_owned())
        .map_err(|e| format!("{url}: {e}"))?;
    let conn =
        rustls::ClientConnection::new(Arc::new(config), name).map_err(|e| format!("{url}: {e}"))?;
    let mut tls = rustls::StreamOwned::new(conn, tcp);
    write!(
        tls,
        "GET {path} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: rusty1v1-setup\r\nAccept: */*\r\n\r\n"
    )
    .and_then(|_| tls.flush())
    .map_err(|e| format!("{url}: {e}"))?;
    let mut reader = BufReader::new(tls);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("{url}: {e}"))?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("{url}: bad status line {line:?}"))?;
    let mut location = None;
    loop {
        line.clear();
        reader
            .read_line(&mut line)
            .map_err(|e| format!("{url}: {e}"))?;
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            if k.eq_ignore_ascii_case("location") {
                let v = v.trim();
                location = Some(if v.starts_with('/') {
                    format!("https://{host}{v}")
                } else {
                    v.to_owned()
                });
            }
        }
    }
    Ok((status, location, Box::new(reader)))
}

/// Unpacks a `.tar.gz` into `dir` (the tar crate refuses paths outside it).
pub fn untar_gz(archive: &Path, dir: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(file)))
        .unpack(dir)
        .map_err(|e| format!("{}: {e}", archive.display()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn hex_and_sha256() {
        let d = ring::digest::digest(&ring::digest::SHA256, b"abc");
        assert_eq!(
            super::hex(d.as_ref()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
