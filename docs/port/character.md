# The player character: `PolyPlayer`

What the real character is made of, how the original animates it, and how it gets from the
Unity export into a GLB for the client (bake kit → one bake in the Unity editor →
`tools/charbake`). Short paths: `EXP/` =
`ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/`, `DEC/` =
`ignored/decompiled/1v1/`. Anything not read from code or data is marked **(inferred)**. The other 26
skins, which share this skeleton, are in [skins.md](skins.md).

## 1. Assets

### Which skin Practice uses

`EXP/Assets/Resources/GameProperties.asset` has one starting skin,
`lol.1v1.playerskins.pack.quick.default`. In `Resources/LocalProductsData.asset` that skin has body
`SM_Chr_Quick_01`, no head and the default label `Quick`, so nothing is loaded from Addressables:
the `QUICK` `SkinPack` built into the prefab is used (`DEC/PlayerSkinManager.cs` `ChangeSkin`).
The body's `PlayerSkinPart` lists two renderers: the skinned body and the face, a plain mesh on the
`Head` bone. When the skin is applied the Animator gets the pack's avatar
(`DEC/PlayerSkinManager.cs:424`) and controller. This `QUICK` skin is the default one of the 27
([skins.md](skins.md)).

### Asset list (paths under `EXP/Assets/`)

| What | Path | GUID | Notes |
|---|---|---|---|
| Prefab | `Resources/PolyPlayer.prefab` | `c59e8e91…` | Spawned by `PhotonNetwork.Instantiate("PolyPlayer")` (`docs/map/player.md` §6.2); root scale 0.95. `GameObject/PolyPlayer.prefab` is another bundle's copy with other asset references, used by `InfluencerPreviewPopup` |
| Skinned body | `Mesh/SM_Chr_Quick_01.asset` | `82c66894…` | 3991 vertices, 3242 triangles, 65 bones, 4 weights per vertex, bind poses; `m_IsReadable: 0` |
| Face | `Mesh/SM_Chr_QuickFace_01.asset` | `c1f6d5c0…` | 68 vertices, 88 triangles, static, child of `Head` at scale 2.54 |
| Avatar | `Avatar/QuickAvatar.asset` | `1345097a…` | Humanoid. Its bone paths start at `Root/`, so they are relative to the `QUICK` object. The prefab's `Avatar/CharactersAvatar_2.asset` is replaced at start |
| Materials | `Material/Quick.mat`, `Material/Quick face.mat` | `c1dc7cfa…`, `66954884…` | Toon shaders. The face is alpha blended (render queue 3000) |
| Textures | `Texture2D/Quick_Albedo.png`, `Quick_Specular.png`, `Quick_Face_Albedo.png` | | `_BaseMap` and `_SpecularColor2` of the body, `_BaseMap` of the face |
| Controller | `AnimatorController/PlayerAnimator.controller` | `f61835f4…` | On the prefab's Animator |
| Override | `AnimatorOverrideController/QuickAnimator.overrideController` | `dee398ef…` | The `QUICK` pack's controller; overrides no clip. `QuickMenu.overrideController` is menu only |
| Clips | `AnimationClip/*.anim` ×104 | | Every motion `PlayerAnimator` references (§3) |

### Skeleton and attach points

The skeleton is `QUICK/Root/Hips/…`: 104 transforms from `Root` down, 65 of them skin bones.
Positions and rotations below are local, in Unity space.

| Anchor | Path under `QUICK/Root/Hips/Spine_01/Spine_02/Spine_03/` | Local position; rotation (x, y, z, w) | Used by |
|---|---|---|---|
| Weapon hand | `Clavicle_R/Shoulder_R/Elbow_R/Hand_R/defaultHandler` | (0.035, 0.043, -0.019); (-0.4735, 0.4720, -0.4911, 0.5585) | Every weapon, parented with an identity local transform (`DEC/WeaponModel.cs:206`) |
| Off hand | `Clavicle_L/Shoulder_L/Elbow_L/Hand_L/LHandHolder` | (-0.065, -0.065, 0.041); (-0.6255, 0.6099, 0.2535, -0.4154) | The pickaxe changes hands between swings (`DEC/MeleeWeaponModel.cs:48-49`) |
| Back | `Spine_03` itself (`SkinPack.BackPos`) | | Jetpack (`DEC/PlayerJetpack.cs:78-80`) |
| Head collider | `Neck/Head/HeadCollider` | | Headshots |

Weapon models are separate assets ([assets.md](assets.md)).

## 2. Animator graph

`PlayerAnimator.controller`: 6 layers, 12 state machines, 81 states, 12 blend trees, 140
transitions, 47 parameters, 104 clips.

| # | Layer | Blending, weight | What it does |
|---|---|---|---|
| 0 | Base Layer | base (always 1) | Locomotion, airborne, downed |
| 1 | UpperBody | override, 1 | Weapon idle, aim and reload poses; drinking |
| 2 | Abilities | override, 1 | Champion abilities |
| 3 | Shot | additive, 1 | Shot kick per `WeaponId` |
| 4 | PickaxeLayer | override, 1 | Pickaxe swings |
| 5 | FullBodyOverride | override, 1 | Emotes and the revive pose |

* **Layer masks: recovered from the build** (Task 06; see "Animator masks" below). UpperBody
  animates only the head, arms and hands; Shot and PickaxeLayer the root, spine, head, arms and
  hands; the other layers are unmasked. AssetRipper lost them, the build has them:
  `data/original/animator.ron`.
* **Clips play in place.** The Animator applies root motion, but `OnAnimatorMove` only takes
  `animator.rootRotation` (`DEC/Invector/CharacterController/vThirdPersonAnimator.cs:114-129`;
  `useRootMotion = 0`).
* **Jumps are started from code,** not by a transition:
  `CrossFadeInFixedTime("Jump", 0.1)` below 1 m/s, else `("JumpMove", 0.2)`
  (`DEC/Invector/CharacterController/vThirdPersonController.cs:194-204`).
* **Emotes are started from code:** `animator.Play(MainAnimationName, 5, 0)`
  (`DEC/Justplay/Utils/EmoteUtils.cs:14`; layer from `Resources/EmotesData.asset`).
* **State behaviour:** both pickaxe swing states carry `MeleeSwingBehaviour`, which tells
  `WeaponsController` when a swing starts, passes 0.3 of its length and ends
  (`DEC/MeleeSwingBehaviour.cs:17-62`).
* **State tags:** `Crawling` is read by `DEC/PlayerRevive.cs:182`; no reader found for
  `HeadTrack` and `CustomAction`.
* **On top of the clips,** `DEC/PlayerIK.cs` `LateUpdate` turns the right upper arm and hand toward
  the aim point, pulls the left hand to the weapon's grip with IK and adds a per-state weapon
  rotation, steered by each weapon's `AnimationSettings` flags. Not the bake's job, and not ported
  yet (§9 "Gaps").

### Parameters and what drives them

Locomotion, pushed every frame by `vThirdPersonAnimator.UpdateAnimator` (lines below without a file
name are in `DEC/Invector/CharacterController/vThirdPersonAnimator.cs`; `Motor.cs` and
`Controller.cs` are its neighbours). Remote players run the same method on networked values
(`DEC/PlayerController.cs:885-893`; `docs/map/player.md` §2, §9).

| Parameter | Type (default) | Driven by |
|---|---|---|
| `InputVertical` | float | `:93`, motor `speed`, damp time 0.1 s. `speed` = forward input; +0.5 above 0.5 while sprinting, which is always on, so running forward is 1.5 (`Motor.cs:468-477`, `vThirdPersonInput.cs:124-127`); × channel and general multipliers (`Motor.cs:494-495`), ×1.5 gliding, ×1.2 diving (`:496-505`) |
| `InputHorizontal` | float | `:86-89`, only when strafing, damp time 0.1 s; motor `direction` = sideways input, same multipliers |
| `InputMagnitude` | float | `:90-92`, length of (`direction`, `speed`) clamped to 1.5 when sprinting, else 1; no damping |
| `IsStrafing` | bool | `:71`; the prefab's strafe-only locomotion keeps it true (`Motor.cs:329-331`) |
| `IsGrounded` | bool (1) | `:72`; ground check, `Motor.cs:746-760` |
| `IsCrouching` | bool | `:73`; toggled on the ground (`Controller.cs:105-117`) |
| `GroundDistance` | float | `:74`; sphere cast down, rounded to 1 cm (`Motor.cs:791-805`) |
| `VerticalVelocity` | float | `:82-84`, airborne only (`Motor.cs:755`). The controller never reads it |
| `IsDiving`, `IsGliding` | bool | `:77-78`, controllers with the dive parameters only (`:168-176`); `Motor.cs:767-789`. Diving only happens in drop volumes (`docs/map/player.md` §3.3) |
| `DivingStrength` | float | `:79`; follows the camera pitch (`Motor.cs:655`) |
| `IsCrawling` | bool | `:80`; set when downed (`Controller.cs:119-123`) |
| `RunSpeedMultiplier` | float (1) | `DEC/Justplay/Gameplay/Abilities/OnTheRunBehaviour.cs:73,84` (parameter name from the On The Run UX asset). Scales the Strafing Movement state's speed |
| `IsReviving` | bool | `DEC/PlayerRevive.cs:136-140` (RPC), which also hides the weapon |

Weapons, all in `DEC/WeaponsController.cs`. Trigger names come from each weapon asset's
`AnimationSettings`; unequipping resets all of them (`:1392-1396`).

| Parameter | Type | Driven by |
|---|---|---|
| `MovesetId` | float | `:445-453` (`FixedUpdate`): the weapon's `PlayerMovesetID` while the aim pose is on, else 0; damp time 0.1 s |
| `WeaponId` | float | `:1341` on equip, `ShootAnimationType`: 0 melee, 1 rifle, 2 shotgun; the Shot layer also has 3 (RPG) and 4 (kunai) (**1:1**, Task 18: `DEC/WeaponShotAnimationType.cs` Default, Rifle, Shotgun, RPG, Kunai) |
| `IdlePickaxe`, `IdlePistol`, `IdleRifle`, `IdleShotgun`, `IdleRPG`, `IdleKunai` | trigger | `:1340` on equip; `:425-436` when the aim pose ends, 1 s after the last shot or aim (`:34`); `:1203` after a channelled item |
| `AimingPistol`, `AimingRifle`, `AimingShotgun`, `AimingRPG` | trigger | `:2104` aim button (RPC); `:1247-1253` when firing from the hip |
| `ReloadPistol`, `ReloadRifle`, `ReloadShotgun`, `ReloadRPG` | trigger | `:2287-2288` |
| `Shoot` | trigger | `:1245-1246`, every shot (`ShootAnimationTrigger`) |
| `PickaxeHitTrigger` | trigger | Same lines: it is the pickaxes' `ShootAnimationTrigger` |
| `Drinking` | trigger | Potions' `ChannelAnimationTrigger`: `:1083` → `TriggerChannelAnimation` `:2262-2276` |
| `Unarmed` | trigger | `:1329` all weapons removed; `:1414` 0.1 s after unequipping with nothing else |
| `IsPickaxeHit` | bool | No setter found |

