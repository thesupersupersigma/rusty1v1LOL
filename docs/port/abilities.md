# Champions and abilities (Task 16)

The original's champions: 11 `ChampionData` assets (`EXP/Resources/Champions.asset`), each with one active ability, a
passive from champion level 3 and an empty ultimate slot; 26 `Ability` assets (24 in the `Abilities.asset` registry,
Poseidon's two outside it). Map: `docs/map/combat.md` §3.6 (every number), code
`DEC/Justplay/Gameplay/Abilities/` (`DEC` = `ignored/decompiled/1v1`). Data here: `data/original/abilities.ron`
(datagen from `ignored/re/combat/abilities.csv`, `ability_levels.csv`, `champions.csv`), every value keyed by its C#
field name per champion level 0..10 (`AbilityDef::value(level, key)`).

## 1. Where abilities apply

**Every human player has a champion in every mode** (`PlayerChampion.Awake`, `DEC/PlayerChampion.cs:18-30`): the
`ChampionID` player property, or `GameProperties.DefaultChampion` = `lol.1v1.champions.quick` when empty. Nothing in
`ModeInfo` turns abilities off; only LOL Ball switches them off while a player holds the ball
(`LOLBallManager.cs:146-149`: `CanUseAbilities = false`, passives off). Bots never get one (`!_player.IsBot`). Modes
only scale the cooldowns (`ModeInfo.AbilityCooldownMultiplier`: 0.1 in WeaponTest, 1 elsewhere) and the unused
ultimate charge (`UltimateChargeRate`).

Here: the room gives every joining player the champion of their `Hello` (protocol 9; unknown or empty = Quick) with
`World::set_champion`, offline (the in-process room) and online alike. `simcli` scenarios and sim tests that add a
player without a champion run exactly as before (no ability state, same hashes).

## 2. Champion level: 10 for everyone (decision)

The original's level came from shards and coins (`UserChampions.UpgradeChampion`, `ChampionUpgradeCosts`): shards
from gacha boxes and the battle pass, whose contents are remote config, and coins that were also sold. None of that is
on disk as earned progression, so (brainstorm 1.26: all cosmetics and champions unlocked, nothing locked) **every
champion is unlocked at level 10** (`abilities::DEFAULT_LEVEL`), the level `PartyInfo.CustomChampionLevel` gives
every player of a friendly battle (`DEC/PartyInfo.cs:136`). A client never sends a level; the server sets it. One
constant to change if an earned level system comes (Task 17).

Consequence: every passive is on (level >= 3), and cooldowns, ranges and the like are their level-10 values.

## 3. The core (`crates/sim/src/abilities/mod.rs`)

| Original | Here |
|---|---|
| `PlayerChampion.SetupChampion` → `PlayerAbilities.SetupAbilities`: active into the first empty of 2 slots (level >= 0), passive (level >= 3), ultimate (none assigned) | `World::set_champion(id, champion, level)` → `Kit` |
| `PlayerAbilitySlot`: `CurrentStock`/`MaxStock` (`IStockAbility`: Dash `MaxStock`, Leap `MaxStocks`, Royal Decree `MaxStock` 2), `CurrentCooldown`, `CurrentReuseDelay`, `IsActivated` | `Slot { stock, max_stock, cooldown, reuse, activated, ends }` (seconds, counted with `cfg.dt` like `Time.deltaTime`) |
| `HandleInputs`: `Ability1` (52, Q) → slot 0, `Ability2` (54, T) → slot 1, when `IsMine && CanAct && CanUseAbilities` | `PlayerInput::ability: Option<u8>`; the step drops the presses of players who cannot act (match not running, frozen, downed) |
| `CanPerformActiveAbility`: `CanAct && !IsFrozen` and `CanBePerformed` (a stock, no reuse delay, not activated, ultimate charged) and the ability's own `CanBePerformed` | `abilities::can_perform` → the family's `can_perform` |
| `PerformActiveAbilityRPC`: `ActiveAbilityUsed`, `ability.Perform`, `ActivateAbility` (reuse delay when `MaxStock > 1`), then unless `IPersistentAbility`: `ApplyCooldown` + `DeactivateAbility`, after `GetDuration` for an `IDurationAbility` | `perform` → the family's `perform`; `Slot::ends` = the tick the duration ends; `finish` |
| `ApplyCooldown`: a full slot starts `GetCooldown(level) * AbilityCooldownMultiplier`; a stock goes. `Update`: full → cooldown 0, else `ReduceCooldown(dt)` (at <= 0 a stock back, cooldown full again); reuse delay counts down | `apply_cooldown`, `update_slots`, `reduce_cooldown` |
| `CancelActiveAbilityRPC`: the slot's token cancels the pending cooldown and deactivation; `ICancelableAbility.Cancel` | `cancel` → the family's `cancel` |
| `OnDiveStateChanged(true)`: every slot `ResetCooldown` | `after_step` on a `DiveChanged` to a dive |
| A respawn instantiates a new `PlayerController`: fresh slots | `on_spawn` (from `reset_avatar`) |
| `ChannelAbility(duration, playAnimation)`: `IsChannellingAbility` (no shooting, aiming, reloading: `WeaponsController.cs:392, 1050`; no building: `PlayerBuildingManager.cs:264`), weapons hidden, IK off, `PowerUp` bool | `abilities::channel`; the step masks those inputs; `Kit::power_up` for the animator |
| `PlayerStatusEffects` (`AddStatusEffect` with `AddAsNewEffect` / `RefreshDuration` / `CancelApplication` / `Stackable`; durations tick; all removed on death) | `Status`, `add_status(.., Reapply)`, `remove_status`, `tick_statuses`, `on_death` |
| `ApplySpeedMultiplier(pct)`: `generalSpeedMultiplier *= 1 + pct/100`, scaling the speeds like the weapon's `channelSpeedMultiplier` (`vThirdPersonController.cs:243-276`) | `StatusKind::Speed` → `player::Mods::speed`, multiplied into `Avatar::speed_mult` |
| `PlayerHealth.DefenceMultiplier`, `PlayerController.OffenceMultiplier`, multiplied in by statuses and passives | `StatusKind::Defence` / `Offence` → `damage_mult`; used in weapon hits (`CalculateDamageResult`), weapon and prop blasts, and ability hits |
| `IDamageModifier.GetBonusFromDamageModifiers` (Ambush), added to the rounded weapon damage (`CalculateHitResult`) | `damage_bonus` → the families |
| `PlayerHealth.SetPlayerImmunity` | `StatusKind::Immune` (`World::damage` ignores the hit) |
| `CombatHelper.CalculateAbilityDamage`: `ceil((PowerScore * 0.4 + 200) * multiplier)` | `ability_damage` (power score: the champion's, 0 for all 11) |
| `ProcessHitDamage(attacker, ability, hitInfo, multiplier)`: `+ ability damage`, `x DefenceMultiplier`, `x OffenceMultiplier` (not on oneself), `TakeHit(..., (int)damage)`; `ShouldProcessHit` with `CanHitAllies`/`CanDamageSelf` (false for every ability) | `hit_player` (`DamageCause::Ability`, `AbilityEvent::Hit`) |
| `ExplosionProcessor.ApplyDamage` with an ability id: players `ProcessHitDamage(ability, DamageToPlayers)`, builds `DamageToBuildings` flat; the shared knockback | `projectile::Blast::Ability`, `abilities::explode`, `explosion_data` |

Movement changes go through `player::Mods` (speed, gravity, rooted, a forced velocity), built each step by
`abilities::mods` from the statuses and the families. With no champion every hook returns at once and every
multiplier is exactly 1, so nothing else changes.

**Networking.** The server is the authority: a press is an input; the slots, statuses and the families' state are in
`WorldState::abilities` (hashed, sent whole in the snapshot's `Ext` when it changed), so clients predict them like
the rest. The original's `PhotonNetwork.Time`-synced durations (`GetNetworkSyncedAbilityDuration`) become ticks.

**Events.** `SimEvent::Ability { player, what }`: `Used`, `Failed`, `Cooldown`, `Ended`, `Cancelled`, `Hit`, `Status`,
`Passive`, and each family's own (`mobility::Event`...), for the client's effects, sounds and animations.

**Combust's blast (flag).** `ExplosionProcessor.ApplyDamage` passes `ExplosionData.DamageToPlayers` (40) straight as
the multiplier of `CalculateAbilityDamage`: `ceil(200 * 40)` = 8000 damage, a kill (`DEC/Justplay/Explosions/
ExplosionProcessor.cs:99-105`); `CombustAbility.GetDamageMultiplier` scales the same field by 0.01 but only feeds the
ultimate charge. The port follows the code.

## 4. Families (Part B)

| File | Abilities |
|---|---|
| `abilities/mobility.rs` | Dash (Quick) + On The Run, Leap (Violet) + Death From Above, Bat Swarm (Fang) + The Thirst, Shadow Clone (Shadow) + Ambush, Sprint and Slice (unused) |
| `abilities/offence.rs` | Combust (Pyro) + Inescapable Heat, Electro Orb (Electro) + Conductivity, Dragon's Grasp (Jade Dragon) + Spiritual Presence, Aqua Cannon (Poseidon) + Ocean's Fury, Electrostorm and Smoke Cloud (unused) |
| `abilities/defence.rs` | Barrier Shockwave (Sentinel) + Protective Armor, Royal Decree (Caesar) + City Of Gold, Snowball (Frosty) + Frosty Recovery |

Each family's section below says, per ability, what is 1:1, what is **(inferred)** and what is missing.

Tests: `cargo test -p rusty1v1-sim --test abilities` (the core: slots, stocks, reuse delay, duration, respawn and dive
resets, ability damage and multipliers, speed statuses, the channel, determinism and restore).

## 5. Champions UI and client hooks (B4)

What a player sees of champions outside the sim: `crates/client/src/champions.rs` (the screens), `hud.rs` (the
ability slot, the kill feed), `animator.rs` / `character.rs` (the Abilities layer), `cli.rs` (`--champion`), the
profile and the backend (`champion`, `champion_skins`). Code: `DEC/Justplay/Champions/UI/*`, `DEC/UserChampions.cs`,
`DEC/PlayerChampionService.cs`, `DEC/PlayerSkinService.cs`, `DEC/ServerSkinsEntry.cs`,
`DEC/Justplay/Gameplay/Abilities/UI/AbilitySlotUI.cs`, `DEC/KillFeedItem.cs`.

### 5.1 The screens (converted, `ui.ron`)

`datagen` converts `ChampionSelectionScreen` #110830 (`champion_selection`, its 12 pre-built cards kept: the screen
fills them by index), `ChampionOverviewScreen` #17096 (`champion_overview`, without `LoadoutPlayer` #129905: stats
and weapon / armor slots, loadouts are off), its background `OverviewScreenBackground` #38041 (without the four
seasonal backgrounds), `ChampionAbilitiesDetailsScreen` #61991 (without its `LoadoutPlayer` #50234) and
`AbilitiesDetailsScreenBackground` #21864. `ui.ron` also gets `ability_icons` (every `* UX.asset`'s `ID` → `Icon`
sprite) and those sprites. `ui_assets.py` adds each ability's `DisplayName` / `DescriptionFormat` and each
champion's `UpgradeTexts` to `texts_en.ron` (texts stay out of git). Menu flags (`_menuScreens`, ScreenName 33, 34,
35): navigation, Back, Home, no settings button, as the locker.

