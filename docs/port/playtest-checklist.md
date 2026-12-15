# Play tests: the checklist (for Super)

The v0.18.0 list below still holds; v0.20.0 adds the MacBook pass after it (the real-GPU pass, planned as Task 22
before that number went to the data generator), and v0.22.0 adds items 11 and 12 there.

## Play test of v0.18.0

About 15 minutes per platform. Do the **web** part on every machine, the **native** part where a package exists.
Everything here is against the live game `https://1v1.thesupersupersigma.com/play/app/` (since v0.21.0; the site's
landing page is `/`) after the v0.18.0 deploy
(`deploy.md` §14), or against a server you host (`selfhost.md`).

## Before you start (once)

1. Open `\\<server>\<share>\rusty1v1LOL-builds\bugs.txt` (on tsss-server:
   `/storage/actuallyStorage/rusty1v1LOL-builds/bugs.txt`) and add a heading `play test 6 (v0.18.0)`.
2. **One bug per line:** the platform (Windows / Mac / Chromebook / PC-GPU, browser or native), what you did, what
   happened, what you expected. A screenshot or a recording's file name at the end of the line if you have one.
3. **Recording something that feels wrong** (lag, rubber-banding, stutter, a wrong look): press **F4** in the game, play
   the bad part for about 60 seconds, press **F4** again. The browser downloads `rusty1v1-<date>.jsonl` (natively: start
   the client with `--record session.jsonl`). Copy it to `\\<server>\<share>\rusty1v1LOL-builds\recordings\`
   and name it in the bug's line. **F3** shows the overlay (fps, ping, prediction error) — a photo of it helps too.

## Every platform: the web game (10 minutes)

1. **Load:** open the game (`/play/app/`, or the site's **Play in your browser**) in a fresh tab. It shows "Downloading Assets" with a bar, then goes straight into the game
   (no "Click to play"). Note roughly how long it took (the box here needs 25 s; a Chromebook may take over a minute).
2. **Name and lobby:** a first visit asks for a name (up to 21 characters). The lobby shows your character on the
   platform, your name top left, the mode button, Play, and on the right the **three loot-box slots** (new).
3. **Offline first:** mode button → Practice tab → Free Build → Play. Walk, jump, build a wall/ramp/floor/roof, edit a
   ramp into another shape, shoot. F3: fps near your screen's rate, "prediction error 0.000". **Sound:** shots,
   building, edits; **new:** footsteps, music in the menu, UI clicks (if any is missing or wrong, a line in bugs.txt).
4. **Walk into a practice dummy:** you now **stop against it** (new: players block each other, as the original). Same
   with another player online.
5. **A 1v1 online** (a second device or a friend; never two tabs of one browser): mode button → the Comp (trophy) tab → **1v1 Competitive** → Play on both (the Custom tab's plain `1v1` is a custom game: it earns no box, XP or trophies, as the original). Play to the
   end. F3 on both: snapshots ~20/s, corrections ~0/s. **Bump into each other**: you block each other and neither
   rubber-bands. The result screen, then **Continue**: the LOL Pass bar fills by the XP the match gave (new).
6. **Loot box (new):** back in the lobby a box sits in a slot (only after a mode that counts, like 1v1 Competitive; the result screen
   said so). Click it → the popup with its prize ranges → **Start** (5 hours, one box at a time: that is the original's
   rule). A box that is ready says OPEN: click → the box animation, then the cards, then "You got". Coins and shards go
   up. Tell me if the 5 hours feel too slow (it is one number to change).
7. **Daily spin (new animation):** the lobby's free prize button → the **roulette spins** and lands on the prize the
   toast names.
8. **Champions:** pick Combust's champion (Pyro) or any other, play Practice, use the ability (Q by default): Combust's
   shield is now **orange-red with a pulsing red glow** (it was pale lilac). Jade's Dragon's Grasp: a skull flies,
   then a **green chain** grows to the target and snaps. Smoke Cloud is still a grey sphere (its art is not in the
   build).
9. **Menus look right:** lobby, locker, champions, LOL Pass, quests, profile, settings, leaderboards, event: **no white
   boxes** over lists or reward cells (fixed on every screen).
10. **Gamepad (new), if you have one:** plug it in (Xbox or PlayStation), press a button in the page, Settings →
    Controller: "No controller found" goes away, the bindings show. In Practice: move, look, RT shoots, LT aims, B taps
    to switch to building and holds to edit, the bumpers pick weapons, Start pauses. Aim assist pulls slightly onto a
    target. Menus still need the mouse.

## v0.20.0 and v0.22.0 on the MacBook: what only a real GPU, speakers and a pad can judge

Task 20 ported every remaining system this server could test without a screen of its own. These are the things it
could not judge: the server renders in software (minutes per frame for some scenes), has no speakers and no pad.
**Compare with and without:** start the native client with `--without <name,...>` or add `&without=<name,...>` to the
page's URL (`client.md` "Visual switches"): `shadows`, `skybox`, `post`, `storm`, `building-fx`, `skin-fx`,
`ability-fx`, `weapon-fx`, `hud-fx`, `transitions`. A line in `bugs.txt` per look that is wrong, with the switch that
changes it.

1. **Light and shadows** (`shadows`, `post`, `skybox`; `client.md` "Rendering (Task 20)"): every map now has the
   original's own sun, ambient light and sky, in gamma space with no post effects (the original has none). Judge the
   characters' and maps' brightness and saturation, the shadows' strength and any acne or "floating" shadows (the
   biases are converted, inferred), the Box maps' cage (slate grey: the original's sky reflection is not drawn), and
   that shadows draw on the web too: since Task 23 the web starts at **Low** quality (no shadows), as the original's
   browser build; Settings → General → quality → High turns them on.
2. **Zone wall and the BR platform** (`storm`): the scrolling grid and cyan band at the ground; the waiting platform's
   one-second cyan dissolve when the bus leaves.
3. **Building** (`building-fx`): a new piece is see-through until its health grows (do pieces sort right against each
   other?), the preview's blue/red tint and slide, the health bar over a damaged piece, the dust puff, the ramp edit
   arrows' direction.
4. **Skins and bodies** (`skin-fx`): the Mythic skins' effects sitting on their bones (Rock Golem's fire, Samurai
   Ryujin's green dragon and its path), the spawn/death dissolve's edge glow, the tints' strength.
5. **Abilities** (`ability-fx`): Combust's white flash at each tick and the burning orange tint, the Burning vignette
   and the flames around the screen's edge at a few window sizes; particles bouncing off the ground and walls, their
   point lights' brightness, how the curl noise wanders compared with the original.
6. **HUD** (`hud-fx`, `transitions`): the crosshair spreading as you shoot and closing while you aim, the reload ring
   on shell-by-shell weapons, the kill feed sliding in and fading after 5 s, each ability's HUD effect (Shadow Clone's
   tint, Bat Swarm's vignette, the visor, chains, electricity), the red edge towards whoever hits you, the
   Victory/Defeat transition and its slow motion. Since Task 23 the speed lines (a dash), the zone's sparks and shields
   and the roulette's lights: their density and brightness.
7. **Gamepad** (Xbox and DualShock/DualSense): the stick dead zone (Xbox 360 0.25, Xbox One 0.2, PlayStation 0.15)
   and that the pad is recognised; **menus with the pad** (new): the left stick moves a white outline between
   buttons, A presses, B goes back, the bumpers spectate, Back held 2 s leaves; the Controller tab's button pictures
   on both pad kinds.
8. **Hitboxes and the pickaxe** (gameplay): headshots land on the head you see, standing, crouched, downed and while
   diving: since Task 23 the hitboxes move with the animation, so also shoot a runner's legs and arms, someone crouching
   down, and a dancer (`sim.md` "Where the colliders stand"); the pickaxe hits on the swing, a short moment after the click.
9. **Weapons, by ear and eye** (`weapon-fx`): each weapon's own shot, swap, reload and zoom sounds; the empty-clip
   click; the flamethrower's start, loop and end; the Seeker's three beeps then its lock; pitch variation on the
   Hellfire, MK7, Plasma Rifle and Silver Bullet; full-auto fire does not pile up voices; footsteps on the ground and
   builds (and whether they tick while standing still). Muzzle flashes at the barrel once per shot in full auto,
   bullet trails, bullet holes facing out of the wall, the explosion's size, the damage numbers' size (no outline).
10. **Screens:** a party in a custom game shows "Friendly Match" and three level fields for the leader; the match plays
   at the leader's champion level. The daily spin's results screen (its background character), the battle pass's
   flying coins and the meter counting up.
11. **New in Task 23:** a diver and a glider in their poses when the platform dissolves (Showdown); Samurai Ryujin with
   Jade: the dragon leaves with Dragon's Grasp and flies back, Spiritual Presence shows a second one and a cyan edge (it
   was a solid cyan screen); every stretched spark, streak and beam of weapons and abilities (their texture was turned
   by 90 degrees until now: do they look like the original's?); WeaponTest: the railgun (next to the flamethrower: hold
   still, 1.5 s of charge with its sound, sparks and beam, then the shot through two targets) and the Tesla Cannon
   (forked lightning to each target in front, up to 6 m). Both are held as a sniper and a black box: no models yet.
12. **New in Task 22 (optional, 1 hour):** the data from your own copy on macOS, where it was written for but never run:
   `tools/gen-data.sh --game <the folder with 1v1_LOL.exe>` in a fresh clone (`datapack.md` "Making it"), then
   `python3 tools/scripts/compare_data.py <the release's data/original> <that clone>/data/original`: the release's data
   was made the same way on Linux, so it should print no differences; send what it prints and the time it took.

