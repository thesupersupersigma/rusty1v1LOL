//! Cloudflare Access's identity (`docs/port/backend.md` §3): behind the tunnel, every request Access let through
//! carries `Cf-Access-Jwt-Assertion`, a JWT signed (RS256) by the team's keys. It is checked here, not trusted:
//! the signature against the team's published certificates (`https://<team>.cloudflareaccess.com/cdn-cgi/access/
//! certs`, cached for an hour and fetched again for an unknown key id, at most once a minute), the issuer (the team
//! domain), the audience (the Access application's AUD tag) and the expiry. The email in it is the login key.
use data_encoding::BASE64URL_NOPAD;
use ring::signature::{RsaPublicKeyComponents, RSA_PKCS1_2048_8192_SHA256};
use serde::Deserialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Clock difference tolerated on `exp` / `nbf`.
const LEEWAY: u64 = 60;
const REFRESH: Duration = Duration::from_secs(3600);
const RETRY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default)]
pub struct Config {
    /// The team domain: `myteam.cloudflareaccess.com` (`myteam` alone, or with `https://`, is fine).
    pub team: String,
    /// The Access application's audience (AUD) tag.
    pub aud: String,
    /// Where the certificates are: the team's URL by default; a file path or another URL for tests.
    pub certs: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Jwk {
    #[serde(default)]
    kid: String,
    #[serde(default)]
    kty: String,
    #[serde(default)]
    n: String,
    #[serde(default)]
    e: String,
}

#[derive(Debug, Deserialize)]
struct JwkSet {
    keys: Vec<Jwk>,
}

#[derive(Debug, Deserialize)]
struct Header {
    alg: String,
    #[serde(default)]
    kid: String,
}

/// `aud` is a list in Access's tokens; a single string is accepted too.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Aud {
    One(String),
    Many(Vec<String>),
}

#[derive(Debug, Deserialize)]
struct Claims {
    aud: Aud,
    iss: String,
    exp: u64,
    #[serde(default)]
    nbf: Option<u64>,
    #[serde(default)]
    email: String,
}

pub struct Verifier {
    issuer: String,
    aud: String,
    certs: String,
    keys: Mutex<(Option<Instant>, Vec<Jwk>)>,
}

impl Verifier {
    pub fn new(c: Config) -> Self {
        let team = c
            .team
            .trim()
            .trim_start_matches("https://")
            .trim_end_matches('/');
        let team = if team.contains('.') {
            team.to_owned()
        } else {
            format!("{team}.cloudflareaccess.com")
        };
        Self {
            certs: c
                .certs
                .unwrap_or_else(|| format!("https://{team}/cdn-cgi/access/certs")),
            issuer: format!("https://{team}"),
            aud: c.aud.trim().to_owned(),
            keys: Mutex::new((None, Vec::new())),
        }
    }

    /// The token's email (lowercase) if it is valid at `now` (unix seconds).
    pub fn verify(&self, token: &str, now: u64) -> Result<String, String> {
        let mut parts = token.trim().split('.');
        let (Some(h), Some(p), Some(s), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err("not a JWT".into());
        };
        let decode = |part: &str| {
            BASE64URL_NOPAD
                .decode(part.as_bytes())
                .map_err(|_| "bad base64".to_owned())
        };
        let header: Header =
            serde_json::from_slice(&decode(h)?).map_err(|e| format!("JWT header: {e}"))?;
        if header.alg != "RS256" {
            return Err(format!("JWT alg {:?}, expected RS256", header.alg));
        }
        let key = self.key(&header.kid)?;
        let signed = &token.trim()[..h.len() + 1 + p.len()];
        let public = RsaPublicKeyComponents {
            n: decode(&key.n)?,
            e: decode(&key.e)?,
        };
        public
            .verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &decode(s)?)
            .map_err(|_| "JWT signature does not check out".to_owned())?;
        let claims: Claims =
            serde_json::from_slice(&decode(p)?).map_err(|e| format!("JWT claims: {e}"))?;
        let aud_ok = match &claims.aud {
            Aud::One(a) => *a == self.aud,
            Aud::Many(v) => v.contains(&self.aud),
        };
        if !aud_ok {
            return Err("JWT for another Access application".into());
        }
        if claims.iss != self.issuer {
            return Err(format!(
                "JWT issuer {:?}, expected {:?}",
                claims.iss, self.issuer
            ));
        }
        if claims.exp + LEEWAY < now || claims.nbf.is_some_and(|nbf| nbf > now + LEEWAY) {
            return Err("JWT expired or not yet valid".into());
        }
        let email = claims.email.trim().to_lowercase();
        if email.is_empty() {
            return Err("JWT without an email (a service token?)".into());
        }
        Ok(email)
    }

    /// The RSA key `kid`, from the cache or freshly fetched.
    fn key(&self, kid: &str) -> Result<Jwk, String> {
        let mut keys = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        let find = |set: &[Jwk]| set.iter().find(|k| k.kid == kid && k.kty == "RSA").cloned();
        let age = keys.0.map(|t| t.elapsed());
        let stale = age.is_none_or(|a| a > REFRESH);
        let found = find(&keys.1);
        if stale || (found.is_none() && age.is_none_or(|a| a > RETRY)) {
            match self.fetch() {
                Ok(set) => *keys = (Some(Instant::now()), set),
                // Keep using what we had; try again after RETRY.
                Err(e) if !keys.1.is_empty() => {
                    keys.0 = Some(Instant::now() - REFRESH + RETRY);
                    eprintln!("level=warn event=access_certs error={e:?}");
                }
                Err(e) => return Err(format!("Access certificates: {e}")),
            }
        }
        find(&keys.1).ok_or_else(|| format!("no Access key {kid:?}"))
    }

    fn fetch(&self) -> Result<Vec<Jwk>, String> {
        let text = if self.certs.starts_with("http://") || self.certs.starts_with("https://") {
            let (status, body) = rusty1v1_protocol::http::request("GET", &self.certs, &[], None)?;
            if status != 200 {
                return Err(format!("{}: HTTP {status}", self.certs));
            }
            body
        } else {
            std::fs::read_to_string(&self.certs).map_err(|e| format!("{}: {e}", self.certs))?
        };
        let set: JwkSet =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", self.certs))?;
        Ok(set.keys)
    }
}