Emotes and champion abilities (`DEC/` paths; abilities are not in classic Practice):

| Parameter | Type | Driven by |
|---|---|---|
| `StopEmote` | trigger | `EmoteManager.cs:246`, after `StopEmote()`: moving (`Invector/CharacterController/vThirdPersonInput.cs:116`) or using a weapon (`WeaponsController.cs:1076`). Name from `EmotesData.asset`. `EmoteManager.cs:173` also sets a `LoopEmote` bool this controller does not have |
| `PowerUp` | bool | `Justplay/Gameplay/Abilities/PlayerAbilities.cs:243,257` while channelling |
| `Dash`, `Slice` | bool | `Justplay/Gameplay/Abilities/DashBehaviour.cs:73` sets the name in its UX asset; the only such asset in the export leaves it empty, and no other setter was found **(inferred unused)** |
| `DragonsGrasp`, `FireOrb`, `Charge`, `Combust`, `Visor`, `BarrierAppear` | trigger | `Justplay/Gameplay/Abilities/`: `DragonsGraspBehaviour.cs:102`, `ElectroOrbAbility.cs:76`, `RoyalDecreeBehaviour.cs:46`, `CombustBehaviour.cs:84`, `LockOnVisorUltimate.cs:27`, `BarrierShockwaveBehaviour.cs:108` |
| `AquaCannon` | bool | `Justplay/Gameplay/Abilities/AquaCannonBehaviour.cs:136,190` |
| `ThrowBall` | trigger | `Justplay/Gameplay/LOLBall/LOLBallHandBall.cs:37` |

### The Practice weapons

From `EXP/Assets/MonoBehaviour/<weapon>.asset` `AnimationSettings`.

| Weapon | `PlayerMovesetID` | `ShootAnimationType` | Idle / aim / reload triggers | Shoot trigger | Arm IK |
|---|---:|---:|---|---|---|
| Pickaxe | 0 | 0 | `IdlePickaxe` / – / – | `PickaxeHitTrigger` | no |
| Shotgun | 1 | 2 | `IdleShotgun` / `AimingShotgun` / `ReloadShotgun` | `Shoot` | yes |
| Assault rifle (and SCAR) | 1 | 1 | `IdleRifle` / `AimingRifle` / `ReloadRifle` | `Shoot` | yes |
| Sniper | 1 | 1 | `IdleShotgun` / `AimingShotgun` / `ReloadShotgun` | `Shoot` | yes |
| 9mm (loadout kit) | 1 | 2 | `IdlePistol` / `AimingPistol` / `ReloadPistol` | `Shoot` | yes |

### Layers, states and transitions

Notation: `→ State if conditions [exit time, duration]`; `exit` is in normalised clip time,
`s` is a fixed duration. `×2` is a blend-tree child's speed, `×-1` plays it backwards.

#### Layer 0: Base Layer (override, IK pass)

```
default state: Free Movement
Any state → Falling if !IsGrounded & GroundDistance > -0.2 & !IsDiving & !IsCrawling [0.1 s, not to self]
Any state → Diving if !IsGrounded & GroundDistance > -0.2 & IsDiving & !IsGliding [0.5 s, not to self]
Any state → Gliding if !IsGrounded & GroundDistance > -0.2 & !IsDiving & IsGliding [0.1 s]
On exit of Airborne → Locomotion (machine)
On exit of Locomotion → Airborne (machine)
[Airborne]  default: LandLow
  On exit of Landing → Exit
  [Landing]  default: LandLow
    LandLow (default, foot IK): Landed
        → Exit [exit 0.2, 0.25 s]
  [Jump]  default: JumpMove
    JumpMove (default): JumpMove
        → Falling [exit 0.6, 0.1 s]
    Jump: Jump
        → Falling [exit 0.6, 0.15 s]
  [Falling]  default: Falling
    Falling (default, tag CustomAction): Falling_0
        → LandLow if IsGrounded [0.1 s]
    Diving (tag CustomAction): 1D(DivingStrength)
        0: Falling
        1: DiveFast
        → LandLow if IsGrounded [0.1 s]
        → DiveToGlide if IsGliding [0.025 normalized]
    Gliding (tag CustomAction): Gliding
        → LandLow if IsGrounded [0.1 s]
    DiveToGlide: DiveToGlide
        → Gliding [exit 0.8, 0.2 normalized]
[Locomotion]  default: Free Movement
  Entry → Strafing Movement if IsStrafing & !IsCrouching
  On exit of Crawling → Strafing Movement
  Free Movement (default, tag HeadTrack, foot IK): 1D(InputVertical)
      0: IdleUnarmed
      0.5: WalkForward
      1: RunningUnarmed
      1.5: SprintUnarmed
      → Strafing Movement if IsStrafing [0.25 s]
  Strafing Movement (tag HeadTrack, speed × RunSpeedMultiplier, foot IK): 1D(MovesetId)
      0: 2D freeform(InputHorizontal, InputVertical)
        (0, 0): IdleUnarmed
        (0, 1): SprintUnarmed
        (-0.707, 0.707): NW2
        (0.707, 0.707): NE
        (1, 0): E
        (-1, 0): W
        (0, -1): S
        (0.707, -0.707): SE
        (-0.707, -0.707): SW
      1: 1D(InputMagnitude)
        0: AimedIdle
        0.5: 2D freeform(InputHorizontal, InputVertical)
          (0, 0.5): AimedWalk
          (0, -0.5): AimedWalkBack
          (-0.5, 0): AimedWalkLeft
          (0.5, 0): AimedWalkRight
        1: 2D freeform(InputHorizontal, InputVertical)
          (0, 1): AimedRunForward_Back
          (0, -1): AimedRunForward_Back ×-1
          (-1, 0): AimedRunRight_Left ×-1
          (1, 0): AimedRunRight_Left
      → Free Movement if !IsStrafing [0.25 s]
      → Strafing Crouch if IsCrouching [0.25 s]
      → Falling if IsCrawling [0.25 s]
  Strafing Crouch (tag HeadTrack, foot IK): 1D(MovesetId)
      0: 2D freeform(InputHorizontal, InputVertical)
        (0, 0): Crouch_Idle
        (0, 0.5): Crouch_Walk ×2
        (0, -0.5): Crouch_WalkBack ×2
        (0.5, -0.5): Crouch_WalkBackRight ×2
        (-0.5, 0): Crouch_WalkRight ×2
        (-0.5, 0.5): Crouch_WalkLeftForward ×2
        (0.5, 0): Crouch_WalkLeft ×2 mirrored offset 0.5
        (0.5, 0.5): Crouch_WalkLeftForward ×2 mirrored offset 0.5
        (-0.5, -0.5): Crouch_WalkBackRight ×2 mirrored offset 0.5
      1: 2D freeform(InputHorizontal, InputVertical)
        (0, 0): AimedCrouchIdle
        (0, 0.5): AimedCrouchWalk
        (0, -0.5): AimedCrouchWalkBack
        (-0.5, 0): AimedCrouchWalkLeft
        (0.5, 0): AimedCrouchWalkRight
      → Crawling if IsCrawling [0.25 s]
      → Strafing Movement if !IsCrouching [0.25 s]
  [Crawling]  default: Crawling
    Crawling (default, tag Crawling, foot IK): 2D freeform(InputHorizontal, InputVertical)
        (0, 0): crawling_idle
        (0, 1): Crawling
        (0, -1): Crawling_Backwards ×-1
        (-1, 0): crawling_left
        (1, 0): crawling_right
        (-0.707, 0.707): Crawling_FL
        (0.707, 0.707): Crawling _FB
        (0.707, -0.707): Crawling_FL ×-1
        (-0.707, -0.707): Crawling _FB ×-1
        → Standing if !IsCrawling [0.25 s]
    Falling (tag Crawling, speed 1.2): KO
        → Crawling [exit 0.61, 0.25 s]
    Standing (tag Crawling, speed 1.25, foot IK): Standing Up
        → Exit [exit 0.69, 0.2 s]
```

#### Layer 1: UpperBody (override)

```
default state: New State
Any state → IdleRifle if IdleRifle [0.25 s, interruptible]
Any state → IdleShotgun if IdleShotgun [0.25 s, interruptible]
Any state → IdlePistol if IdlePistol [0.25 s, interruptible]
Any state → IdleRPG if IdleRPG [0.25 s]
Any state → IdleKunai if IdleKunai [0.25 s]
Any state → AimingRifle if AimingRifle [0.25 s]
Any state → AimingShotgun if AimingShotgun [0.25 s]
Any state → AimingPistol if AimingPistol [0.25 s]
Any state → AimingRPG if AimingRPG [0.25 s]
Any state → ReloadShotgun if ReloadShotgun [0.25 s]
Any state → ReloadRifle if ReloadRifle [0.25 s]
Any state → ReloadPistol if ReloadPistol [0.25 s]
Any state → ReloadRPG if ReloadRPG [0.25 s]
Any state → IdlePickaxe if IdlePickaxe [0.25 s, interruptible]
Any state → Drinking if Drinking [0.25 s, interruptible]
Any state → New State if Unarmed [0.25 s, interruptible]
New State (default): —
IdleShotgun: Idle@Shotgun
AimingRifle: Aiming@Rifle
AimingShotgun: Aiming@Shotgun
IdleRifle: Idle@Rifle
ReloadRifle: Reload_Rifle
ReloadShotgun: Reload_Rifle
IdlePickaxe: idle_0
IdlePistol: pistol_idle_animation
AimingPistol: Aiming@Pistol
ReloadPistol: Reload_Pistol
    → IdlePistol [exit 0.903, 0.25 s]
Drinking: mixamo.com_0
IdleRPG: RocketLauncher@Idle
AimingRPG: RocketLauncher@Aiming
ReloadRPG: RocketLauncher@Reload
    → IdleRPG [exit 0.936, 0.25 s]
IdleKunai: Crouch_Idle
```

#### Layer 2: Abilities (override)

```
default state: New State
Any state → PowerUp if PowerUp [0.1 s, not to self]
Any state → Slice if Slice [0.05 s, not to self]
Any state → Dash if Dash [0.2 s]
Any state → DragonsGrasp if DragonsGrasp [0.25 s]
Any state → FireOrb if FireOrb [0.1 s]
Any state → Charge if Charge [0.25 s]
Any state → Combust if Combust [0.25 s]
Any state → Visor if Visor [0.35 s, not to self]
Any state → BarrierAppear if BarrierAppear [0.1 s]
Any state → ThrowBall if ThrowBall [0.1 s]
Any state → AquaCannon if AquaCannon [0.25 s, not to self]
New State (default): —
PowerUp (speed 2): PowerUp
    → Exit if !PowerUp [0.25 s]
Slice: Slice
    → Exit if !Slice [exit 0, 0.25 s]
Dash: Slice
    → Exit if !Dash [0.2 s]
DragonsGrasp (speed 2): Stabbing
    → Exit [exit 0.732, 0.25 s]
Charge: Charge
    → Exit [exit 0.4, 0.25 s]
FireOrb (speed 1.5, no write defaults): FireOrb
    → Exit [exit 0.7, 0.25 s]
Combust: CombustAppear
    → Exit [exit 0.786, 0.25 s]
Visor: HeadVisor
    → Exit [exit 0.5, 0.35 s]
BarrierAppear: BarrierAppear
    → Exit [exit 1.25, 0.5 s]
ThrowBall (speed 1.5): Grenade_throw
    → Exit [exit 0.5, 0.25 s]
AquaCannon: FireOrb
    → Exit if !AquaCannon [0.25 s]
```