| Original | Here | |
|---|---|---|
| `ChampionsLobbyButton` → `ChampionSelection` (`OnClickScreenSwitcher` 34) | the lobby's left side shows only it; no new / level-up badges (nothing new, nothing to upgrade) | 1:1; shown offline too **(inferred)**: the original shows it only with a `ServerUser`, here the local profile stands in (as for the locker) |
| `ChampionSelectionScreen.OnEnable`: "Champions {owned}/{all}", `ChampionCard.Init` per champion, the rest hidden, featured banner | "Champions 11/11"; each card: name, "Lvl. n", the level segments (`i < n`), the default skin's thumbnail, the tick on the champion played, `MaxLevelState` at level 10; no shard bar, upgrade badge, "find in" or new badge; banner hidden (remote config) | 1:1 (n = `abilities::DEFAULT_LEVEL`); no shard bar: no shards exist here; order = `abilities.ron` (by asset name) **(inferred)**: the original's is the backend's product order; card colour stays the scene's (rarity is backend data) |
| `ChampionOverviewScreen` | name (both headers), "Lvl. n" and segments, active and passive (`ChampionAbilityDisplay`: name, "Active" / "Passive", icon, the lock and "Unlocks at level 3" below the passive's level), Select / Selected, arrows (`BrowseToChampionByOffset`, wrapping), the skin button (current and next skin) and the skins panel, the character in the shown skin; `DetailsPanel` opens the abilities screen | 1:1; the special header for Mythic skins **(inferred)**: `SkinType` is backend data; the character's camera is the locker preview's **(inferred)**, the original's is placed at run time |
| `ChampionUpgradeUI.RefreshDisplay` | `MaxedButton` ("You've reached Max Level") at level 10; no level-up badge, shard bar, upgrade, unlock or "find in" button | the original turns on `UpgradeButonInactive` (owned, not upgradable) with a coin price, and below level 10 the shard bar: left out, nothing can be bought or earned here |
| `TryButton` (not owned) | hidden | everything is owned |
| `ChampionSkinsDisplay` / `ChampionSkinItem` | the champion's skins (thumbnail, rarity colour, name, never locked); a click previews it on the character and in the header; closing the panel (the darkener), the arrows, the details or leaving equips it (`EquipSelectedSkin`) | 1:1; the darkener has no `ButtonBehaviourOnAction`, so the port makes it clickable |
| `ChampionAbilitiesInfoScreen` | the info line, both abilities with description (`GetDescription(level)`) and "Cooldown: n" for the active, the 10 upgrade cards (long text, the upgraded ability's icon, "Lvl. n", filled up to the level, locked above it) | 1:1 |
| `ChampionsNavigationBar` (selection, overview, the locker) | Champions, Overview (`ShowEquippedChampionOverview`), Locker; the current one active | Loadout tab hidden (loadouts are off); the locker now shows the bar too |
| `SeenContentManager` new badges, `PressOnPlayIndicator` tutorials, analytics | not ported | no seen-content store, no tutorials |

The menu screens show the level everyone plays at (`abilities::DEFAULT_LEVEL`, `champions::LEVEL`; never a
hard-coded one): out of a match there is no kit to read. In a match
the HUD reads the kit (`Kit::level`) for cooldowns and durations.

Layout fixes the conversion cannot express (`champions::prepare`): the selection's list is centred at its preferred
1100 width with the grid's three fixed columns (the layout gave it its minimum width at the left, and the scaled
cells' rounding wrapped the third), its `Background` covers the screen at 2:1 (`AspectRatioFitter` Envelope
Parent), the skins panel's darkener is made clickable, and the upgrade cards' icons (no sprite in the scene, so
drawn white) get an image.

Texts the C# formats (`"Lvl. {0}"`, `"Cooldown: {0}"`, `"Champions {0}/{1}"`, `Ability.Type`) are the decompiled
defaults without their TMP size and colour tags (not drawn, `ui.md` §8.2); the scene's values differ only in those
tags. Champion names are the asset names **(inferred)**: `ChampionProductData.DisplayName` is backend data.

### 5.2 Skins per champion (inferred)

`ChampionProductData.Skins` and `DefaultSkin` are remote config (`combat.md` §3.6). On disk: the five packs named
after a champion (`lol.1v1.playerskins.pack.<champion>.<variant>`: Quick 10, Violet 3, Fang 2, Poseidon 2, Sentinel 1)
and six numbered Mythic skins whose names carry a champion's internal name, the one its ability icons use
(`Midas_Active_0` is Royal Decree's icon, `Voltage_*` Electro Orb's, `Blaze_*` Combust's, `Ryujin_*` Dragon's
Grasp's, `Shadow_*` Shadow Clone's, `Frost_*` Snowball's) and four of their packs' animators too (`MidasAnimator`,
`VoltageAnimator`, `ShadowAnimator`, `FrostAnimator`): 65 Leader (Midas) → Caesar, 66 Cyborg Ninja (Voltage) →
Electro, 67 Rock Golem (Blaze) → Pyro, 68 Samurai Warrior (Ryujin) → Jade Dragon, 69 Ninja (Shadow) → Shadow, 293
Snowman (Frost) → Frosty; exactly the six champions no other skin is named after (`champions::NUMBERED`). A
champion's default skin is its `.default` skin, else its only one. `Default` and the two zombies belong to no
champion. Order: `GetSkinsOrdered` (owned, available, rarity: Mythic first, else `skins.ron`'s).

**Equipping** (`PlayerChampionService.SelectChampion`, `PlayerSkinService.EquipSkin`, `ServerSkinsEntry`): Select
sets `Profile::champion`, and the character then wears that champion's skin (`EquippedChampionSkin` =
`GetEquippedChampionSkin(champion)`: its equipped skin, else its default); a skin equipped in a champion's panel is
kept for that champion (`Profile::champion_skins`) and worn at once when that champion is the one played. **Every
skin stays wearable from the locker** (its Skins category, `ui.md` §8.3), with any champion: the original's
`PlayerSkinManager.IsInvalidChampionSkin` (a champion wears only its own skins, else its default) is not ported
(brainstorm 1.26: nothing locked).

**Stored**: the local profile, and signed in the server's (`Cosmetics::champion`, `champion_skins`, `PUT
/me/profile` and the import, like the skin and pickaxe; `backend.md` §5); the backend checks the champion ids
against `abilities.ron` and the skins against `skins.ron` (unknown → 400).

### 5.3 Before a match, and mode select

The champion is chosen on these screens before queueing (the lobby's button, Select); Play sends it in the `Hello`
(`--champion` first, else the profile's). Mode select has nothing champion-specific: `ModeInfo` has only
`AbilityCooldownMultiplier` (0.1 in WeaponTest, 1 elsewhere, ported by the core) and `UltimateChargeRate` (no
ultimates); `ChangeModeButton`, `ModeUI`, `ModesMenuSettings` and the mode select screens never read a champion.
Champions appear elsewhere only in quests (`ChallengeConditionType.WithChampion`, `Challenge.cs:145-180`),
progression events (`ProgressionEventConditionType.Champion`) and friendly battles' `CustomChampionLevel`.

### 5.4 The HUD ability slot (`AbilitySlotUI`)

`WebProV1/Abilities/AbilitiesParent/Slot1` (`_slotIndex` 0, `Ability1`); `UltimateSlotUI` stays hidden (no
ultimates). Shown with a champion (`_hideIfEmpty`). Read each frame from `abilities::kit`:

| Original | Here |
|---|---|
| `LoadAbilityIcon`: `AbilityUXData.Icon` | the `ability_icons` sprite in `Container/Image` (disabled in the scene, so drawn as a fitted child) |
| animator `OnCooldown` (= `IsOnCooldown`, no stock) → `AbilitySlotOnCooldown` (`CooldownFrame` on) | `CooldownFrame` while `stock == 0` |
| `CooldownCountdown`: `CeilToInt(CurrentCooldown)`, fill `CurrentCooldown / maxValue` (the cooldown when it started) | the same; `maxValue` = the slot's cooldown when it was first seen with no stock |
| `IsActivated` → `AbilitySlotActivated` (`Activated` on), not while on cooldown (Any State order) | the same, from `Slot::activated` |
| `HandleDurationAbility`: `1 - passed / GetDuration` | from `Slot::ends` and the class's duration key |
| `UpdateAbilityStockUI` (`MaxStock > 1`): the stock, the ring `1 - CurrentCooldown / GetCooldown` while one is missing | the same |
| `AbilityUsed` trigger → `AbilitySlotUsed` (the outline to 1.33 and fading out over 0.33 s) | on `AbilityEvent::Used` (linear) |
| `ActionDisplay` of action 52 | `Keymap::label(Ability(0))`: the player's binding (Q by default) |
| `ActiveAbilityFailed` | nothing: no UI subscribes to it in the original (`PlayerAbilities.cs:45, 146, 316` only) |

**Shortcut:** the cooldown, duration and stock images are radial fills (Radial 360 from the top); here they drop
from the top (a radial fill needs its own UI material).

### 5.5 The Abilities animator layer

`animator::LAYERS` runs "Abilities" (override, full-body mask, weight 1; in the Bevy graph between UpperBody and
the layers above, Unity's layer 2). Parameters: `PowerUp` = `Kit::power_up` while channelling
(`ChannelAbility(.., playAnimation: true)`, Bat Swarm's), `AquaCannon` = an Aqua Cannon slot activated
(`AquaCannonBehaviour.cs:136, 190`), and on `AbilityEvent::Used` the trigger of the ability's class, set at once as
each `Perform` does (`animator::ability_trigger`):

| Ability | Trigger | Source |
|---|---|---|
| Dragon's Grasp | `DragonsGrasp` | `DragonsGraspBehaviour.cs:102` (`AnimationID`) |
| Electro Orb | `FireOrb` | `ElectroOrbAbility.cs:76` (`FireProjectileAnimation`) |
| Royal Decree | `Charge` | `RoyalDecreeBehaviour.cs:46` (`SummonAnimation`) |
| Combust | `Combust` | `CombustBehaviour.cs:84` (`AppearAnimationID`) |
| Barrier Shockwave | `BarrierAppear` | `BarrierShockwaveBehaviour.cs:108` |

Never set: `Dash` / `Slice` (bools named by UX assets: Dash's name is empty, Slice has no UX asset), `Visor` (the
unshipped Lock-On Visor ultimate), `ThrowBall` (LOL Ball's `LOLBallHandBall`, not an ability). The other abilities'
behaviours set no animator parameter. The families' own reports may add timing; the master reconciles.

### 5.6 The kill feed

`DamageCause::Ability` with a killer shows the ability's icon (`KillFeedItem.SetIconByDamageSource`:
`Abilities.TryGetAbility(id)` → `AbilityUXData.Icon`), unturned; an unregistered ability (Aqua Cannon, Ocean's Fury)
is not found there, so the default icon (`hud::ability_feed_icon`).

### 5.7 `--champion`

`--champion <id>` natively, `&champion=` in the page URL: an id, an id without `lol.1v1.champions.` (`violet`,
`tron`) or a name (`"Jade Dragon"`); unknown stops the boot with the list (as `--skin`). It plays over the profile's
choice (the menus' Play too, `MatchSetup::cli_champion`) without changing it. The same fix applies to `--skin`:
the menus' Play took the skin the profile had at launch (`MatchSetup::skin`) over the locker's later choice; now
only a `--skin` overrides the profile (`MatchSetup::cli_skin`).

### 5.8 Screenshots (`ignored/screenshots/task16/champions/`)

`01_lobby_champion_button` (the lobby with the champion button), `02_selection` (the 11 cards, 3 columns, Quick
ticked), `03_overview_violet` (Violet: name, Lvl. 10 (taken with the base's level 10), Leap and Death From Above, Select, max level, the skin button),
`04_overview_skins` (the skins panel, Dark Violet picked: on the character and in the header), `05_abilities` (Quick:
both abilities with descriptions and "Cooldown: 5", the upgrade cards with their icons), `06_lobby_after_select`
(Violet selected: the lobby wears Dark Violet), `07_locker_tabs` (the locker's champion tabs), `08_hud_ready` (Pyro's
Combust slot with its icon and Q), `09_hud_combust_pose` (the `Combust` trigger's CombustAppear pose, the slot
activated with its duration frame), `10_hud_cooldown` (the cooldown frame and seconds). Menus with `--auto` and a
`--server` on 127.0.0.1 with nothing listening (the local profile); the HUD from an offline `--script` (Pyro presses
the ability at tick 91).

