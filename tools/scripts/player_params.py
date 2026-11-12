"""player area: build ignored/re/player/player_params.csv (+ mode_player_params.csv, armor_levels.csv, weapon_camera_move.csv).

player_params.csv columns: component, field, value, note, source.
 - prefab rows come from Resources/PolyPlayer.prefab (the real player prefab); ACTk Obscured* fields are
   `fakeValue` member (the inspector value; the XOR-hidden copy was not decoded) and flagged in `note`.
 - scene rows come from Scenes/Maps/NormalMap.unity (vThirdPersonCamera, CameraManager, MainCamera).
 - 'code' rows are constants hard-coded in the decompiled C# (file:line in `source`).
Read-only on ignored/; writes only ignored/re/player/.
"""
import sys, os, csv, re, glob
sys.path.insert(0, os.path.dirname(__file__))
from player_yaml import *
import player_layers as PL

OUT = os.path.join(ROOT, "ignored/re/player")
os.makedirs(OUT, exist_ok=True)
rows = []
PREFAB = "Assets/Resources/PolyPlayer.prefab"


def add(comp, field, value, note, source):
    rows.append([comp, field, value, note, source])


def flat(v, note_obscured=False):
    if isinstance(v, dict) and "hiddenValue" in v and obscured(v) is not None and "cryptoKey" not in v:
        val, kind = obscured(v)
        if v.get("fakeValueActive") and v.get("fakeValue") != val:
            kind += " (decoded %s != fakeValue %s)" % (val, v.get("fakeValue"))
        return val, "ACTk " + kind + " decoded from hiddenValue"
    if isinstance(v, dict) and "fakeValue" in v:
        return v["fakeValue"], "ACTk Obscured (not decoded): fakeValue"
    if isinstance(v, dict) and set(v) == {"serializedVersion", "m_Bits"}:
        return "%d (%s)" % (v["m_Bits"], "+".join(PL.decode(v["m_Bits"]))), "LayerMask"
    if isinstance(v, dict) and "m_Curve" in v:
        keys = v["m_Curve"]
        return " ".join("(t=%.4g v=%.4g)" % (k["time"], k["value"]) for k in keys), "AnimationCurve keys (time,value; tangents in prefab)"
    if isinstance(v, dict):
        return " ".join("%s=%s" % (k, x) for k, x in v.items()), ""
    return v, ""


# ---------------------------------------------------------------- prefab
docs = load_docs(EXP + "/" + PREFAB)
by_id = {d["file_id"]: d for d in docs}
go_name = {d["file_id"]: d["data"].get("m_Name") for d in docs if d["type"] == "GameObject"}
tf_father = {}
go_tf = {}
for d in docs:
    if d["type"] == "Transform":
        go_tf[d["data"]["m_GameObject"]["fileID"]] = d["file_id"]
        tf_father[d["file_id"]] = d["data"]["m_Father"]["fileID"]
tf_go = {v: k for k, v in go_tf.items()}


def path_of(g):
    p = []
    while g:
        p.append(go_name.get(g, "?"))
        g = tf_go.get(tf_father.get(go_tf.get(g), 0))
    return "/".join(reversed(p))