#### Layer 3: Shot (additive)

```
default state: Default
Any state → Default [0.25 s]
Any state → KunaiShot1 if Shoot & WeaponId > 3 & WeaponId < 5 [0 s]
Any state → ShotOccured if Shoot [0 s]
Default (default): —
ShotOccured: 1D(WeaponId)
    1: Shot_Rifle
    2: Shot_Shotgun
    3: Shot_RPG
    → Exit [exit 0.9, 0.1 s]
KunaiShot1: Grenade_throw
    → Exit [exit 0.9, 0.1 s]
    → KunaiShot2 if Shoot & WeaponId > 3 & WeaponId < 5 [0 s]
KunaiShot2: Grenade_throw
    → Exit [exit 0.9, 0.1 s]
    → KunaiShot1 if Shoot & WeaponId > 3 & WeaponId < 5 [exit 0.674, 0.25 s]
```

#### Layer 4: PickaxeLayer (override, IK pass)

```
default state: Default
Any state → SwingLeft if PickaxeHitTrigger [0.019 s, not to self]
Any state → Default [0.25 s]
Default (default): —
SwingLeft (MeleeSwingBehaviour): swing left
    → Exit [exit 0.722, 0.25 s]
    → SwingRight if PickaxeHitTrigger [0.0133 s, offset 0.0022]
SwingRight (MeleeSwingBehaviour): swing right
    → Exit [exit 0.722, 0.25 s]
    → SwingLeft if PickaxeHitTrigger [0.0133 s, offset 0.0022]
```

#### Layer 5: FullBodyOverride (override): emotes and the revive pose

Default state `Default` (no motion) → `Revive` if IsReviving [exit 0.75, 0.25 s]. Every other state is entered with `Animator.Play`; "Exit" returns to `Default`.

| State | Clip | Leaves |
|---|---|---|
| Chicken Dance | Chicken Dance | Exit if StopEmote (0.25 s); Exit (exit 0.948, 0.25 s) |
| Jump Dance | Dancing | Exit if StopEmote (0.25 s); Exit (exit 0.98, 0.25 s) |
| Hip Hop Dance Legs | Hip Hop Dancing Legs | Exit if StopEmote (0.25 s); Exit (exit 0.959, 0.25 s) |
| Macarena Dance | Macarena Dance | Exit if StopEmote (0.25 s); Exit (exit 0.97, 0.25 s) |
| Sticker (speed 1.7) | Unarmed Equip Torch 01 | StickerIdle (exit 0.779, 0.25 s); Exit if StopEmote (0.25 s) |
| StickerIdle | Standing Torch Idle 01 | Exit if StopEmote (0.1 s) |
| Silly Dancing | Silly Dancing | Exit if StopEmote (0.25 s); Exit (exit 0.935, 0.25 s) |
| Hip Hop Dance Wave | Hip Hop Dancing Wave | Exit if StopEmote (0.25 s); Exit (exit 0.952, 0.25 s) |
| Creepy Waving | Creepy Waving | Exit (exit 0.808, 0.25 s); Exit if StopEmote (0.25 s) |
| Angry Chick | Angry | Exit if StopEmote (0.25 s); Exit (exit 0.987, 0.25 s) |
| Flair | Flair | Flair2 (exit 0.85, 0.262 s); Exit if StopEmote (0.25 s) |
| Flair2 | Flair 2 | Exit if StopEmote (0.25 s); Exit (exit 0.899, 0.25 s) |
| Victory | Victory | Exit (exit 0.971, 0.25 s); Exit if StopEmote (0.25 s) |
| Salute | Salute | Exit (exit 0.912, 0.25 s); Exit if StopEmote (0.25 s) |
| Clapping | Clapping | Exit (exit 0.786, 0.25 s); Exit if StopEmote (0.25 s) |
| Pointing Forward | Pointing Forward | Exit (exit 0.947, 0.25 s); Exit if StopEmote (0.25 s) |
| Defeated | Defeated | Exit (exit 0.936, 0.25 s); Exit if StopEmote (0.25 s) |
| Hip Hop Dancing | Hip Hop Dancing | Exit if StopEmote (0.25 s); Exit (exit 0.939, 0.25 s) |
| Robot Hip Hop Dance | Robot Hip Hop Dance | Exit if StopEmote (0.25 s); Exit (exit 0.975, 0.25 s) |
| Victory Idle | Victory Idle | Exit if StopEmote (0.25 s); Exit (exit 0.792, 0.25 s) |
| Victory 2 | Victory | Exit if StopEmote (0.25 s); Exit (exit 0.951, 0.25 s) |
| Kicking | Kicking | Exit (exit 0.951, 0.25 s); Exit if StopEmote (0.25 s) |
| Flying Kick | Flying Kick | Exit if StopEmote (0.25 s); Exit (exit 0.833, 0.25 s) |
| Shooting Arrow | Shooting Arrow | Exit if StopEmote (0.25 s); Exit (exit 0.95, 0.25 s) |
| Twist Dance | Twist Dance | Exit if StopEmote (0.25 s); Exit (exit 0.973, 0.25 s) |
| Breakdance Freeze Var 3 | Breakdance Freeze Var 3 | Exit if StopEmote (0.25 s); Exit (exit 0.959, 0.25 s) |
| Win Victory | Win Victory | Exit if StopEmote (0.25 s); Exit (exit 0.944, 0.25 s) |
| Revive | Revive | Default if !IsReviving (exit 0.956, 0.25 s) |
| Victory 2 0 | Victory | — |
| Soccer Head | Soccer Head | Exit if StopEmote (0.25 s); Exit (exit 0.894, 0.25 s) |
| Squat | Squat | Exit if StopEmote (0.25 s); Exit (exit 0.89, 0.25 s) |
| Taunt | Taunt | Exit if StopEmote (0.25 s); Exit (exit 0.847, 0.25 s) |

### Animator masks

**Recovered (Task 06, 2026-12-05).** What is where:

* **AssetRipper's export has no masks.** All six layers of every `PlayerAnimator*.controller`
  carry `m_Mask: {fileID: 0}` and there is no `.mask` asset. AssetRipper 2.0.0 (the release we
  used, compiled 2026-08-24 = tag `2.0.0`, commit `1ac666f4`) never fills the field:
  `Source/AssetRipper.Processing/AnimatorControllers/AnimatorControllerProcessor.cs:122-123` is
  `#warning TODO: animator` / `// animatorControllerLayer.Mask = new();`.
* **The build has no `AvatarMask` objects either** (UnityPy scan of every serialized file in
  `1v1_LOL_Data/`): Unity strips them from player builds. What it keeps is each layer's mask
  compiled into the controller's `LayerConstant`: `m_BodyMask` (a `HumanPoseMask`, three u32
  words) and `m_SkeletonMask` (transform path hashes + weights).
* **`PlayerAnimator` = `resources.assets` path_id 741**, Unity 2022.3.53f1. Layer names come from
  `m_Binding` through `m_TOS`. Every `m_SkeletonMask` is empty, so the masks are humanoid only.

| # | Layer | `m_BodyMask` words | Body parts | Blending, weight, IK pass |
|---|---|---|---|---|
| 0 | Base Layer | ffffffff ffffffff 0007ffff | all (no mask) | override, (always 1; stored 0), yes |
| 1 | UpperBody | 003ffc00 3cffffc0 0007f806 | Head, LeftArm, RightArm, LeftFingers, RightFingers, LeftHandIK, RightHandIK | override, 1, no |
| 2 | Abilities | ffffffff ffffffff 0007ffff | all | override, 1, no |
| 3 | Shot | 003fffff f0ffffc0 0007f807 | Root, Body, Head, LeftArm, RightArm, LeftFingers, RightFingers | additive, 1, no |
| 4 | PickaxeLayer | same as Shot | same as Shot | override, 1, yes |
| 5 | FullBodyOverride | ffffffff ffffffff 0007ffff | all | override, 1, no |

So UpperBody's weapon poses leave the legs **and the spine** to the base layer (aiming the torso is
`PlayerIK`'s job), while the shot kick and the pickaxe swing also move the spine and root.

