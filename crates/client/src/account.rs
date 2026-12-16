//! Signing in to our backend (`docs/port/backend.md` §5): when the menus open, the client asks the game server's
//! `/api/v1/me`. By default the server gives this device a guest account: a token kept in the local profile, one per
//! server, which is also the player's **recovery code** ([`recovery_code`], [`Account::recover`]: the same account on
//! another device). Behind Cloudflare Access (a gated deployment) the browser's Access cookie says who it is. The first time, the local profile is imported (name, what the player wears, settings); from then on the
//! server's copy is the player's: changes go up, the stats the game server wrote come down after every match.
//! Without a backend (none, unreachable, or nobody signed in) the local profile works as before (offline play).
use bevy::prelude::*;
use rusty1v1_protocol::api::{
    Cosmetics, Guest, Me, NameChange, OAuthConflict, OAuthDone, OAuthProviders, ProfileUpdate,
};
use std::sync::{Arc, Mutex};

use crate::boot::MatchSetup;
use crate::menu::{server_url, Flow, Phase};
use crate::profile::{Profile, Settings};
use crate::ui::nav::Screen;

/// An HTTP answer: status and body, or why there is none.
pub type Answer = Result<(u16, String), String>;

/// An answer on its way.
#[derive(Clone, Default)]
pub struct Pending(Arc<Mutex<Option<Answer>>>);

impl Pending {
    /// The answer, once (`None` while it is on its way).
    pub fn take(&self) -> Option<Answer> {
        self.0.lock().ok()?.take()
    }

    /// Hands the answer over (from a background thread or task).
    pub fn fill(&self, a: Answer) {
        if let Ok(mut o) = self.0.lock() {
            *o = Some(a);
        }
    }
}

/// `method url` (JSON `body`, the guest `token` if any) in the background.
pub fn send(
    method: &'static str,
    url: String,
    token: Option<String>,
    body: Option<String>,
) -> Pending {
    let slot = Pending::default();
    let out = slot.0.clone();
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        let auth = token.map(|t| format!("Bearer {t}"));
        let headers: Vec<(&str, &str)> =
            auth.iter().map(|a| ("Authorization", a.as_str())).collect();
        let answer = rusty1v1_protocol::http::request(method, &url, &headers, body.as_deref());
        if let Ok(mut o) = out.lock() {
            *o = Some(answer);
        }
    });
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move {
        let answer = fetch(method, &url, token, body)
            .await
            .map_err(|e| format!("{e:?}"));
        if let Ok(mut o) = out.lock() {
            *o = Some(answer);
        }
    });
    slot
}

/// The browser's `fetch`, same origin: Cloudflare Access's cookie goes with it.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn fetch(
    method: &str,
    url: &str,
    token: Option<String>,
    body: Option<String>,
) -> Result<(u16, String), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    let headers = web_sys::Headers::new()?;
    if let Some(b) = &body {
        headers.set("Content-Type", "application/json")?;
        init.set_body(&wasm_bindgen::JsValue::from_str(b));
    }
    if let Some(t) = token {
        headers.set("Authorization", &format!("Bearer {t}"))?;
    }
    init.set_headers(&headers);
    let request = web_sys::Request::new_with_str_and_init(url, &init)?;
    let window = web_sys::window().ok_or("no window")?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_request(&request))
        .await?
        .dyn_into()?;
    let text = JsFuture::from(response.text()?).await?;
    Ok((response.status(), text.as_string().unwrap_or_default()))
}

/// The backend's address next to a game server's: `wss://host/ws` → `https://host/api/v1`, `ws://h:p` →
/// `http://h:p/api/v1`, and for a self-hosted QUIC server `udp://h:p` → `http://h:p/api/v1` (its TCP port has the
/// same number, `docs/port/selfhost.md`).
pub fn api_base(game: &str) -> Option<String> {
    let (scheme, rest) = game.split_once("://")?;
    let scheme = match scheme {
        "wss" => "https",
        "ws" | "udp" => "http",
        _ => return None,
    };
    let host = rest.split('/').next().filter(|h| !h.is_empty())?;
    Some(format!(
        "{scheme}://{host}{}",
        rusty1v1_protocol::api::PREFIX
    ))
}

