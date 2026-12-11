"""Extract the game's sounds and music into ignored/assets/audio18/ (Task 18, docs/port/client.md "Audio (Task 18)").

Usage (the repo venv, docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/audio_assets.py          # (re)write ignored/assets/audio18/
  target/venv/bin/python -I tools/scripts/audio_assets.py --test   # the self-checks only

Every sound of the original is a MasterAudio sound group played by name (`AudioManager.PlayClip`, the name is an
`AudioClipType` or a `[SoundGroup]` string); music is a MasterAudio playlist (`AudioManager.StartPlaylist`). This reads,
from the AssetRipper export (EXP):
  - the sound groups of the match scene (`Scenes/Maps/NormalMap.unity`: its `MasterAudio` and the
    `InGameSoundGroups` creator), the LOL Ball scene's extra ones and the menu's (`Scenes/MainMenu.unity`), with their
    bus (a bus may force a group to 2D); the abilities' own groups stay `ability_assets.py`'s;
  - the playlists the port plays (`Lobby background` of the menu, `In-Game Platform Phase Background` of the BR and
    Clash scenes) and MasterAudio's crossfade time;
  - each weapon's `WeaponSoundSettings` (`ignored/re/combat/weapons.csv`, `AudioClipType` numbers -> names);
  - the footstep triggers of `GameObject/PolyPlayer.prefab` (`FootStepManager`, `FootStepTrigger` spheres).
Writes, under ignored/assets/audio18/ (AUDIO18_OUT: elsewhere), never git:
  audio.ron            sounds: {<group>: (clips, volume, volumes, looped, spatial, rolloff..)}, playlists, weapons,
                       footsteps, crossfade
  sfx/<clip>.ogg       every clip a group plays (OGG Vorbis copied as is, the two WAVs re-encoded with ffmpeg)
  music/<clip>.ogg     every song of the playlists
The client reads audio.ron (`crates/client/src/audio.rs`); without the folder it plays the classic kit's 18 clips.
"""
import csv
import os
import re
import shutil
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ability_assets as A  # noqa: E402
from modes_uyaml import num  # noqa: E402

ROOT = A.ROOT
EXP = A.EXP
OUT = os.environ.get("AUDIO18_OUT") or os.path.join(ROOT, "ignored/assets/audio18")
CLIP_TYPES = os.path.join(ROOT, "ignored/decompiled/1v1/AudioClipType.cs")
WEAPONS = os.path.join(ROOT, "ignored/re/combat/weapons.csv")

# Where the groups are defined, first wins: the match scene (every in-match group), LOL Ball's extras, the menu's.
SCENES = ["Scenes/Maps/NormalMap.unity", "Scenes/Maps/LOL_Ball/LOLBall_City.unity", "Scenes/MainMenu.unity"]
# Playlists: (scene, playlist, songs the port can reach). The menu's `StoreMusic` and `AlbumExtended 3` are the
# ScreenMusic of the Shop and Album screens, which the port does not have (no store), so they are left out.
PLAYLISTS = [
    ("Scenes/MainMenu.unity", "Lobby background", {"JPMainLoopVersion", "VictoryMusic"}),
    ("Scenes/Maps/1v1_Clash/Clash_City.unity", "In-Game Platform Phase Background", None),
]
# MasterAudio's first bus index: 0 is "no bus", 1 "create new"; a DynamicSoundGroupCreator also has "use existing".
BUS_OFFSET = {"MasterAudio": 2, "creator": 3}
# Groups nothing in the port plays: the menu's spinner (`RouletteController`, 1.5 MB; spins.rs shows no wheel).
UNUSED = {"SpinSound1", "SpinSound2", "SpinSound3"}


def clip_types():
    """`AudioClipType` names by value (the enum's order, from 0)."""
    text = open(CLIP_TYPES, encoding="utf-8").read()
    body = text[text.index("{") + 1:text.index("}")]
    return [n.strip() for n in body.split(",") if n.strip()]


