# CI and release builds (Task 04.1)

GitHub Actions checks the code and builds release packages. **No game assets are ever in CI or in a
release:** `ignored/` is not in git, and `tools/package.sh` refuses to pack anything but the files
listed below.

## Workflows

| File | Runs on | Does |
|---|---|---|
| `.github/workflows/ci.yml` | push to `master`, pull requests | One Linux job: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the client's clippy for the browser (`--target wasm32-unknown-unknown --all-targets`, since v0.10.0), `cargo test --workspace`, `cargo run -p assetcheck -- --allow-missing` |
| `.github/workflows/release.yml` | a `v*` tag, or by hand | For a tag, first fails unless it is `v<[workspace.package] version>`. Runs `ci.yml`, then builds every target; for a tag it then publishes a GitHub release |

Not checked in CI:

* `cargo run -p datagen -- --check`: it reads `ignored/re/`, which CI does not have. Run it where the data is
  (tsss-server).
* Everything that needs `data/original/` (the original game's data, not in git since v0.19.0): CI has none, so those
  tests are ignored there ("needs data/original"); `crates/data/tests/fixture_pack.rs` loads and validates a small
  made-up pack instead (`datapack.md`). Run `cargo test --workspace` on tsss-server for the whole set.
* The packages are built but never started.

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
or `index.html` + `.js` + `.wasm`) and `README.txt`. Since v0.19.0 **no `data/`**: the game data is the
original game's, so whoever runs a package makes it from their own copy of 1v1.LOL with `tools/gen-data.sh`
([datapack.md](datapack.md)) and puts `data/original/` next to the program as `data/`, where the client looks
for it; `README.txt` says so, and `tools/package.sh` refuses to pack any file not on its list. Since Task 15 the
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
`rusty1v1LOL vX.Y.Z`, with the tag message as its text. The publish job does nothing if the
repository is not private.

## Running the release workflow by hand

On GitHub: repository → **Actions** → **Release** (left list) → **Run workflow** → branch `master` →
**Run workflow**. It builds everything and makes **no release**; the packages are under
**Artifacts** at the bottom of the run's page for 7 days. The button exists once `release.yml` is on
`master`.

## What a release costs

The repository is private, so runners draw on the plan's included usage. **These minutes are
estimates; nothing has run on GitHub yet.** For scale, tsss-server (16 slow threads) takes 6 minutes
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
* **The publish job says the release already exists:** delete that release (not the tag) on the
  Releases page and re-run the job.
* **Jobs fail at once without logs:** usually billing (included usage spent, no payment method).

## Expiry date

GitHub retires the `ubuntu-22.04` and `ubuntu-22.04-arm` runners on **2027-04-17**, with brownouts
from March ([runner-images#14254](https://github.com/actions/runner-images/issues/14254)). Before
then, build the Linux packages in an `ubuntu:22.04` container on a newer runner, or move to 24.04
and require glibc 2.39.