/// The game's WebSocket with the guest token, if this server gave one.
pub fn with_token(url: &str, profile: &Profile) -> String {
    let token = api_base(url).and_then(|b| profile.guest_tokens.get(&b).cloned());
    // `ws://host:port?token=` would ask for no path at all: the game is on `/ws`. QUIC has no paths.
    let bare = !url.starts_with("udp://")
        && url
            .split_once("://")
            .is_some_and(|(_, rest)| !rest.contains('/'));
    let url = &if bare {
        format!("{url}/ws")
    } else {
        url.to_owned()
    };
    match token {
        Some(t) if url.contains('?') => format!("{url}&token={t}"),
        Some(t) => format!("{url}?token={t}"),
        None => url.to_owned(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Waiting for the menus.
    Start,
    Me,
    Guest,
    Import,
    /// Signed in; changes go up.
    Idle,
    Push,
    Name,
    /// Trying a recovery code typed by the player.
    Recover,
    /// Asking for a new recovery code (`POST /me/recovery`).
    NewCode,
    /// No backend: the local profile.
    Offline,
}

/// What the account dialog's request under way is (`profile_screen.rs`, `docs/port/backend.md` §3b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    /// A sign-in or link with a provider: the browser, then the redeem.
    SignIn,
    Unlink,
    Delete,
}

#[derive(Resource)]
pub struct Account {
    base: String,
    step: Step,
    pending: Option<Pending>,
    /// The account, once signed in.
    pub me: Option<Me>,
    /// What the server holds of the profile (to see what changed).
    pushed: Option<ProfileUpdate>,
    /// A name typed on the name screen, to send.
    rename: Option<String>,
    /// Why the last name was refused (shown on the name screen).
    pub name_error: Option<String>,
    /// The token in use before a recovery code was tried (kept if the code is wrong).
    recovering: Option<Option<String>>,
    /// Why the last recovery code did not work (`None`: it did, or none was tried).
    pub recover_error: Option<String>,
    /// The answer to the last "New recovery code": `Ok` (this device now holds the new code) or why not; `None`
    /// while none was asked or it is on its way.
    pub new_code: Option<Result<(), String>>,
    refresh: bool,
    last_phase: Option<Phase>,
    /// The sign-in providers this server has on (`GET /oauth`), in the order to show them.
    pub providers: Vec<String>,
    providers_pending: Option<Pending>,
    /// The account dialog's request under way.
    job: Option<(Job, Pending)>,
    /// The last sign-in's PKCE verifier (a conflict's login code needs it).
    verifier: String,
    /// What the last sign-in, link, unlink or deletion did (`Ok`) or why it did not (`Err`), for the dialog.
    pub notice: Option<Result<String, String>>,
    /// A provider that is another account's: the player chooses (`use_other` or `stay`).
    pub conflict: Option<OAuthConflict>,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            base: String::new(),
            step: Step::Start,
            pending: None,
            me: None,
            pushed: None,
            rename: None,
            name_error: None,
            recovering: None,
            recover_error: None,
            new_code: None,
            refresh: false,
            last_phase: None,
            providers: Vec::new(),
            providers_pending: None,
            job: None,
            verifier: String::new(),
            notice: None,
            conflict: None,
        }
    }
}

impl Account {
    pub fn signed_in(&self) -> bool {
        self.me.is_some()
    }

    /// Signing in, importing or renaming is under way: a game connection now could be refused (no token yet,
    /// or an account without its name), so Play waits (`menu::play_again`).
    pub fn settling(&self) -> bool {
        matches!(
            self.step,
            Step::Start
                | Step::Me
                | Step::Guest
                | Step::Import
                | Step::Name
                | Step::Recover
                | Step::NewCode
        ) || self.rename.is_some()
    }

    /// Signs this device in with a recovery code (another device's token on this server); a wrong code keeps the
    /// current account and sets [`Account::recover_error`].
    pub fn recover(&mut self, profile: &mut Profile, code: &str) {
        let code = normalize_code(code);
        if self.base.is_empty() || self.pending.is_some() || code.is_empty() {
            self.recover_error = Some("not now: no server, or busy signing in".into());
            return;
        }
        self.recovering = Some(profile.guest_tokens.insert(self.base.clone(), code.clone()));
        self.recover_error = None;
        self.step = Step::Recover;
        self.pending = Some(send("GET", format!("{}/me", self.base), Some(code), None));
    }

