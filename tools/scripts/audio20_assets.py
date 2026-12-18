"""The sound rules and clips Task 18 left out, into ignored/assets/audio20/ (Task 20, docs/port/client.md "Audio (Task 18)").

Usage (the repo venv, docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/audio20_assets.py          # (re)write ignored/assets/audio20/
  target/venv/bin/python -I tools/scripts/audio20_assets.py --test   # the self-checks only

`audio_assets.py` (audio18/) took every MasterAudio group's clips and volumes; this adds, from the AssetRipper export:
  - each group's play rules (the same groups, in the same scenes; its linked start and end groups): `limitMode`
    (0 none, 1 frame-based
    `limitPerXFrames`, 2 time-based `minimumTimeBetween`), `limitPolyphony` / `voiceLimitCount`,
    `retriggerPercentage`, `curVariationSequence` (0 randomized, 1 top to bottom), `useNoRepeatRefill`, its bus;
    per variation (in audio18's clip order) its `weight` (MasterAudio clones a variation that many times: the
    group's voices), random pitch and volume (`useRandomPitch`, `randomPitchMode`, `randomPitchMin/Max`, the same
    for volume), `probabilityToPlay` and its clip's length (what ffprobe gives, read without it);
  - the buses' `voiceLimit` and `busVoiceLimitExceededMode` (0 do not play, 1 stop the oldest, 2 the farthest, 3 the
    least important);
  - the groups no scene has: the railgun's `RailgunCharge` / `RailgunFire` (its `_sfxGroup` prefab,
    `RailgunWeaponEffects`);
  - per weapon what `WeaponSoundSettings` does not say: continuous (`ContinuousWeaponEffects`: one shot sound while
    it fires), the trail shot sound (`HitscanWeaponEffects._trailShotSound` when `UseTrailEffect`), the railgun's
    charge and fire groups;
  - the Seeker lock-on HUD's groups and count (`SeekerLockOnHUD` of the match scene);
  - the footstep triggers again (`audio_assets.footsteps`) with their spheres' centres (`m_Center`, Unity space in
    the bone's frame) and `FootStepManager._stepLayers`.
Writes, under ignored/assets/audio20/ (AUDIO20_OUT: elsewhere), never git:
  audio.ron     version 1: sounds (the new groups, `audio.ron`'s layout), rules, buses, weapons, lock_on
  sfx/<clip>    the new groups' clips
The client reads it after audio18/audio.ron (`crates/client/src/audio.rs`); without it, every group plays as Task 18
did (no limits, no random pitch).
"""
import csv
import os
import struct
import sys
import wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ability_assets as A  # noqa: E402
import audio_assets as AA  # noqa: E402
from modes_uyaml import num  # noqa: E402

ROOT = A.ROOT
EXP = A.EXP
OUT = os.environ.get("AUDIO20_OUT") or os.path.join(ROOT, "ignored/assets/audio20")
WEAPONS = os.path.join(ROOT, "ignored/re/combat/weapons.csv")
MATCH = "Scenes/Maps/NormalMap.unity"