WANT_MB = {
    "vThirdPersonController": ["groundLayer", "groundMinDistance", "groundMaxDistance", "locomotionType", "freeRotationSpeed", "strafeRotationSpeed",
        "jumpTimer", "BounceTimer", "airControlPower", "airSpeed", "jumpHeight", "jumpAirControl", "jumpForward", "BounceHeight", "useRootMotion",
        "freeWalkSpeed", "freeRunningSpeed", "freeSprintSpeed", "crawlSpeed", "strafeWalkSpeed", "strafeRunningSpeed", "strafeSprintSpeed", "flySpeed",
        "KnockbackMultiplier", "stepOffsetEnd", "stepOffsetStart", "stepSmooth", "slopeLimit", "extraGravity", "isAlwaysGrounded", "CheckForStepOffset",
        "EnableExtraGravity", "_divingMinCameraAngle", "_divingMaxCameraAngle", "_divingMinVerticalVelocity", "_divingMaxVerticalVelocity",
        "_divingHorizontalSpeedMultiplier", "_divingStrengthControl", "_glidingMaxVerticalVelocity", "_glidingHorizontalSpeedMultiplier",
        "_divingToGlidingEaseSpeed", "_fallStopDistance", "AnimationSpeedDampTime", "_distanceForSlowUpdate", "_customJumpAirControlPowerTimeout"],
    "PlayerController": ["isStrafing", "OffenceMultiplier", "currentState"],
    "PlayerHealth": None, "PlayerRevive": None, "PlayerJetpack": None, "PlayerEffects": ["_dissolveLength", "_bodyDissappearDistance", "_createHitEffectOnHit"],
    "FootStepManager": None, "PlayerIK": None, "WeaponsController": ["timeToStayInAim", "_autoShootDelay", "_autoShootGracePeriod", "_buildingsLayerMask",
        "_playersLayerMask", "_otherHitsLayerMask", "_autoAimMask"],
    "LegacyMagneticAimAssist": None, "AimAssistEnemyFollower": None,
}
SKIPF = {"m_ObjectHideFlags", "m_CorrespondingSourceObject", "m_PrefabInstance", "m_PrefabAsset", "m_GameObject", "m_EditorHideFlags", "m_EditorClassIdentifier", "m_Script", "m_Name", "m_Enabled"}
for d in docs:
    t = d["type"]
    dd = d["data"]
    g = dd.get("m_GameObject", {}).get("fileID")
    p = path_of(g) if g else ""
    if t == "MonoBehaviour":
        cls = script_class(dd)
        short = cls.split(".")[-1]
        if short in WANT_MB:
            keep = WANT_MB[short]
            for k, v in dd.items():
                if k in SKIPF or (keep is not None and k not in keep):
                    continue
                if isinstance(v, dict) and set(v) <= {"fileID", "guid", "type"}:
                    continue
                if isinstance(v, list) and (not v or all(isinstance(x, dict) and "fileID" in x for x in v)):
                    continue
                val, note = flat(v)
                add(short, k, val, note, PREFAB + " (%s)" % p)
    elif t in ("Rigidbody", "CapsuleCollider", "SphereCollider", "Animator") and (p == "PolyPlayer" or re.search(r"PolyPlayer/(LegsCollider|CrawlCollider|ReviveCollider|AutoAim|AutoShootCanceller)$", p) or "HeadCollider" in p or p.endswith("/Collider") or p.endswith("Spine_01") or p.endswith("Spine_02")):
        for k, v in dd.items():
            if k in SKIPF or k in ("m_IncludeLayers", "m_ExcludeLayers", "m_LayerOverridePriority", "m_ProvidesContacts", "m_InertiaTensor", "m_InertiaRotation", "m_CenterOfMass", "m_ImplicitCom", "m_ImplicitTensor", "m_WarningMessage"):
                continue
            if isinstance(v, dict) and set(v) <= {"fileID", "guid", "type"}:
                continue
            val, note = flat(v)
            if t == "Rigidbody" and k == "m_Constraints":
                note = "112 = FreezeRotationX|Y|Z (16+32+64); position free"
            if t == "Rigidbody" and k == "m_CollisionDetection":
                note = "1 = Continuous"
            if t == "Rigidbody" and k == "m_Interpolate":
                note = "1 = Interpolate"
            add(t + "(" + p.replace("PolyPlayer/QUICK/Root/Hips/", "") + ")", k, val, note, PREFAB)
# root GameObject layer/tag + sub GameObject layers (used by the hitbox / collision logic)
for d in docs:
    if d["type"] == "GameObject":
        dd = d["data"]
        p = path_of(d["file_id"])
        if p.count("/") <= 1 or "Collider" in p or "Spine_0" in p:
            add("GameObject(" + p.replace("PolyPlayer/QUICK/Root/Hips/", "") + ")", "layer / tag", "%s (%s) / %s" % (dd["m_Layer"], PL.names[dd["m_Layer"]], dd["m_TagString"]), "", PREFAB)