    /// "New recovery code" (`docs/port/backend.md` §3): the server makes a new token for this account and the old
    /// one stops working; the answer lands in [`Account::new_code`] and the new token in the profile.
    pub fn renew_code(&mut self, profile: &Profile) {
        let token = profile.guest_tokens.get(&self.base).cloned();
        if self.step != Step::Idle || self.pending.is_some() || token.is_none() {
            self.new_code = Some(Err(
                "Not now: still signing in. Try again in a moment.".into()
            ));
            return;
        }
        self.new_code = None;
        self.step = Step::NewCode;
        let url = format!("{}/me/recovery", self.base);
        self.pending = Some(send("POST", url, token, None));
    }

    /// The account dialog's request under way, if any.
    pub fn job(&self) -> Option<Job> {
        self.job.as_ref().map(|j| j.0)
    }

    /// Sign in with `provider` (`docs/port/backend.md` §3b): signed in, it links the provider to this account;
    /// otherwise it signs this device in to the provider's account (a new one if it is linked nowhere).
    pub fn sign_in(&mut self, profile: &Profile, provider: &str) {
        if self.base.is_empty() || self.job.is_some() {
            return;
        }
        let token = self
            .signed_in()
            .then(|| profile.guest_tokens.get(&self.base).cloned())
            .flatten();
        self.notice = None;
        if let Some((p, v)) = crate::oauth::start(&self.base, provider, token) {
            (self.job, self.verifier) = (Some((Job::SignIn, p)), v);
        }
    }

    /// The conflict's "use that account on this device": its login code, with this sign-in's verifier.
    pub fn use_other(&mut self) {
        if let Some(c) = self.conflict.take() {
            let body = crate::oauth::redeem_body(&c.login, &self.verifier);
            let p = send(
                "POST",
                format!("{}/oauth/redeem", self.base),
                None,
                Some(body),
            );
            self.job = Some((Job::SignIn, p));
        }
    }

    /// The conflict's "stay here": nothing changes.
    pub fn stay(&mut self) {
        self.conflict = None;
    }

    /// Unlinks `provider` from this account.
    pub fn unlink(&mut self, profile: &Profile, provider: &str) {
        if self.job.is_none() {
            let path = format!("/me/links/{provider}");
            self.notice = None;
            self.job = self
                .request(profile, "DELETE", &path, None)
                .map(|p| (Job::Unlink, p));
        }
    }

    /// Deletes this account (`DELETE /me`); the device then starts again as a fresh guest.
    pub fn delete(&mut self, profile: &Profile) {
        if self.job.is_none() {
            self.notice = None;
            self.job = self
                .request(profile, "DELETE", "/me", None)
                .map(|p| (Job::Delete, p));
        }
    }

    /// The server's privacy page (`<public base>/privacy`, next to its API).
    pub fn privacy_url(&self) -> Option<String> {
        let host = self.base.strip_suffix(rusty1v1_protocol::api::PREFIX)?;
        Some(format!("{host}/privacy"))
    }

    /// The backend's address (`https://host/api/v1`), the key of this server's token in the profile.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The name screen's OK while signed in: the server decides (unique, filtered).
    pub fn rename(&mut self, name: String) {
        self.rename = Some(name);
    }

    /// A request to the backend as this player (`path` under `/api/v1`, e.g. `/me`; `body`: JSON), for the
    /// features' own endpoints; `None` when not signed in.
    pub fn request(
        &self,
        profile: &Profile,
        method: &'static str,
        path: &str,
        body: Option<String>,
    ) -> Option<Pending> {
        self.signed_in().then(|| {
            if method == "POST" && path.ends_with("/claim") {
                crate::audio::claimed();
            }
            let token = profile.guest_tokens.get(&self.base).cloned();
            send(method, format!("{}{path}", self.base), token, body)
        })
    }
}

