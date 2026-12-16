//! A local stand-in for Google, Discord and GitHub, for tests only (`rusty1v1_backend::oauth_mock`):
//! `cargo run -p rusty1v1-server --example mock_oauth -- [127.0.0.1:<port>]`, then point a local server's providers at it
//! (`docs/port/backend.md` §3b): `RUSTY1V1_OAUTH_<P>_AUTH_URL=<base>/authorize`, `_TOKEN_URL=<base>/token`,
//! `_USER_URL=<base>/user`, `RUSTY1V1_OAUTH_GOOGLE_ISSUER=<base>`, client id `mock-id`, secret `mock-secret`.
//! `GET <base>/as?user=<id>[&tamper=deny]` chooses who signs in next.
fn main() {
    let bind = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:0".into());
    let mock = rusty1v1_backend::oauth_mock::start(&bind, "mock-id", "mock-secret")
        .unwrap_or_else(|e| panic!("{bind}: {e}"));
    println!("{}", mock.base);
    loop {
        std::thread::park();
    }
}
