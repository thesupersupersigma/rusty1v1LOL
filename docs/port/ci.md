# CI and release builds (Task 04.1)

GitHub Actions checks the code and builds release packages. **No game assets are ever in CI or in a
release:** `ignored/` is not in git, and `tools/package.sh` refuses to pack anything but the files
listed below.

## Workflows

| File | Runs on | Does |
|---|---|---|
| `.github/workflows/ci.yml` | push to `master`, pull requests | `cargo test -p rusty1v1-setup` on `windows-latest` (since v0.26.1), and one Linux job: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the client's clippy for the browser (`--target wasm32-unknown-unknown --all-targets`, since v0.10.0; since v0.25.0 also with `--features bevy/webgpu`, the WebGPU build's code), `cargo test --workspace`, `cargo run -p assetcheck -- --allow-missing`, and the external-mode test event run headless (Task 26: `examples/test_event` on the made-up pack with no art, under Xvfb and lavapipe, until it ends itself; [external-modes.md](external-modes.md)) |
| `.github/workflows/release.yml` | a `v*` tag, or by hand with an existing tag | Fails unless the tag is `v<[workspace.package] version>` of the tagged code. Runs `ci.yml` on the tag, builds every target from it, then publishes one GitHub release with every package and `SHA256SUMS.txt` |

Not checked in CI:

* The web build itself (CI only lints both of its backends; the release's web leg builds both): it takes a fat-LTO
  wasm build per backend, and the release workflow already does that on every tag. Since v0.25.0 the web leg builds
  twice (WebGL2, WebGPU), about twice as long as before; still well inside its 90-minute limit **(inferred: not yet
  measured on GitHub; tsss-server's times are in deploy.md §21)**. The page and its backend pick are checked by
  `tools/web-smoke.mjs` on tsss-server (`client.md` "WebGPU and WebGL2").

* `cargo run -p datagen -- --check`: it reads `ignored/re/`, which CI does not have. Run it where the data is
  (tsss-server).
* Everything that needs `data/original/` (the original game's data, not in git since v0.19.0): CI has none, so those
  tests are ignored there ("needs data/original"); `crates/data/tests/fixture_pack.rs` loads and validates a small
  made-up pack instead (`datapack.md`). Run `cargo test --workspace` on tsss-server for the whole set.
* The packages are built but never started. The client runs only as the test event above: straight into the event,
  since the menus need `ui.ron` (game data); the menu path (card, Play, Exit, the end back to the lobby) is run on
  tsss-server with the data.

The compiler is pinned in `rust-toolchain.toml` (1.100.1). rustup downloads it on the first `cargo`
command in a clone that does not have it yet.

## Release targets

| Target | Runner | Package |
|---|---|---|
| `x86_64-unknown-linux-gnu` | `ubuntu-22.04` | `.tar.gz`, needs glibc 2.35 or later |
| `aarch64-unknown-linux-gnu` | `ubuntu-22.04-arm` | `.tar.gz`, needs glibc 2.35 or later |
| `x86_64-pc-windows-msvc` | `windows-latest` | `.zip` |
| `aarch64-pc-windows-msvc` | `windows-latest` (cross-compiled) | `.zip` |
| `universal-apple-darwin` (Intel + Apple Silicon) | `macos-latest` | `.tar.gz` |
| `wasm32-unknown-unknown` (browser) | `ubuntu-24.04` | `.zip` |

Each package is a folder `rusty1v1-<version>-<target>/` with the game (`rusty1v1`, `rusty1v1.exe`,
or `index.html` + `.js` + `.wasm`; since v0.25.0 the web package has both builds, WebGL2 `rusty1v1.*` and WebGPU
`rusty1v1_webgpu.*`, [client.md](client.md) "WebGPU and WebGL2") and `README.txt`. Since v0.19.0 **no `data/`**: the game data is the
original game's. Since Task 28 the Linux, Windows and macOS packages make it themselves from the player's own copy
of 1v1.LOL (the setup, `crates/setup`, [datapack.md](datapack.md) "Making it"): next to the program they hold
`datagen`, `charbake` (on macOS universal binaries too), `setup/scripts/` (`tools/scripts/*.py`) and
`setup/dotnet/` (`decompile` and `list_types`, published by `dotnet publish` as portable .NET 8 programs, so the
build machine needs a .NET SDK 8: `actions/setup-dotnet` in `release.yml`). The web package still needs
`data/original/` from `tools/gen-data.sh` next to `index.html` as `data/`; `README.txt` says so, and
`tools/package.sh` refuses to pack any file not on its list. Since Task 15 the
Linux, Windows and macOS packages also hold the game server (`rusty1v1-server`, `rusty1v1-server.exe`; a
universal binary on macOS), which finds the same `data/` next to itself: anyone can host a server from a release
([selfhost.md](selfhost.md)). The server needs no assets; the web build it can serve does. `<version>` comes
from `[workspace.package]` in `Cargo.toml`.

The same script runs locally: `tools/package.sh <target> [--out <dir>]`, output in `dist/release/`.
tsss-server can build `x86_64-unknown-linux-gnu`, `wasm32-unknown-unknown` and
`x86_64-pc-windows-gnu` (a local stand-in for the Windows layout).

## Making a release

`git push --follow-tags`. The push starts `ci.yml` (for `master`) and `release.yml` (for the tag).
When all builds pass, the release appears under **Releases** on the repository page, titled
`rusty1v1LOL vX.Y.Z`, with the tag message as its text, the six packages and `SHA256SUMS.txt`
(check a download with `sha256sum -c --ignore-missing SHA256SUMS.txt`).

**Why no release existed before v0.23.0** (found in Task 25): the publish job carried
`if: github.event_name == 'push' && github.event.repository.private`, written when releases were meant to stay
private. GitHub skipped it in every run (v0.4.1 to v0.22.0: "release" skipped, 0 s), and on the public repository
it could never run. Since v0.23.0 it runs for every tag. **Why v0.22.0's run failed:** its web job's
`apt-get update` stopped on a 403 from `packages.microsoft.com` (a repository the runner image ships and we never
use), exit code 100, before anything was built; both workflows now drop that repository before `apt-get update`.

## Running the release workflow by hand

For a tag that exists but has no release (v0.22.0), or to rebuild one: the workflow file from `master`
builds and tests **the tag's code** and publishes its release (or replaces the files of a release that exists,
keeping its text). From a clone:

```sh
cd ~/rusty1v1LOL && gh workflow run release.yml --ref master -f tag=v0.22.0
cd ~/rusty1v1LOL && gh run list --workflow release.yml -L 3
```

or on GitHub: **Actions** → **Release** → **Run workflow** → branch `master`, tag `v0.22.0` → **Run workflow**.
The tag must be annotated (its message is the release text) and match the version in its `Cargo.toml`.

## What a release costs

**Since the repository is public (2026-12-13), standard GitHub-hosted runners cost nothing**; the table
below is what it cost while it was private, kept for a private fork. Measured runs (v0.17.0, v0.22.0)
took about 40 minutes end to end. For scale, tsss-server (16 slow threads) takes 6 minutes
for a cold Linux release build; GitHub's private-repository runners have 2 or 3 cores.

| Runner | Jobs | Minutes (cold cache) | Weight | Linux-equivalent | Price/min | Cost |
|---|---|---|---|---|---|---|
| Linux x64 | CI on `master`, release tests, Linux, web, publish | ~95 | 1 | ~95 | $0.006 | ~$0.57 |
| Linux arm64 | Linux arm64 | ~20 | 1 | ~20 | $0.005 | ~$0.10 |
| Windows | x64 and arm64 | ~55 | 2 | ~110 | $0.010 | ~$0.55 |
| macOS | universal (two builds) | ~30 | 10 | ~300 | $0.062 | ~$1.86 |
| **Total** | | **~200** | | **~525** | | **~$3** |

Prices and included amounts as read on 2026-12-04 from GitHub's
[runner pricing](https://docs.github.com/en/billing/reference/actions-runner-pricing) and
[Actions billing](https://docs.github.com/en/billing/concepts/product-billing/github-actions) pages:
GitHub Free includes $12 a month (about 4 releases), Pro $18. A manual run costs about the same
without the `master` CI job. Warm caches make runs cheaper: CI saves one on `master`, and the build
jobs save theirs only on manual runs from `master`, because one tag cannot read another's cache.
Check the first run's real numbers on its **Usage** page.

Workflow artifacts count against a storage quota (500 MB on Free); they are kept 7 days. A release's
own files do not.

## Adding the data and the assets to a download

**The data first** (the game does not start without it): copy `data/original/` from a checkout where
`tools/gen-data.sh` ran next to the program as `data/` (web: next to `index.html`). On tsss-server,
`dist/linux/data/` after `tools/build-linux.sh` is the same thing.

**The assets:** you need a folder with `manifest.ron` at its top. On tsss-server that is `dist/linux/assets/` after
`tools/build-linux.sh` (only what the client uses), or all of `ignored/assets/` (`tools/gen-data.sh` makes it). Copy it by hand;
**never upload it to GitHub.**

* **Linux, Windows, macOS:** unpack, then copy the folder next to the program as `assets/`, or start
  with `--assets <dir>`. Without assets the game runs with placeholder shapes and no sound.
* **macOS:** the program is unsigned. In its folder run `xattr -dr com.apple.quarantine .` once.
* **Windows:** the exe is unsigned, so SmartScreen may ask first.
* **Web:** copy the folder next to `index.html` as `assets/` and serve it with a web server that
  sends `.wasm` as `application/wasm`. The folder then contains the original game's art: private
  only. On tsss-server, `tools/build-web.sh && tools/serve-web.sh` is simpler.

## When a job fails

* **A runner or network hiccup:** open the run → **Re-run failed jobs**. Builds that passed keep
  their artifacts (7 days), and the publish job runs once all builds pass. The other builds are not
  cancelled when one fails (`fail-fast: false`).
* **A real bug (code or workflow):** a re-run uses the tagged files, so it fails again. Fix it on
  `master`, try it with a manual run, then release a patch version (for example `v0.4.2`). Never
  move or delete a tag (`brainstorm.md` §1.10).
* **The release already exists:** the publish job replaces its files (`--clobber`) and keeps its text.
* **Jobs fail at once without logs:** usually billing (included usage spent, no payment method).

## Expiry date

GitHub retires the `ubuntu-22.04` and `ubuntu-22.04-arm` runners on **2027-04-17**, with brownouts
from March ([runner-images#14254](https://github.com/actions/runner-images/issues/14254)). Before
then, build the Linux packages in an `ubuntu:22.04` container on a newer runner, or move to 24.04
and require glibc 2.39.