def length(path):
    """A clip's length in seconds, 0 when it cannot be read: a WAV's frames, an OGG Vorbis's samples (the last page's
    granule position) over the sample rate (its identification header), in whole microseconds rounded half up, as
    ffprobe's `format=duration` gives it (checked on all 162 clips of the export)."""
    try:
        if path.lower().endswith(".wav"):
            with wave.open(path) as w:
                samples, rate = w.getnframes(), w.getframerate()
        else:
            with open(path, "rb") as f:
                data = f.read()
            rate = struct.unpack_from("<I", data, data.index(b"\x01vorbis") + 12)[0]
            samples = struct.unpack_from("<q", data, data.rindex(b"OggS") + 6)[0]
        return (samples * 1000000 + rate // 2) // rate / 1e6
    except (OSError, ValueError, EOFError, struct.error, wave.Error, ZeroDivisionError):
        return 0.0


def buses(path):
    """{group: bus name} and {bus name: (voice limit, exceeded mode)} of a scene (`AA.buses_and_groups`' walk)."""
    doc = A.Doc(path)
    owners, limits = {}, {}
    for f, (cls, lines) in doc.raw.items():
        if cls == 114 and any(ln.startswith("  groupBuses:") for ln in lines):
            _, mb = doc.get(f)
            bs = mb.get("groupBuses") or []
            bs = [bs] if isinstance(bs, dict) else bs
            offset = AA.BUS_OFFSET["MasterAudio" if "musicPlaylists" in mb and "mixerSpatialBlendType" in mb
                                   else "creator"]
            owners[A.fid(mb["m_GameObject"])] = (offset, bs)
            for b in bs:
                limits.setdefault(b.get("busName"), {"voices": int(num(b.get("voiceLimit"), -1)),
                                                     "mode": int(num(b.get("busVoiceLimitExceededMode")))})
    out = {}
    for f, (cls, lines) in doc.raw.items():
        if cls != 114 or not any("groupMasterVolume:" in ln for ln in lines):
            continue
        _, mb = doc.get(f)
        go = doc.get(A.fid(mb["m_GameObject"]))[1]
        tr = next(doc.get(A.fid(c["component"]))[1] for c in go["m_Component"]
                  if doc.raw[A.fid(c["component"])][0] == 4)
        parent = A.fid(doc.get(A.fid(tr["m_Father"]))[1]["m_GameObject"])
        offset, bs = owners.get(parent, (2, []))
        i = int(num(mb.get("busIndex"))) - offset
        out.setdefault(go["m_Name"], bs[i].get("busName") if 0 <= i < len(bs) else "")
    return out, limits


def rules(path, wanted, paths):
    """{group: rules} for the groups of `wanted` in `path`, variations in `ability_assets.sound_groups`' order
    (children with an `AudioSource` whose clip is in the export)."""
    doc = A.Doc(path)
    out = {}
    for f, (cls, lines) in list(doc.raw.items()):
        if cls != 114 or not any("groupMasterVolume:" in ln for ln in lines):
            continue
        _, mb = doc.get(f)
        go = doc.get(A.fid(mb["m_GameObject"]))[1]
        name = go.get("m_Name")
        if name not in wanted or name in out:
            continue
        tr = next(doc.get(A.fid(c["component"]))[1] for c in go["m_Component"]
                  if doc.raw[A.fid(c["component"])][0] == 4)
        variations = []
        for child in tr.get("m_Children") or []:
            cgo = doc.get(A.fid(doc.get(A.fid(child))[1]["m_GameObject"]))[1]
            src, var = None, {}
            for c in cgo["m_Component"]:
                ccls, body = doc.get(A.fid(c["component"]))
                if ccls == 82:
                    src = body
                elif ccls == 114 and "weight" in body:
                    var = body
            clip = src and paths.get(src["m_audioClip"].get("guid", ""))
            if not clip:
                continue
            variations.append({
                "weight": max(1, int(num(var.get("weight"), 1))),
                "random_pitch": int(num(var.get("useRandomPitch"))) == 1,
                "pitch_mode": int(num(var.get("randomPitchMode"))),
                "pitch_min": float(num(var.get("randomPitchMin"))), "pitch_max": float(num(var.get("randomPitchMax"))),
                "random_volume": int(num(var.get("useRandomVolume"))) == 1,
                "volume_mode": int(num(var.get("randomVolumeMode"))),
                "volume_min": float(num(var.get("randomVolumeMin"))),
                "volume_max": float(num(var.get("randomVolumeMax"))),
                "probability": int(num(var.get("probabilityToPlay"), 100)),
                "length": length(clip),
            })
        if not variations:
            continue
        out[name] = {
            "limit_mode": int(num(mb.get("limitMode"))), "per_frames": int(num(mb.get("limitPerXFrames"), 1)),
            "min_time": float(num(mb.get("minimumTimeBetween"))),
            "polyphony": int(num(mb.get("voiceLimitCount"), 1)) if int(num(mb.get("limitPolyphony"))) else 0,
            "retrigger": int(num(mb.get("retriggerPercentage"))),
            "sequence": int(num(mb.get("curVariationSequence"))),
            "no_repeat": int(num(mb.get("useNoRepeatRefill"), 1)) == 1,
            # Linked groups: played with it (`childSoundGroups`) and when it stops (`endLinkedGroups`); all of them,
            # or one at random (`linkedStart/StopGroupSelectionType` 1). Only the flamethrower's shot has them.
            "start_linked": names(mb.get("childSoundGroups")), "end_linked": names(mb.get("endLinkedGroups")),
            "start_one": int(num(mb.get("linkedStartGroupSelectionType"))) == 1,
            "end_one": int(num(mb.get("linkedStopGroupSelectionType"))) == 1,
            "bus": "", "variations": variations,
        }
    return out


def names(v):
    """A YAML list of group names (`[]`, one name, or several)."""
    if not v:
        return []
    return [str(x) for x in (v if isinstance(v, list) else [v]) if str(x) not in ("", "[]")]


def weapon_extras(paths):
    """Per weapon id: continuous, the trail shot group, the railgun's charge / fire groups; and the railgun's
    `_sfxGroup` prefab."""
    types = AA.clip_types()
    out, sfx = {"__map": True}, None
    for row in csv.DictReader(open(WEAPONS, encoding="utf-8")):
        doc = A.Doc(os.path.join(EXP, row["model_prefab"]))
        w = {"continuous": False, "trail_shot": "", "charge": "", "fire": ""}
        for f, (cls, lines) in doc.raw.items():
            if cls != 114:
                continue
            if any(ln.startswith("  _streamTransform:") for ln in lines) or "Tesla" in row["model_prefab"]:
                w["continuous"] = True
            if any(ln.startswith("  UseTrailEffect: 1") for ln in lines):
                w["trail_shot"] = AA.name_of(types, doc.get(f)[1].get("_trailShotSound"))
            if any(ln.startswith("  _chargeUpSound:") for ln in lines):
                mb = doc.get(f)[1]
                w["charge"], w["fire"] = mb["_chargeUpSound"], mb["_fireSound"]
                sfx = paths[mb["_sfxGroup"]["guid"]]
        out[row["Id"]] = w
    return out, sfx


def footsteps():
    """`audio_assets.footsteps` plus each foot sphere's `m_Center` and the step layers' names."""
    out = AA.footsteps()
    doc = A.Doc(os.path.join(EXP, "GameObject/PolyPlayer.prefab"))
    centres = {}
    for f in doc.of_class(135):
        sc = doc.get(f)[1]
        centres[doc.get(A.fid(sc["m_GameObject"]))[1]["m_Name"]] = A.vec(sc["m_Center"])
    for foot in out["feet"]:
        foot["center"] = centres.get(foot["bone"], [0.0, 0.0, 0.0])
    mgr = mono_with_field(doc, "_stepLayers")
    bits = int(num(mgr["_stepLayers"]["m_Bits"]))
    tags = A.Doc(os.path.join(EXP, "..", "ProjectSettings/TagManager.asset"))
    layers = tags.get(tags.of_class(78)[0])[1]["layers"]
    out["layers"] = [layers[i] for i in range(32) if bits >> i & 1 and i < len(layers)]
    return out


def mono_with_field(doc, field):
    for f, (cls, lines) in doc.raw.items():
        if cls == 114 and any(ln.startswith("  " + field + ":") for ln in lines):
            return doc.get(f)[1]
    raise SystemExit("no " + field)


def lock_on():
    doc = A.Doc(os.path.join(EXP, MATCH))
    for f, (cls, lines) in doc.raw.items():
        if cls == 114 and any(ln.startswith("  _lockingOnSound:") for ln in lines):
            mb = doc.get(f)[1]
            return {"locking": mb["_lockingOnSound"], "locked": mb["_lockedOnSound"],
                    "count": int(num(mb.get("_lockingOnSoundCount"), 3))}
    raise SystemExit("no SeekerLockOnHUD in " + MATCH)


def main():
    paths = A.guid_paths()
    os.makedirs(os.path.join(OUT, "sfx"), exist_ok=True)
    skip = set(A.SOUND_GROUPS)
    all_rules, all_buses = {"__map": True}, {"__map": True}
    for scene in AA.SCENES:
        path = os.path.join(EXP, scene)
        bus_of, limits = buses(path)
        for k, v in limits.items():
            all_buses.setdefault(k, v)
        for name, r in rules(path, set(bus_of) - skip - set(all_rules), paths).items():
            all_rules[name] = dict(r, bus=bus_of.get(name) or "")
    weapons, sfx = weapon_extras(paths)
    sounds = {"__map": True}
    wanted = {w[k] for w in weapons.values() if isinstance(w, dict) for k in ("charge", "fire") if w[k]}
    if sfx:
        for name, g in A.sound_groups(sfx, wanted, paths).items():
            clips, volumes = [], []
            for base, src, vol in g["clips"]:
                clips.append("sfx/" + AA.copy(src, os.path.join(OUT, "sfx")))
                volumes.append(vol)
            sounds[name] = {"clips": clips, "volume": g["volume"], "volumes": volumes, "looped": g["looped"],
                            "spatial": g["spatial"], "min_distance": g["min_distance"],
                            "max_distance": g["max_distance"], "rolloff": g["rolloff"],
                            "curve": [tuple(k) for k in g["curve"]]}
        for name, r in rules(sfx, wanted, paths).items():
            all_rules[name] = dict(r, bus="")
    data = {"version": 1, "sounds": sounds, "rules": all_rules, "buses": all_buses, "weapons": weapons,
            "lock_on": lock_on(), "footsteps": footsteps()}
    with open(os.path.join(OUT, "audio.ron"), "w", encoding="utf-8") as f:
        f.write("// Written by tools/scripts/audio20_assets.py from the AssetRipper export; docs/port/client.md.\n")
        f.write(AA.lists(A.ron(data)) + "\n")
    pitched = sum(1 for r in all_rules.values() if isinstance(r, dict) for v in r["variations"] if v["random_pitch"])
    print(f"{len(all_rules) - 1} groups' rules ({pitched} variations with a random pitch), {len(all_buses) - 1} "
          f"buses, {len(sounds) - 1} new groups, {len(weapons) - 1} weapons -> {OUT}")


def test():
    # ron() writes a group's volumes as a list (one entry is not a tuple in RON).
    assert AA.lists(A.ron({"volumes": [0.5]})) == "(\n  volumes: [0.5],\n)"
    assert length("/nonexistent.ogg") == 0.0
    import tempfile
    with tempfile.TemporaryDirectory() as tmp:
        with wave.open(os.path.join(tmp, "a.wav"), "wb") as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(22050), w.writeframes(b"\0\0" * 11025)
        ogg = (b"OggS\0\2" + bytes(8) + b"\x01vorbis" + bytes(4) + b"\1" + (44100).to_bytes(4, "little")
               + b"OggS\0\4" + (66151).to_bytes(8, "little"))
        with open(os.path.join(tmp, "a.ogg"), "wb") as f:
            f.write(ogg)
        assert length(os.path.join(tmp, "a.wav")) == 0.5
        assert length(os.path.join(tmp, "a.ogg")) == 1.500023  # 1.5000227 s, to the microsecond
    assert names(None) == [] and names("FlamethrowerStart") == ["FlamethrowerStart"] and names(["a", "b"]) == ["a", "b"]
    print("audio20_assets.py: self-checks pass")


if __name__ == "__main__":
    test() if "--test" in sys.argv else main()