# ---------------------------------------------------------------- scene camera (NormalMap)
SCENE = "Assets/Scenes/Maps/NormalMap.unity"
lut = script_lut()
SC = re.compile(r"m_Script: \{fileID: (-?\d+), guid: ([0-9a-f]{32})")
go_n = {}
hits = []
for cid, fid, lines in iter_raw(EXP + "/" + SCENE):
    if cid == 1:
        for l in lines:
            if l.startswith("  m_Name:"):
                go_n[fid] = l[9:].strip()
                break
    elif cid == 114:
        for l in lines:
            s = SC.search(l)
            if s:
                r = lut.get((s.group(2), int(s.group(1))))
                if r and r["class"] in ("vThirdPersonCamera", "CameraManager"):
                    hits.append(parse_lines(cid, fid, lines))
                break
    elif cid == 20:
        d = parse_lines(cid, fid, lines)
        hits.append(d)
for h in hits:
    dd = h["data"]
    g = dd.get("m_GameObject", {}).get("fileID")
    if h["class_id"] == 20:
        if go_n.get(g) != "vThirdPersonCamera":
            continue
        for k in ("field of view", "near clip plane", "far clip plane", "m_CullingMask", "m_ClearFlags"):
            val, note = flat(dd[k])
            add("Camera(MainCamera)", k, val, note, SCENE)
        continue
    cls = script_class(dd)
    for k, v in dd.items():
        if k in SKIPF or k in ("indexList", "indexLookPoint", "currentStateName", "movementSpeed", "Height", "shouldMoveCamera"):
            continue
        if isinstance(v, dict) and set(v) <= {"fileID", "guid", "type"}:
            continue
        val, note = flat(v)
        add(cls, k, val, note, SCENE + " (GameObject 'vThirdPersonCamera')")

# ---------------------------------------------------------------- project settings
for k, v, src in [("gravity", "(0, -9.81, 0)", "ProjectSettings/DynamicsManager.asset"), ("defaultContactOffset", 0.01, "ProjectSettings/DynamicsManager.asset"),
                  ("defaultSolverIterations", 6, "ProjectSettings/DynamicsManager.asset"), ("defaultSolverVelocityIterations", 1, "ProjectSettings/DynamicsManager.asset"),
                  ("bounceThreshold", 2, "ProjectSettings/DynamicsManager.asset"), ("sleepThreshold", 0.005, "ProjectSettings/DynamicsManager.asset"),
                  ("defaultMaxDepenetrationVelocity", 10, "ProjectSettings/DynamicsManager.asset"), ("autoSyncTransforms (project default; PlayerController.ChangeState toggles it)", 0, "ProjectSettings/DynamicsManager.asset"),
                  ("queriesHitTriggers", 1, "ProjectSettings/DynamicsManager.asset"), ("queriesHitBackfaces", 0, "ProjectSettings/DynamicsManager.asset"),
                  ("Fixed Timestep (s) => FixedUpdate = 20 Hz", 0.05, "ProjectSettings/TimeManager.asset"), ("Maximum Allowed Timestep", 0.33333334, "ProjectSettings/TimeManager.asset"),
                  ("Time.timeScale", 1, "ProjectSettings/TimeManager.asset")]:
    add("Physics/Time", k, v, "", src)