/// This device's recovery code on the server at `base` (its guest token, in groups of four), if it has one.
pub fn recovery_code(profile: &Profile, base: &str) -> Option<String> {
    let t = profile.guest_tokens.get(base)?;
    let chars: Vec<char> = t.chars().collect();
    Some(
        chars
            .chunks(4)
            .map(|c| c.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("-"),
    )
}

/// The recovery code to show: this device's token, when it is the account's code (not a provider sign-in's own
/// token, `Me::own_token`, `docs/port/backend.md` §3b).
pub fn shown_code(acc: &Account, profile: &Profile) -> Option<String> {
    acc.me
        .as_ref()
        .filter(|m| !m.own_token)
        .and_then(|_| recovery_code(profile, acc.base()))
}

/// A typed recovery code as the token it stands for: lowercase, without the dashes and spaces.
pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The answer to `POST /me/recovery`: the new token replaces this device's old one, or why there is none.
fn new_code(profile: &mut Profile, base: &str, status: u16, body: &str) -> Result<(), String> {
    match (status, serde_json::from_str::<Guest>(body)) {
        (200, Ok(g)) if !g.token.is_empty() => {
            profile.guest_tokens.insert(base.to_owned(), g.token);
            Ok(())
        }
        (429, _) => Err("Too many new codes today. Try again tomorrow.".into()),
        _ => Err(serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| format!("The server said no (HTTP {status})."))),
    }
}

/// The local profile as the server keeps it.
fn update_of(p: &Profile) -> ProfileUpdate {
    ProfileUpdate {
        name: p.name.clone(),
        cosmetics: Cosmetics {
            skin: p.skin.clone(),
            pickaxe: p.pickaxe.clone(),
            emotes: p.emotes.clone(),
            champion: p.champion.clone(),
            champion_skins: (!p.champion_skins.is_empty()).then(|| p.champion_skins.clone()),
        },
        settings: serde_json::to_value(&p.settings).unwrap_or_default(),
    }
}

/// The server's account into the profile.
fn apply(me: &Me, p: &mut Profile) {
    p.name.clone_from(&me.name);
    p.skin.clone_from(&me.cosmetics.skin);
    p.pickaxe.clone_from(&me.cosmetics.pickaxe);
    p.emotes.clone_from(&me.cosmetics.emotes);
    p.champion.clone_from(&me.cosmetics.champion);
    p.champion_skins = me.cosmetics.champion_skins.clone().unwrap_or_default();
    if !me.settings.is_null() {
        p.settings = serde_json::from_value::<Settings>(me.settings.clone()).unwrap_or_default();
    }
    p.stats = me.stats.clone();
}

fn json<T: serde::Serialize>(v: &T) -> Option<String> {
    serde_json::to_string(v).ok()
}

fn sync(
    mut acc: ResMut<Account>,
    mut profile: ResMut<Profile>,
    setup: Res<MatchSetup>,
    mut flow: ResMut<Flow>,
) {
    // Developer overrides (a match from the command line) play without accounts.
    if !setup.menus || flow.phase == Phase::Boot {
        return;
    }
    // Back in the menus after a match: the stats the game server wrote.
    if acc.last_phase == Some(Phase::Match) && flow.phase == Phase::Menu {
        acc.refresh = true;
    }
    acc.last_phase = Some(flow.phase);
    if let Some(a) = acc.providers_pending.as_ref().and_then(Pending::take) {
        acc.providers_pending = None;
        if let Ok((200, body)) = a {
            acc.providers = serde_json::from_str::<OAuthProviders>(&body)
                .map(|p| p.providers)
                .unwrap_or_default();
        }
    }
    if let Some((job, a)) = acc.job.as_ref().and_then(|(j, p)| Some((*j, p.take()?))) {
        acc.job = None;
        job_done(&mut acc, &mut profile, job, a);
    }
    if let Some(p) = &acc.pending {
        let Some(answer) = p.take() else { return };
        acc.pending = None;
        answered(&mut acc, &mut profile, &mut flow, answer);
    }
    // Another server was set (the settings' field, Join by address in `join.rs`): sign in there instead.
    if acc.step != Step::Start
        && api_base(&server_url(&setup, &profile)).unwrap_or_default() != acc.base
    {
        let last_phase = acc.last_phase;
        *acc = Account {
            last_phase,
            ..default()
        };
    }
    let token = profile.guest_tokens.get(&acc.base).cloned();
    let url = |acc: &Account, path: &str| format!("{}{path}", acc.base);
    let next = match acc.step {
        Step::Start => {
            let Some(base) = api_base(&server_url(&setup, &profile)) else {
                acc.step = Step::Offline;
                return;
            };
            acc.base = base;
            let token = profile.guest_tokens.get(&acc.base).cloned();
            acc.providers_pending = Some(send("GET", url(&acc, "/oauth"), None, None));
            // The web page the provider sent back to: redeem its login code.
            #[cfg(target_arch = "wasm32")]
            if let Some((p, v)) = crate::oauth::resume(&acc.base) {
                (acc.job, acc.verifier) = (Some((Job::SignIn, p)), v);
            }
            Some((Step::Me, send("GET", url(&acc, "/me"), token, None)))
        }
        Step::Idle => {
            let now = update_of(&profile);
            if let Some(name) = acc.rename.take() {
                let body = json(&NameChange { name });
                Some((Step::Name, send("PUT", url(&acc, "/me/name"), token, body)))
            } else if acc.refresh {
                acc.refresh = false;
                Some((Step::Me, send("GET", url(&acc, "/me"), token, None)))
            } else if acc
                .pushed
                .as_ref()
                .is_some_and(|p| p.cosmetics != now.cosmetics || p.settings != now.settings)
            {
                let body = json(&now);
                acc.pushed = Some(now);
                Some((
                    Step::Push,
                    send("PUT", url(&acc, "/me/profile"), token, body),
                ))
            } else {
                None
            }
        }
        _ => None,
    };
    if let Some((step, p)) = next {
        (acc.step, acc.pending) = (step, Some(p));
    }
}

