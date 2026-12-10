# How the original's online rating and matchmaking worked (Task 16, A1)

Super's decision (2026-12-10, brainstorm 1.29): don't invent an Elo blindly; find out how 1v1.LOL actually rated and
matched players, then build that. This page gathers every clue: the client's code (the only primary source: the
server side, JustPlay's Firebase functions, is not on disk) and public sources. Section 4 is the reconstruction, with
each point marked **certain** (cited), **implied** or **(inferred)**. Section 5 is what the port does.
`DEC` = `ignored/decompiled/1v1`.

## 1. Everything the client sent or read about rating

| Number | Where it lives | Written by | Read by |
|---|---|---|---|
| **Trophies** = rank road season XP (`UserRankRoadSeason.XP`) | the account (`ServerUser` rank road season), Photon player property `RankXP` | the client after each counted match from `RankXPGainPerGameModeData` (remote: `rank_*` XP by placement, our `progression.ron`; backend.md §9.1) | the lobby bar and trophy road; **the Photon matchmaking rating** (below); the Unity Matchmaker ticket |
| **MMR** (`Player.MMR`) | Photon player property | `MatchmakingUtils.CalculateMMR(trophies, powerScore)` = `power_score_weight * PowerScore + trophy_count_weight * trophies` (`DEC/Justplay/Utils/MatchmakingUtils.cs`), 0 without the remote `MatchmakingSettings`; set at login (`DEC/Assets/Scripts/Network/Connector.cs:394`) | `GameModeConnector.GetUserRating` when the remote gameplay settings are there (`DEC/Assets/Scripts/GameModeConnector.cs:270-278`); the Unity Matchmaker ticket; analytics (`GameManager.cs:748, 782`) |
| **Elo** (`GeneralData.Elo`, default `MmrHelper.DEFAULT_ELO` 1000) | the account; Photon property `Elo` | **JustPlay's server**, answering `rating/updateMMR` (guests: `rating/guestMMR` with their stored values) after each counted match (`DEC/MmrHelper.cs:22-44`, `DEC/FirebaseAPI.cs:1688-1717`, `ApiUrls.MMR`) | the Unity Matchmaker ticket's per-player `customData` only (`DEC/Justplay/Matchmaking/MatchmakerPlayer.cs`) |
| **OpenSkill** (`GeneralData.OpenSkillModel { Ranking, RatingData { mu 25, sigma 8.333333 } }`, `DEC/OpenSkillModel.cs`, `DEC/OpenSkillRatingData.cs`) | the account; Photon property `OpenSkill` (= `Ranking`) | the same `rating/updateMMR` answer (`PlayerMMR { Elo, OpenskillModel }`) | the Unity Matchmaker ticket's `customData` only |
| **Legacy rating per `RankType`** (`CustomRating`, `BoxRating`, `DuosRating`, `DEC/GeneralDataModel.cs:43-105`) | the account | the client: `RatingSettings.GetRatingChange` (`Resources/RatingSettings.asset`: +8/0 at 0 down to +3/-12 from 1200) in `GameManager.UpdateGameFinishedStats` | only its change, shown as the result boards' trophies (`FFALeaderboardManager.cs:33`) |
| `PowerScore` | Photon property, `powerScore` room property of rated rooms | the client: equipped items + champion (`Equipment.PowerScore`) | `CalculateMMR`; the rated room's `powerScore` lobby property (sent, never filtered on) |

What `rating/updateMMR` receives (`MmrHelper.UpdateMMR`, called from `GameManager.PostGameUpdates` only when
`ModeInfo.ShouldUpdateProgressAndStats`, `GameManager.cs:855-880`):
- `strongerPlayer`, `weakerPlayer`: the Firebase ids of the players just **above and below the caller by kills**
  (`playersInfo` ordered by `KillCount` descending; players without a Firebase id, bots and signed-out guests, are left
  out). With neither, the client sends nothing (`return false`).
- `teams`: the players grouped by placement (`EndGamePlayersSelector.SortAndGroupPlayers`), best first, as Firebase ids.
- guests: their stored `PlayerMMR` (`PlayerPrefs` `UserMMR`).
The answer is the caller's new `PlayerMMR`, stored on the account (or `PlayerPrefs`) and in the Photon properties.