def buses_and_groups(path):
    """{group: (bus volume, bus forces 2D)} for every group of the scene: a group's bus is in the bus list of the
    MasterAudio or creator it sits under (`groupBuses`), at `busIndex` minus that owner's offset."""
    doc = A.Doc(path)
    owners = {}  # GameObject fileID -> (offset, buses)
    for f, (cls, lines) in doc.raw.items():
        if cls == 114 and any(ln.startswith("  groupBuses:") for ln in lines):
            _, mb = doc.get(f)
            buses = mb.get("groupBuses") or []
            if isinstance(buses, dict):
                buses = [buses]
            offset = BUS_OFFSET["MasterAudio" if "musicPlaylists" in mb and "mixerSpatialBlendType" in mb
                                else "creator"]
            owners[A.fid(mb["m_GameObject"])] = (offset, buses)
    out = {}
    for f, (cls, lines) in doc.raw.items():
        if cls != 114 or not any("groupMasterVolume:" in ln for ln in lines):
            continue
        _, mb = doc.get(f)
        go = doc.get(A.fid(mb["m_GameObject"]))[1]
        tr = next(doc.get(A.fid(c["component"]))[1] for c in go["m_Component"]
                  if doc.raw[A.fid(c["component"])][0] == 4)
        parent = A.fid(doc.get(A.fid(tr["m_Father"]))[1]["m_GameObject"])
        offset, buses = owners.get(parent, (2, []))
        i = int(num(mb.get("busIndex"))) - offset
        bus = buses[i] if 0 <= i < len(buses) else {}
        out.setdefault(go["m_Name"], (float(num(bus.get("volume"), 1)), int(num(bus.get("forceTo2D"))) == 1))
    return out


def playlist(path, name):
    """(songs [(song name, clip guid, volume, looped)], crossfade seconds) of playlist `name` in the scene's
    MasterAudio."""
    doc = A.Doc(path)
    for f, (cls, lines) in doc.raw.items():
        if cls == 114 and any("musicPlaylists:" in ln for ln in lines) and any(name in ln for ln in lines):
            _, mb = doc.get(f)
            pls = mb.get("musicPlaylists") or []
            for pl in pls if isinstance(pls, list) else [pls]:
                if pl.get("playlistName") != name:
                    continue
                songs = pl.get("MusicSettings") or []
                songs = [(s.get("songName"), s["clip"].get("guid"), float(num(s.get("volume"), 1)),
                          int(num(s.get("isLoop"))) == 1) for s in (songs if isinstance(songs, list) else [songs])]
                return songs, float(num(mb.get("crossFadeTime"), 1))
    raise SystemExit(f"no playlist {name!r} in {path}")


def weapons(types):
    """{weapon asset name: its `WeaponSoundSettings` as group names ("" = None)}."""
    out = {"__map": True}
    keys = [("swap", "WeaponSwapSound"), ("shoot", "ShootSound"), ("empty", "EmptyClipSound"),
            ("reload", "ReloadSound"), ("zoom_in", "ZoomInSound"), ("zoom_out", "ZoomOutSound"), ("hit", "HitSound")]
    for row in csv.DictReader(open(WEAPONS, encoding="utf-8")):
        w = {k: name_of(types, row["Sound/" + col]) for k, col in keys}
        w["pickup"] = row["Sound/PickUpSound"] or ""
        out[row["Id"]] = w
    return out


def name_of(types, value):
    """`AudioClipType` value -> its group name; 0 (`None`) or unknown -> ""."""
    v = int(value or 0)
    return types[v] if 0 < v < len(types) else ""


def footsteps():
    """`FootStepManager` (cooldown, volumes) and its `FootStepTrigger` spheres (bone, radius) of the player prefab."""
    doc = A.Doc(os.path.join(EXP, "GameObject/PolyPlayer.prefab"))
    out = {"feet": []}
    for f, (cls, lines) in doc.raw.items():
        if cls != 114:
            continue
        if any(ln.startswith("  _volumeMe:") for ln in lines):
            _, mb = doc.get(f)
            out.update(cooldown=float(num(mb["_cooldown"])), volume=float(num(mb["_volume"])),
                       volume_me=float(num(mb["_volumeMe"])))
        elif any(ln.startswith("  _manager:") for ln in lines) and any(ln.startswith("  _audioSource:")
                                                                       for ln in lines):
            _, mb = doc.get(f)
            go = doc.get(A.fid(mb["m_GameObject"]))[1]
            for c in go["m_Component"]:
                ccls, body = doc.get(A.fid(c["component"]))
                if ccls == 135:  # SphereCollider
                    out["feet"].append({"bone": go["m_Name"], "radius": float(num(body["m_Radius"])),
})
    out["feet"].sort(key=lambda x: x["bone"])
    return out


