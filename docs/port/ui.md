# UI and menus (Task 10)

The original's screens, how they connect, what each shows and does, and how this port draws them.
Paths: `DEC/` = `ignored/decompiled/1v1/`, `EXP/` = the AssetRipper export's `Assets/`, `RE/ui/` =
`ignored/re/ui/` (scene trees made by `tools/scripts/ui_tree.py`; `#<n>` is a GameObject's fileID in
those trees). Guesses are marked **(inferred)**.

## 1. Where the UI lives in the original

| Scene / object | What it holds |
|---|---|
| `InitialScene` / `LoadingScreen` (`LoadingScreenManager`) | The boot screen: `Preloader-Sentinel` art, "Finding best server" (`RE/ui/InitialScene.tree.txt` #21), a bar with a percentage, popups for age gate and privacy |
| `MainMenu` / `OverlayCanvas` #173 (`UiManager`, `ScreenSwitchHandler`) | Every menu screen, one child each (`SafeContent/PlayScreen` #52 is the lobby). 38 screens are listed in `ScreenSwitchHandler._menuScreens` (table in §3) |
| `MainMenu` / `LoaderCanvas` #11445 (`LoaderUI`) | The matchmaking and loading overlay over every screen |
| `MainMenu` / `Popups` #4707 (`MenuPopupHandler`) | Popups (rewards, offers, news, age) |
| `MainMenu` / `LockerScreenHolder` #34796 | The locker (`LockerScreen` #79492, with its 3D presenters) |
| `Maps/NormalMap` / `MainCanvas` #784 (`MainCanvasManager`) | The in-match HUD (`HudCanvas/Hud` #5114, `HudManager`) |
| `Maps/NormalMap` / `PauseCanvas` #10986 | The pause menu (`Pause Menu` #4843, `PausePanel`) and the result screens (`ResultsScreens` #11318, `ResultScreenManager`) |

Every canvas uses the same `CanvasScaler`: **Scale With Screen Size, reference 1920 × 1080, screen
match mode Expand** (`m_ScreenMatchMode: 1`), i.e. scale = min(width / 1920, height / 1080), so the
whole 1920 × 1080 layout always fits and the extra space goes to the longer side.
Texts are TextMeshPro (`Blinker-Bold SDF` in 19,081 of 19,373 texts of the two scenes, `Blinker-Black SDF`
278, `LiberationSans SDF` 14) with a `LocalizedTextMeshPro` naming a string table entry (Unity
Localization: a table collection GUID and a key id; 76 English tables in the
`localization-string-tables-english(en)` bundle, plus Spanish and Hebrew).

## 2. Flow (the PC/Steam build, `PlatformManager.IsSteam`)

```mermaid
flowchart TD
  Boot[InitialScene loading<br/>LoadingScreenManager] -->|gates passed| Lobby
  Boot -.->|mobile only, first launch| ChooseDefaultSkin -.-> Tutorial[(tutorial match)]
  Lobby[Lobby / PlayScreen] -->|mode button| ChooseMode -->|pick a mode| Lobby
  Lobby -->|Settings button| Settings
  Lobby -->|Locker| Locker
  Lobby -->|profile, shop, pass, party, friends...| Other[backend screens, §5]
  Settings & Locker & ChooseMode -->|Back / Home| Lobby
  Lobby -->|Play| Queue[LoaderUI: Matchmaking... n/max, Cancel]
  Queue -->|Cancel| Lobby
  Queue -->|room full| Starting[LoaderUI: Get ready! Starting game...] --> Match
  Lobby -->|Play, offline mode| Match
  Match[NormalMap: HUD] -->|Escape / pointer unlocked| Pause[Pause menu] -->|resume| Match
  Pause -->|Exit| Lobby
  Match -->|match ends| Transition[Victory / Defeat transition] --> Result[1v1 result screen]
  Result -->|Continue| Lobby
  Result -->|Play Again| Requeue[Lobby + loader, 1 s] --> Queue
```

* **Boot.** `LoadingScreenManager` (`DEC/LoadingScreenManager.cs`) waits for its gates (backend map
  `docs/map/backend.md` §4), then loads `MainMenu`. On mobile only, a first launch shows
  **ChooseDefaultSkin** (4 skins, `lol.1v1.playerskins.pack.61`–`64`, `RE/ui` #32723) and then the
  tutorial (`LoadingScreenManager.cs:383-401`); on PC the lobby comes straight away.
* **EnterName** (#60753: "Welcome to [logo]!", "What's your name?", a name field, OK, Skip) exists, but no
  code in this build opens it (`DEC/EnterNameScreen.cs`; the only references are the screen list and the
  music controller). On Steam the nickname comes from the account (`player/login`).
* **Navigation** is `ScreenSwitchHandler.SwitchScreen` (`DEC/ScreenSwitchHandler.cs:60-120`): a list of
  visited screens; switching to the default screen (Lobby) clears it, a new screen is appended, going
  to the screen before the current one removes the current one; Back (`LoadLastScreen`) goes to the
  second-to-last entry or the Lobby; switching to the current screen does nothing. Each screen says
  whether the navigation bar, Back, Home, Settings and the currency bar show (§3).
* **Play** (`GameModesHandler.OnPlayPressed`, `DEC/GameModesHandler.cs:50-85`) starts the selected
  mode's connector. Photon modes join or create a room and show `LoaderUI.UpdateRoomInfo`:
  "Matchmaking..." with `players/max` and a Cancel button (`GameModeConnector.cs:296-357`,
  `DEC/LoaderUI.cs`); a full room shows "Get ready! Starting game..." (`GameStarter._localizedStartingGameText`)
  and loads the map (`SceneMoveHandler.LoadLevel`). Offline modes load the map at once.
* **In the match:** unlocking the pointer (Escape) pauses (`PausePanel.OnCursorUnlocked` →
  `PauseGame`, `DEC/PausePanel.cs:64-90`): cursor shown, HUD hidden, pause items shown. Not during the
  result screen.
* **End of a match** (`ResultScreenManager.ShowEndgameScreen`, `DEC/ResultScreenManager.cs`): a
  2-player mode uses `1v1LeaderboardResults` (#1552, `FFALeaderboardManager`). The win or defeat jingle
  and a 1.5 s slow motion, the `MatchWinTransition` / `MatchDefeatTransition` animation (1.5 s), then
  `ModeInfo.DelayBeforeResultScreenDisplay` (1 s for `1v1`), then the result screen. Being killed shows
  "Eliminated by <name>" first (`ShowEliminatedNotification`). Escape on the result screen = Continue.
* **Continue** = `ExitGameSession` → back to `MainMenu` (Lobby). **Play Again**
  (`MatchResultScreen.PlayAgainPressed`, `DEC/MatchResultScreen.cs:30-37`) sets
  `Connector.IsPlayingAgain` and exits the same way; `MainMenu` then shows the loader and, once connected,
  waits 1 s and presses Play again with the same mode (`DEC/Assets/Scripts/Network/Connector.cs:86-89,
  404-414, 528-532`): **back into matchmaking, not a rematch in place**. Play Again is hidden in a party,
  when the mode has `DisablePlayAgain`, or when remote config turns it off (`ShouldShowPlayAgainButton`).

## 3. The screens (`ScreenSwitchHandler._menuScreens`, `RE/ui/MainMenu.tree.txt` #173)

Nav = navigation bar, B/H = Back/Home, S = settings button, $ = currency bar. Port: **done** (drawn
from the converted layout, works), **disabled** (shown as the original shows it without its servers),
**hidden** (not reachable, as the original without its backend), with the reason.

| Screen | Object | Nav B H S $ | What it shows / does | Data it reads | Port |
|---|---|---|---|---|---|
| Lobby | `PlayScreen` #52 | 0 1 1 1 1 | Profile panel (name, rank bar), mode button (selected mode, its art), Play button, top-left FPS/ping, right side lootboxes, battle pass, quit button | nickname, rank XP, selected mode (`LastUsedModeV2` pref), lootboxes | done: profile name, mode button, Play, quit (native), settings, locker; rank bar when signed in (Task 14); lootboxes, battle pass: hidden (backend); news banners, leaderboards and event buttons when signed in (Task 17, §15) |
| ChooseMode | `ChangeModesScreen` #130 | 1 1 1 0 0 | "Change Mode", tabs Comp / Casual / Practice / Custom, a scrolling row of mode cards, an info popup | remote config `GameModesV5` (the rotations; **not on disk**), offline modes from `ModesMenuSettings` | done: Practice tab = the offline list (Free Build = `Practice`, Zombies, Aim Trainer, Showdown Practice); `1v1` in Custom (it is a custom mode, `is_custom_game`); the others listed disabled |
| Settings | `Settings` #183 / page #57748 | 1 1 1 0 0 | Tabs General / Keyboard / Controller; mouse sensitivity X/Y, aim and sniper-aim multipliers, invert Y, auto-open doors, edit on release, reset edit without confirm, scroll-wheel reset, FPS limit, show FPS, quality, SFX / music volume, colour, streamer mode; key bindings (Rewired control mapper) | `PlayerPrefs` (`SettingsPanel.cs`), Rewired | done: General, Keyboard and Controller (Task 18: bindings, rebinding, settings; `client.md` "Input devices"), applied live (§6); region / language / links disabled or left out; Server field added (B5) |
| Locker | `LockerScreen` #79492 | 1 1 1 0 0 | Categories (Skins [off in this build], Pickaxes, Emotes, Stickers), item grid, 3D preview of the character (drag to rotate), equip | owned items (`ServerUser.Skins`), products | done: the Skins category with the played champion's skins (Task 17), preview on the animated character, equip → profile (§8.3); Pickaxes, Emotes, Stickers (Task 13, `skins.md` §8): lists, equip, emote wheel slots, preview; champion tabs hidden (backend) |
| Profile | `ProfileScreen` #147 | 1 1 1 0 0 | "Player Profile", the profile panel (avatar, name, pencil = rename in place), six stats: 1v1 / Showdown Victories, Total Kills, 1v1 / Showdown Victories %, Kill/Death; version | `ServerUser.GeneralData.Stats` | done (Task 14, `profile_screen.rs`, `backend.md` §9.4): opened by the lobby's profile panel; the account's stats signed in, the local profile's offline; no rank on this screen (`_isXPBarVisible` 0) |
| EnterName | `EnterNameScreen` #60753 | 0 1 1 0 0 | Name entry | — | done as the first-launch name entry (inferred: on PC the name came from Steam; we have no account), and where a refused name is asked again (`backend.md` §4) |
| ChooseDefaultSkin | `ChooseDefaultSkin` #32723 | 0 1 1 0 0 | Four characters, Select | — | hidden: mobile-only first launch in the original; the 4 skins (61–64) are not among the 27 we have |
| Shop, BuyItemPreview, GeneralItemPreview, PurchaseSuccess, CoinPurchaseSuccess, PremiumPurchaseSuccess, OpenLootbox, LootboxPurchaseSuccess, LootboxItemPreview, GachaSkinsResults, ProductReceived, RewardClaim, SubscriptionRewards | | | Store, purchases, gacha | `ProductsV9`, `StoreSettingsV13`, `product/*`, `lootBox/*` | hidden: economy (backend.md §9); the original without its servers never reaches the menu at all (backend.md §0.6) |
| TrophyRoad | `AccountRoadScreen` #128412 | 1 1 1 0 1 | The rank road: a tier item per rank (icon, `<DIVISION> <n>`, trophies needed, bar, rewards) | rank road (`backend.md` §9.1) | done (Task 14) when signed in, opened from the lobby's rank bar; rewards left out (none here) |
| Quests | `ChallengesScreen` #101764, `QuestsContent` #2743 | 1 0 1 0 0 | Daily / Seasonal tabs, quests with progress and claim, daily bonus, streak, countdown | `challenges/*`, `ChallengesV2` | done when signed in (Task 14, `backend.md` §9.2), from the lobby's `QuestsButton` #60940; offline hidden |
| BattlePass | `BattlePassScreen` #6917 | 1 0 1 0 1 | The LOL Pass: tiers with their free and premium rewards, the bar between tiers, XP to the next tier, season countdown, "lol pass" / "quests" tabs, premium "Activate" | `battlePass/*`, `BattlePassV4` | done when signed in (Task 17, §15, `backend.md` §11): the free track only; premium (bought) left out of the screen |
| Leaderboards, ProgressionEvent | `LeaderboardsScreen` #8733, `SpecialEventScreen` #1184 | 1 0 1 0 0 | Boards with tabs and rows; an event's tiers, progress, claims | `leaderboards/*`, `progressionEvents/*` | done when signed in (Task 17, §15, `backend.md` §12) |
| AlbumScreen, SetScreen | | | Progression | `albums/*` | hidden: backend |
| Party (Party Up) | `PartyUpScreen` #223 | 1 1 1 0 0 | "Create party", party code field, "Join with code", "Play with friends" → Friends | `friends/*`, Photon party rooms | done when signed in (Task 14, `backend.md` §9.3): create, join with the 5-digit code, Go to Friends; copy/share hidden (no clipboard) |
| Friends | `FriendsScreen` #96165 | 1 1 1 0 0 | Tabs Friends / Recent / Invites, "Online (n)", rows (`FriendDisplayItem`: name, status, last online, Invite, Join, Full, Accept, Reject, options → Remove with a confirmation), add by id | `UserFriends`, Photon Chat status | done when signed in: friends added **by display name** (the field still says "Enter friend ID"); Recent stays empty (no history kept); copy id, paste, invite link hidden |
| GuardianEmail | | | Age gate | `ageGate/*` | hidden: backend |

Task 14 social overlays (signed in only): the top panel's friends button (online count, requests badge), the lobby's
Party Up button with `OnlineFriendsTooltip`, the party panel (`InPartyPanel`: code, Leave), the members' names
(`PartyNameContainers`, up to 8; a click opens `PartyMemberClickedUI` with Add as Friend / KICK, inferred: the original
clicks the 3D character), Play and the mode button disabled for members, the toast (`ToastMessage` #87585), the
party invite popup (`ConfirmationPopup` #70112, in the menu only; invites during a match or the queue are declined as
in `OnPartyInviteReceived`) and the party error popup (`PartyPopupScreen` #128263). `crates/client/src/social.rs`.
| ChampionSelection, ChampionsOverview, ChampionAbilitiesDetails | `ChampionSelectionScreen` #110830, `ChampionOverviewScreen` #17096, `ChampionAbilitiesDetailsScreen` #61991 | 1 1 1 0 0 | The champions as cards; one champion (abilities, skins, Select); its abilities in full and the 10 level upgrades | `ChampionsConfig` (products, skins: remote), `UserChampions` | done (Task 16, `champions.rs`, [abilities.md](abilities.md) §5): every champion owned at the account's level (Task 17: shards, the Upgrade button with its coin price, earned only); skins per champion inferred from the skin ids, each champion wears only its own; Select → `Profile::champion` |
| Loadout, EquipmentEquipSelection, Armory | | | Loadouts | `EquipmentV2`, `equipment/*` | hidden: loadouts are off (`brainstorm.md` §1.16) |
| PracticeBattle | (no object) | | | | hidden: no object in the scene |
| News | `NewsScreen` #110326 | | PSF carousel | Playtika gateway | hidden |

Overlays and match screens:

| Screen | Object | What it shows / does | Port |
|---|---|---|---|
| Boot loading | `InitialScene` / `LoadingScreen` #39 | `Preloader-Sentinel` art, the step ("Downloading Assets", "Starting Game", …) and a bar with a percentage | done: "Downloading Assets" with the bar following the art that has loaded, then "Starting Game"; the percentage (a legacy `Text`) is not drawn; the gates' other steps (signing in, server list) have no counterpart |
| Matchmaking / loading | `LoaderCanvas` #11445 | Three spinning circles, "Loading..." / "Matchmaking..." / "Get ready! Starting game...", `n/max` or a timer, Cancel, "Autostarts in N" | done ("Autostarts" never: no auto-start without a backend) |
| HUD | `Hud` #5114, PC layout `WebProV1` #2152 | Weapon and building hotbars (grid layouts), ammo, building materials, health/shield bars (`WebStatBars`), crosshair per weapon (`CrosshairDefinition`s) and hit marker, sniper / red-dot scope images, kill feed, player counters (alive / killed / spectating), minimap (off in `1v1`: `is_minimap_visible: false`), "Hold ALT to free mouse cursor", "Hold B to use emotes & stickers", pause icon (off on PC), HUD effects (vignette, speed lines...) | done (§8.4, §21); not ported: the HUD effects' UI particles (speed lines, sparks), the kill indicator |
| Pause | `Pause Menu` #4843 | Darkened background, "click to resume" area, Settings, Exit; party settings (party only) | done |
| Waiting | `ResultsScreens/Container/Waiting` #11314 | "Waiting for players (1/2)" | done |
| Eliminated | `.../Eliminated` #2136 | "Eliminated by <name>" in the killer's colour | done |
| Win / defeat transition | `WinFxHolder` / `DefeatFxHolder` | `panel-victory` / `panel-defeat` with electricity | done: the `WinFx` / `DefeatFx` clips and the slow motion (Task 20, §21.4); `--without transitions` shows the old static frame |
| 1v1 result | `1v1LeaderboardResults` #1552 | Background, "Victory!" / "Defeat" / "Time's Up!", the mode's name, trophies (rank gain, only with `ShouldUpdateRank`: off for `1v1`), two rows (rank icon, name, `(kills/deaths)`, Winner! / Tie), Continue, Play Again | done; trophies = the legacy rating change when signed in, `+0` otherwise (Task 14, `backend.md` §9.1); rank icons off |
| Report player | `ReportHolder` | Report button (online, logged in) | hidden: no backend to report to |

**Hats and masks** (`brainstorm.md` §1.24): no screen of the original equips a head part. The locker's
categories are skins, pickaxes, emotes and stickers; `PlayerSkinManager.ChangeHeadSkin` only takes the head part
a skin entry names, and none of the 27 names one (`docs/port/skins.md` §1). So the 39 hats and masks stay out.

**Mode select** shows the original's categories and cards; which modes the online categories list is the
original's remote config (not on disk), so (inferred, since v0.11.0) Trophy lists the playable modes with
`IsCompetitive`, Custom those with `IsCustomGame`, Casual the rest (and Showdown, locked "To be unlocked").
The scene has 2 large, 2 medium and 4 small cards per category and `ModeMenuManager.SetCategoryModes` fills
them by index; where a category has more modes, copies of the scene's card (a pair for small ones) are added
to its grid (a deviation: the original's daily rotation never needed more). The tabs scroll to their category
and show the others inactive (on click; the original follows the scroll position). The Arena family converted
the default (FFA) and team result boards, the team score boxes and the scoreboard (`team_scores`,
`scoreboard` screens), the Box family the Clash round screen (`clash`): [modes-arena.md](modes-arena.md),
[modes-box.md](modes-box.md). Card art keeps its aspect (`Image.preserveAspect`, `ui::Contain`, since
2026-12-08): before that the art was stretched over its rect and spilled across the neighbouring cards (play test 4).
The lobby's mode button shows no art since Task 15 (§12). Only childless preserve-aspect images are fitted (a scale on the node); the
159 with children stay stretched. Empty grids are 10-15 px off Unity's width (`padding - spacing` there).

## 4. Result screen counting (what the original counts and keeps)

* **Result of a player** (`MatchResultInfo.GetMatchResult`, `DEC/MatchResultInfo.cs`): win condition
  `Undefined` → none; left mid-game or not among the winners → **Loss**; else **Tie** if the match was a
  tie, otherwise **Win**. Text: "Victory!" (`leaderboard_victory`), "Defeat" (`leaderboard_defeat`),
  "Time's Up!" (`leaderboard_time_up`) for a tie or none.
* **Rows** (`FFALeaderboardManager.DisplayResults`, `PlayerLeaderboardItem.InitLeaderboardItem`): players
  sorted by death time (the survivor first) for a non-score mode; each row shows the rank icon (from rank
  XP; none for us), the name, `(<score>/<deaths>)` where the score is `GameScoreManager`'s (kills in `1v1`),
  "Winner!" for a win and "Tie" for a tie, in the player's UI colour.
* **Stats kept** (`GeneralDataModel.UpdateLocalStats`, `DEC/GeneralDataModel.cs:154-179`, called from
  `GameManager.PostGameUpdates`, `DEC/Assets/Scripts/GameManager.cs:850-899`): a win adds one to
  `Victories[mode]` and to the win streak (`ConsecutiveWins`); a loss adds one to `Defeats[mode]` and resets
  the streak; a tie or none resets the streak; always `TotalKills += kills`, `TotalDeaths += deaths`,
  `TotalGamesPlayed += 1`. The profile shows victories (sum over a list of modes), win % = victories /
  (victories + defeats) with one decimal (`0.0 %` when none), K/D with one decimal (`0.0` with no kills,
  `<kills>.0` with no deaths), total kills (`VictoriesAmountItemHandler`, `VictoriesPercentageItemHandler`,
  `KDItemHandler`, `TotalKillsItemHandler`). The server keeps them (`player/updateProgressAndStats`).
  **Only modes with `ShouldUpdateProgressAndStats`** count: offline modes, **custom games** (the `1v1`
  mode is one), Zombies, Race and `Undefined` win conditions skip it (`ModeInfo.cs:447`). The port follows
  this since 2026-12-08 (Super's decision after play test 4): `1v1` wins are not counted
  (`matchui::counts`); v0.10.0 counted them.

## 5. Backend screens without their servers

The unmodified original does not reach the menu at all without its servers (`docs/map/backend.md` §0.6:
remote config, login, Photon and the catalog check are hard gates). Once in the menu, a screen whose
`ScreenFeatureRequirements` (internet, login, remote config) fail is refused by
`LimitedFeaturesManager.ValidateFeature` (`ScreenSwitchHandler.ValidateCanMoveToScreen`), and buttons
with `NetworkDependableButton` / `LimitedFeatureButton` are disabled or hidden. So the port **hides**
the economy, progression and social screens (§3) and their buttons, as the original's lobby does for a
guest without those features; their buttons are left out of the lobby rather than drawn inert.

## 6. Settings (PC page)

`OverlayCanvas/Settings/SettingsScreen/SettingsWeb` #114, port `crates/client/src/settings.rs`. Tabs
(`BottomTabsHelper` #104670): **General** = `ContentGame` #440 (sound sliders, Show FPS, FPS limit [Steam only,
`SettingsPanel.cs:372`], quality ◀▶ Low/Medium/High, streamer mode; region, language and links), **Keyboard** =
`ContentWeb` #267 (the key grid of 27 `ActionDisplay`s, edit on release, scroll wheel reset, Reset keybinds;
sensitivity X/Y, invert Y, targeting and sniper sensitivity, auto-open doors, reset edit choice), **Controller**
#271 (Task 18): `TopTabs` #29990 **Bindings** = `ControllerKeys` #27895 (the Shooting #87715 and Building #97938
`RebindManager` columns, 29 `ActionDisplay`s: a click listens 3 s for the next gamepad button, conflicts allowed
as their `allowConflicts`; the button shows as text, A / B / RT / D-Pad Left..., in place of the
`GlyphsSettings` sprites **(inferred)**; "Reset to default"; without a gamepad the `Blocker` #129365 "No
controller found" covers it, its xbox / playstation help links left out as remote config) and **Settings** =
`Column2` #255 (`ControllerSettings._web*`: sensitivity 35.0 and aim sensitivity 28.0 as percents, build /
edit / Y-axis multipliers 1.0 as `SettingsInputFloat` "f1", look acceleration, aim assist, edit on release,
reset edit choice, all on; `ControllerSettings.cs:150-161`). The mouse settings sit on the Keyboard tab, as
in the original.

Defaults from `SettingsPanel.InitSettingsInputs` (`DEC/SettingsPanel.cs:360-390`): sensitivity X and Y
**0.28**, aim multiplier **1**, sniper-aim multiplier **1**, invert Y off, auto-open doors on, edit on
release on, reset edit without confirm on, scroll-wheel reset off, show FPS off, streamer mode off, SFX
volume 1, music 0.5, colour slider 0.6 (no colour slider on the PC page), quality High natively (Steam) and Low on the web (Task 23), FPS limit 144
(Steam, `Utils.CheckDefaultFPS`). Percent fields show value × 100 with one decimal; typed numbers above 1 are
percentages, clamped 0..10 (`SettingsInputPercents.cs:97-122`).

Applied live: look = 0.1 × 8.267501 × slider degrees per count per axis, × the aim multiplier while aiming, ×
the sniper multiplier × 0.25 through a scope instead, y negated with invert Y (`InputCalculations.cs:229-296`;
`input::degrees_per_count`); edit on release / reset edit choice confirm on button-up, scroll-wheel reset resets
the edit and stops wheel cycling (`EditingManager.cs:257-273, 409-431`, `PlayerBuildingManager.cs:400`,
`WeaponsController.cs:1661`); SFX volume = Bevy's `GlobalVolume` (`MasterAudio.MasterVolumeLevel`,
`AudioManager.cs:27-30`); Show FPS = the lobby's `FpsCounter` #130071 (the match HUD's #4147 is not converted).
Kept, not applied: music (no music), FPS limit, quality, streamer mode, auto-open doors (the sim always
auto-opens), colour.

Key bindings (`RebindManager`): click a key, "..." until the next key or button (3 s timeout); Escape and the left
mouse button are protected; a key taken from another action is removed there, except the right button and the
wheel (`allowedMultipleKeys`); "Reset keybinds" = `RestoreDefaults`. Stored in the profile and applied to the
`Keymap`. Inferred: one element per action direction, text names instead of mouse glyphs, the FPS dropdown steps
on click.

**B5 (our addition):** a "Server:" field in place of the region dropdown (`Region` #42197), with the sensitivity
field's look; host:port or a `ws://` URL into `Profile.server`; empty = the page's host on port 9800
(`menu::server_url`), shown as such. The pause menu's Settings opens the same screen over the match; Back closes
it.

**Join server (Task 15, our addition, native only):** a lobby button at `LeftLayoutHolder`'s place (Party Up's
`JoinPartyButton` #270) opens a copy of `ConfirmationPopup` #70112 with Party Up's code field #302: the address typed
there becomes the Server value above and Play is pressed (`crates/client/src/join.rs`, [selfhost.md](selfhost.md) §6).

## 7. Profile (local, and on our backend since Task 14)

What the original keeps on its servers and this port kept locally until Task 14 (`brainstorm.md` §1.24 / Task 10
decisions): nickname, equipped skin, selected mode, the settings of §6, and the stats of §4. Natively a RON file in
the user's config folder, on the web `localStorage`. **Since Task 14** a signed-in player's name, cosmetics, settings
and stats live on our backend (`docs/port/backend.md` §5, `crates/client/src/account.rs`): the local profile is
imported once at the first login, then kept as the device's cache and the offline profile; the stats come from the
game server. The name screen (`EnterNameScreen`) then sends the name to the server, which keeps it unique; a refused
name puts the server's reason where "What's your name?" was **(inferred: the original's names were not unique)**.

## 8. Port notes

### 8.1 Converting the layouts (A2): a tool, not hand-built screens

**Decision: convert the original layouts with a tool.** The screens are deep uGUI trees (the lobby alone is
1,234 RectTransforms, the settings page 936, the HUD 1,087), built from anchors, pivots, nested layout groups
and content size fitters; rebuilding them by hand would mean copying tens of thousands of numbers and getting
many of them wrong, and the result could not be checked against the original. A converter keeps every number
the original's, is re-runnable when a screen is added, and `datagen --check` proves the committed file is what
the export says.

Pipeline (no Unity needed):

1. `python3 -I tools/scripts/ui_tree.py EXP/Scenes/MainMenu.unity EXP/Scenes/Maps/NormalMap.unity` → `RE/ui/
   <scene>.nodes.jsonl` (every GameObject: rect, components with their fields) and `<scene>.tree.txt`
   (readable). MainMenu (734 MB of YAML) takes about 3 minutes.
2. `cargo run -p datagen` (module `tools/datagen/src/ui.rs`) → `data/original/ui.ron`: the chosen subtrees
   (`SCREENS`: lobby, its background, the top panel, mode select, settings (PC page), locker, name entry,
   loader, HUD (without the touch controls), pause, results (the 1v1 screen and what leads to it)) as
   `UiNode`s: rect, image (sprite name, colour, simple / sliced / tiled / filled), text (string-table key or
   the node's id, TMP font, size, auto-size range, colour, alignment, style, wrap), layout group, content size
   fitter, layout element, button look (`ButtonBehaviourOnAction`), clip, scroll, input field, aspect fitter,
   the game's own scripts on the node (so the client can bind to it by name) and the sorting order of
   canvases that sort on their own. Plus the sprites' texel sizes and 9-slice borders, the Canvas scaler and
   the mode cards of `ModesMenuSettings` (mode, card sprite, layout, offline). Ids and numbers only (6.1 MB;
   the mode-select screen's pre-built cards are cut to 2 per grid).
3. `target/venv/bin/python -I tools/scripts/ui_assets.py` → `ignored/assets/ui/`: the sprites the layouts
   draw cut out of their atlas textures, the TMP fonts' source fonts (`Blinker-Bold`, `Blinker-Black`; the
   export has no source for `LiberationSans SDF`, used by 14 texts, so it falls back to Blinker-Bold), the
   English string tables (75 tables, 733 strings; every one of the 134 keys the layouts use resolves) and the
   authored text of every TMP node, the mode cards' names, and a `manifest.ron`. The build also has Spanish
   and Hebrew tables (not extracted). The build scripts copy the folder into `dist/*/assets/ui/`.

### 8.2 Drawing them (`crates/client/src/ui/`)

* Task 12: TMP texts keep their material's underlay (a hard shadow: `_UnderlayColor`, offset × `_GradientScale` ×
  `_ScaleRatioC` atlas texels × size / the font's `m_PointSize`; `UiText::shadow`, drawn as a `TextShadow`; 220
  texts, e.g. the Clash countdown digit over the white round title); `_UnderlayDilate` (a thicker shadow) is not
  drawn **(inferred: the shadow alone keeps the text readable)**. Pinned nodes scale about their pivot as in Unity
  (`layout::pivot_rotation`), which the mirrored VS display needs.
* `ui/layout.rs` (pure, tested): a RectTransform outside a layout group becomes an absolutely placed Bevy node
  (each axis stretched between its anchors and inset by the offsets, or pinned to its anchor at
  `anchoredPosition` with the pivot moved there by a `UiTransform` translation of a fraction of the node's own
  size, so a node sized by its content still lands right); a child of a layout group becomes a flex item
  (horizontal / vertical groups) or a wrapping item (grids) with the group's padding, spacing, child alignment,
  control and expand flags; content size fitters size to content. `CanvasScaler` (Expand) is `UiScale`.
* `ui/mod.rs`: loads `ui.ron` (data pack) and `texts_en.ron` (assets), spawns a screen's tree (names, images
  with 9-slices (`max_corner_scale` carries Unity's pixels-per-unit), TMP texts as Bevy text aligned in their
  box, clipping for `Mask` / `RectMask2D` / `SoftMask`, canvas sorting as `GlobalZIndex`), finds nodes by path,
  and provides the widgets: buttons (hover tint and press scale of `ButtonBehaviourOnAction`, disabled tint),
  text fields (`TMP_InputField`: typing, placeholder), scroll areas (mouse wheel). A scene's root canvas is
  saved with no size and scale 0; it is sized to the window. Gamepad key hints (`ControllerDependantImage`)
  stay hidden (no gamepad support).
* `ui/nav.rs` (pure, tested): `ScreenSwitchHandler`'s history (section 2).
* `ui/text.rs`: string-table lookup, TMP rich-text tags dropped (colours and sizes inside a text are not drawn),
  `{0}` arguments.
* `menu.rs`: the flow (section 2): the menu screens, Play (offline room, or the server's queue with the
  loader), the hand-off to the match and back (Continue, Exit, Play again after 1 s), failed joins shown under
  the Play button (`ShowPlayErrorText`). The menu hides the lobby's backend parts (section 3).
* `ui/park.rs`: a screen (or a part of one from 24 nodes on) that is off leaves Bevy's UI tree and comes back in its
  place when it is switched on. Bevy walks every node below a UI root every frame, hidden or not: the screens' 12,000
  took 10 ms of a laptop's frame. Each has a slot, an extra child without a `Node` just before it: code that goes by
  the position of a node's children must allow for it (go by the `Tree`'s paths).
* `choose_mode.rs`: the mode select screen (section 3). `matchui.rs`: waiting, eliminated, the win / defeat
  transition, the 1v1 result screen, the pause menu, the stats (section 4). `profile.rs`: section 7.

The web page has no "Click to play" gate (Task 15, B-03): it shows the wasm download (a bar, MB read) and goes
straight into the game, whose loading screen then shows the art downloading. Browsers need a user gesture for the
pointer lock and audio: a match takes the pointer with a click (the pause menu's "click to resume", which is also
what shows when a match starts in a browser), and the page resumes the audio on the first click or key.

## 9. Testing the UI: `--auto`

`--auto "<steps>"` (web: `&auto=`) drives the menus and matches unattended (`crates/client/src/autopilot.rs`):
`click:<screen>/<path>`, `type:<text>`, `field:<screen>/<path>=<text>` (types into that field and leaves it, Task 20), `until:<screen>/<path>` / `until:match`, `wait:<s>`, `shot:<file>` (after 1.5 s to settle; `snap:<file>` at once),
`bot:shooter|builder` (a scripted player from `rusty1v1_protocol::bot` plays the match), `release` (lets go of the
mouse: the pause menu), `dump:<screen>/<path>` (logs a node and its parents), `mode:<name>` (the mode the lobby
plays, as a mode card sets it), `pad:` (connects a virtual gamepad) / `pad:<button>` / `pad:-<button>` (presses /
lets go a gamepad button by its Rewired name, `RightTrigger`, `B/Circle`; Task 18), `pad:LeftStickY=-1` (a stick axis, Task 20), `quit`. It keeps the player's
profile out of it (memory only). Natively `shot:` writes the file; in a browser it logs `--auto: mark <file>` and
`tools/web-smoke.mjs` takes the picture. Example: two clients against a server play a 1v1, get the result screen
and Play again:

```sh
cd ~/rusty1v1LOL && target/release/rusty1v1-server --bind 127.0.0.1:9800 &
cd ~/rusty1v1LOL && target/release/rusty1v1 --server 127.0.0.1:9800 --auto "type:Alpha;click:enter_name/Ok (Button);click:lobby/BottomPanel/PlayButtonParent/PlayButton;until:match;bot:shooter;until:results/Container/ResultScreensContainer/1v1LeaderboardResults/BottomPanel/BarContainer/Continue;shot:a.png;click:results/Container/ResultScreensContainer/1v1LeaderboardResults/BottomPanel/BarContainer/PlayAgain;until:match;quit"
```

### 8.3 The Locker (`crates/client/src/locker.rs`)

`LockerScreen` #79492 with its list filled from three converted prefabs (`locker_row` = `Row`, `locker_item` =
`ScrollerItem`, `locker_placeholder` = `LockerRowPlaceHolder`; `SCREENS` in `tools/datagen/src/ui.rs`), spawned
with `Ui::spawn_copy` (a copy of a converted subtree under a parent, as its own `Tree`).

* **Decision: the Skins category is on.** In the build its button is off and the screen opens on `Special` (the
  Pickaxes button): skins moved to the champion screens. Here it opens on Skins with **the played champion's skins**
  (Task 17: a champion wears only its own, [abilities.md](abilities.md) §5.2; Quick 10, Violet 3, Fang and Poseidon
  2, the others 1), all owned. The original's `SkinsCategoryController` listed every skin (`GetAllSkins`) and
  `EquipSkin` made one its own champion's equipped skin, worn only when that champion is played
  (`PlayerSkinService.EquipSkin`, `MenuPlayer.OnSkinEquipped`); listing the played champion's skins is the same rule
  without equips that change nothing on screen **(inferred)**. `Default` and the zombies (no champion's) are not
  listed.
  The champion tabs (`BottomAnchor`, `ChampionsNavigationBar`) show since Task 16 (Loadout hidden); the new-item
  counters are hidden.
* **Pickaxes, Emotes, Stickers** (Task 13, `docs/port/skins.md` §8): the category buttons switch the list
  (`SwitchCategory`; the focused one does nothing) to `locker.ron`'s pickaxes, dances or stickers, each with its
  picture in the item's `Pickaxe_Sprite` / `Image_Sprite` (`_productImages` by product type). A pickaxe equips like a
  skin and shows in the preview character's hand **(inferred)**. Emotes and stickers: the details are hidden until an
  item is selected (`OnCategoryShow` → `DisableProductDetails`), selecting plays it on the character; Customize
  (`LockerChoiceWheel/Button_Customize`) or a second click on the item opens the wheel (`WheelContainer`, eight slots
  with their pictures, highlighted while an item waits for a slot; the preview and details hidden), where a click on
  a slot equips the selected item there (`OnEmoteSlotClicked`) and Back leaves; no Equip graphics on the items
  (`_showEquipStateGraphics` 0). Drag and drop and swapping slots are not ported.
* List order (`CategoryController.GetScrollerItemsOfCategory`): the locker's default skin (`_lockerDefaultSkins` =
  Quick's; here the played champion's default, inferred) first, then by rarity (stable); skins without a rarity count
  as Common (inferred). Rows of 4
  (`_itemsPerRow`); cells shrink to fit as the `HorizontalLayoutGroup` does, height from the `AspectRatioFitter`
  (0.8). Filters show for the rarities present (All, Mythic).
* Item: rarity colour (`LocalProductsData._rarityDefinitions`), thumbnail (`skins.ron` `thumbnail`, cut by
  `ui_assets.py` into `ui/skins/`), tick when equipped; selected: frame, plus "Equip", or "Equipped" for the
  equipped one (the played champion's skin). A click selects (details and preview follow); a click on the selected item
  equips (`EquipSkin` → the champion's `Profile.champion_skins` and `Profile.skin`, saved, sent when joining) and
  refills the list. Details: name and "{0} Skin" with the rarity's
  name, in the rarity's colour.
* Preview (`SkinPreviewPresenter`): a camera on its own render layer draws the skin's model with the game's idle
  (the menu's `new_idle_animation` is not baked) into a 1028×1028 texture shown in `PlayerTexture`; a drag over it
  turns the player 1° per pixel (`DragToRotate`, 350 px raycast padding each side). Camera placement inferred (FOV
  30° from #110493).
* Not ported: the player's shadow sprite, the skin-loading spinner, drag-to-scroll on items, the locked-items
  separator (everything is owned), hover tint on items. The lobby's avatar picture stays the default one.

### 8.4 The HUD (`crates/client/src/hud.rs`)

`hud.rs` spawns the converted `hud` screen (`Hud` #5114) under its own root, once per match, and turns on the PC
layout `WebProV1` #2152 (`HudManager.InitializeHUDLayoutMode`, `HUDMode.WebPro`). Set up once:
`PlatformVisibility` nodes show on PC exactly when their name ends in `Web` (inferred from the 70 in NormalMap);
`ControllerKeyImage`s, HUD effects, the kill indicator, the minimap (`IsMinimapVisible`), abilities
(`_hideIfEmpty`), the stat-bar avatar (`ShowTeammateHud`) and level texts (`LevelCap` 1) are hidden; key hints
are the first keyboard binding (`ActionDisplay`). The champion's ability slot (`AbilitySlotUI`, Task 16:
[abilities.md](abilities.md) §5.4) shows with a champion. Each frame it reads the sim: slots (`InitWeaponSlot`,
`HotbarSlot`; icon = the weapon graphics' `HotbarIcon`, selected outline), the ammo box (`SetWeaponAmmo`,
`_hideRedundantButtons`), the building bar and materials (`SelectBuilding`, `ToggleBuildingButtonsVisibility`),
health and armor (`UIBar`: horizontal fill from the left, the red `DecreaseEffect` eases with `(t/5)²`), the
crosshair (`HudManager.Crosshairs`: Melee in build mode, the weapon's `CrosshairType`, none while dead or scoped),
the scopes (`ActivateScope`, scale = `GetZoomPercentage`), the hit marker (`HitMarkerController`: my non-melee
hits on players, white 0.5 s / red 0.8 s on headshots), the kill feed (`KillFeed`, 3 items × 5 s, `KillFeedIcon`
turned by `KillFeedIconAngle`; fall and default icons without a killer; off in offline modes, as in the original),
the player counters (only without `CanSeePlayerList`) and the tips (emotes until the game starts; free cursor only
with `IsWeaponHotbarAdjustable`); an ability's kill shows the ability's icon (`SetIconByDamageSource`). It hides while the pause menu or the result screen is up
(`MainCanvasManager.SetVisibility`). Since Task 20 (§21): crosshair spread, the gradual-reload cooldown ring,
the kill-feed animations and the HUD effects. Not ported: the kill indicator. The F1 help (hidden at start), the build/edit
messages and banners are the port's own overlays at the end of `hud.rs`.

## 10. Screenshots (`ignored/screenshots/task10/`)

`00_toon_*` (Step 0), `01_boot_loading`, `02_enter_name`, `03_lobby`, `04_choose_mode`, `05_lobby_practice`,
`07_pause`, `08_back_lobby`, `09_match_again`, `10_queue_alone` (Matchmaking 1/2), `11_match_B`, `12_result_win`,
`13_result_loss`, `14_play_again_loader`, `15/16_matched_again_*`, `17_hud_1v1_A`, `18_lobby_after_wins` (Wins:
2), `19_settings_over_match`, `20_pause_again`; `settings/`, `locker/`, `hud/` (the agents' sets); `web/` (headless
Chromium).

## 11. Task 12 additions

* **Solo result screen** (`SoloEndGameResults`, `BotsPracticeEndGameResults`): converted without their backend
  panels; result or placement, mode, eliminations, the player's skin on the locker's stage (`matchui.rs`;
  `modes-arena.md` §4).
* **Clash VS screen** (`ClashScreen/Container`): each side's first player on a stage, names, winner banner, the
  intro and outro timings of `1v1Clash.controller` (`clash_view.rs`; `modes-box.md` §4). The scoreboard shows for
  its animation's 1.84 s.
* **Lobby team dropdown** for `CanSelectTeamInLobby` modes (`InPartyPanel/TeamSelectPanel`, `menu.rs`).
* **Party's host button** in the pause menu (`PartyIngameSettings`).
* **Mode select**: the wave-2 modes with cards, in the inferred categories (Trophy = competitive, Custom = custom
  games, Casual = the rest, Practice = the offline cards); `menu::PLAYABLE` lists 73 modes.
* Converted TMP texts keep their underlay; pinned nodes scale about their pivot (§8.2); the families' own screens:
  the Zombies wave HUD and board (`zombies_view.rs`), the tutorials' canvas (`training_view.rs`), LOL Ball's messages
  and header (`ball_view.rs`), the BR HUD's counters and weapon icons (`hud.rs`, `br_view.rs`).
* `--auto` gained `mode:<name>` and `snap:<file>` (§9).

## 12. Task 15 (B3, play test 5)

* **No click gate on the web page** (B-03): §8.2's last paragraph.
* **The player on the lobby's platform** (B-04, `lobby_player.rs`): `MenuPlayer` #113899 in the equipped skin, idling,
  drawn by its own camera into a 16:9 texture over the background art, placed as in `MainMenu.unity` (the camera, the
  camera canvas and the transforms are cited in the file: feet 0.91 m below the camera and 4.18 m in front of it, scale
  0.943, turned 193°). Not ported: drag to turn, the party members' characters, their emotes; the menu's idle clip is
  not baked (the game's idle plays, as in the locker).
* **The lobby's mode button** (B-05): no art. `ChangeModeButton.UpdateButton` swaps `_image`'s sprite only, and that
  image (`ModeImg` #120460) is inactive in the scene with nothing that activates it (no code, no persistent call), so
  the original's button is its panel with the mode's name. v0.9-v0.14 turned it on: a 2:1 card art in its 217 × 254
  preserve-aspect rect centred 136 units left of the button's centre, clipped by the button's mask, so a third of it was
  cut off at the left and the rest looked shrunk.
* **The top-left player panel** (B-06): its place and size are the scene's (`TopLeftLayout` #125840, upper-left child
  alignment: 34 × 48 from the top left, 151 × 127; checked against the drawn panel). What was wrong: the name was cut
  (no auto-size, below) and the avatar was the scene's placeholder; it is now the equipped skin's thumbnail
  (`ProfilePanelHandler`: `GetSkinOrDefault(GetEquippedSkin()).ThumbnailPath`), also on the Profile screen. The
  avatar's rect (`Avatar` / `AvatarDefault`, 290 × 426 larger than the panel, 99 down) shows the thumbnail's upper
  body, as the scene places it.
* **TMP auto-size** (`ui::AutoSize`, B-06/B-07; was the `ui/mod.rs` shortcut of texts drawn at their scene size): a
  text with `enableAutoSizing` that overflows its box (its width; wrapped, its height past one line) shrinks until it
  fits, down to the range's minimum, from a laid-out size seen two frames running (a text's first layout can be a
  transient one). The most it grows back to, on a new text, is the scene's size (what TMP computed for the authored
  text), capped by the range's maximum, so texts that fit keep their look. Texts a screen sizes itself
  (`settings::fit`) are left to it. **Name slots** without auto-size (a text node whose name contains `Name`:
  the result rows' `NameText (TMP)`, the kill feed's `KillerNameText`, `UserName`, `Nickname`...) shrink the same way,
  to half their size at most: there TMP's `Ellipsis` overflow would cut a name longer than the original's 12, and
  ours go to 21 (B-07; a deviation that follows Super's). Rechecked screens: lobby, mode select, settings, locker, profile, match HUD, pause
  (`ignored/screenshots/task15/b3/after/`).
* **Names up to 21 characters** (B-07, a deliberate deviation from the original's 12, `docs/port/backend.md` §4):
  `rusty1v1_protocol::MAX_NAME`; the name fields stop there; boxes made for 12 shrink the text (above).
* **Party names in the lobby** (B-08): white, as `PartyPlayer._playerName` (`PlayerData/DataUI/Name` #78566, colour
  (1, 1, 1), `Blinker-Bold-Overlay SDF`), not the unused `PartyNameContainers`' light blue (0.655, 0.784, 1), which was
  faint over the sky; a dark shadow added **(inferred)**: they stand over the sky here, the original's over the
  characters.
* **Recovery code** on the Profile screen (`docs/port/backend.md` §3, §9.4): the code where `DebugInfo` shows the user
  id, a code field and "Sign in" where the panel's phone sign-in buttons are. A copied tree's root field works
  (`ui::fields` joins the path from the root).


## 13. Task 16 (B5, carry-overs and accounts)

* **The Profile screen's version text over a stat box** (B-12, carry-over from Task 15): the cause was the layout, not
  the text. `Categories` #21 (the six stats) is scaled 0.8 about its pivot at its top edge, 451 below the screen's top,
  and sized by its content (a 2 × 3 grid of 500 × 300 cells, 10 apart: 610 tall). Unity keeps the top edge in place;
  Bevy scales about the centre, so the grid sat 0.2 × 610 / 2 = 61 units low and its second row of boxes ran into
  `Debug/VersionText (TMP)` (#55, 397 below the centre). `ui::layout::place` now moves a scaled node that is not sized
  in pixels on both axes (stretched or fitted) by (1 − scale) × (pivot − 0.5) of its own size, so its pivot stays put
  as in Unity (test `a_scaled_fitted_node_keeps_its_pivot_in_place`). Other nodes this moves to their scene places:
  the Challenges (quests) screen's `TabsTop` #52326 (scale 0.78, pivot top left) and the match results' `ResultPanel` #682 (scale
  1.06, pivot top left); the rest so placed are inactive or scaled to 0.
* **New recovery code** (B-14, `docs/port/backend.md` §3): a "New recovery code" button on the ID row (a copy of the
  screen's `Logout` #99724, right of the code), and a dialog that is a copy of `ConfirmationPopup` #70112 (as Join
  server's, §12): "Make a new recovery code? Your current code stops working at once...", Make new code / Cancel; then
  "Your new recovery code: <code>. The old code no longer works. Write the new one down." or "No new code: <why>"
  (too many today, no connection, the server's reason), OK. Our addition **(inferred)**: no such screen in the
  original. Tests: `the_new_code_dialog_says_what_happened`, `account.rs`
  `a_new_code_replaces_the_devices_token_only_when_the_server_gives_one`.
* **The party on the lobby's platform** (B-13, `lobby_player.rs`): every member after me stands at the scene's
  `PartyPlayer (1)`..`(15)` (`PartyPlayersManager._partyPlayers`, transforms from `MainMenu.unity`, listed in the
  file) in their equipped skin (the backend lists party members' skins, `backend.md` §9.3), idling as the player does;
  order: me, then the others as they joined (`PartyRoomConnector.UpdatePartyMembersUI`). With 3-4 players `Content`
  moves to `SmallParty` #128023, with 5 or more to `BigParty` #67943, in a linear move of `_moveTime` = 1 s
  (`ManageCamera`, `MoveCameToPos`): the camera moves back 0.56 and 2.82 stage units. The name tags (white with the
  shadow of §12, "(Leader)" after the leader's name) are the party names moved over each character's head, where its
  `PlayerData` canvas is (1.95 above the feet, #74798), projected through the stage's camera. Not ported: the
  members' weapons in hand (`MainMenuPlayerWeaponSkinController`: no weapons in the lobby here), their emotes
  (`EmotePlayer`), the rank icon in the tag, dragging to turn; a party of more than 8 has no tags past the 8th (8
  name slots; the original had a tag per character). Tests: `party_players_stand_at_the_scenes_places`,
  `the_camera_moves_back_for_bigger_parties`, `a_name_tag_floats_over_the_head`.
* Screenshots: `ignored/screenshots/task16/accounts/`.

## 14. Task 16 (B4, champions)

* **Champion screens** (`champions.rs`): selection, overview (skins panel, the character in the shown skin),
  abilities details, the lobby's champions button (the lobby's left side keeps only it) and the champions navigation
  bar (also on the locker). Converted by `datagen` (`champion_*` screens, `ability_icons`); the ability and upgrade
  texts come from `ui_assets.py` (`texts_en.ron` `abilities`, `champions`; `UI_ASSETS_OUT` writes a copy elsewhere).
  Details, what is 1:1 and what is inferred: [abilities.md](abilities.md) §5.
* **HUD**: the ability slot and the ability kill-feed icon ([abilities.md](abilities.md) §5.4, §5.6).
* `--champion <id>` / `&champion=` ([abilities.md](abilities.md) §5.7); the menus' Play no longer prefers the
  launch-time skin over the locker's choice (`MatchSetup::cli_skin`).
* Screenshots: `ignored/screenshots/task16/champions/`.

## 15. Task 17 (B5, bugs and checks)

* **Radial fills** (`ui/radial.rs`, `radial.wesl`): Unity's `Image.Type` Filled with `FillMethod.Radial360` draws the
  sprite only inside the sector that starts at `fillOrigin` (bottom, right, top, left) and turns `fillAmount` of a full
  turn about the rect's middle, clockwise or not. A screen puts `ui::radial::Radial { amount, clockwise }` on a converted
  image node; the UI swaps its `ImageNode` for a UI material with the same sprite and colour that discards what lies
  outside the sector, and updates it when `amount` changes. `ui.ron` does not keep the fill method, so the screen
  names the direction from the scene; only the top origin is drawn (every radial fill shown starts there). Used by the HUD (`hud.rs` `RADIALS`, `NormalMap.unity`): the
  ability slot's cooldown #8587 and duration #6017 (from the top, counter-clockwise), its stock ring #4916 (from the
  top, clockwise) and the revive ring #2650 (counter-clockwise, `1 - timeLeft / totalTime`, `ChannelActionUI.UpdateUI`;
  it was drawn full before). The Quests rings keep their conic gradient (their sprite is a plain disc under a ring
  mask, which the gradient draws exactly). Not drawn, as before: the crosshair's gradual-reload ring #984 (reloads are
  not gradual here), the open-box and channelled-weapon rings (no such channels), the ultimate slot (no ultimates),
  the controller key loaders (no controller). Test `a_radial_fill_turns_from_its_origin`; screenshots
  `ignored/screenshots/task17/bugs/slot_*.png`.
* **What Task 16's pivot fix moved** (`docs/port/bugs.md` B-15): checked on the screens that show such nodes; all at
  their scene rects, nothing changed.

## 16. Task 17 (B3, news, leaderboards, events)

Rules, API and what is inferred: [backend.md](backend.md) §12. Converted by `datagen` (`leaderboards`,
`leaderboards_background`, `event`, `event_background`; the news banners and the event's coin and token sprites in
`MENU_SPRITES`); `ui_assets.py` must run for the new sprites. Signed in only: offline every one of these stays hidden,
as the original's (the banners need a connection, `NewsBannerController.ShouldShowBanners`; the leaderboards button a
login, `LeaderboardsLobbyButton.SetVisibility`; the event's XP and model a user, `ProgressionEventScreen.GetEventModel`).

| Screen / part | Object | Port (`crates/client/src/...`) |
|---|---|---|
| News banners | lobby `RightSidePanel/Banner` #14923 (`NewsBannerController`, `ScrollViewSnapper`, `ScrollItemPicker`) | `news.rs`: the six slots by index, one banner at a time, the next every 7 s (`_changeBannerInterval`; the slide is not animated), the pickers (white / grey) jump to one, the strip shows its message; the asset's sprite by id, else a text banner (a blue panel and the file's `title`, **(inferred)**); a click does the asset's action or opens `screen`. Hidden in a party (`PartyInfo.IsPartyMode`). **Moved into view (inferred):** the scene pins `Banner` 524 px past the screen's right edge (`p=(524,17)` on `RightSidePanel`'s corner; this build showed news through the PSF carousel), so here it sits under the right side's buttons. The slot images have no sprite in the scene (drawn as a colour by `ui/mod.rs`): the banner's sprite is put in an `ImageNode`. The PSF "News" button (`LobbyBanner` #8690) stays hidden |
| Leaderboards | `LeaderboardsScreen` #8733 (`LeaderboardsScreenManager`, `LeaderboardListDisplay`, `LeaderboardPlacementDisplay`), lobby `LeaderboardButton` #107739 | `leaderboards.rs`: the tabs (`Trophies`; `Stats` with the sub tabs `Victories`, `Eliminations`: the name under the active one, as the original's; in place of a skin's picture, **(inferred)** icons of the game's own: `medal-leaderboards` and the kill feed's `death-notif`), the 50 rows by index (place, name, points; the own row purple, the others blue, `_localPlayerPlacementColor` / `_defaultColor`), the docked own row "{name} (You)" with the place on the whole board (the original's only within the list), title and description; no rewards, timer, banner or influencer-skin button (`GoToInfluencersIShoptemButton`: all-time boards, no downloaded art, no shop); the lobby button without its timer ribbon and badge |
| Event | `SpecialEventScreen` #1184 (`ProgressionEventScreen`, `ProgressionEventsTierItem`, `ProgressionEventsInfoToolTip`), lobby `ProgressionEventsHolder/ProgressionEventButton` #95510 | `events.rs`: ten tier items (XP, the reward's sprite and amount, the bar filled from the previous tier, the XP tooltip over the bar being filled, Claim when reached, the check when claimed), the last-tier item, the countdown (`d'd 'h'h 'm'm'`), the info text and the "?" tooltip with the actions, GO PLAY! → modes; the lobby button's countdown ("Ended" after) and badge while a tier waits. The event's art was downloaded (logo, banner, XP icon, tier pictures): the name is drawn where the logo was, the XP icons are left out, the scene's background and lobby icon stay. No "Get more!" (nothing sold), the tooltip's own background (`tooltip.asset` on a content-size-fitted `bg`) is not drawn, no claim animations or flying icons, no toasts ("Claim Failed", "Get more event points to unlock tier") |

Screenshots: `ignored/screenshots/task17/screens/`.
## 17. Task 17 (B2, battle pass, daily spins, currencies)

Rules and endpoints: [backend.md](backend.md) §11. Client: `battle_pass.rs`, `spins.rs`, `currency.rs`.

* **Battle pass screen** (`battle_pass` in `ui.ron`: `BattlePassScreen` #6917): converted without the premium track
  (its side panel and background stripes, the sticky "Activate" panel, the buy scripts, each tier's premium and
  unique items and tier-up button), the about popup, the item preview and the info button; `Grid` #6918 keeps its
  first `TierItem` (`KEEP_FIRST_ID`), copied once per tier (trees `battle_pass_tier<n>`, so `--auto` can click
  `battle_pass_tier1/FreeItem`). `BattlePassScreenManager.SetGrid` → `TierItem.InitBar` (bar from the last tier,
  off for a free tier 0; tier number achieved / not; the crown on the last) and `BattlepassItemDisplay.Init` (reward
  icon `lol-coin` / `lol-token` / `free-spin-icon-p1` / `BluePrints_Icon_Champion`, the amount, `Claimed`,
  `ClaimButton` and the claimable glow); `BPProgressionDisplay` (next tier, fill, `xp/length` or "Complete",
  inferred text); the timer (`{0}d {1}h`, under a day `H:M:S`); then `ScrollToTierItem` puts the current tier 1.5
  cells from the left (a jump, not the original's slide). `RewardsMask`'s `ScrollRect` content is its direct `Grid`
  (`ui/mod.rs` now finds a `Grid` content too). The masks that do not show their graphic (`m_ShowMaskGraphic` 0:
  `RewardsMask`, the items' `BackgroundMaskHolder` and `Mask`) are no longer drawn: the converter leaves their
  image out since Task 18 (below). Clicks: a reached reward claims it; a locked one toasts
  "Earn more XP to unlock this tier"; the quests tab opens Quests. The season's background and banner art
  (`BackgroundImage`, `banner_image`) were remote: the scene's defaults stay.
* **Lobby:** the battle pass button's two variants (`BattlePassButtonNoNotifications` / `WithNotifications` with the
  claimable count, `BPMenuBar`); the free prizes button (`FreePrizesButtonHolder`, only it of its row) while a spin
  is available, a click spins, the toast tells the reward. They and the top panel's currencies run after the menu
  (which hides them whenever it redraws) and show only signed in.
* **Top panel:** `CurrenicesHolder` (coins, tokens; the tokens meter gets the `lol-token` icon as
  `CurrencyMeterDisplay.Init` does) where `ShowCurrency` is on: lobby, battle pass, trophy road, champion overview.
* Not converted: the daily spin popup and the roulette (a prefab, not in the scene's tree; see backend.md §11.3), the
  battle pass XP panels of the result screens.
* `ui_assets.py` must run again into the shared folder at release (new sprites of the battle pass screen).
* Screenshots: `ignored/screenshots/task17/battlepass/`.

## 18. Task 18 (loot boxes, the roulette, battle pass XP on the result screens)

Rules and endpoints: [backend.md](backend.md) §10.1 (boxes) and §11 (spins, battle pass). Client: `boxes.rs`,
`roulette.rs`, `bp_results.rs`, the clip player `ui/clip.rs`. Converted by `datagen` (`SCREENS`: `box_popup`, `open_box`,
`results_bp`, `results_solo_box`, `results_solo_bp`, `roulette`; `KEEP_FIRST_ID` keeps 2 of the opening's 9 reward cards).
`roulette` is the prefab `Prefabs/GachaSkins/Canvas_Roullete.prefab`: its tree must be dumped once with
`tools/scripts/ui_tree.py <EXP>/Prefabs/GachaSkins/Canvas_Roullete.prefab` (into `ignored/re/ui/`) before `datagen`
runs, and `ui_assets.py` must run for the new sprites. Signed in only (as the original's `IsLoggedIn` checks).

**UI animation clips (`ui.ron` `clips`, `tools/datagen/src/ui_clips.rs`).** The export's `AnimationClip/<name>.anim`
read line by line: rotation (quaternion), position and scale curves and the float curves the UI uses
(`m_AnchoredPosition`, `m_SizeDelta`, `m_Color.a`, `m_fontColor.a`, `m_Alpha`, `m_IsActive`), the keys (time, value,
slopes), the length, looping and the events. `ui/clip.rs` samples them as Unity does (cubic Hermite between keys, an
infinite slope steps, clamped outside the keys; `UiClip::sample`), puts a moved node's values into its converted rect and
places it again with `layout::place` (so anchors and pivots hold), turns the quaternion into the rect's rotation
(2 atan2(z, w)), shows and hides with `m_IsActive`, fades images and texts. A `ClipPlayer` is an entity naming a tree,
the animated object's path and a queue of clips (an `Animator`'s states chained by exit time 1); it goes with its
tree. Not played: particles (`UIParticle`) but the HUD effects' and the roulette's (§21.3), `m_Alpha` on children of a `CanvasGroup` (only the node itself), blend
between states (every transition here has duration 0).

| Screen / part | Original | Port |
|---|---|---|
| Lobby box slots | `MenuLootBoxes` #58132, 3 `LootBoxMenuItem`s: empty (`EmptyLootbox`), before the countdown ("Start", blue), counting down (timer `GetChangingLengthTimeFormat`, purple), ready ("OPEN", gold, glow) | `boxes.rs` `lobby`: those states and colours (`_beforeCountdownBackgroundColor` …) **1:1**; while another box counts down the slot says "Locked" **(inferred**: the original offered its LOL+ queue there); the gems price, the ad badges, the LOL+ icon and queue hints hidden. A click on a box not ready opens the popup, on a ready one opens it (`OnLootBoxClickedAsync`). The slots are placed
by `boxes.rs` (`place_item`): `ui.ron` does not keep the group's `m_ChildScaleWidth`, which gives each 0.5-scaled item
a 428.67-wide rect ((557 + 2 × 43) / 3 / 0.5). The slots are asked for again whenever the lobby comes back |
| Box popup | `MenuLootboxesPopup` #111758 (`InventoryLootboxPopup`, `LootboxPopupUIDisplay`) | the box's name ("Mega LOL Box", the opening screen's scene text: the product name was remote, **inferred**), its rank's name and icon, the timer while it counts down, the guaranteed prizes `"{min} - {max}\n LOL Coins"` and `"{min} - {max} <CHAMPION> SHARDS"` (`LootboxItemsUIData`; the ranges of `match_rewards`; the champion's name added **(inferred)**), Start (the unlock time `GetMenuLootboxMaxTimeFormat`, "5h") while no box counts down, the locked button ("ANOTHER BOX ONGOING", the time) while one does, Open once ready, Close. Left out: the drop-rate list and info popup (remote pools), the 3D reward preview, gems, ads, the LOL+ queue |
| Opening | `OpenLootBoxScreen` #34953 | `boxes.rs` `opening`: the screen's intro (`OpenLootboxScreenIntro`), the box's own animation (`LootboxEnter` → `LootboxOpen` → `LootboxDisappear`, `LootboxOpen.controller`) and `Lootbox3D`'s sequence (`LootboxSequencePosition2-part1/2/3`, `OpenLootbox.controller`; `FinishedLoading` is set at once, so part 2 plays once) whose event `OnOpeningAnimationFinished` shows the first stage; then a stage per click after `_minTimeBetweenStages` 0.4 s: each coin reward ("COINS", "x50", items remaining), each shard reward ("<CHAMPION> SHARDS", "+15", the champion's picture, the shard bar to its next level), all of them ("You got", the cards one after the other, `_delayBetweenItemAppearances` 0.1 s, `LootboxItemAppear`), back to the lobby. **Inferred:** the coin card keeps the scene's coins picture (`GetCoinSpriteByAmount` is in a product asset not converted); the shard bar is shown at its end (its 1.8 s fill tween is not played); the LOL+ booster and the lab capsule are left out |
| Solo / bots practice results: box | `LOLBoxPanel` (`ResultScreenLootBoxDisplay`) | a copy in each screen's `LeftSidePanel`: the loader until the slots come back (a second after the end), then the new box (name, rank, icon: the lobby's closed box art, the product's sprite being remote **(inferred)**), "All Box Slots Full!" (every slot full before the match) or "No box reward!" **1:1** |
| Solo / bots practice results: battle pass | `BPHolder/BattlePassPanel` (`BPResultScreenManager`, `EndMatchRVBoostHandler`) | the "+XP" badge with the XP the server granted (the season's XP after minus before, `PreviousBattlePassXP`); no ads, so `HandleBoostInCooldown`'s look (no boost icon, no "Double?" button). The panel's bar and title are off in the scene and stay off **1:1** |
| Unranked progress screen | `UnrankedProgressResultScreen` #7672, opened by the 1v1, teams and default boards' Continue (`ResultScreenManager.MoveToBattlePassScreen`, signed in, a mode that counts) | `bp_results.rs`: over the board, the LOL Pass bar: "LOL Pass Tier n" / "Complete!", `"{0} XP"` / "MAX XP", the tiers either side and the fill (`BPResultScreenProgressionDisplay.UpdateProgressBarUI` **1:1**), animated from the XP before to the XP after with the build's `AcceleratingValueTweener` (2 s to 128 XP/s, slowing from 80 %); Continue leaves, Play Again queues (hidden in a party). **Inferred:** in this build the screen's `BPResultScreenManager._boostHandler` is null (so `DisplayBattlePassResults` would stop before showing the panel) and `StartBattlePassProgressBarAnimation` has no caller; the panel is shown and animated as the code intends. The challenges list and the ad "x2 XP" button are left out. Escape still leaves at once (`ResultScreenManager.Update` → `ExitGameSession`) |
| Roulette | `Canvas_Roullete` (addressable `Popups/Canvas_Roullete`: `RouletteScreen`, `GachaSkinsRoulette`) | `roulette.rs`: after the lobby's free prizes button spins (`POST /me/spins/spin`), the 30 segments get the wheel's 8 slices in turn, shifted so the server's slice lands under the picker (`OrderAccordingWinner`, `SetInitialSegmentData` **1:1**), one of the three spins plays (`MegaSpin1..3`, `_totalSpins`, `_angleOffset`, `_startingSegment`; picked at random as `GetRandomAnimationData`), a click speeds it up (15× easing back to 1× by the end, `SpeedUp`), the winning segment's `RouletteSegmentWin` plays, then the screen closes onto the results screen. Task 20 (§20): the slices' names, art, colours and order, the results screen (`GachaSkinsResults`); the spin sounds since B6 ([client.md](client.md) "Audio (Task 18)"); the particles since Task 23 (§21.3) |
| Daily spin popup | `Canvas_DailySpinPreviewPopup` (`DailySpinDisplayPopup`) | **not ported:** never shown in this build (`DailySpinsUIController` loads it disabled; nothing enables it or listens to its button) |

Screenshots: `ignored/screenshots/task18/missing/`.

## 19. Task 18: masks that hide their graphic (every screen)

A `Mask` with `m_ShowMaskGraphic: 0` uses its `Image` only to clip its children; Unity draws nothing of it. The
converter drew that image (white boxes over lists and reward cells), and Task 17 cleared it screen by screen. Now
`tools/datagen/src/ui.rs` (`convert`) leaves the image out of `ui.ron` for every enabled `Mask` that hides its
graphic (the node still clips, `clip: true`; a disabled `Mask` does nothing, so its image stays). In the scenes 636 such
masks (598 in `MainMenu`, 19 in `NormalMap`, 19 in `Zombies`), none of them a button (so no hover tint loses its
target); in the converted screens of `ui.ron` that is 61 images fewer and nothing else changed (`git diff`: 427 lines
removed, none added). `RectMask2D` has no graphic. `SoftMask` (`SoftMasking.SoftMask`, a plugin) is not a `Mask` and draws its
source graphic: the scenes hide those by an alpha of 0 already, so they are unchanged. The per-screen clears that
this replaces are gone: the battle pass's `RewardsMask` and its items' `BackgroundMaskHolder` / `Mask`
(`battle_pass.rs`), the friends list (`social.rs`), the leaderboards list (`leaderboards.rs`) and the locker list
(`locker.rs`). Test: `a_mask_that_hides_its_graphic_has_no_image` (shown, hidden, disabled). Screenshots of every main
screen before and after: `ignored/screenshots/task18/fx/ui/{before,after}/`.

## 20. Task 20 (B6): friendly battles, the spin's slices and results screen, claimed rewards, preview popups

Client: `social.rs` (`friendly`), `roulette.rs`, `spin_results.rs`, `flying_icons.rs`, `battle_pass.rs`, `boxes.rs`.
Converted by `datagen`: `spin_results` (#40719), `spin_results_background` (#4206), the clips `MaskedOpening` and
`PopUpLarge`, and the sprites `coins-3`..`6`, `lol-token-pack-2`, `lol coins`, `tokens`, `gray` (`MENU_SPRITES`):
`ui_assets.py` must run for them.

**Friendly battles** (rules, endpoint, tests: [backend.md](backend.md) §9.3). The screen is the lobby's own
`RightSidePanel/FriendlyBattleLayout` #72315 (already in `lobby`; `PartyFriendlyBattleUI` sits on `InPartyPanel` #111):

| Part | Original | Port |
|---|---|---|
| Who sees it | `UpdatePartyState(toState, isMaster)`: in a party (`toState`) whose mode `IsCustomGame`; else both containers off (`PartyFriendlyBattleUI.cs:38-45`) | the same, from the party poll and the lobby's mode (a member's mode follows the leader's) **1:1** |
| "Friendly Match" toggle `FriendlyBattle` #118184 | `isOn = PartyInfo.IsFriendlyBattle`, `interactable = isMaster`; `OnFriendyBattleToggleClicked` sets the room's `friendly` | a click by the leader flips it (`POST /party/friendly`); the checkmark (`Toggle.graphic`) cross-fades in 0.1 s (`toggleTransition` Fade); for members the `Background` wears `m_DisabledColor` (0.784, 0.784, 0.784, 0.502) **1:1** |
| `FriendlyBattleOptions` #127482: `Weapon Level`, `Armor Level`, `Champ Level` (`TMP_InputField`, integer validation) | shown while friendly; text = the party's value; `m_OnValueChanged` → `On*LevelInputChanged` (a text that parses is clamped: 1..50, 1..50, 0..10); `m_OnEndEdit` → `On*LevelEntered` (sets the room property) | typing keeps digits (a minus in front), clamps what parses (`social::level_typed`); leaving the field or Enter sends the three levels; a member's fields show the party's values and cannot be focused **1:1**. Defaults 10 / 10 / 10 (`PartyInfo`) |
| What the levels do | champion: `PlayerChampion.Awake`; weapon and armour: loadout items only (`ModeInfo.UsesLoadout`) | champion **1:1** (server side); weapon and armour kept and shown, without effect: loadouts are off (brainstorm §1.16) |

`--auto` got `field:<screen>/<path>=<text>` (types into one field and leaves it) for these fields.

**The roulette's slices** (`roulette.rs`; `RouletteDataHelper.CreateRouletteData`, `RouletteView.SetData`):

| Part | Original | Port |
|---|---|---|
| Name | a currency's `LocalizedCurrencyName` (table `Products currency`: "LOL Coins", "Gems"), a gacha box's name, else the product's rarity name (`GetSegmentTitleAccordingProduct`) | coins "LOL Coins", tokens "Gems" from the string table **1:1**; shards "Shards" and spins "Free Spin" **(inferred)**: the original has no product type for either (`ProductType.cs`), its wheel never held them |
| Picture | coins and tokens: the pack's tier art (`GetCoinsTiersDefinitionByTier(tier).Sprite`: `coins-1`..`6`, `lol-token-pack-1`/`2`); others their sprite | the same art, picked by the original's art-by-amount table (`LocalProductsData._coinImageByAmount` 0 / 200 / 500 / 770 / 1150 / max, `_lolTokensImageByAmount` 200 / max: the first row over the amount, `GetCoinSpriteByAmount`) **(inferred)**: a pack's tier was the remote product's. Shards and spins: their reward icons **(inferred)** |
| Amount plate | `IsCurrencyProduct` (Coins, LoLTokens): `txt-bg-bckup` with the amount | **1:1** |
| Colour | `Image_BG.color` = `GachaSkinsUIConfig._productUIConfig[type][rarity]._rouletteScreenConfig._segmentBackgroundColor` | Coins (0.976, 0.784, 0), LoLTokens (0.792, 0.404, 0.820) **1:1** at rarity Common **(inferred**: the rarity was the remote product's; the two differ in the last digit only); shards as Champion Common (0.424, 0.741, 0.631), spins as None (0.451, 0.373, 1) **(inferred)** |
| Order | `LootBoxContentToSegmentData`: fill to 30, `DuplicateToMaxType` by rarity and by type, `ToCircularPattern` by rarity and by type | fill to 30 and both `ToCircularPattern` passes **1:1** (`roulette::circular`), so the kinds alternate round the wheel; `DuplicateToMaxType` is left out **(inferred)**: with this wheel it would make 48 items and switch on the original's conveyor of more items than segments (`RouletteController.FixedUpdate`, `_angleToSwitchData`), not ported |
| Jackpot badge, header (`SubTitle` = the loot box's name, `TitleRarity` its rarity colour) | remote (`FirebaseLootBoxesData`, the loot box product) | off / the scene's **(inferred)** |
| Sounds | one sound a spin: `AnimationData._soundClip` (`SpinSound1`..`3`, MasterAudio, volume 0.4365, bus UI) through `RouletteController.PlaySound`; silent until 0.95 of a sped-up spin (`_speedUpUnmuteTime`), pitch = time scale. No tick or win sound exists: the ticks are in the clip; `FireEvent` only plays particles (§21.3) | **1:1** since Task 18 (`SPIN_SOUNDS`, `sped_up_volume`; `client.md` "Audio (Task 18)"). The results screen has no sound of its own; its Ok button clicks like every `ButtonBehaviourOnAction` |

**The results screen** (`spin_results.rs`; `GachaSkinsResults`, `OverlayCanvas/GachaSkinsResultsScreen` #40719 over
`BackgroundCanvas/"GachaSkinsSuccessBackground "` #4206). `RouletteSpinHandler.SpinRoulette` switches to it after every
spin (`RouletteSpinHandler.cs:79`). The wheel pays currencies here, so it is `ShowCurrencyReward`:

| Part | Original | Port |
|---|---|---|
| Texts | `Text_Head` "You recieved" and `Text_Ok` "Ok" (table `Roulette spin rewards`, sic); the title = the currency's name; `ProductTier/Text (TMP)` = the amount (`_coinsAmountText`) | **1:1** (shards and spins named as on the wheel **(inferred)**) |
| Picture | `Image_Product_Currency` = the product's sprite, else `GetDefaultCoinsImage(type, amount)` | the art-by-amount table **1:1** (the product's own sprite was remote) |
| Background | `_bg.sprite` = `_resultsScreenConfig._bgImage` of the type and rarity: Coins `lol coins`, LoLTokens `tokens` | **1:1**; shards and spins `gray` (Champion / None, Common) **(inferred)** |
| Buttons and signs | `ToggleUIForNonSkinReward`: Equip, Convert, the duplicate sign and the skin texture off, Ok on, and `EquipSucces` (the green sign) on again by its last line | **1:1**, the green sign included |
| Character | `_bgCharacterHolder.SetActive(true)`: `StorePlayer` standing in the background | a stage (`locker::spawn_stage`) drawn into `CharacterHolder`; its skin (the equipped one) and framing **(inferred)**: set at run time in the original |
| Animation | the screen's Animator (`GachaSkinsSuccessBackground.controller`): `MaskedOpening` once, 0.75 s: the title holder flies in from x 1659 with a squash (scale (1.19, 0.93) → (0.93, 1.13) → 1), the buttons rise from below (y -235 → 139 → 105) | `ClipPlayer` **1:1** |
| Ok | `OnOkClicked`: `SwitchToLastScreen`; flying coins only for a duplicate's refund | the screen closes onto the one below **1:1**; no duplicates here |
| Not reachable here | skins, emotes, equipment, weapon skins, champions (their 3D previews, Equip, Convert, the ability panels, `ChampionReceived`), a gacha box inside the wheel | not converted: the port's wheel holds none |

**After a loot box:** the original opens this screen only for a box's Equipment and Champion rewards
(`OpenLootBoxScreen._fullScreenProductTypes` = 5, 15; `DisplayProductFullScreen`, `OpenLootBoxScreen.cs:336-339,
443-449`). The port's boxes hold coins, tokens and shards, so their opening never goes there, as the original's.

**Claimed rewards** (`BPRewardClaimDisplayFactory._rewardClaimDisplays` on #70528, by `ProductType`):

| Product type | Original's display | Port |
|---|---|---|
| Coins, LoLTokens | `CurrencyBPRewardClaimDisplay`: `FlyingIconsEffectsActivator.DisplayFlyingIcons(type, amount before, amount, the item's position)` | `flying_icons.rs` **1:1**: after 0.1 s, min(amount, 100) icons (`FlyingCoin` / `FlyingToken`, 60.8 px, a white flash fading) spread within 120 px over 0.69 s (`_expansionCurve`), wait up to 0.2 s, fly to the meter's coin over 0.74 s (`_travelCurve`); the meter shows the old amount, then from 1.45 s counts linearly to the new one in 0.4 s (`LinearValueTweener`), truncated. Icons vanish if the meters do; a hidden meter gets no icons (`DisplayAnimationCoroutine`) |
| LootBox (a gacha spin) | `GachaSkinsBPRewardClaimDisplay`: the roulette at once | the port's pass gives spins as spin tokens for the lobby's button **(inferred**, Task 17): no display |
| Champion, Equipment | `GachaSkinsResults`, then back to the pass | not on the port's pass. Shards (not a product type) have no display **(inferred)** |
| LootBoxGacha, WeaponSkin, the rest (`RegularBPRewardClaimDisplay` → `RewardClaimScreen` #63422) | their screens | not on the port's pass: not converted |

The same effect elsewhere: the event screen's claims call it too (`ProgressionEventScreen.cs:275-287`), but that
screen has no currency meters (`ShowCurrency` off), so the original shows nothing there either; quests fly pass XP
icons (`FlyingBPXPIcon`), the rank road trophies: **missing** (with the album's, not planned).

**Item preview popups** (`OverlayCanvas/BattlePassScreen/BattlepassItemPreview` #42598 and the shop's):

| Popup | Opens for | Here |
|---|---|---|
| `SkinPreview`, `EmotePreview`, `WeaponSkinsPreview` (`RewardPopupItemPreview`), `BPLootBoxPopupItemPreview`, `BPEquipmentPopupItemPreview` | a pass item that cannot be claimed yet, of `ProductType` Skin, Emote, WeaponSkin, LootBoxGacha or Equipment (`BattlePassPopupPreviewFactory._previews`; `BattlePassScreenManager.OnItemPressed`, `:390-410`) | never: the port's free track holds coins, shards and spins. For those the original has no preview either (Coins, LootBox, Champion are not in the factory's dictionary): a locked item only toasts, which `battle_pass.rs` does **1:1**. Not converted |
| `CoinPreview`, `BPXPBoostPreview`, `LootboxPreview`, `GachaSkinsPreview` | nothing (in the scene, not in the dictionary) | dead in the original |
| Rank road and event rewards (`AccountRoadItem.cs:126-137`, `ProgressionEventScreen.cs:357-377`) | an Equipment or loot box reward; anything else toasts | the port's event rewards are coins and tokens; rank-road rewards are not planned |
| `GeneralItemPreview`, `BuyItemPreview`, `BuyItemPreviewFactory`, `LootboxPopupBuyItemPreview`, `MultiProductBuyItemPreview`, `SubscriptionBuyItemPreview`, the premium and tier popups | the shop | not planned: only for buying |
| The box popup's 3D reward (`RewardHolder` #26027) | a box with an equipment or skin prize | the port's boxes hold none: left out |

**Popup animation.** Every large popup has an Animator with `LargePopupScreen.overrideController` (`PopUp2` →
`PopUpLarge`: `Popup` scales 0.9 → 1.025 at 0.133 s → 1 at 0.183 s, once, when the popup is switched on; closing is
`SetActive(false)`, `PopupWindow.CloseWindow`). Of the port's popups that is the box popup (`MenuLootboxesPopup`
#111758): played by `boxes.rs`. The others with it are the preview popups above, the shop's and the news carousel.

Screenshots: `ignored/screenshots/task20/b6-screens/`.


## 21. Task 20 (B4): the HUD's moving parts, HUD effects, the match end's transition, menus with a gamepad

Everything here is drawing only (the sim and its hashes are unchanged) and the visuals obey the switches `hud-fx`
and `transitions` (`client.md` "Visual switches"): switched off, the HUD and result screens look as in Task 18.
Code: `crates/client/src/hud_fx.rs` (new), `hud.rs` (`animate`), `matchui.rs` (`transition`, `slow_motion`),
`ui/clip.rs` (clip playback), `ui/padnav.rs` (new), `pad.rs`, `settings.rs`. Data: `ui.ron` gains `crosshairs`,
`glyphs` and the clips below, `input_actions.ron` gains `pads` (`tools/datagen/src/{ui,ui_clips,player}.rs`); the
new sprites (the glyphs, `vignette`, `visor`, `damage_vignette`, `chains_white`, the transition's `electricity-*`
frames) come from `ui_assets.py`.

### 20.1 Crosshair spread and the fire-cooldown ring

| What | Original | Here |
|---|---|---|
| The crosshair's size | `CrosshairController` per crosshair under `CrosshairContainer` #3758 (`DEC/CrosshairController.cs`): each frame the size is clamped to `_minSpread..._maxSpread` (the lower limit is the scene's size after `SpreadToDefault`), then a running `SpreadOutOverTime` adds `_fastSpreadPower`; `WeaponsController.UpdateCrosshairState` (`DEC/WeaponsController.cs:1726-1748`) then adds `_fastSpreadDecreasePower` while the camera zooms in, `_slowSpreadDecreasePower` once zoomed and aiming, and moves it back to its scene size at the hip (`SpreadToDefault`: in by the slow decrease, out by the slow power); `_isStatic` crosshairs never move | `hud_fx::Spread`, the numbers per crosshair from the scene (`ui.ron` `crosshairs`: AR, Pistol, Pinpoint, Flamethrower 2 / 4 / -0.25 / -1, 13..30; SMG 3 / 5, 18..32; Default, Misc, RPG, Grenade Launcher, Seeker static). 1:1, run at 60 frames a second **(inferred: the original runs once per rendered frame; 60 is its PC frame cap's default)**, the controller's `Update` before the weapon controller's **(inferred: Unity's script order is not in the build)** |
| A shot | `SpreadOutOverTime(SpreadSettings.SpreadOutTime, isFast: true)` on my shot (`:1289`) | my `ShotFired` / `ProjectileFired` with the weapon's `spread_out_time` |
| Zoom states | `CameraManager.IsZoomIn` / `IsZoomed` (the camera has arrived: `Mathf.Approximately` on distance, offset, FOV) | the sim's aim state and the camera zoom against the weapon's zoom target |
| Dimming | `SetCrossHairActive`: alpha 0.3 while reloading, unless the reload is gradual and ammo is left (`:1439-1476`) | `hud_fx::crosshair_alpha` on the crosshair's group |
| The ring | `HudManager.cooldownContainer` `Cooldown` #984 (a grey quarter of `thick_circle`) and `cooldownImage` #11991: on for a gradual-reload weapon's wait between shots (`SyncCooldown`, `:1292`; again on equip, `:1364-1367`), fill `(1 - left / total) x 0.25` (`HudManager.UpdateCooldown`, `DEC/HudManager.cs:560-567`), counter-clockwise from the bottom | `hud.rs` with the `Radial` fill (turned half round: `Radial` starts at the top). The equip delay counts as the wait **(inferred: the sim keeps both in one timer)** |
| Sniper / red-dot scope | `SniperScope` / `RedDotScope` images of the HUD, scaled by `GetZoomPercentage` | already the original's art since Task 10 (§8.4); `client.md` differences 2 was out of date |

Tests: `hud_fx::tests::a_shot_spreads_the_crosshair_and_it_comes_back`, `aiming_narrows_it_and_letting_go_snaps_back`,
`the_crosshair_dims_while_reloading_and_the_ring_fills`.

### 20.2 Kill feed

`KillFeedItem.controller`: the `Appear` trigger plays `KillItemAppear` (0.117 s: the item's `Container` slides in
and its `CanvasGroup` fades in), the item rests (`KillItemDefault`, one pose), after `KillFeed.FeedItemDisplayTime`
5 s the `Disappear` trigger plays `KillItemDisappear` (0.117 s, `_disappearDuration`). Max rows stay 3 (`KillFeed`
#5105). `hud_fx::feed_pose` samples the converted clips at the line's age; `hud.rs` places the container and fades
its subtree (`ui::clip::Fade`, a `CanvasGroup` alpha). 1:1. Test: `a_feed_item_slides_in_and_fades_out`.

### 20.3 HUD effects

`HUDEffectsManager` (`DEC/HUDEffectsManager.cs`) keeps one `HUDEffect` per `HUDEffectType` under `HUDEffects` #9957;
`PlayEffect(type, duration)` / `StopEffect` / `StopAllEffects` call `SetEffectState`, which plays the effect's
`_playAnimationClip` or `_stopAnimationClip` (legacy `Animation`, `PlayMode.StopAll`) and starts / stops its
`_particleSystem`; `OnEnable` plays `_defaultAnimationClip`. Here **`hud_fx::HudEffects`** is that manager: any
system takes `ResMut<HudEffects>` and calls `play(HudEffectType::X, seconds)` (0: until stopped), `stop(X)` or
`stop_all()`; `hud_fx::run` plays the clips on the HUD. The clips are converted (`ui_clips.rs`; `m_Enabled`, colour
channels and sprite swaps were added to the converter and `ui/clip.rs`).

| Effect | Clips | What it shows | Played by (here as in the original) |
|---|---|---|---|
| SpeedLines | `SpeedLinesStart` / `End` | only a `UIParticle` (radial speed lines) | On The Run's boost (`OnTheRunBehaviour.SetBoostState`) |
| ShadowStealth | `StealthHUD*` | `Background` vignette fading in | Shadow Clone, `InvisibilityDuration` (`ShadowCloneBehaviour.cs:60`) |
| Vignette | `StealthHUD*` | the `vignette` image | Bat Swarm for its `Duration` (`Bat Swarm UX.asset`, `BatSwarmBehaviour.cs:72`); Hyper Mode (not in the sim) |
| Visor | `VisorHUD*` | `vignette` and `visor` | Death From Above's slow fall (`DeathFromAboveBehaviour.cs:113, 125`) |
| ElectricityDamage | `Electricity*` | `white_vignette` and a `UIParticle` | standing in another team's electro zone (`ElectroOrbZone.OnPlayerEnter / Exit`) |
| ShieldHeal | `Electricity*` | the same on its own node | any electro zone with Conductivity (`ConductivityBehaviour`) |
| Burning | `Electricity*` | the same on its own node | Combust's burn on me (`BurnStatus.OnApply / OnRemove`, `ability_fx_combust.rs`) |
| DamageReduction | `DamageReductionHUD*` | a group fade of a cyan vignette: a full-screen `Image` in a `SoftMask` of `white_vignette`; until Task 23 the mask was ignored and the whole screen went cyan for the passive's 5 s (now the vignette takes the image's colour) | Spiritual Presence's status (`SpiritualPresenceStatus.OnApply / OnRemove`) |
| Chains | `ChainsHUD*` | four chains sliding in, flashing white (sprite swap `chains_white`) | grasped by Dragon's Grasp, 0.78 s (`Dragons Grasp UX.asset` `ChainsEffectDuration`) |
| LockOnVisor | `DamageReductionHUD*` | a group fade | the Lock-On Visor (not in the sim) |

My death stops them all (`HudManager.OnPlayerDied`). Bat Swarm cancelled early keeps its vignette until its time is
up, as the original's (its wait is not cancelled).

**UI particles (Task 23, `ui/particles.rs`; switch `hud-fx`).** In the original a `UIParticle` (Coffee.UIParticle,
its source in `ignored/ripped/primary/Scripts/Coffee.UIParticle/`) bakes its particle systems' meshes each frame and
draws them as a canvas graphic. `tools/scripts/ui_particle_assets.py` reads the systems, their nodes and
`m_Scale3D` into `ignored/assets/fx_hud/` ([assets.md](assets.md)); without it nothing is drawn.

| What | Original | Here |
|---|---|---|
| Systems | SpeedLines (`spike` streaks, 125 a second on a circle of radius 35), Electricity (`hit1-atlas` sparks, 125, radius 30), ElectricityHeal (`armor-bar-shield`, 8, radius 10 x 2 wide), Burning (`fire2_6x3` flames, 50, radius 21, inwards); the roulette's `RouletteBg/UIParticle` (lobby lights), `Rays` (the glow behind the wheel), `RouletteAnchor/UIParticle` (the picker's hit and sparks) and `WinFx` (with its sub-emitter) | the same modules through the abilities' particle port (`particles.rs`) **1:1** |
| Size and place | `autoScaling` always answers true (`UIParticle.cs:164-168`): the node's saved scale is undone each frame, so `m_Scale3D` (50; the roulette's 9 and 10) is canvas pixels per particle unit, about the node's pivot | **1:1** |
| View | an orthographic bake camera along the canvas's normal on an overlay canvas (`GetBakeCamera`) | the particles' quads seen from straight ahead **1:1** |
| Order | a child graphic of its node: over the effect's `Background`, the hotbars and the bars (`WebProV1` comes before `HUDEffects`), under the kill feed and the crosshair | each particle is a UI node under the `UIParticle`'s (a pool, about 60 at most on the HUD) **1:1** |
| Blending | UI/Default (alpha), UI/Additive | premultiplied, additive by leaving the alpha 0; in linear light, like the port's whole UI, where the original blends in gamma space **(inferred** to look close**)** |
| Play and stop | `HUDEffect.SetEffectState`: `ParticleSystem.Play` / `Stop`, the clips switch the node on and off (`playOnAwake` starts over); `prewarm` systems have run their `duration` when they appear | **1:1**. `UIParticle` drives a stopped system with `Simulate`; that no new particle is born in the 1/6 s end clip is **(inferred)** |
| The wheel's ticks | each `FireEvent` of the spin's clip calls `UIParticle.Play`, which restarts the hit and its sparks | **1:1** (`UiParticles::restart`) |

Not drawn: the jackpot segments' `JackpotFx` (the port's wheel has no jackpot) and the `UIParticle`s of other
screens (result screens' winner sparks and rays, the Clash screen, claimable quests, the pass's and the rank road's
special items, loot box cards). Tests: `ui::particles::tests::a_particles_quad_lands_on_the_canvas`, the script's `--test`.

**Damage vignette** (`VignetteManager`, `DirectionalIndicatorManager/DamageVignette` #2685, converted as the screen
`damage_vignette`): damage to me from a player lights the eight images around the screen towards the attacker,
`InverseLerp(45, 0, |angle - i x 45|)` per image (`ActivateDamageVignette`, `DEC/VignetteManager.cs:33-51`; the
angle from `DirectionalIndicator.LookAtTarget`), then each fades by `Lerp(a, 0, dt x 3)` a frame. 1:1; hidden with the
HUD **(inferred: its canvas is under `MainCanvas`)**. Tests: `effects_play_stop_and_time_out`,
`the_damage_vignette_points_at_the_damage`.

### 20.4 The match end: transition and slow motion (switch `transitions`)

`GameManager.EndGame` (`Assets/Scripts/GameManager.cs:464-470`): on a win, or a loss in a mode with
`ShowDefeatAnimationUponLoss`, `ShowEndGameScreen` → `ResultScreenManager.DisplayResultsCoroutine`
(`DEC/ResultScreenManager.cs:476-500`): `PlaySlowMotionEffect`, and (not in Clash) the `MatchWinTransition` /
`MatchDefeatTransition` trigger of `ResultsScreen.controller` (`WinFx` 2.88 s, `DefeatFx` 2.17 s), the animator at
speed `length / (2 x 1.5)` for the first 1.5 s (`_transitionDurationInSeconds`), then 1; otherwise the slow motion
alone. The animator runs on unscaled time (`m_UpdateMode` 2). The "eliminated by" popup is `EliminatedPopup` (2.17 s)
on the same animator, once per death. A Clash round's end plays the slow motion alone (`ClashModeManager.cs:137-140`).

**Slow motion** (`SlowMotionCoroutine`, `:465-474`): `Time.timeScale = _slowMotionCurve(t / 1.5)` for 1.5 real
seconds (keys (0, 0.099), (0.803, 0.373), (1, 1)), then 1. Here `Time.timeScale` maps to the speed of Bevy's game
clock (`Time<Virtual>::set_relative_speed`, `matchui::slow_motion`, set before the clocks advance): everything drawn
from the game clock slows exactly as `Time.deltaTime` does there (the characters' animation, particles, the HUD's
animations, the camera's smoothing, the stick's turn: `InputCalculations.cs:93-94` multiplies it by `timeScale` once
more). **The sim does not slow**: `main::tick` divides the speed back out, so the match, the server and the 20 Hz
ticks keep real time (the server is authoritative); players drawn between ticks still move at their real speed.
Sounds keep their pitch (the original ties no `AudioSource.pitch` to the time scale outside the roulette). The
match's end is over by then in both, so nothing playable is affected. Tests: `matchui::tests` (the curve and the
transition speed).

### 20.5 Gamepad: menus, dead zone, glyphs, magnetic aim assist

See `client.md` "Input devices (Task 20)".
