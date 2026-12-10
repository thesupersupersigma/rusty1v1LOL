# Bugs from play tests (Task 15 onward)

One row per bug Super reported. Source: `/storage/actuallyStorage/rusty1v1LOL-builds/bugs.txt` (play test 5, 2026-12-09,
v0.14.0 deployed through Coolify, played over the Cloudflare Tunnel); no recordings were in `recordings/`. Areas are
Task 15's: **net** (master, Part A), **B1** self-hosting, **B2** rating & matchmaking, **B3** UI, **B4** building and
gameplay. Status: `open`, `fixed` (with its test and screenshot), `need steps` (we could not reproduce it; what we need
from Super is in the row).

Reproduced in Step 0 (2026-12-09) with the v0.14.0 native client under `xvfb-run` (`--auto`, screenshots in
`ignored/screenshots/task15/step0/`) and by reading the code.

| Id | Area | What Super did / saw | Steps to reproduce | Expected (the original) | Status |
|---|---|---|---|---|---|
| B-01 | – | "Overall the game feels very buggy" | none given | – | **need steps**: which mode, what happened, and an F4 recording (`recordings/`) for each; the specific rows below are what we have |
| B-02 | B4 | Ramp edit only produces the U-shaped ramp | build a ramp, edit, select any tiles, confirm: the piece always turns into the U ramp (cause: B4) | every shape the ramp's `edit_patterns` allow (`RampBuilding`'s mask → shape table, `DirectionalEditableBuilding`, `docs/map/building.md` §5; `building.ron` FullRamp, Half Ramp, 1 Shaped Ramp, U Shaped Ramp …) | **fixed** (B4): the data and the sim were right (`building.ron`'s 28 ramp patterns = `RampBuilding.cs:18-132`); the client never let you pick ramp tiles and instead stepped to the next mask of the table on each click (`edit.rs` `next_pattern`), and the entry after the full ramp (216) is 225, the U ramp. Now the ramp's 8 flat tiles are picked and dragged as in `DirectionalEditableBuilding.HandleToggle` (`building::RampEdit`); all 28 shapes, their rotation and mirroring, and walking up each: `crates/sim/tests/shapes.rs` (`ramp_drags_reach_exactly_the_edit_table`, `every_ramp_edit_takes_the_shape_of_its_drag`, `every_edited_ramp_can_be_walked_up`); screenshots `task15/b4/` |
| B-03 | B3 | The boot page's "Click to play" overlay should not exist | open the site: a "Click to play" button (`crates/client/web/index.html:24`) waits for a click after loading | while loading, say that game files/assets are downloading; when loaded, go straight into the game (the original's WebGL page loads into the game with a progress bar, **(inferred)**: no click gate); pointer lock and audio start on the first real click | open |
| B-04 | B3 | Lobby: I can't see my character on the platform | menus → lobby (`step0/lobby.png`: the platform is empty) | the equipped skin standing on the lobby platform, as in the original's `MainMenu` scene (cite in B3) | open, reproduced |
| B-05 | B3 | Lobby: the 1v1 mode icon is shrunk wrong and off-center | lobby, mode button bottom right (`step0/lobby.png`: the art fills a small box at the left of the card) | the mode art filling its frame, centered, as the original's layout (`MainMenu.unity`) | open, reproduced |
| B-06 | B3 | Lobby: the player icon (top left) is shrunk / misplaced | lobby, top left (`step0/lobby.png`: a small portrait, the name cut) | the original's player panel size and anchors | open, reproduced |
| B-07 | B3 + backend | Display name limit too short: "thesupersupersigma" and "thesuper2sigma" refused | enter a name over 12 characters: the backend cuts it to 12 (`NAME_LIMIT`, `crates/backend/src/names.rs`), the fields stop at 12 | **21 characters** (Super's decision 2026-12-09, a deliberate deviation from the original's 12: `TMP_InputField.m_CharacterLimit: 12`, `ProfilePanelHandler.TruncateName`) everywhere: backend, name fields, name tags, kill feed, result screens | open, reproduced |
| B-08 | B3 | Party member names are very faint (Task 14 report) | Friends → Party Up with a party member | readable names with the original's colours (cite in B3) | open |
| B-09 | B2 | Elo/rating and rating-based matchmaking missing (feedback, not a bug) | the lobby matches by mode only (`docs/port/netcode.md` §11) | the original's rating (`RatingSettings.asset`, `rating/updateMMR`) and matchmaking by rating | open |
| B-10 | net | Native clients default to this machine (`127.0.0.1:9800`), not our server (feedback) | start the native client with no flags | `wss://1v1.thesupersupersigma.com/ws` by default, UDP (`udp://host:port`) as an option for self-hosted servers | open |