# ---------------------------------------------------------------- code constants (decompiled C#, file:line)
C = "ignored/decompiled/1v1/"
code = [
    ("vThirdPersonController", "Sprint input forced on", "Sprint(true) every frame in vThirdPersonInput.SprintInput => isSprinting always true", C + "Invector/CharacterController/vThirdPersonInput.cs:89,124-127"),
    ("vThirdPersonAnimator.OnAnimatorMove", "speed tier thresholds", "num=(sprint?1.5:1)*(crouch?0.5:1)*channelMult*generalMult; strafe: num<=0.5 walk, <=1 run, >1 sprint speed; crawl uses crawlSpeed", C + "Invector/CharacterController/vThirdPersonAnimator.cs:114-165"),
    ("vThirdPersonMotor.ControlSpeed", "ground velocity lerp (strafe)", "velocity = Lerp(velocity, dir*speed, 20*dt) (dt during knockback)", C + "Invector/CharacterController/vThirdPersonMotor.cs:535-566"),
    ("vThirdPersonMotor", "KNOCKBACK_LOSS_OF_CONTROL_MULT", 0.0005, C + "Invector/CharacterController/vThirdPersonMotor.cs:32"),
    ("vThirdPersonMotor.ApplyKnockback", "velocity damping before impulse (grounded/air)", "0.2 / 0.8", C + "Invector/CharacterController/vThirdPersonMotor.cs:447-454"),
    ("vThirdPersonMotor.ApplyKnockback", "control-loss duration", "force.magnitude * 0.0005 s", C + "Invector/CharacterController/vThirdPersonMotor.cs:453"),
    ("vThirdPersonMotor.CheckGround", "extra gravity while airborne", "AddForce(up*extraGravity*dt, VelocityChange) every Update => about -10 m/s^2 on top of PhysX -9.81; x2 in the near-ground band", C + "Invector/CharacterController/vThirdPersonMotor.cs:752-764"),
    ("vThirdPersonMotor.CheckGroundDistance", "ground sphere-cast", "origin pos+up*r, radius 0.9*capsule.radius, dir down, length r+2, mask groundLayer; groundDistance = round(hit.distance - 0.1*r, 2), else 10", C + "Invector/CharacterController/vThirdPersonMotor.cs:791-805"),
    ("vThirdPersonMotor.CheckGround", "grounded rule", "groundDistance <= _fallStopDistance(0.08) => grounded; >= groundMinDistance 0.2 (0.5 if horizontal speed^2 > 1) => airborne", C + "Invector/CharacterController/vThirdPersonMotor.cs:739-752"),
    ("vThirdPersonMotor.Sliding", "slide on steep slope", "angle > slopeLimit+1 and <= 85 and groundDistance<=0.05: vy = -clamp((angle-slopeLimit)*2, 0, 10)", C + "Invector/CharacterController/vThirdPersonMotor.cs:812-833"),
    ("vThirdPersonMotor.AirControl", "air steering (FixedUpdate)", "lerp(vel, forward*jumpForward*speed + right*jumpForward*direction, jumpTimePassed*airControlPower); clamp(|(direction,speed)|)=1.5", C + "Invector/CharacterController/vThirdPersonMotor.cs:602-688"),
    ("vThirdPersonMotor.ControlJumpBehaviour", "jump", "while jumpCounter>0 (jumpTimer 0.2s) vy = jumpHeight (5.5) each Update; bounce pads (tag Bounce): vy = BounceHeight 30 for BounceTimer 1.8 s", C + "Invector/CharacterController/vThirdPersonMotor.cs:585-600"),
    ("vThirdPersonController.Jump", "preconditions", "IsGrounded && !isJumping && !IsCrawling && !isGodMode; if crouching, Jump only un-crouches", C + "Invector/CharacterController/vThirdPersonController.cs:139-153"),
    ("vThirdPersonController.Crouch", "camera height crouch offset", "_crouchHeight = camera.Height - 0.5 (1.5 -> 1.0)", C + "Invector/CharacterController/vThirdPersonController.cs:83,105-116"),
    ("vThirdPersonController.ChangeJumpMultiplier", "jump multiplier side effect", "jumpHeight*=1+p/100; extraGravity*=(1+p/100)*3", C + "Invector/CharacterController/vThirdPersonController.cs:293-306"),
    ("vThirdPersonController.UpdateSpeedMultipliers", "speed scaling", "strafe{Walk,Running,Sprint}Speed and flySpeed = default * channelSpeedMultiplier * generalSpeedMultiplier", C + "Invector/CharacterController/vThirdPersonController.cs:270-276"),
    ("PlayerController.Awake", "PhotonNetwork.SendRate / SerializationRate", 24, C + "PlayerController.cs:361-362"),
    ("PlayerController.Awake", "MotionGenerator interpolation latency", "1/24 + fixedDeltaTime = 0.0917 s", C + "PlayerController.cs:365"),
    ("MotionGenerator (AnyAsync.dll)", "InterpolationLatency default / ErrorCorrectionSpeed / TimeCorrectionSpeed", "0.12 / 10 / 3", "ignored/re/player/MotionGenerator.decompiled.cs.txt:22-26"),
    ("PlayerController.OnPhotonSerializeView", "fields sent per update", "position(V3), rotation(Q), velocity(V3), speed, direction, isGrounded, isSprinting, isCrouching, isCrawling", C + "PlayerController.cs:689-726"),
    ("PlayerController.Start", "remote players", "Rigidbody FreezePositionY + useGravity=false for non-owners (until master-client switch gives them back physics for bots)", C + "PlayerController.cs:444-448,929-937"),
    ("PlayerController.HandleFalling", "fall tracking", "records y when leaving ground; on landing calls Health.HandleFallDamage(lastY, newY); glide starts when Y <= Map.GlideStartingHeight while diving", C + "PlayerController.cs:839-870"),
    ("PlayerController.GetHitInfo", "headshot rule", "collider tag == Head and weapon CanHeadshot", C + "PlayerController.cs:673"),
    ("PlayerController.InitializePlayerHitBoxSize", "hitbox scale", "Firebase PlayerSettings.HitBoxSizeMultiplier scales radii; Spine_01/Spine_02/Collider x1, HeadCollider x2", C + "PlayerController.cs:39-45,782-808"),
    ("PlayerController.CanAct", "can act", "game CanPlayersAct && !dead && !diving && !gliding && !downed", C + "PlayerController.cs:297-307"),
    ("PlayerController.PlayerId", "id", "bot: 1000 + ViewID; human: photonView.CreatorActorNr", C + "PlayerController.cs:331-338"),
    ("PlayerController.Respawn", "respawn re-uses the object", "Health.ResetProperties, collider enable, position set (only BotController calls it; humans respawn by PhotonNetwork.Instantiate)", C + "PlayerController.cs:517-531"),
    ("PlayersManager", "_minimumRespawnTime", 2, C + "PlayersManager.cs:16"),
    ("PlayerHealth", "PlayerHitTimeRange (last-hit attribution window)", "5 s", C + "PlayerHealth.cs:28,399"),
    ("PlayerHealth.HealthBleed", "downed bleed", "TakeHit(\"DownedBleed\", 5 dmg) every 1 s (pierces armor)", C + "PlayerHealth.cs:353-360"),
    ("PlayerHealth.Revive", "revive HP", "_maxHealth * (_reviveHealthPercent/100) integer math (100 => full)", C + "PlayerHealth.cs:266-282"),
    ("PlayerHealth.PlayerDown", "downed HP", "MaxDownedHealth = _maxHealth", C + "PlayerHealth.cs:88,248-264"),
    ("PlayerHealth.HandleFallDamage", "formula", "x=(lastY-newY-12.6); if x>=0: damage = curve(x/(22.5-12.6)) * maxHealth, pierces armor, only for photonView.IsMine && mode.IsFallDamageEnabled", C + "PlayerHealth.cs:410-421"),
    ("PlayerHealth.ApplyHit", "damage routing", "downed: HP only; armor>0 && !pierce: armor first, overflow to HP; else HP (heals armor with overshoot); clamps 0..max", C + "PlayerHealth.cs:499-523"),
    ("PlayerHealth.ShieldRegenCoroutine", "shield regen", "every _regenIntervalInSeconds(5s) heal _shieldRegen (prefab 0 + armor BonusShieldRegen*maxArmor ceil) while armor<max", C + "PlayerHealth.cs:585-594,297-300"),
    ("PlayerHealth.OnPlayerDied", "siphon", "killer (local) heals mode.Siphon via HealPlayer (health first, overflow to armor)", C + "PlayerHealth.cs:663-673"),
    ("PlayerHealth.UpdateStartingHealthAndArmor", "starting values", "ceil(max * StartingHealth/100) etc. (0 means leave full) - per mode, see mode_player_params.csv", C + "PlayerHealth.cs:339-351"),
    ("PlayerHealth.ResetProperties", "max values", "start 100/100 (prefab), + armor loadout HealthBonus/ShieldBonus when mode UsesLoadout (see armor_levels.csv); players: Owner.Health/Armor custom props", C + "PlayerHealth.cs:213-225,302-337"),
    ("PlayerRevive", "revive channel (prefab overrides script default 2 s)", 5, "Assets/Resources/PolyPlayer.prefab (PlayerRevive._timeToRevive); " + C + "PlayerRevive.cs:14"),
    ("PlayerRevive", "ReviveCollider sphere radius", 1.32, "Assets/Resources/PolyPlayer.prefab (ReviveCollider)"),
    ("PlayerChannellingController", "channel types", "Potion, OpenBox, Revive, Railgun (byte enum)", C + "PlayerChannelType.cs"),
    ("PlayerBoundaries", "out of bounds", "y < Map.MinGroundSize.y or > Max.y => teleport (parkour: checkpoint; teams non-score: random spawn; else initial position); box modes clamp xyz", C + "PlayerBoundaries.cs:25-56"),
    ("vThirdPersonCamera.CameraMovement", "camera math", "target=player.pos+(0,height,0); cam = target + normalize(-fwd + rightOffset*right)*distance; look-at point +2 forward; pitch clamp [-89.9,89.9]; collision = 4 corner rays + sphere-cast up", C + "vThirdPersonCamera.cs:339-393"),
    ("vThirdPersonCamera.RotateCamera", "mouse -> angles", "mouseX += x*xMouseSensitivity; mouseY -= y*yMouseSensitivity; pitch clamp yMinLimit..yMaxLimit; yaw wraps +-360", C + "vThirdPersonCamera.cs:295-312"),
    ("vThirdPersonCamera.CameraShake", "shake", "per-frame random offset in camera space of +-intensity, lerped to 0 over duration (unscaled time)", C + "vThirdPersonCamera.cs:426-453"),
    ("CameraManager.KillCamCoroutine", "kill cam", "_killCamDuration 2 s: camera slerps to look at killer (+1 up) using _killCamCurve; TPCamera disabled meanwhile", C + "CameraManager.cs:264-300"),
    ("InputCalculations", "SENSITIVITY_BASE_MODIFIER / MOUSE_SENSITIVITY_MODIFIER", "11.4192 / 8.267501", C + "InputCalculations.cs:9-11"),
    ("InputCalculations (mouse)", "look delta", "Input.GetAxis('Mouse X/Y') * 8.267501 * SettingsPanel.SensitivityX/Y (static default 0.1), * ZoomedInMultiplier when aiming, * timeScale; invert-Y flips", C + "InputCalculations.cs:51-54,96-103"),
    ("InputCalculations (gamepad)", "look delta", "axis*(ctrlSens/0.4)*11.4192*ctrlSens, Y*0.5*YAxisMult; *dt*60 (120 with look accel); build/edit multipliers", C + "InputCalculations.cs:118-143,66-72"),
    ("InputCalculations (touch)", "look delta", "customController axes 2,3 (or 4,5 if active)*8.267501*Sensitivity (Y/2) * Firebase YSensitivityFactor; optional LookAcceleration curve; InputSmoothness lerp", C + "InputCalculations.cs:33-58,108-126"),
    ("InputManager", "Rewired axes used", "Move X=14 (raw), Move Y=15 (raw), Mouse X=12, Mouse Y=13; Jump=0, Crouch=26, FastDive=36", C + "Invector/CharacterController/vThirdPersonInput.cs:88-89"),
    ("vThirdPersonInput", "execution order", "Update: motor+animator for owner/bots; LateUpdate: InputHandle + camera input; FixedUpdate: AirControl", C + "Invector/CharacterController/vThirdPersonInput.cs:35-77"),
    ("EmoteManager", "EmotesData asset", "_emotesAnimationLayer 5, _menuEmotesAnimationLayer 1, StickerDisplayTime 2.5 s, WaitBeforeStickerDisplay 0.6 s, StopEmote trigger 'StopEmote', loop bool 'LoopEmote'", "Assets/Resources/EmotesData.asset"),
]
for comp, field, val, src in code:
    add(comp + " [code]", field, val, "hard-coded in decompiled C#", src)