**Bit layout of a `HumanPoseMask`** (83 bits in Unity 2022.3; all set = 2^83-1, which is exactly
the unmasked layers' words): bit 0 root; 1-55 the 55 body/head/leg/arm muscles in
`HumanTrait.MuscleName` order (= AssetRipper `Enums/AnimationClip/Bones/MuscleType.cs`:
Spine…UpperChest 1-9, Neck/Head/Eyes/Jaw 10-21, left leg 22-29, right leg 30-37, left arm 38-46,
right arm 47-55); 56-59 IK goals in `AvatarIKGoal` order (LeftFoot, RightFoot, LeftHand,
RightHand); 60, 61 left and right fingers; 62-82 the 21 translation DoFs in AssetRipper
`TDoFBoneType.cs` order (Spine, Chest, UpperChest, Neck, Head, 4 left leg, 4 right leg, 4 left
arm, 4 right arm). A body part (`AvatarMaskBodyPart`) owns its muscles and translation DoFs.
The muscle and TDoF orders are AssetRipper's tables for clip bindings; that goals come before the
finger bits is **(inferred)** from Unity's mecanim layout. Checks that it holds: every one of
the 83 bits belongs to exactly one part, and every part in the three real masks is either fully
set or fully clear (datagen refuses a part that is only partly set).

**Data:** `tools/scripts/extract_avatar_masks.py` (UnityPy in `target/venv`) →
`ignored/re/character/avatar_masks.json` → `cargo run -p datagen` → `data/original/animator.ron`
(layers with named body parts, parameters with defaults, state names; tests:
`crates/data/tests/golden_animator.rs`, `tools/datagen/src/animator.rs`). Nothing is inferred
in the masks themselves.

**AssetRipper patch: not done.** Tag `2.0.0` targets `net10.0`; tsss-server has only the
.NET 8 SDK (`/usr/lib/dotnet`), so it could not be built (the task's rule: no system packages).
The clone is at `ignored/third_party/AssetRipper` (checked out at `2.0.0`), and the change
belongs in `InitializeLayer` above: build an `AvatarMask` from `layer.BodyMask` with the layout
above (+ `m_SkeletonMask` paths via `m_TOS`), add it to the processed collection and set
`animatorControllerLayer.Mask`. Our client reads `animator.ron`, so the patch only matters for
re-exporting a Unity project; the bake kit does not need it. To build it later:
`curl -sSL https://dot.net/v1/dotnet-install.sh -o ~/dotnet-install.sh && bash ~/dotnet-install.sh --channel 10.0 --install-dir ~/.dotnet`.

## 3. Clips

All 104 are used by the graph above: 240 s in total, 50 loop. They are Unity humanoid muscle curves,
and their per-clip import settings ("Bake Into Pose" and the like) are applied by the editor during
the bake. `Falling_0`, `JumpMove` and `SprintUnarmed` also carry transform curves on paths this
rig does not have (AssetRipper could not resolve them: `path_0x…`); those bind to nothing. File
names are the asset names; where the `m_Name` inside differs it is noted.

| Clip (file name) | s | Hz | loops |
|---|---:|---:|---|
| AimedCrouchIdle | 1.30 | 30 | yes |
| AimedCrouchWalk | 1.30 | 30 | yes |
| AimedCrouchWalkBack | 1.27 | 30 | yes |
| AimedCrouchWalkLeft | 1.27 | 30 | yes |
| AimedCrouchWalkRight | 1.27 | 30 | yes |
| AimedIdle | 1.33 | 30 | yes |
| AimedRunForward_Back (`m_Name` AimedRunForward/Back) | 0.83 | 30 | yes |
| AimedRunRight_Left (`m_Name` AimedRunRight/Left) | 0.83 | 30 | yes |
| AimedWalk | 1.07 | 30 | yes |
| AimedWalkBack | 1.07 | 30 | yes |
| AimedWalkLeft | 1.07 | 30 | yes |
| AimedWalkRight | 1.07 | 30 | yes |
| Aiming@Pistol | 0.03 | 30 | yes |
| Aiming@Rifle | 0.03 | 30 | yes |
| Aiming@Shotgun | 0.03 | 30 | yes |
| Angry | 19.17 | 30 |  |
| BarrierAppear | 0.30 | 30 |  |
| Breakdance Freeze Var 3 | 6.17 | 30 |  |
| Charge | 1.93 | 30 |  |
| Chicken Dance | 4.77 | 30 |  |
| Clapping | 1.17 | 30 |  |
| CombustAppear | 1.17 | 30 |  |
| Crawling | 1.17 | 30 | yes |
| Crawling _FB | 1.17 | 30 | yes |
| Crawling_Backwards | 1.20 | 30 | yes |
| Crawling_FL | 1.17 | 30 | yes |
| crawling_idle | 4.00 | 30 | yes |
| crawling_left | 0.67 | 30 | yes |
| crawling_right | 0.67 | 30 | yes |
| Creepy Waving | 1.30 | 30 |  |
| Crouch_Idle | 2.00 | 30 | yes |
| Crouch_Walk | 1.93 | 30 | yes |
| Crouch_WalkBack | 1.70 | 30 | yes |
| Crouch_WalkBackRight | 1.70 | 30 | yes |
| Crouch_WalkLeft | 1.70 | 30 | yes |
| Crouch_WalkLeftForward | 1.70 | 30 | yes |
| Crouch_WalkRight | 1.70 | 30 | yes |
| Dancing | 12.37 | 30 |  |
| Defeated | 3.93 | 30 |  |
| DiveFast | 2.63 | 30 | yes |
| DiveToGlide | 0.83 | 30 |  |
| E | 0.67 | 30 | yes |
| Falling | 4.50 | 30 | yes |
| Falling_0 (`m_Name` Falling) | 0.59 | 30 |  |
| FireOrb | 1.13 | 30 |  |
| Flair | 1.67 | 30 |  |
| Flair 2 | 2.47 | 30 |  |
| Flying Kick | 1.50 | 30 |  |
| Gliding | 8.27 | 30 |  |
| Grenade_throw | 0.93 | 30 |  |
| HeadVisor | 0.03 | 30 |  |
| Hip Hop Dancing | 4.10 | 30 |  |
| Hip Hop Dancing Legs | 6.10 | 30 |  |
| Hip Hop Dancing Wave | 5.20 | 30 |  |
| Idle@Rifle | 0.03 | 30 | yes |
| Idle@Shotgun | 0.03 | 30 | yes |
| idle_0 (`m_Name` idle) | 1.97 | 60 | yes |
| IdleUnarmed | 1.60 | 30 | yes |
| Jump | 0.58 | 24 |  |
| JumpMove | 0.55 | 30 |  |
| Kicking | 1.93 | 30 |  |
| KO | 1.20 | 30 |  |
| Landed | 0.03 | 30 | yes |
| Macarena Dance | 8.23 | 30 |  |
| mixamo.com_0 (`m_Name` mixamo.com) | 4.00 | 30 |  |
| NE | 0.67 | 30 | yes |
| NW2 | 0.67 | 30 | yes |
| pistol_idle_animation | 0.03 | 30 | yes |
| Pointing Forward | 4.70 | 30 |  |
| PowerUp | 0.83 | 30 |  |
| Reload_Pistol | 2.57 | 30 |  |
| Reload_Rifle | 2.80 | 30 |  |
| Revive | 5.67 | 30 |  |
| Robot Hip Hop Dance | 9.83 | 30 |  |
| RocketLauncher@Aiming | 0.07 | 30 | yes |
| RocketLauncher@Idle | 0.13 | 30 | yes |
| RocketLauncher@Reload | 3.93 | 30 |  |
| RunningUnarmed | 0.71 | 24 | yes |
| S | 0.67 | 30 | yes |
| Salute | 2.83 | 30 |  |
| SE | 0.67 | 30 | yes |
| Shooting Arrow | 5.00 | 30 |  |
| Shot_Rifle | 0.13 | 30 |  |
| Shot_RPG | 0.60 | 30 |  |
| Shot_Shotgun | 0.60 | 30 |  |
| Silly Dancing | 3.83 | 30 |  |
| Slice | 0.03 | 30 |  |
| Soccer Head | 2.37 | 30 |  |
| SprintUnarmed | 1.08 | 24 | yes |
| Squat | 2.27 | 30 |  |
| Stabbing | 2.13 | 30 |  |
| Standing Torch Idle 01 | 6.33 | 30 | yes |
| Standing Up | 1.97 | 30 |  |
| SW | 0.67 | 30 | yes |
| swing left | 0.88 | 60 |  |
| swing right | 0.90 | 60 |  |
| Taunt | 1.63 | 30 |  |
| Twist Dance | 9.43 | 30 |  |
| Unarmed Equip Torch 01 | 1.13 | 30 |  |
| Victory | 5.07 | 30 |  |
| Victory Idle | 1.67 | 30 |  |
| W | 0.67 | 30 | yes |
| WalkForward | 1.00 | 30 | yes |
| Win Victory | 4.50 | 30 |  |

## 4. The bake without Unity (Task 22): `tools/scripts/bake_character.py`

`tools/gen-data.sh` makes the bake output of §5 itself, from the AssetRipper export only (the prefab, `QuickAvatar`, the
controller, the 104 clips, the meshes, materials and textures), in about 40 s on 4 cores: it re-implements what Unity's
humanoid system does when the editor script below samples a clip. Measured against Super's Unity 2022.3.53f1 bake
(7387 frames x 105 nodes and the root track): positions within 0.75 µm (mean 3 nm), rotations within 0.00015°; the
meshes, textures, nodes and materials are the same bytes. What the data takes from the bake: every clip's ground
speed (`extract_clip_speeds.py`, 3 decimals) comes out the same; the hit colliders' places (`player_hit_colliders.py`,
5 decimals = 10 µm) differ in 8 of about 600 numbers by one in the last decimal, the rounding of values that lie within
0.05 µm of a half: only Unity's exact f32 arithmetic would round them the same way (its quaternion product and normalise were
matched; the swing quaternion stays 1-3 ulps off in a way no sin/cos/tan variant reproduces). `animated_nodes` of two clips differs (a bone at 0.4989° against the 0.5° test; nothing reads it).
`hit_poses.ron` (Task 23, from the same bake): the bones' rest rotations agree within 0.00003°, but its key frames
are thinned to 0.5° and 1 mm of the bake, and thinning two bakes 1 µm apart keeps other frames, so the two files'
poses differ by up to 0.51° and 0.1 mm (measured in Task 24, every frame of all 107 clips), each within its tolerance.
`tools/gen-data.sh --bake <dir>` uses a bake made in Unity instead (§7), and never overwrites one.