/// What the account dialog's request did (`docs/port/backend.md` §3b).
fn job_done(acc: &mut Account, profile: &mut Profile, job: Job, answer: Answer) {
    let error = |status: u16, body: &str| {
        serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| format!("The server said no (HTTP {status})."))
    };
    let (status, body) = match answer {
        Ok(a) => a,
        Err(e) => {
            acc.notice = Some(Err(e));
            return;
        }
    };
    if status != 200 {
        acc.notice = Some(Err(error(status, &body)));
        return;
    }
    let base = acc.base.clone();
    match job {
        Job::SignIn => {
            let done = serde_json::from_str::<OAuthDone>(&body).unwrap_or_default();
            if let Some(t) = done.token {
                // Another account (or a new one) on this device: sign in again with its token.
                info!("account: signed in with a provider");
                profile.guest_tokens.insert(base, t);
                let keep = (acc.last_phase, acc.providers.clone());
                *acc = Account {
                    last_phase: keep.0,
                    providers: keep.1,
                    notice: Some(Ok("Signed in.".into())),
                    ..default()
                };
            } else if let Some(p) = done.linked {
                info!("account: linked {p}");
                acc.notice = Some(Ok(format!("{} linked.", provider_name(&p))));
                acc.refresh = true;
            } else {
                acc.conflict = done.conflict;
            }
        }
        Job::Unlink => {
            info!("account: unlinked");
            acc.notice = Some(Ok("Unlinked.".into()));
            acc.refresh = true;
        }
        Job::Delete => {
            // A fresh guest from here: nothing of the old account stays on the device but its settings.
            info!("account: deleted");
            let mut tokens = std::mem::take(&mut profile.guest_tokens);
            tokens.remove(&base);
            *profile = Profile {
                mode: std::mem::take(&mut profile.mode),
                server: std::mem::take(&mut profile.server),
                settings: profile.settings.clone(),
                guest_tokens: tokens,
                ..default()
            };
            let keep = (acc.last_phase, acc.providers.clone());
            *acc = Account {
                last_phase: keep.0,
                providers: keep.1,
                notice: Some(Ok("Your account was deleted.".into())),
                ..default()
            };
        }
    }
}

/// The sign-in providers the client knows, in the order it shows them (the server says which are on).
pub const PROVIDERS: [&str; 3] = ["google", "discord", "github"];

/// A provider's name as its brand writes it.
pub fn provider_name(p: &str) -> &str {
    match p {
        "google" => "Google",
        "discord" => "Discord",
        "github" => "GitHub",
        _ => p,
    }
}

