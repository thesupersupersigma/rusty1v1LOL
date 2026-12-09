# rusty1v1LOL

# Important Notice
## I will not be spending much time on this since im currently working on [rustyAC](https://github.com/thesupersupersigma/rustyAC) and that already uses all my tokens

A private hobby revival of 1v1.LOL rewritten in Rust: a Bevy client and our own authoritative Rust
server instead of Photon, with all gameplay rules in an engine-free sim crate that both share (offline
modes run the same sim over an in-process loopback). Game data is moddable RON derived from the original
game; the first playable target is the offline Practice mode. Task 01's map of the original game is in
`docs/map/` (start at `docs/map/README.md`).

## Layout

| Path | What |
|---|---|
| `crates/data` (`rusty1v1-data`) | Typed data structs, RON load/save, per-table and cross-file validation |
| `crates/sim` (`rusty1v1-sim`) | Engine-free, authoritative game rules |
| `crates/client` (`rusty1v1-client`) | Bevy client: the original's menus and modes on Linux, Web and Windows |
| `crates/protocol`, `crates/server` (`rusty1v1-server`) | Network protocol and the authoritative server; `--web-root` also serves the web build on the same port |
| `tools/build-*.sh`, `tools/serve-web.sh` | Client builds into `dist/` and a development web server |
| `tools/systemd/` | The server as a systemd user service ([deploy](docs/port/deploy.md): the Cloudflare Tunnel behind Access) |
| `tools/package.sh`, `.github/workflows/` | Release packages (never any assets) and GitHub Actions |
| `tools/simcli` | Headless scenario runner |
| `tools/datagen` | Regenerates `data/original/*.ron` from `ignored/re/` |
| `tools/assetcheck` | Validates `ignored/assets/` against its manifest |
| `tools/unity-bake/` | The Unity editor script that bakes the player character, and the builder of its kit |
| `tools/charbake` | Turns that bake into `ignored/assets/player/character.glb` |
| `tools/scripts/` | Python helpers (Task 01 extraction, curve test samples) |
| `data/original/` | Generated game data (RON, numbers only) |
| `docs/map/` | How the original game works (Task 01) |
| `docs/port/` | Port notes: [client](docs/port/client.md) (how to play), [deploy](docs/port/deploy.md) (online for friends), [netcode](docs/port/netcode.md) (online, the server), [sim](docs/port/sim.md), [CI](docs/port/ci.md), [datapack](docs/port/datapack.md), [coordinates](docs/port/coordinates.md), [assets](docs/port/assets.md), [character](docs/port/character.md) (the bake) |
| `ignored/` | Gitignored: RE tables, rips, selected assets (`ignored/assets/`) |

## Commands

```sh
cargo run -p datagen               # regenerate data/original (needs ignored/re and ignored/ripped)
cargo run -p datagen -- --check    # fail if data/original is stale
cargo test --workspace             # golden values, round trips, curves, whole-pack validation
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p assetcheck            # check ignored/assets; add --allow-missing on a clean clone
cargo run -p charbake --release -- <BakeOutput> --out ignored/assets/player/character.glb  # after the bake
cargo run -p rusty1v1-client --release   # play (needs ignored/assets and a display)
```

## Builds

Pushing a `vX.Y.Z` tag makes GitHub Actions build Linux (x86_64, arm64), Windows (x86_64, arm64),
macOS (universal) and browser packages and publish them as a release on this private repository. They
contain no assets from the original game. One target locally: `tools/package.sh <target>`. Details,
costs and how to add assets to a download: [docs/port/ci.md](docs/port/ci.md).