## 2. Photon matchmaking (`GameModeConnector`, `PartyGameConnector`, `ConnectionProperties`)

* One SQL lobby, `1v1Lobby` (`1v1Lobby_Mobile` for mobile without crossplay). Rooms carry `C0` = the mode's name in
  the lobby; a rated room also `C1`/`C2` (its rating window) and `powerScore` (`CreateRatedRoomOptions`).
* `ShouldUseRank` (`GameModeConnector.cs:419-430`): competitive modes always; `MatchmakingType == PhotonRanked` modes
  when `PhotonNetwork.CountOfPlayers >= ModeInfo.LowPopulation`; otherwise none (first come).
* Join: `JoinRandomRoom` with the expected property `C0 = mode` and, when rated, the SQL filter
  `rating >= C1 AND rating <= C2 AND C0 = 'mode'` (`ConnectionProperties.GetRankedSqlFilter`), `FillRoom`; failing
  that, create a room. The rating: `GetUserRating` = trophies, or `CalculateMMR(trophies, powerScore)` with the remote
  gameplay settings; parties (`PartyGameConnector.GetUserRating`) always the leader's raw trophies.
* A rated room's window starts at `[r - InitialRange, r + InitialRange]` (`ModeInfo.GetRoomInitialRangeToUseByPlayerRating`)
  and its master widens it every `RangeIncreaseTime` s by `cycle * GetRatingRangeIncrement()` (x `HardIncreaseFactor`
  after `MaxWaitTimeBeforeHardIncrease`), `GameModeConnector.cs:227-268`.
* `GetMaxRealPlayers(rating)` and bot difficulty by rating (`ModeInfoOverrideByRating`) come from remote overrides.

Remote-config keys that touch rating or matchmaking (none of their values is on disk):
`MatchmakingRemoteSettings` (`trophy_count_weight`, `power_score_weight`, master-client prioritising settings),
`MatchmakerSettings` (`unity_matchmaker_enabled`, `is_region_limited`, `matchmaking_regions`), `ModeInfoOverrides`
(`MatchmakingType`, `ShouldPerformMatchmakingInGame`, `OverridenLowPopulation`, `RoomRangeBasePopulation`,
`OverridenInitialRange`, `OverridenRangeIncreaseFactor`, `ShouldUseBotsWithPhotonMatchmaking`,
`ShouldUseFixedMatchmakingGroupRanges`, `FixedMatchmakingGroupRangesByRating`, `ModeInfoOverrideByPlayerRating`
{`MinRating`, `BotDifficulty`, `MinBots`, `InitialRangeOverride`, `MaxInitialRange`}), `RankXPGainPerGameModeData`.

## 3. The Unity Matchmaker (11 competitive modes)