# physic materials swapped on the capsule by vThirdPersonMotor.CheckGround (read from Assets/PhysicMaterial/*.physicMaterial)
for nm, df, sf, comb, when in [("MaxFrictionPhysics", 1, 1, "Maximum", "grounded and no input"), ("FrictionPhysics", 0, 0, "Maximum", "grounded and moving"), ("SlippyPhysics", 0, 0, "Minimum", "airborne or during knockback")]:
    add("PhysicMaterial(" + nm + ")", "dynamicFriction/staticFriction/frictionCombine", "%s / %s / %s" % (df, sf, comb), "used " + when, "Assets/PhysicMaterial/%s.physicMaterial (referenced by PolyPlayer.prefab vThirdPersonController)" % nm)
add("vThirdPersonController", "colliders by pose", "stand: root CapsuleCollider (_currCollider) solid + LegsCollider trigger; crouch: root disabled, LegsCollider solid; crawl: CrawlCollider (capsule along Z) solid, root disabled", "see vThirdPersonController.Crouch/SetCrawling", "Assets/Resources/PolyPlayer.prefab; " + C + "Invector/CharacterController/vThirdPersonController.cs:105-136")

# look acceleration (mobile)
la = load_docs(EXP + "/Assets/Resources/lookacceleration/LookAccelerationSettings.asset")[0]["data"]
add("LookAccelerationSettings(New; used by Instance)", "_useLegacyLookAcceleration", la["_useLegacyLookAcceleration"], "", "Assets/Resources/lookacceleration/LookAccelerationSettings.asset")
add("LookAccelerationSettings(New; used by Instance)", "_accelerationFactor/_deltaFactor", "%s / %s" % (la["_accelerationFactor"], la["_deltaFactor"]), "", "Assets/Resources/lookacceleration/LookAccelerationSettings.asset")
val, note = flat(la["_animationCurve"])
add("LookAccelerationSettings(New; used by Instance)", "_animationCurve", val, note, "Assets/Resources/lookacceleration/LookAccelerationSettings.asset")