/// What an answer means for the step that asked.
fn answered(acc: &mut Account, profile: &mut Profile, flow: &mut Flow, answer: Answer) {
    let token = profile.guest_tokens.get(&acc.base).cloned();
    let (status, body) = match answer {
        Ok(a) => a,
        Err(e) => {
            if acc.step == Step::NewCode {
                acc.new_code = Some(Err("No connection to the server. Try again later.".into()));
            }
            info!(
                "account: no backend at {} ({e}); the local profile",
                acc.base
            );
            acc.step = if acc.me.is_some() {
                Step::Idle
            } else {
                Step::Offline
            };
            return;
        }
    };
    let me = || serde_json::from_str::<Me>(&body).ok();
    let base = acc.base.clone();
    if acc.step == Step::Recover {
        let before = acc.recovering.take().flatten();
        if status == 200 && me().is_some() {
            // Another device's account: its profile replaces this one's (the `Me` answer below applies it).
            info!("account: signed in with a recovery code");
            acc.me = None;
            acc.step = Step::Me;
        } else {
            match before {
                Some(t) => profile.guest_tokens.insert(base, t),
                None => profile.guest_tokens.remove(&base),
            };
            acc.recover_error = Some(if status == 401 {
                "that code is not known on this server".into()
            } else {
                format!("could not check the code (HTTP {status})")
            });
            acc.step = if acc.me.is_some() {
                Step::Idle
            } else {
                Step::Offline
            };
            return;
        }
    }
    if acc.step == Step::NewCode {
        acc.new_code = Some(new_code(profile, &base, status, &body));
        // A provider's device holds the account's code from now on.
        if let (Some(Ok(())), Some(m)) = (&acc.new_code, &mut acc.me) {
            m.own_token = false;
        }
        acc.step = Step::Idle;
        return;
    }
    let (step, pending) = match (acc.step, status) {
        (Step::Me | Step::Import | Step::Name, 200) => {
            let Some(me) = me() else {
                acc.step = Step::Offline;
                return;
            };
            if !me.imported {
                // The first sign-in: this device's profile becomes the account's.
                let body = json(&update_of(profile));
                (
                    Step::Import,
                    Some(send("POST", format!("{base}/me/import"), token, body)),
                )
            } else {
                // A name typed while signing in (after the import left) is sent rather than lost.
                let typed = profile.name.clone();
                apply(&me, profile);
                if acc.step == Step::Name {
                    acc.name_error = None;
                }
                match (&me.name, typed) {
                    (None, Some(n)) if acc.step != Step::Name => acc.rename = Some(n),
                    (None, _) => flow.go(Screen::EnterName),
                    _ => {}
                }
                if acc.me.is_none() {
                    info!("account: signed in as {:?}", me.name);
                }
                acc.pushed = Some(update_of(profile));
                acc.me = Some(me);
                (Step::Idle, None)
            }
        }
        // Not signed in: a LAN server with guests gives this device an account (an unknown old token too).
        (Step::Me, 401) => (
            Step::Guest,
            Some(send("POST", format!("{base}/guest"), None, None)),
        ),
        (Step::Guest, 200) => match serde_json::from_str::<Guest>(&body) {
            Ok(g) => {
                profile.guest_tokens.insert(base.clone(), g.token.clone());
                (
                    Step::Me,
                    Some(send("GET", format!("{base}/me"), Some(g.token), None)),
                )
            }
            Err(_) => (Step::Offline, None),
        },
        (Step::Import, _) => (
            Step::Me,
            Some(send("GET", format!("{base}/me"), token, None)),
        ),
        (Step::Name, _) => {
            let why = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_owned))
                .unwrap_or_else(|| format!("HTTP {status}"));
            acc.name_error = Some(why);
            flow.go(Screen::EnterName);
            (Step::Idle, None)
        }
        (Step::Push, 200) => (Step::Idle, None),
        (Step::Push, _) => {
            warn!("account: profile not saved on the server ({status}: {body})");
            (Step::Idle, None)
        }
        _ if acc.me.is_some() => (Step::Idle, None),
        _ => {
            info!("account: none at {base} ({status}); the local profile");
            (Step::Offline, None)
        }
    };
    (acc.step, acc.pending) = (step, pending);
}

pub struct AccountPlugin;