The maths (Unity's humanoid evaluation as found against the bake):

1. Curves are evaluated in f32: a curve with a key on every frame was stored as samples and is read linearly, the
   others are Hermite.
2. A muscle value m becomes an angle: m x max if m >= 0, else m x -min, times the axis' sign; the axes are z, then y,
   x is the twist (the foot's twist is y).
3. The bone's local rotation is preQ · normalise(tx, ty + tz·tx, tz - ty·tx, 1) · conj(postQ), t = tan(angle / 2).
4. Twist split (forearm → hand before arm → forearm, the legs alike): the bone keeps x x `ArmTwist` (0.5 here) of its
   twist, the child becomes conj(bone') · bone · child.
5. Bones without axes get the human skeleton pose; positions come from `m_SkeletonPose` divided by the Root's scale.
6. Forward kinematics with the hips at rest; the body position is the mass-weighted sum of each bone's mass point (the
   mean of its joints: hips = both upper legs and the spine, upper chest = itself, the neck and both shoulders, head,
   feet, toes, hands = their joint, other limb parts = the bone and its child, but the left forearm takes the left arm
   and hand: Unity's own slip, which is why the body's `RootX.x` is 0.00104).
7. Body rotation: up = arms - legs, right = (right arm - left arm) + (right upper leg - left upper leg), both
   normalised; f = right x up, r = up x f; quaternion from that matrix, times conj(`m_RootX.q`).
8. Hips in the rig = RootX(RootT x humanScale, RootQ) · body⁻¹ · hips.
9. Root motion per channel (rotation as yaw, XZ, Y) from the clip settings: baked and kept 0, baked and not kept the
   start value, not baked the value now (Y relative to its start); Y adds `Level` x humanScale, from the feet the start
   is the lowest foot; `OrientationOffsetY` multiplies in. The rig takes this, the body is expressed in the rig.
10. Loop blend: body = body(t) · lerp(I, body(stop)⁻¹ · body(0), w) with w = t mod 1 s (the editor's sampling), muscles
    not blended.

It stops with an error on what the game's clips do not use (mirror, cycle offset, a start time other than 0, original
orientation or XZ without "bake into pose"); eye and jaw muscles and translation DoFs are left out (this avatar has
none). `--check <other bake>` compares two bakes (errors per clip), `--test` runs its self-check.

## 4a. The bake kit

`tools/unity-bake/make_kit.py` builds a minimal Unity 2022.3.53f1 project from the export into
`ignored/unity-bake/` and zips it:

```sh
cd /home/thesupersupersigma/rusty1v1LOL && python3 -I -B tools/unity-bake/make_kit.py
```

It writes `/storage/actuallyStorage/rusty1v1LOL-builds/rusty1v1-unity-bake-kit.zip` (about 8 MB,
144 MB unpacked, nearly all of it clips). Inside, under `rusty1v1-unity-bake/`:

* `Assets/`: the prefab, body and face meshes, `QuickAvatar`, the two materials, three textures,
  both animator controllers and the 104 clips, copied with their `.meta` files so GUIDs hold. The
  only change to a copy: the two meshes get `m_IsReadable: 1` so the script may read them. Since
  Task 09 it also holds the `VIOLET` skin pack (prefab, avatar, two meshes and materials, the
  textures, and the three clips its animator overrides, [skins.md](skins.md) §7), for the optional
  second bake below.
* `Assets/Editor/Rusty1v1Bake.cs`: our editor script (source of truth
  `tools/unity-bake/Rusty1v1Bake.cs`). **No game script**; the builder fails if any other code
  file slips in. The prefab therefore shows "missing script" warnings in Unity, which is expected,
  as are pink materials (the toon shaders are not copied).
* `Packages/manifest.json` (the export's: built-in modules only, nothing to download) and
  `ProjectSettings/` with the version file and the tags and layers the prefab uses.

### What the script does

Menu **Rusty1v1 → Bake character**, or `-batchmode -executeMethod Rusty1v1Bake.Run -quit`.

1. Instantiates the prefab, takes the `QUICK` object as the rig (identity transform) and gives it an
   Animator with `QuickAvatar` and root motion on.
2. Writes the skeleton's rest pose, the skinned body and the face mesh, their materials and a copy
   of every texture they reference.
3. In `AnimationMode`, samples every clip with `AnimationMode.SampleAnimationClip` at 30 fps plus
   its last instant, from the rest pose each time, and records every node's local transform. Root
   motion lands on the rig and is recorded as a separate track.
4. Writes `BakeOutput/` and `BakeOutput/bake_log.txt`. `character.json` is written last, so a
   failed bake has none. In batch mode a failure exits with code 1.

A second menu item, **Rusty1v1 → Bake Violet skins** (`-executeMethod Rusty1v1Bake.RunViolet`), does
the same for the VIOLET pack (its own prefab, its own avatar, the 104 clips plus its three override
clips) into `BakeOutputViolet/`. It is optional and nothing reads its output yet ([skins.md](skins.md)
§7).

## 5. Bake output, `format_version` 1

Everything is in raw Unity space (left-handed, Y up). Arrays are little-endian files named by
`character.json`; an empty string means "none". Nothing carries a time stamp, so the same project
and editor give the same files.

| `character.json` field | Meaning |
|---|---|
| `format_version`, `unity_version`, `fps` | 1, the editor's version, 30 |
| `character`, `player_scale` | `PolyPlayer` and the prefab root's scale (0.95) |
| `nodes[]` | `name`, `parent` (index, -1 for node 0), local `position`, `rotation` (x, y, z, w), `scale` at rest. Node 0 is the rig, parents come before children |
| `materials[]` | `name`, `base_color` (rgba), `base_texture` (file), `alpha_blend`, `textures[]` (`property`, `file`, `scale`, `offset`) |
| `meshes[]` | `name`, `skinned`, `node` (static meshes; -1 when skinned), `vertex_count`, the files below, `joints` (node indices, the renderer's bone order), `submeshes[]` (`material`, `index_count`, `indices`) |
| `clips[]` | `name` (asset file name, unique), `clip_name` (`m_Name`), `length` (s), `frame_rate` (authored), `loop`, `human`, `frames`, `root_motion`, `animated_nodes` (nodes other than the hips whose rotation changes over the clip), `data` |

| File field | Contents, per vertex unless said otherwise |
|---|---|
| `positions`, `normals` | 3 × f32 |
| `tangents` | 4 × f32 (w = handedness) |
| `uvs` | 2 × f32, Unity convention (V up) |
| `bone_indices`, `bone_weights` | 4 × u16 into `joints`, 4 × f32 |
| `bind_poses` | per joint, 16 × f32, row-major `m00 m01 m02 m03 m10 …` (mesh space → bone space) |
| `submeshes[].indices` | `index_count` × u32, triangles, Unity winding |
| `clips[].data` | `frames` × f32 times (s); then `frames` × `nodes` × 10 × f32 (position, rotation, scale; node 0 stays at rest); then `frames` × 7 × f32 root track (the rig's position and rotation) |

`textures/` holds the copied texture files, `bake_log.txt` the counts, one line per clip (frames,
animating nodes, root motion, how far the hips travel) and any warnings, ending in `BAKE OK` or
`BAKE FAILED: <reason>` (the full error is above it).

## 6. Converting to GLB (`tools/charbake`)

```sh
cd /home/thesupersupersigma/rusty1v1LOL && cargo run -p charbake --release -- ignored/unity-bake-output --out ignored/assets/player/character.glb --report
```

| Flag | Effect |
|---|---|
| `--out <file>` | required; written through a temporary file, so a failure leaves nothing half done |
| `--clips <glob>` | only the clips whose name matches (`*`, `?`) |
| `--mirror <glob>` | also write each matching clip as its mirror image, named `<clip>@mirror` (repeatable; fails if a pattern matches no clip) |
| `--fps <n>` | resample the clips (1–240; default: the baked 30) |
| `--no-textures` | no images in the GLB |
| `--report` | joint, node, mesh, clip and frame counts, one line per clip |
| `--validate` | load the result back with the `gltf` crate and check weights, joints and keys before writing |

Every file the bake names is checked first (size, indices, node order, finite numbers, paths inside
the folder); an error names the file.

`character.glb` is built with the three mirrored copies the animator uses (§9 "Mirrored crouch
walks"):

```sh
cd /home/thesupersupersigma/rusty1v1LOL && cargo run -p charbake --release -- ignored/unity-bake-output --out ignored/assets/player/character.glb --mirror Crouch_WalkLeft --mirror Crouch_WalkLeftForward --mirror Crouch_WalkBackRight --report --validate
```

`charbake skin <id>` and `charbake skin --all` build the other skins ([skins.md](skins.md) §4).

What the GLB holds:

* Node `PolyPlayer` with the prefab's 0.95 scale (do not apply it a second time) → `QUICK` →
  `Root/Hips/…`, 105 bake nodes in all.
* The body as a skinned mesh at the scene root: a skin of 65 joints, inverse bind matrices from the
  bind poses. The face as a plain mesh on its node under `Head`.
* Materials: base colour (converted from sRGB to linear) and texture, metallic 0, roughness 1; the
  face is `alphaMode: BLEND`. Since Task 09 each material also keeps the Unity material's numbers in
  its glTF `extras` (`{"shader": …, "props": {…}}`) and its emission texture, which the client's toon
  material reads (§9 "Toon shading"); the standard material is only what other viewers see.
* One animation per clip, named after the clip's file, linear keys, `extras.loop`. **Which node
  properties are keyed** (`glb.rs` `channels`): a translation only where it varies within some clip
  (in practice the hips: every other bone's position is the avatar's bone length, the same in every
  clip, so a skin keeps its own proportions), a rotation only where some clip moves it away from
  the rest pose, never a scale. This made the GLB smaller (16.4 → 8.7 MB with three more clips).
* **Clips play in place,** as in the original (§2): the root track stays in the bake output and is
  not applied.
* **Coordinates:** the same convention as every ripped GLB (X mirrored), so it **needs the same
  Y-180° loader fix**, `Quat::from_rotation_y(PI)` ([coordinates.md](coordinates.md)).

`player/character` is an optional entry of `ignored/assets/manifest.ron`: until the GLB exists
`assetcheck` only mentions it and the client keeps its capsule. Since Task 08 the client loads it
(§9).

## 7. Doing the bake

**Optional since Task 22:** `tools/gen-data.sh` computes the same output without Unity (§4). With a bake from the editor
(`tools/gen-data.sh --bake <BakeOutput>`) 8 hit-collider numbers also match the first pack in their last digit.

Once, on a machine with a screen: a Unity Personal licence can only be activated by signing in to
the Unity Hub window, so the server cannot do it.

**You need** (estimates, **(inferred)**): about 12 GB free (the editor is a ~3 GB download and ~7 GB
installed, the opened kit stays under 1 GB, the result is ~35 MB), 8 GB RAM, and 30–60 minutes,
mostly download and install. The bake itself should take a few minutes.

### macOS (the Intel MacBook)

1. Install **Unity Hub** from <https://unity.com/download> and open it.
2. Sign in with a free Unity account. If no licence appears: Hub settings (gear) → **Licenses** →
   **Add** → **Get a free personal license**.
3. Install the editor **2022.3.53f1** (the game's own build), Intel version, with **no extra
   modules**. This opens it in the Hub:

   ```sh
   cd ~ && open "unityhub://2022.3.53f1/df4e529d20d3"
   ```

   (Or in the Hub: Installs → Install Editor → Archive → download archive → 2022.3.53f1.)
4. Get the kit: Finder → Go → Connect to Server (⌘K) →
   `smb://<server>/<share>/rusty1v1LOL-builds/` (sign in as `thesupersupersigma` if
   asked), copy `rusty1v1-unity-bake-kit.zip` into Downloads, then:

   ```sh
   cd ~/Downloads && unzip -q -o rusty1v1-unity-bake-kit.zip
   ```
5. Hub → Projects → **Add** → **Add project from disk** → `Downloads/rusty1v1-unity-bake`, and open
   it with 2022.3.53f1. The first import takes a while. "Missing script" warnings and pink
   materials are expected. If Unity offers **Safe Mode**, our script did not compile: stop and keep
   the first red line of the Console.
6. Menu **Rusty1v1 → Bake character**. A dialog appears when it is done.

   Without the window instead (sign in once in the Hub first, keep Unity closed):

   ```sh
   cd ~/Downloads/rusty1v1-unity-bake && rm -rf BakeOutput && /Applications/Unity/Hub/Editor/2022.3.53f1/Unity.app/Contents/MacOS/Unity -batchmode -projectPath "$PWD" -executeMethod Rusty1v1Bake.Run -quit -logFile unity_batch.log; echo "exit $?"; tail -n 1 BakeOutput/bake_log.txt
   ```
7. Check that `BakeOutput/bake_log.txt` ends with `BAKE OK`, then drag the whole **BakeOutput**
   folder from `Downloads/rusty1v1-unity-bake` into the `rusty1v1LOL-builds` share window (choose
   **Replace** if one is there).

### Windows PC

1. Install **Unity Hub** from <https://unity.com/download> and open it.
2. Sign in with a free Unity account; if no licence appears: **Licenses** → **Add** → **Get a free
   personal license**.
3. Install the editor **2022.3.53f1** with **no modules** (untick Visual Studio too). In PowerShell:

   ```powershell
   cd $HOME; Start-Process "unityhub://2022.3.53f1/df4e529d20d3"
   ```
4. Sign in to the share once: in Explorer open `\\<server>\<share>`, enter the user
   `thesupersupersigma` and its password, and tick "Remember my credentials". Then get and unpack
   the kit:

   ```powershell
   cd $HOME\Downloads; Copy-Item \\<server>\<share>\rusty1v1LOL-builds\rusty1v1-unity-bake-kit.zip .; Expand-Archive -Force rusty1v1-unity-bake-kit.zip .
   ```
5. Hub → Projects → **Add** → **Add project from disk** → `Downloads\rusty1v1-unity-bake`, open it
   with 2022.3.53f1. "Missing script" warnings and pink materials are expected; **Safe Mode** means
   our script did not compile.
6. Menu **Rusty1v1 → Bake character**, or without the window (Unity closed):

   ```powershell
   cd $HOME\Downloads\rusty1v1-unity-bake; Remove-Item -Recurse -Force BakeOutput -ErrorAction SilentlyContinue; & "C:\Program Files\Unity\Hub\Editor\2022.3.53f1\Editor\Unity.exe" -batchmode -projectPath "$PWD" -executeMethod Rusty1v1Bake.Run -quit -logFile unity_batch.log | Out-Null; "exit $LASTEXITCODE"; Get-Content BakeOutput\bake_log.txt -Tail 1
   ```
7. Check that the log ends with `BAKE OK`, then make the share's `BakeOutput` an exact copy (the
   summary's FAILED column should be 0):

   ```powershell
   cd $HOME\Downloads\rusty1v1-unity-bake; robocopy BakeOutput \\<server>\<share>\rusty1v1LOL-builds\BakeOutput /MIR
   ```

### Optional: the Violet skins

Only if [skins.md](skins.md) §7 says so. In the same project: menu **Rusty1v1 → Bake Violet skins**
(or `-executeMethod Rusty1v1Bake.RunViolet` instead of `Rusty1v1Bake.Run` in the batch commands
above), check that `BakeOutputViolet/bake_log.txt` ends with `BAKE OK`, and copy the folder next to
`BakeOutput` on the share. It uses the same Unity, the same kit and about the same time.

### Then on the server

```sh
cd /home/thesupersupersigma/rusty1v1LOL && tail -n 1 /storage/actuallyStorage/rusty1v1LOL-builds/BakeOutput/bake_log.txt
cd /home/thesupersupersigma/rusty1v1LOL && rsync -a --delete /storage/actuallyStorage/rusty1v1LOL-builds/BakeOutput/ ignored/unity-bake-output/
cd /home/thesupersupersigma/rusty1v1LOL && cargo run -p charbake --release -- ignored/unity-bake-output --out ignored/assets/player/character.glb --report --validate
cd /home/thesupersupersigma/rusty1v1LOL && cargo run -p assetcheck
```

### Did it work?

A good `bake_log.txt` has: `nodes: 105, humanoid bones mapped: 52`, the body mesh with 3991
vertices and 65 joints, the face with 68 vertices, `clips in Assets/AnimationClip: 104, referenced
by the controller: 104`, one line per clip, about 7300 frames in total, about 90 or more `clips that
animate the skeleton`, and `BAKE OK` last. Ten clips are static poses by their own data and show
`0 nodes animate`: `Aiming@Pistol`, `Aiming@Rifle`, `Aiming@Shotgun`, `HeadVisor`, `Idle@Rifle`,
`Idle@Shotgun`, `pistol_idle_animation`, `RocketLauncher@Aiming`, `RocketLauncher@Idle`, `Slice`.

| Sign | Meaning |
|---|---|
| Safe Mode, or no **Rusty1v1** menu | The script did not compile in the editor |
| `BAKE FAILED: … not a valid humanoid avatar` or `missing asset …` | The export's files did not import |
| `BAKE FAILED: no clip animates the skeleton…` | Humanoid retargeting did not work at all |
| `WARNING: … does not report QuickAvatar bound` | Check that the clip lines still show animating nodes |
| `WARNING: … does not change over its length` / `not imported as a humanoid clip` | That clip did not retarget; the rest may be fine |
| `WARNING: … moves the hips … without root motion` | The clip keeps its travel in the hips. Right for falls and some emotes, wrong for walk and run clips |
| `WARNING: material … no base colour texture` | The character will be untextured |
| `charbake: …` on the server | The message names the file; usually an incomplete copy |

Either way, keep `bake_log.txt` (and `unity_batch.log` or the Editor log).

### Removing Unity afterwards

* **macOS:** Hub → Installs → ⋯ next to 2022.3.53f1 → Uninstall. Quit the Hub, move **Unity Hub**
  from Applications to the Bin, and delete `~/Library/Application Support/UnityHub`,
  `~/Library/Unity`, `Downloads/rusty1v1-unity-bake` and the zip.
* **Windows:** Hub → Installs → Uninstall; Settings → Apps → uninstall **Unity Hub**; delete
  `%APPDATA%\UnityHub`, `%LOCALAPPDATA%\Unity`, `Downloads\rusty1v1-unity-bake` and the zip.

## 8. What was checked without Unity

* The bake script type-checks (C# 9, .NET Standard 2.1) against the `UnityEngine` assemblies the
  game ships (2022.3.53f1). The game ships no `UnityEditor.dll`, so the editor calls were checked
  only against hand-written stand-ins. **It has never run in an editor.** (Task 09's Violet changes
  type-check the same way.)
* Not checkable before the bake: that the editor imports these exported assets, and that
  `AnimationMode` retargets the humanoid clips onto `QuickAvatar` as the game does.
* `charbake` on a rest-pose bake built from the real mesh, prefab and materials (a scratch script,
  no Unity) gives a body identical in every vertex attribute to AssetRipper's
  `SM_Chr_Quick_01.glb`, node transforms identical to its `PolyPlayer.glb`, and a skinned rest pose
  where the Unity data puts it (1.79 m tall at 0.95 scale).

## 9. The character in the client (Task 08)

The bake ran on 2026-12-06 (Super's Windows PC) and `charbake` made `player/character.glb` (16.4 MB:
2 meshes, 1 skin, 65 joints, 104 animations, 7,387 frames; `--validate` OK). Task 09 rebuilt it with the
smaller channel rule and the three mirrored clips (§6): 8.7 MB, 107 animations. Code:
`crates/client/src/character.rs` (model, Bevy graph), `crates/sim/src/animator.rs` (the animator; the client's until
Task 23), `crates/sim/src/rig.rs` (what drives it). Since Task 23 the sim runs the same animator for its hit colliders
([sim.md](sim.md) "Where the colliders stand"), so a change there changes what a shot hits; movement and aim do not
depend on it.

### Loading and placing

* `player/character` from the manifest is loaded twice: as a glTF (scene, meshes, clips) and as raw
  bytes (`GlbBytes`) for the additive clips below. Missing (CI packages), broken or `--capsules`:
  the old capsules.
* Every avatar (players, remote players, Practice's dummies, which are `PolyPlayer`s in the original
  AimTrainer, `docs/map/modes.md` §8.2) gets an instance under the 180° Y turn every ripped GLB needs
  (§6, [coordinates.md](coordinates.md)); the 0.95 scale is already on its top node. Materials: the
  body texture, the face alpha-blended, made matte like the other models; each avatar gets its own
  copies for the hit flash.
* The held weapon sits in `defaultHandler` (§9 "Weapon grips"); both GLBs are in the same mirrored
  space, so the weapon needs no turn of its own there.
* The model is the scene of the player's skin, not always `character.glb`'s body (§9 "Skins").
* Hidden when the camera is within 0.7 m of the head, and dead bodies are hidden, as before.
  Name tags float 2.1 m above the feet (the character is 1.79 m).

### The animator, from data

`animator.ron` now holds the whole graph (`tools/scripts/extract_animator_graph.py` →
`ignored/re/character/animator_graph.json` → `datagen`): per layer the states with their motion
(clip or blend tree, children with thresholds/positions, time scale, cycle offset, mirror), speed and
speed parameter, and the transitions (conditions, duration fixed or normalised, offset, exit time,
"can transition to self"). Sub-state machines are flattened the way Unity walks them: a transition
into a machine goes through its entry transitions, else its default state; a transition to Exit goes
through the parent's "on exit of" transitions, else the parent's entry. A target is therefore a list
of (conditions, state) candidates; the first that holds wins. `clips` lists every clip's length, loop
flag and ground speed (`tools/scripts/extract_clip_speeds.py`, from the bake). `weapons.ron` gained
each weapon's `AnimationSettings` (moveset id, shoot type, idle/aiming/reload/shoot triggers).

Unity rules the runtime follows: Any State transitions are checked before the current state's, in
order; a transition with neither conditions nor an exit time never fires (Unity ignores it: this
matters for Shot's and PickaxeLayer's unconditional `Any State → Default`); triggers stay set until a
transition uses them; a running transition is not interrupted (every transition has interruption
source 0); a blend tree's length is its children's, averaged by weight; 1D trees blend linearly
between thresholds, `FreeformCartesian2D` trees by gradient band interpolation (the only two types
`PlayerAnimator` uses).

Layers run: **Base Layer, UpperBody, Shot, PickaxeLayer**. Abilities (champion abilities) and
FullBodyOverride (emotes, the revive pose) stay in their empty defaults: those features are not
ported.

### Parameters: what sets them

Every frame, for every avatar, from the sim state the client has (the predicted own player; the
other players' snapshots) and the sim's events (`animator::drive`, tested by
`animator::tests::parameters_from_the_sim`):

| Parameter | Original setter | Here |
|---|---|---|
| `InputVertical`, `InputHorizontal` | motor speed/direction, sprint forward 1.5, damp 0.1 s (`vThirdPersonAnimator.cs:86-93`) | the body-frame velocity × 1.5 / 6 m/s (sprint speed = 1.5), damp 0.1 s (exponential **(inferred)**) |
| `InputMagnitude` | length, clamped 1.5 (`:90-92`) | same |
| `IsStrafing` | always true (`Motor.cs:329-331`) | true |
| `IsGrounded`, `IsCrouching` | `:72-73` | the sim's `grounded`, `crouched` (dummies count as grounded: the sim never grounds them) |
| `GroundDistance` | sphere cast (`Motor.cs:791-805`) | 0 grounded, else 1: only `GroundDistance > -0.2` reads it |
| `VerticalVelocity` | `:82-84` | the sim's vertical velocity (nothing reads it) |
| `MovesetId` | weapon moveset while the aim pose is on, damp 0.1 s (`WeaponsController.cs:445-453`) | same; the aim pose is on while aiming and 1 s after the last shot or aim (`:34`, `:425-436`) |
| `WeaponId` | `ShootAnimationType` on equip (`:1341`) | same |
| `Idle*` | on equip (`:1340`), when the aim pose ends | same |
| `Aiming*` | aim pressed (`:2104`), firing from the hip (`:1247-1253`) | when the aim pose starts |
| `Reload*` | reload starts (`:2287-2288`) | the sim's `ReloadStarted` |
| `Shoot`, `PickaxeHitTrigger` | every shot (`:1245-1246`) | the sim's `ShotFired`; the graph alternates the swings |
| `Unarmed` | nothing held (`:1329`, `:1414`) | building (the sim holds no weapon then) |
| Jump | `CrossFadeInFixedTime("Jump", 0.1)` below 1 m/s, else `("JumpMove", 0.2)` (`vThirdPersonController.cs:194-204`) | the sim's `Jumped` |
| Death | the body goes away | hidden, as before; a respawn starts a fresh animator |

Driven since: `IsCrawling`, `StopEmote` and the ability parameters (Tasks 12-16); `IsDiving` (on while gliding too),
`IsGliding`, `DivingStrength` and `IsReviving` (Task 23: until then a diver was drawn falling and a reviver standing).
Not driven: `RunSpeedMultiplier` (On The Run; stays 1, the playback rate below covers it), `ThrowBall`. `Drinking`
(a potion's `ChannelAnimationTrigger`) plays while a potion is drunk, and the railgun charges in the aim pose (Task 23).

### Layers and masks in Bevy

```text
root (Add) ─┬─ pickaxe (Blend) ─┬─ upper (Blend) ─┬─ Base Layer clips (all bones)
            │                   │                 └─ UpperBody clips (UpperBody mask)
            │                   └─ PickaxeLayer clips (PickaxeLayer mask)
            └─ Shot delta clips (Shot mask, additive)
```

* **Masks:** every rig node is put in a mask group by body part (Hips and Spine_01-03 Body; Neck,
  Head and everything under it Head; Clavicle/Shoulder/Elbow/Hand arms; fingers and thumbs under a
  hand Fingers; legs down to the toes; other nodes a group no mask removes). A layer's clips mask out
  the groups its `body_mask` leaves out, so UpperBody's reload never touches the legs or the spine
  (test `animator::tests::upper_body_reload_leaves_the_legs_running`). Hips go with Body: Root and
  Body are always in or out together in `PlayerAnimator`, so the split does not matter.
* **Override layers:** Bevy averages a blend node's children by weight; a layer at Unity weight
  `f` gets clip weights summing to `f / (1 − f)` (f capped at 0.999) against the layer below's
  weight 1, which is exactly `lerp(below, layer, f)` on the masked bones. An empty state (UpperBody's
  `New State`) weighs 0, so the base layer shows through, as in Unity.
* **Additive Shot layer:** Unity adds each clip's change from its first frame; Bevy adds the clip's
  values. The Shot clips are rebuilt at load from the GLB's keys as changes from frame 0 (rotation
  `q·q0⁻¹`, translation `t − t0`, scale left out) and added under the root `Add` node.
* **Time:** the animator decides every clip's time and weight each frame and seeks the Bevy player to
  it (speed 0); Bevy only blends.

### Feet and the sim's speed

Clips play in place and the sim moves the body (root motion is not applied, as in the original,
§2). Rule: the base layer plays at `sim horizontal speed / ground speed of the current motion`,
the motion's ground speed being its leaves' ground speeds weighted like the blend; kept within
0.5–2 **(inferred)**, and 1 below 0.3 m/s (standing, air). A clip's ground speed is measured from
the bake: the mean horizontal speed of an ankle while it is within 3 cm of its lowest point (the
standing foot slides back under the body at the walking speed), both feet averaged, at 0.95 scale.
Sprint forward: `SprintUnarmed` 5.92 m/s against the sim's 6 m/s, rate 1.01 (test
`locomotion_follows_the_sim`). The original plays at rate 1 (× `RunSpeedMultiplier`), so its feet
slide where its clips are slower than the motor.

### Skins (Task 09)

Every avatar draws the skin its roster entry names (dummies and anyone without one wear the default);
the 27 skins and how they were built are in [skins.md](skins.md). A skin is a GLB with its own skeleton
under the same joint names, so what is described above runs unchanged: the clips of `character.glb`
find the skin's joints by name path (the skin carries a two-frame `rest` clip, because Bevy's glTF
loader only makes a skeleton an animation root, with a target on every joint, if some clip moves it),
and the masks, layers and IK use the joint names. The model is the skin's scene under the same 180° Y
turn, lifted by the skin's `ground_offset` ([skins.md](skins.md) §3: a skin with longer legs would
otherwise sink). The weapon and off-hand sockets are the skin's own `defaultHandler` and
`LHandHolder`. A clip channel for a joint the skin lacks (fingers on the six older packs) does
nothing. The fallback while a skin has no file is in [skins.md](skins.md) §5.

### Weapon grips

**Original.** `WeaponModel.AddToPlayerLoadout` parents the weapon to the skin pack's `DefaultHandler`
and sets its local position to zero and rotation to identity (`DEC/WeaponModel.cs:201-212`), so the
prefab root's own transform is dropped and the weapon's parts keep their place relative to the root.
Two transforms inside the prefab matter to the animation: `_aimReference` (its forward is where the
barrel points) and `_handIKTarget` (where the off hand goes); both are read in §9 "Aim IK". The
pickaxe is the exception: `MeleeWeaponModel.AddToPlayerLoadout` puts it at the local transform of its
`_handIKTarget` (`DEC/MeleeWeaponModel.cs:44-52`), and `SwitchAxeHand` re-parents it to the off-hand
anchor `LHandHolder` during the swing states that have `_isAlternativeHandHolding`
(`DEC/MeleeSwingBehaviour.cs:5-8`, `DEC/MeleeWeaponModel.cs:112-136`): `SwingLeft` has it set,
`SwingRight` does not, and the pickaxe goes back to the main hand when the swing ends.

**Here.** `tools/scripts/extract_weapon_grips.py` reads the five prefabs (`ARPoly`, `ShotgunPoly`,
`Sniper`, `9mmPistol`, `Pickaxe_0`) and `PlayerIK`'s numbers into `animator.ron` (`grips`, `player_ik`);
`WeaponDef.animation` (in `weapons.ron`) carries the align and IK flags. In the client
(`character.rs`, `Library::grip`, `hold`) each weapon's parts are placed relative to the prefab's
root, the root is put at the socket with identity, and the pickaxe takes `Pickaxe_0`'s `_handIKTarget`
transform (-0.021, -0.364, -0.101 m) and changes to `LHandHolder` for `SwingLeft`. **(inferred)**: the
weapon's world scale stays 1, so inside the 0.95-scaled character it is 1/0.95 locally: `SetParent`
with one argument keeps the world scale and the code only zeroes the position and rotation.

| Weapon | Prefab | Held at | `_aimReference` position (m) | `_handIKTarget` position (m) |
|---|---|---|---|---|
| Pickaxe | `Pickaxe_0` | its `_handIKTarget` | (-0.009, 0.241, -0.059) | (-0.021, -0.364, -0.101) |
| Shotgun | `ShotgunPoly` | socket, identity | (-0.008, 0.050, 0.277) | (-0.085, 0.039, -0.331) |
| Assault rifle | `ARPoly` | socket, identity | (0.101, 0.074, 0.345) | (-0.074, 0.040, -0.234) |
| Sniper | `Sniper` | socket, identity | (-0.005, 0.062, 0.427) | (-0.035, -0.004, -0.167) |
| 9mm pistol | `9mmPistol` | socket, identity | (0.101, 0.074, 0.345) | (-0.026, -0.081, 0.017) |

(Unity space, inside the prefab root; the client mirrors them like every ripped transform.)

### Aim IK (`PlayerIK`)

**Original** (`DEC/PlayerIK.cs`). The clips hold one aim pose; what makes the arms follow the look is
`PlayerIK`, which runs in `LateUpdate`, after the animation:

* The **aim point** is the camera's position plus its forward × 100 m for the player's own character
  (`Update`, `:130`); every other player's character lerps towards the aim point its owner sends in the
  PhotonView stream (`OnPhotonSerializeView`, `:306-316`) at `_aimPositionLerpSpeed` (`:135`).
* Only while `IsAiming || IsAimingPoseActive` (`LateUpdate`, `:139-152`): `RotateAimArm`,
  `RotateAimHand`, `UpdateArmsIK`.
* `RotateAimArm` / `RotateAimHand` (`:173-228`): an alignment weight rises to 1 at
  `_smoothArmAlignWeight` per second (4) and is 0 otherwise; with the weapon's `AlignRightUpperArmToAim`
  / `AlignRightHandToAim` and a weight above 0.1, the bone gets `FromToRotation(bone.InverseTransformDirection(aimReference.forward),
  bone.InverseTransformDirection(aimPoint − aimReference.position))`, smoothed with
  `Lerp(previous, target, _smoothArmIKRotation × (0.001 + dt))` (30), only while the aim point is within
  `_maxAimAngle` of the head's forward; the bone's local rotation is then multiplied by
  `Quaternion.Euler(NormalizeAngle(smoothed.eulerAngles) × weight × clamp01(UpperBody normalizedTime))`.
  Upper arm first, then the hand.
* `UpdateArmsIK` (`:230-304`): the off (left) hand is put on the weapon's `_handIKTarget` with
  `vIKSolver` (`DEC/Invector/IK/vIKSolver.cs`) when the weapon's `UseIKOn*` flag for the situation holds
  (`UseIKOnAiming` while the aim pose is on) and the player is grounded or aiming; its weight goes to 1
  at 10 per second and back to 0 at 25; `DisableIKOnShot` turns it off.
* `UpdateWeaponAnimationRotation` (`:318-337`): the weapon model's rotation eases (10 per second) to the
  weapon's idle, aiming or reload rotation of its `AnimationSettings`, or back to its original rotation
  when that is zero.
* **Spine, chest and head: nothing.** No code of the original turns them towards the look:
  `IKOffsetSpine` (spine and head offsets of `IKAdjust`) is a data class only `_weaponIKAdjustList`
  could feed, and that is unset on the prefab; the controller's `HeadTrack` is a state tag no script
  reads. Aiming up and down shows in the right arm, the hand, the weapon and the off hand, as here.
* The numbers on the `PolyPlayer` prefab (not the field defaults 10 and 60): `_aimPositionLerpSpeed`
  12, `_maxAimAngle` 90, `_smoothArmIKRotation` 30, `_smoothArmAlignWeight` 4,
  `_rotateWeaponByAnimationSpeed` 10; no `_weaponIKAdjustList`. All five weapons of the Practice kit
  have both align flags and `UseIKOnAiming` set and every rotation zero (`weapons.ron`).

**Here** (`crates/sim/src/ik.rs`, the client's until Task 23, 7 tests; `sim::rig::aim`; `character.rs`:
`aim_ik`). The same recipe on the same bones, per avatar with a weapon that has IK, after Bevy's
animation systems and before transforms propagate, while the animator's aim pose is on (the same
condition as `IsAiming || IsAimingPoseActive`, §"Parameters"): the aim point is 100 m along the
forward of the camera the sim computes for the avatar (the own one moves with recoil and shake; the
others' use their snapshot's yaw and pitch and ease at 12 per second like the original's lerp), the
arm and hand alignment has the original's weights, rates and clamps, and the left hand reaches the
weapon's `_handIKTarget` with a two-bone solver (upper arm, forearm, hand; `vIKSolver`'s elbow rule,
bending the way the animated arm already bends, as with no hint object) at weight 10 up and 25 down
per second. The maths is in the character's mirrored
space with the original's recipe: a mirror negates each Euler angle, which scaling and wrapping
commute with, so the results are the mirror images of Unity's.

The pure parts are tested: `normalize_angle`, `euler_scaled` (the Euler mapping Unity uses, glam's
`YXZ`), `from_to`, the align step (a straight arm is degenerate, so the test bends it), the weights
and the left hand. The aim *pitch* shows on the body (screenshots up, level, down).

Differences:

| Original | Here |
|---|---|
| The other players' aim point is sent over the network | derived from their look angles in the snapshot (no new field) **(inferred)**: the original sends the camera's point, the same thing |
| The head-forward limit (`_maxAimAngle`) is measured at `_aimAngleReference`, a child of the animated head | at the right upper arm, against the body's forward, which follows the look; only differs when the aim is far to the side of the body **(inferred)** |
| Bots' visual aiming point | no bots |
| `UpdateWeaponAnimationRotation` | not ported: every Practice weapon has zero rotations, which the original maps to the weapon's original rotation (no change) |
| IK state when the aim pose ends | left as it was, like the original (the weights are only reset in the `else` branches while the pose is on) |
| Foot IK on `Strafing Crouch` (a tag in the controller) | nothing to port: no script of `DEC/` implements `OnAnimatorIK` or reads the tags `HeadTrack` and foot IK |

### Mirrored crouch walks

**Original.** Three children of the `Strafing Crouch` blend tree (moveset 0, position (0.5, 0),
(0.5, 0.5) and (-0.5, -0.5)) have `m_Mirror: 1` (`EXP/Assets/AnimatorController/PlayerAnimator.controller:1891,
1899, 1907`): `Crouch_WalkLeft`, `Crouch_WalkLeftForward` and `Crouch_WalkBackRight`, at time scale 2 and
cycle offset 0.5, play as their mirror images, so the left-side walks that the clips only have for one
side exist for the other. Unity mirrors humanoid clips in muscle space.

**Here.** Our clips are bone rotations, and this rig's bone axes on the left and the right are not mirror
images of each other, so `charbake` mirrors the *motion*: for every bone it takes the turn away from
the rest pose in world space, reflects it across the middle plane (x to -x) and gives it to the bone's
partner (`_L` to `_R` and back); bones without a side that hang below a side bone stay rigid with it,
other bones without a side are reflected in place, the hips' position goes from x to -x, bone lengths
stay the node's own. `charbake ... --mirror <glob>` writes the matching clips twice, the second named
`<clip>@mirror` ([§6](#6-converting-to-glb-toolscharbake)); the animator plays `<clip>@mirror` for a
mirrored child (`animator.rs`, `Leaf::asset`), and an older GLB without it plays the clip unmirrored as
before. Tests: mirroring twice gives the clip back; a mirrored clip's left bones do what the source's
right bones did (on the real data and a small fixture); the animator names the three mirrored clips.
**(inferred)**: this geometric reflection equals Unity's muscle-space mirror for this symmetric
character.

### Toon shading

**Original.** Every player material uses a Toony Colors Pro 2 shader: `PlayerToonShader` and its
variants `…Mythic`, `…Mythic_Specular`, `…Mythic_Specular_Pattern`, `…Emission` and
`…MythicTransparent` (the faces: alpha blended), plus `BasicToonShader` (the snowman's snow)
(`EXP/Assets/Shader/*.shader`). AssetRipper writes only their property lists and a dummy body
(`//DummyShaderTextExporter`), so **the shader code is not in the export**; the model below is
reconstructed from the properties and TCP2's published shading model **(inferred)**. The properties of
`PlayerToonShader`: `_Color`, `_HColor` (default 0.75) and `_SColor` (0.2), `_BaseMap`,
`_LightWrapFactor` (0.5), `_SpecularColor` (0.5) and its texture `_SpecularColor2`,
`_SpecularShadowAttenuation` (0.25), `_SpecularRoughnessPBR` (0.5), `_UseRim` with `_RimColor`,
`_RimMin` (0.5) and `_RimMax` (1), `_SilhouetteColor` and `_SilhouetteEnabled`, `_TintColor` and
`_TintAlpha`; the Mythic and Emission variants add `_RampThreshold`, `_RampSmoothing`, `_Emission` (a
texture) and `_Emission1` (its HDR colour). The plain `PlayerToonShader` declares no ramp properties,
yet its materials still carry `_RampThreshold` and `_RampSmoothing` values (the default skin: 0.4 and 1);
they are used as they are **(inferred)**. The values of every material are in the data (the
extractor keeps them, §6 of this file and [skins.md](skins.md)): for example the default skin uses
`_HColor` white, `_SColor` black-ish, wrap 0.96, ramp threshold 0.73 and smoothing 0.34.

**Here** (`crates/client/src/toon.rs` and `toon.wesl`): a Bevy `Material` with its own fragment shader,
fed per material with the Unity material's numbers (read from the GLB's material extras when the scene
is ready; sRGB colours converted to linear):

* albedo = `_BaseMap` × `_Color`;
* the light is wrapped (`(N·L + wrap) / (1 + wrap)`), run through a smoothstep ramp
  (`_RampThreshold`, `_RampSmoothing`) and picks a colour between `_SColor` and `_HColor`;
  diffuse = albedo × (ambient + sun × that colour) × 0.6;
* a GGX highlight with `_SpecularRoughnessPBR`, in `_SpecularColor`, weaker in shadow
  (`_SpecularShadowAttenuation`);
* with `_UseRim`, a fresnel edge between `_RimMin` and `_RimMax` blends the silhouette to
  `_RimColor` (alpha = strength);
* emission = the emission texture × `_Emission1` (only where the material has an emission texture);
* the hit flash is added as a white wash (the original's `_TintColor`/`_TintAlpha` through
  `PlayerEffects`); the result is tonemapped with the scene's own ACES curve.

The 0.6 factor is a calibration, not a number from the original: lit like the scene's standard materials
the characters came out much paler than the original's own beauty renders of the same skins
(`Quick_Beauty` and the other thumbnails in the export), so it was chosen by comparing them. (The
plain `Default` mannequin is the exception that is not an error: its store icon `flat-select-BasicBlue`
is a deeper blue than its material's `_Color` (0.40, 0.61, 1.0), which is what the game draws.)

Not reproduced: the silhouette pass (`_SilhouetteEnabled`), `_SpecularColor2` (the specular map), the
`…Pattern` variant's pattern texture, and anything TCP2 does that these properties do not name. Since Task 20
the code itself is known and used ("Toon shading, exactly", below), received shadows included.

**Building pieces and the ground (Task 10, Super's answer 2026-12-07, `brainstorm.md` §1.24).** Pieces use
`FadeToonShader`, the same family without rim, emission or specular map; the ground uses `BasicToonShader`
(`FadeToonShader`'s sibling, with an emission slot it does not use). The same `ToonMaterial` draws both with
their materials' numbers (`ToonMaterial::brick` and `::ground` in `toon.rs`; the piece GLBs and the ground
carry no extras, so the numbers are written there with the file they come from):

| Material | Shader | `_HColor` | `_SColor` | threshold / smoothing / wrap | specular |
|---|---|---|---|---|---|
| `Material/Builds_Brick.mat` | `FadeToonShader` | (0.64, 0.66, 0.75) | (0.33, 0.36, 0.55) | 0.5 / 0.2 / 1 | black (none) |
| `Material/Ground08.mat` | `BasicToonShader` | (0.71, 0.71, 0.71) | (0.14, 0.14, 0.14) | 0.4 / 1 / 1 | 0.5, roughness 0.9 |

Pieces are drawn on both sides (`double_sided`: edit shapes are mirrored with a negative scale), the ground
keeps its 10 × 10 tiling (`uv` = Unity's `_BaseMap_ST`). The same 0.6 brightness applies **(inferred)**. Not
reproduced: `FadeToonShader`'s fade (`_RenderingMode`, the placement dissolve); received shadows since Task 20. Before and
after: `ignored/screenshots/task10/00_toon_before.png`, `00_toon_after.png`.

### Toon shading, exactly (Task 20)

The shader code is in the **build** even though the export has only dummies: each `Shader` object of the level
files carries its compiled DX11 programs, which were read with UnityPy and a DXBC disassembler (Task 20 scratch, not
committed) for `BasicToonShader`, `FadeToonShader`, `PlayerToonShader` and its variants, the main light's forward pass
without lightmaps. They are TCP2's "Hybrid" shaders; per fragment, in gamma space (the project's colour space):

* `ndl = saturate((N·L + _LightWrapFactor) / (1 + _LightWrapFactor))`;
* `ramp = smoothstep(_RampThreshold - _RampSmoothing/2, _RampThreshold + _RampSmoothing/2, ndl)` in `BasicToonShader`,
  `FadeToonShader` and the Mythic/Emission variants; **`ramp = ndl`** in plain `PlayerToonShader` (no ramp step in its
  code: the `_RampThreshold`/`_RampSmoothing` its materials carry are unused);
* `ramp *= atten`, the main light's shadow: `lerp(1, shadow map, m_Shadows.m_Strength)`, faded to 1 over the last
  `m_CascadeBorder` of the shadow distance by squared distance (URP's `MainLightRealtimeShadow`,
  `GetMainLightShadowFade`);
* `colour = albedo × (ramp × light × _HColor + (1 - saturate(ramp × max(light.rgb))) × _SColor)`, `light` =
  `m_Color × m_Intensity`; with `_UseRim` the lit albedo turns into `_RimColor` by `smoothstep(_RimMin, _RimMax,
  1 - |V·N|)` (TCP2's rim outline);
* plus `albedo × SampleSH9(N)` (the scene's ambient probe, made gamma), a GGX highlight
  `sqrt(max(D × π/20, 1e-4)) × ndl × (1 - 0.28 × r³) × saturate(atten × ndl + _SpecularShadowAttenuation) × light ×
  _SpecularColor` (r = `_SpecularRoughnessPBR`), and the emission;
* clamped to 1 (LDR), not tonemapped.

**Here** `toon.wesl` `original()` computes exactly this whenever the match's scene is lit the original's way
(`render20.rs`; switch `post`), with Bevy's shadow map for the `atten` term (`fetch_directional_shadow`). The 0.6
brightness and the ACES curve of "Toon shading" above remain only for `--without post` and the menus' characters (no
match: no scene light). The additional lights' loop of the compiled code is not ported (no point lights).

### Gaps (what Bevy's graph or this port does not do)

| Gap | Closest equivalent here |
|---|---|
| Foot IK | none, and none in the build (Task 20 checked): no script implements `OnAnimatorIK` or builds a foot `vIKSolver` (`DEC/PlayerIK.cs` makes only the two hand solvers, `:260-264`; `DEC/Invector/IK/vIKSolver.cs` is the only other IK code); `PlayerAnimator.controller` ticks Unity's own `m_IKOnFeet` on `LandLow`, `Free Movement`, `Strafing Movement`, `Strafing Crouch`, `Crawling`, `Standing`, `Revive`, which only pins the retargeted feet to where the clip had them (no ground raycast); the bake samples the clips on this rig already, so the feet follow the clips. Switch `foot-ik` has nothing to switch |
| Humanoid retargeting at runtime | not needed: the bake already sampled the clips on this rig; the other skins use the same clips, Violet's three own clips only after its own bake ([skins.md](skins.md) §3, §7) |
| Unity's damper for `SetFloat(…, dampTime)` | exponential with time constant `dampTime` **(inferred)** |
| Interruptible transitions | none needed: every `PlayerAnimator` transition has interruption source 0 |
| Toon shader details (silhouette pass, specular map) | see "Toon shading"; received shadows since Task 20 ("Toon shading, exactly") |
| Effects of the skins (particles, lines, rim outlines, dissolve) | not drawn ([skins.md](skins.md) §6) |
| `ThrowBall` | left at its default (see "Parameters") |