with open(os.path.join(OUT, "player_params.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["component", "field", "value", "note", "source"])
    w.writerows(rows)
print("player_params.csv rows:", len(rows))

# ---------------------------------------------------------------- armor levels
arm = []
for p in sorted(glob.glob(EXP + "/Assets/MonoBehaviour/*Armor.asset")):
    d = load_docs(p)[0]["data"]
    st = d.get("_statsByLevel", [])
    for lvl, s in enumerate(st, 1):
        arm.append([d.get("Id"), os.path.basename(p), lvl, s["HealthBonus"], s["ShieldBonus"], s["PlayerStatModifier"]["BonusShieldRegen"],
                    s["PlayerStatModifier"]["BonusMaterialHarvestMultiplier"], "Assets/MonoBehaviour/" + os.path.basename(p)])
with open(os.path.join(OUT, "armor_levels.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["armor_id", "asset", "level", "HealthBonus", "ShieldBonus", "BonusShieldRegen", "BonusMaterialHarvestMultiplier", "source"])
    w.writerows(arm)
print("armor_levels rows:", len(arm))

# ---------------------------------------------------------------- per-mode player params (from modes.csv)
want = ["StartingHealth", "StartingArmor", "StartingBotHealth", "StartingBotArmor", "Siphon", "IsFallDamageEnabled", "DoPlayersStartInDiveState",
        "CanPlayersMoveWhileWaiting", "ImmunityTime", "ShowImmunityBubble", "HasDownedState", "RespawnOnDeath", "RespawnDelay", "RespawnType",
        "RespawnStartingArmor", "ShowDeathCam", "HasSpectate", "SpectateAfterPressingContinue", "IsParkourMode", "IsBoxMode", "ArePlayerColorsStatic",
        "IsPlayerCustomColor", "_usesLoadout", "IsTeams", "MaxPlayersPerTeam"]
mrows = list(csv.DictReader(open(os.path.join(ROOT, "ignored/re/modes.csv"), encoding="utf8")))
with open(os.path.join(OUT, "mode_player_params.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["ModeName"] + want + ["source"])
    for r in mrows:
        w.writerow([r["ModeName"]] + [r.get(c, "") for c in want] + ["ignored/re/modes.csv <- Assets/Resources/ModesProperties.asset"])
print("mode_player_params rows:", len(mrows))

# ---------------------------------------------------------------- weapon camera / move speed (ADS) table
wr = []
for p in sorted(glob.glob(EXP + "/Assets/MonoBehaviour/*.asset")):
    txt = open(p, encoding="utf8", errors="ignore").read()
    if "ZoomSettings:" not in txt:
        continue
    d = load_docs(p)[0]["data"]
    # weapon level stats live under nested structures; find the first dict that has ZoomSettings
    def find(o):
        if isinstance(o, dict):
            if "ZoomSettings" in o:
                return o
            for v in o.values():
                r = find(v)
                if r:
                    return r
        elif isinstance(o, list):
            for v in o:
                r = find(v)
                if r:
                    return r
    st = find(d)
    if not st:
        continue
    z = st["ZoomSettings"]
    a = st.get("AnimationSettings", {})
    wr.append([d.get("Id", d.get("m_Name")), os.path.basename(p), z.get("HasScope"), z.get("ScopeType"), z.get("FieldOfView"), z.get("Distance"),
               z.get("RightOffset"), z.get("ZoomDuration"), flat(st.get("BonusMoveSpeedMultiplier"))[0] if st.get("BonusMoveSpeedMultiplier") is not None else "", flat(st.get("ChannelMoveSpeedMultiplier"))[0] if st.get("ChannelMoveSpeedMultiplier") is not None else "",
               a.get("PlayerMovesetID"), a.get("IdleAnimationTrigger"), a.get("AimingAnimationTrigger"), a.get("ShootAnimationTrigger"), a.get("ReloadAnimationTrigger"),
               "Assets/MonoBehaviour/" + os.path.basename(p)])
with open(os.path.join(OUT, "weapon_camera_move.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["weapon_id", "asset", "HasScope", "ScopeType", "ADS_FieldOfView", "ADS_Distance", "ADS_RightOffset", "ADS_ZoomDuration",
                "BonusMoveSpeedMultiplier", "ChannelMoveSpeedMultiplier", "PlayerMovesetID", "IdleTrigger", "AimingTrigger", "ShootTrigger", "ReloadTrigger", "source"])
    w.writerows(wr)
print("weapon_camera_move rows:", len(wr))


# full curves (with tangents) for the Rust port
import json
def curve(v):
    return [{k: kk[k] for k in ("time", "value", "inSlope", "outSlope", "inWeight", "outWeight", "weightedMode", "tangentMode")} for kk in v["m_Curve"]]
cj = {}
for d in docs:
    if d["type"] == "MonoBehaviour":
        sh = script_class(d["data"])
        if sh == "PlayerHealth":
            cj["PlayerHealth._fallDamageCurve"] = {"source": PREFAB, "keys": curve(d["data"]["_fallDamageCurve"])}
        if sh == "LegacyMagneticAimAssist":
            cj["LegacyMagneticAimAssist._aimDirectionAssistanceCurve"] = {"source": PREFAB, "keys": curve(d["data"]["_aimDirectionAssistanceCurve"])}
cj["LookAccelerationSettings._animationCurve"] = {"source": "Assets/Resources/lookacceleration/LookAccelerationSettings.asset", "keys": curve(la["_animationCurve"]), "deltaFactor": la["_deltaFactor"], "accelerationFactor": la["_accelerationFactor"]}
json.dump(cj, open(os.path.join(OUT, "curves.json"), "w"), indent=1)
print("curves.json written")

# ---------------------------------------------------------------- emotes (LocalProductsData._emotes)
lp = load_docs(EXP + "/Assets/Resources/LocalProductsData.asset")[0]["data"]
with open(os.path.join(OUT, "emotes.csv"), "w", newline="", encoding="utf8") as f:
    w = csv.writer(f)
    w.writerow(["id", "type (0 Dance, 1 Sticker)", "ThumbnailAdress", "MainAnimationName (Animator state on emote layer 5)", "ExtraAnimations", "ScaleSize", "source"])
    for e in lp["_emotes"]:
        w.writerow([e["Id"], e["Type"], e.get("ThumbnailAdress"), e.get("MainAnimationName"), ";".join(e.get("ExtraAnimations") or []), e.get("ScaleSize"), "Assets/Resources/LocalProductsData.asset (_emotes)"])
print("emotes rows:", len(lp["_emotes"]))