Used only when `Matchmaker.IsEnabled` (`DEC/Justplay/Matchmaking/Matchmaker.cs:57-71`): the remote
`unity_matchmaker_enabled`, optionally limited to listed regions, **and** the mode's `MatchmakingType ==
UnityMatchmaker`. The ticket (`GetTicket`): queue = the mode's name with `-` for `_`; attributes `{ Lobby: "Web" |
"Mobile", Trophies, MMR, GameVersion, Region, InputMethod }`, for a party the members' **average** MMR and trophies;
per player `customData { Elo, Openskill, Trophies, MMR, Region, GameVersion, Lobby, InputMethod }`. The matching rules
were configured on Unity's servers: not on disk.

## 4. Reconstruction

**Certain (the code above):**
1. Players saw trophies, the trophy road, the rank road and the trophies won or lost on the result board; never Elo,
   OpenSkill or MMR.
2. **Matchmaking matched by trophies** (times a remote weight, plus power score times another) through Photon's SQL
   lobby with widening windows, only for competitive modes, and `PhotonRanked` modes above `LowPopulation`; every other
   mode was first come, first served.
3. A hidden Elo and OpenSkill rating existed per account, updated by JustPlay's server after every counted match from
   the neighbours by kills and the placement groups. Nothing in the client reads them except the Unity Matchmaker
   ticket.
4. The Unity Matchmaker was a remote switch, region-limited, for the 11 `UnityMatchmaker` modes.

**Implied:**
5. The server ran **OpenSkill**: the defaults are the OpenSkill library's (`mu` 25, `sigma` 25/3 = 8.333333), `Ranking`
   defaults to 0 = `mu - 3 sigma` (the library's `ordinal`), and the request sends exactly what OpenSkill's `rate`
   takes: teams in placement order. The library's default model is Plackett-Luce.
6. The **Elo** update compared the player with its neighbours by kills: a loss to the one above, a win over the one
   below (why else send exactly those two).
7. Whatever the Unity Matchmaker's rules were, they could only use the ticket: trophies, MMR (trophies-based), region,
   version, platform, and the players' Elo/OpenSkill.

**(inferred):** the Elo's K (32, the classic value); OpenSkill's `beta` (`sigma0 / 2`) and `kappa` (0.0001), the
library defaults; updates computed from everyone's ratings before the match (the server got one request per player,
in no fixed order); `trophy_count_weight` 1 and `power_score_weight` 0 (Task 15; power score does not exist here); no
remote overrides (`OverridenInitialRange` etc. at the asset's defaults); the Unity Matchmaker switched off (the
default without remote config), so its modes use the Photon rules.

**Public sources** (Task 16 search, 2026-12-10; summaries only). Almost nothing about how rating worked:
- A guide (LDPlayer, 2024-02-20,
  https://www.ldplayer.net/blog/match-and-action-with-1v1-LOL-battle-royale-game.html) says trophies come from winning
  and lead along a Trophy Road with rewards; Showdown puts you with 15 others "randomly". It gives no thresholds and
  doesn't mention skill.
- Steam announcements for the game (app 2305790, https://steamcommunity.com/app/2305790/announcements/): champions
  arrived in 2024 (Sentinel in March, the "Champions Era" with abilities in April, Poseidon in 4.700 on 2024-06-17). No
  note mentions trophy, rank or matchmaking changes. The last update was 4.713 (2025-03-18). The servers closed on
  2025-11-03 (reported by Delisted Games and Game Rant; only their search snippets were read).
- An unofficial remake's site (1v1lolreloaded.com) says 1v1 Clash pairs players by skill and that trophies go up and
  down. It is the weakest source, about a different game, and gives no numbers.
- Nothing found: trophies per win or loss, rank tiers, a hidden MMR, region rules, season resets. Reddit, Fandom
  (paywalled to the fetcher), YouTube titles and archive.org (unreachable from the tool) gave nothing.
The client's own data (`RatingSettings.asset`, `progression.ron`'s XP by placement) remains the only source for the
numbers.

## 5. What the port does

| Part | Original | Here |
|---|---|---|
| Trophies, rank road, result-board changes | §1 | since Task 14 (`backend.md` §9.1) |
| Matchmaking by trophies, widening windows, first come below `LowPopulation` and in casual modes | §2 | since Task 15 (`backend.md` §9.5, `crates/protocol/src/lobby.rs`); confirmed by this research. Super's decision keeps first come in casual modes |
| Hidden Elo + OpenSkill per account, updated after every counted match | §1, §4.5-6 | **new** (`crates/backend/src/rating.rs`, migration `0401_ratings`): Elo against the neighbours by kills (K 32), OpenSkill Plackett-Luce over the placement groups, from everyone's ratings before the match; players with nobody above or below are not updated, players without an account are left out; written in `Backend::record`'s transaction by the game server only; never sent to a client (`Backend::mmr` is for the server) |
| Unity Matchmaker (party = average, `customData` Elo/OpenSkill) | §3 | not used (switched off without remote config); its modes use the Photon rules. When a matchmaker with those rules is wanted, the stored Elo/OpenSkill are ready for it |
| Remote overrides by rating (`MinBots`, bot difficulty, max players by rating, fixed group ranges) | §2 | not used (no values on disk) |
| Power score in the MMR | `power_score_weight` | none (no equipment power; every champion's power score is 0) |

Tests: `cargo test -p rusty1v1-backend rating` (Elo and Plackett-Luce worked by hand: a duel of two fresh players
moves `mu` 25 → 27.635220 / 22.364780, Elo ±16; teams of two; a lone player is not updated) and
`a_counted_match_moves_the_hidden_mmr` (through `Backend::record`: a custom game moves nothing, `FFA_Normal` does, no
endpoint shows it); Task 15's lobby tests stay as they were.