def copy(src, folder):
    """Copies a clip into `folder`, its file name there: OGG as is; WAV (2 of the clips) re-encoded to OGG Vorbis
    (the client's Bevy reads only Vorbis; smaller on the web too)."""
    base = os.path.basename(src)
    if base.lower().endswith(".wav"):
        base = base[:-4] + ".ogg"
        dst = os.path.join(folder, base)
        if not os.path.exists(dst):
            subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", src, "-c:a", "libvorbis", "-q:a", "5", dst],
                           check=True)
        return base
    dst = os.path.join(folder, base)
    if not os.path.exists(dst) or os.path.getsize(dst) != os.path.getsize(src):
        shutil.copyfile(src, dst)
    return base


def lists(text):
    """`ron()` writes number lists as tuples; `volumes` is a list (one entry is not a tuple in RON)."""
    return re.sub(r"volumes: \(([^)]*)\)", r"volumes: [\1]", text)


def main():
    paths = A.guid_paths()
    for d in ("sfx", "music"):
        os.makedirs(os.path.join(OUT, d), exist_ok=True)
    skip = set(A.SOUND_GROUPS) | UNUSED  # the abilities' own groups: abilities.ron
    sounds = {"__map": True}
    size = 0
    for scene in SCENES:
        path = os.path.join(EXP, scene)
        buses = buses_and_groups(path)
        wanted = set(buses) - skip - set(sounds)
        for name, g in A.sound_groups(path, wanted, paths).items():
            bus_volume, flat = buses[name]
            clips, volumes = [], []
            for base, src, vol in g["clips"]:
                base = copy(src, os.path.join(OUT, "sfx"))
                size += os.path.getsize(os.path.join(OUT, "sfx", base))
                clips.append("sfx/" + base)
                volumes.append(vol)
            sounds[name] = {"clips": clips, "volume": g["volume"] * bus_volume, "volumes": volumes,
                            "looped": g["looped"], "spatial": 0.0 if flat else g["spatial"],
                            "min_distance": g["min_distance"], "max_distance": g["max_distance"],
                            "rolloff": g["rolloff"], "curve": [tuple(k) for k in g["curve"]]}
    playlists = {"__map": True}
    crossfade = 1.0
    music = 0
    for scene, name, keep in PLAYLISTS:
        songs, crossfade = playlist(os.path.join(EXP, scene), name)
        out = []
        for song, guid, volume, looped in songs:
            if keep is not None and song not in keep:
                continue
            base = copy(paths[guid], os.path.join(OUT, "music"))
            music += os.path.getsize(os.path.join(OUT, "music", base))
            out.append({"name": song, "clip": "music/" + base, "volume": volume, "looped": looped})
        playlists[name] = out
    data = {"sounds": sounds, "playlists": playlists, "weapons": weapons(clip_types()), "footsteps": footsteps(),
            "crossfade": crossfade}
    with open(os.path.join(OUT, "audio.ron"), "w", encoding="utf-8") as f:
        f.write("// Written by tools/scripts/audio_assets.py from the AssetRipper export; docs/port/client.md.\n")
        f.write(lists(A.ron(data)) + "\n")
    print(f"{len(sounds) - 1} sound groups ({size / 1e6:.1f} MB), {len(playlists) - 1} playlists "
          f"({music / 1e6:.1f} MB), {len(data['weapons']) - 1} weapons -> {OUT}")


def test():
    types = clip_types()
    # The enum's order: 0 None, 7 SingleShotAssaultRifle, 44 MeleeSwing, 55 the 9mm's shot.
    assert (types[0], types[7], types[44], types[55]) == ("None", "SingleShotAssaultRifle", "MeleeSwing",
                                                         "SingleShotNineMillimeterPistol")
    assert name_of(types, "0") == "" and name_of(types, "") == "" and name_of(types, "9999") == ""
    assert re.fullmatch(r"\w+", name_of(types, "45"))
    assert lists("volumes: (1.0),\n  curve: (0.2, 1.0)") == "volumes: [1.0],\n  curve: (0.2, 1.0)"
    print("audio_assets.py: self-checks pass")


if __name__ == "__main__":
    test() if "--test" in sys.argv else main()