## Windows (native, +5 minutes)

1. After the push, the GitHub release `v0.18.0` has `rusty1v1-0.18.0-windows-x86_64.zip` (or build it on tsss-server:
   `cd ~/rusty1v1LOL && tools/package.sh windows --out target/pkg`). Unzip, run `rusty1v1.exe`.
2. SmartScreen warns (unsigned): More info → Run anyway. **A console window opens next to the game** — note whether
   you want it hidden.
3. The client connects to the live server by default. Lobby → a 1v1 against the web game on another device. Sound, fps
   (F3), a gamepad as above (Windows 10+, only while the window has focus).
4. Note your GPU (NVIDIA / AMD / Intel) and the fps in the menus and in a Battle Royale with bots (mode select →
   Showdown Practice).

## Mac (+5 minutes)

1. The release's macOS package (universal). Unsigned: right-click → Open the first time. Or play the web game only.
2. Same as Windows step 3-4: Metal, Retina scaling, Cmd-Q quits, a Bluetooth Xbox / DualSense pad.
3. Safari and Chrome both for the web game: pointer lock (the mouse stays captured), sound after the first click.

## Chromebook (web only, +5 minutes)

1. The web game: load time, fps in the menus and a 1v1 (F3), pointer lock, sound, a pad through the browser.
2. Wi-Fi: the first load downloads about 53 MB (73 MB before v0.18.0), a reload far less.

## A PC with a real GPU (+5 minutes)

1. The native client (Windows or Linux) and the web game in Chrome: fps in the menus and in Showdown Practice (BR with
   bots), at your monitor's resolution. Shadows, lighting and particles: anything that looks wrong next to your memory
   of the original goes in bugs.txt.

## When you are done

Put any decision you made in `bugs.txt` too (console window yes/no, box unlock time, trophies below 0 or not,
`brainstorm.md` §4), then start the next task. v1.0.0 comes after this play test (brainstorm §1.31).