impl Plugin for AccountPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Account>()
            .add_systems(Update, sync.run_if(resource_exists::<MatchSetup>));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_api_is_next_to_the_game() {
        assert_eq!(
            api_base("wss://1v1.example.test/ws").unwrap(),
            "https://1v1.example.test/api/v1"
        );
        assert_eq!(
            api_base("ws://10.0.0.5:9800").unwrap(),
            "http://10.0.0.5:9800/api/v1"
        );
        assert_eq!(api_base("http://x"), None);
        let mut p = Profile::default();
        assert_eq!(with_token("ws://h:1/ws", &p), "ws://h:1/ws");
        p.guest_tokens
            .insert("http://h:1/api/v1".into(), "abc".into());
        assert_eq!(with_token("ws://h:1/ws", &p), "ws://h:1/ws?token=abc");
        assert_eq!(with_token("ws://h:1", &p), "ws://h:1/ws?token=abc");
        assert_eq!(with_token("ws://other:1/ws", &p), "ws://other:1/ws");
        assert_eq!(
            with_token("udp://h:1", &p),
            "udp://h:1?token=abc",
            "QUIC: same port, no path"
        );
        assert_eq!(api_base("udp://h:1").unwrap(), "http://h:1/api/v1");
    }

    #[test]
    fn recovery_codes_are_the_token_in_groups() {
        let mut p = Profile::default();
        let base = "https://h/api/v1";
        assert_eq!(recovery_code(&p, base), None);
        p.guest_tokens
            .insert(base.into(), "abcdefghijklmnopqrstuvwxyz".into());
        let code = recovery_code(&p, base).unwrap();
        assert_eq!(code, "abcd-efgh-ijkl-mnop-qrst-uvwx-yz");
        assert_eq!(normalize_code(&code), "abcdefghijklmnopqrstuvwxyz");
        assert_eq!(
            normalize_code(" ABCD efgh-ijkl "),
            "abcdefghijkl",
            "typed sloppily"
        );
        // Task 14's hex tokens survive the round trip too.
        assert_eq!(normalize_code("0a1b-2c3d"), "0a1b2c3d");
    }

    #[test]
    fn a_new_code_replaces_the_devices_token_only_when_the_server_gives_one() {
        let base = "https://h/api/v1";
        let mut p = Profile::default();
        p.guest_tokens.insert(base.into(), "old".into());
        let e = new_code(&mut p, base, 429, r#"{"error":"too many"}"#).unwrap_err();
        assert!(e.contains("Too many"), "{e}");
        assert_eq!(
            new_code(
                &mut p,
                base,
                400,
                r#"{"error":"only a guest account has a recovery code"}"#
            ),
            Err("only a guest account has a recovery code".into())
        );
        assert_eq!(
            new_code(&mut p, base, 502, "<html>").unwrap_err(),
            "The server said no (HTTP 502)."
        );
        assert_eq!(p.guest_tokens[base], "old", "a refusal keeps the old code");
        assert_eq!(
            new_code(&mut p, base, 200, r#"{"token":"abcdefgh"}"#),
            Ok(())
        );
        assert_eq!(recovery_code(&p, base).unwrap(), "abcd-efgh");
    }

    #[test]
    fn the_servers_account_becomes_the_profile() {
        let mut p = Profile::default();
        let me = Me {
            name: Some("Super".into()),
            cosmetics: Cosmetics {
                skin: Some("lol.1v1.playerskins.pack.quick.cyber".into()),
                champion: Some("lol.1v1.champions.violet".into()),
                champion_skins: Some(
                    [(
                        "lol.1v1.champions.violet".to_owned(),
                        "lol.1v1.playerskins.pack.violet.dark".to_owned(),
                    )]
                    .into(),
                ),
                ..Default::default()
            },
            settings: serde_json::json!({"invert_y": true}),
            ..Default::default()
        };
        apply(&me, &mut p);
        assert_eq!(p.name.as_deref(), Some("Super"));
        assert_eq!(p.champion.as_deref(), Some("lol.1v1.champions.violet"));
        assert!(p.settings.invert_y);
        assert_eq!(
            p.settings.sensitivity,
            Settings::default().sensitivity,
            "missing fields keep their defaults"
        );
        let u = update_of(&p);
        assert_eq!(u.cosmetics, me.cosmetics);
    }
}
