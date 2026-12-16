# Licensing

rusty1v1LOL is a Rust rewrite of 1v1.LOL. Copyright (c) 2026 thesupersupersigma.

## Which part is under which license

| Part | Paths | License |
|---|---|---|
| The game: the simulation, the client, the protocol, the server and the backend | `crates/sim/`<br>`crates/client/`<br>`crates/protocol/`<br>`crates/server/`<br>`crates/backend/` | `GPL-3.0-or-later`: [LICENSE-GPL](LICENSE-GPL) |
| Tools built on the game's crates | `tools/simcli/`<br>`tools/datagen/`<br>`tools/charbake/`<br>`tools/session-report/` | `GPL-3.0-or-later` |
| Notes and reports | `docs/` | `GPL-3.0-or-later` |
| Small standalone libraries and tools | `crates/data/`<br>`tools/assetcheck/`<br>`tools/unity-bake/`<br>the scripts `tools/*.sh`, `tools/scripts/`, `tools/systemd/`<br>the GitHub workflows `.github/`<br>the deploy files `deploy/` | `MIT OR Apache-2.0`: [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE) |
| The original game's data | `data/original/`, not in this repository | **Not ours to license.** Numbers and layouts taken from 1v1.LOL so the port plays the same; everyone makes them from their own copy of the game with `tools/gen-data.sh`. |
| Our own tuning values | `data/inferred/` | `MIT OR Apache-2.0` |
| The sign-in buttons' marks | `crates/client/src/brand/` | **Not ours to license.** Google's official "Sign in with Google" button (from Google's sign-in branding assets, <https://developers.google.com/identity/branding-guidelines>), Discord's symbol (<https://discord.com/branding>) and GitHub's Invertocat (<https://brand.github.com>), unmodified but for size: trademarks of Google LLC, Discord Inc. and GitHub Inc., used only on their sign-in buttons as each brand's guidelines allow. Not covered by the licences above. |

**What the licenses mean in short:**
- **GPL-3.0-or-later:** use, change and share it freely, even for money, but anything you
  distribute that is built on it must also be GPL with its source available.
- **MIT OR Apache-2.0:** you pick one of the two. Both let you do almost anything, including
  using it in closed-source work, as long as the copyright notice stays. Apache-2.0 adds an
  explicit patent licence.

GPL code may use the MIT / Apache parts; the reverse is not allowed, which is why everything
that links the game's crates is GPL.

## The original game

1v1.LOL belongs to its owners. None of its art, models, sounds, music or code is in this
repository or its releases. The game loads those from an `assets/` folder that the player
supplies. rusty1v1LOL is an independent fan project, not affiliated with or endorsed by
JustPlay.LOL.
