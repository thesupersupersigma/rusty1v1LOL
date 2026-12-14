"""Bakes the skies of the playable maps into ignored/assets/render20/sky/ (Task 20, docs/port/client.md
"Rendering"; never git).

Usage (the repo venv; after tools/gen-data.sh, which makes its two inputs):
  target/venv/bin/python -I tools/scripts/render_assets.py          # (re)write ignored/assets/render20/
  target/venv/bin/python -I tools/scripts/render_assets.py --test   # self-checks only (needs the export)
RENDER_ASSETS_OUT: another output folder.

Reads data/original/maps/*.ron (which skies the maps name, `render.sky`), ignored/re/render/scenes.json (what
each is: tools/scripts/render_tables.py) and the cubemaps of the AssetRipper export (EXP/Assets/Cubemap/).
Writes death_texture.png (the noise the Battle Royale waiting platform dissolves by, copied) and
sky/<name>.png, one per sky: the six cube faces +X -X +Y -Y +Z -Z from top to bottom, in Unity's axes
with Direct3D's face layout, which is what Bevy's skybox samples for our mirrored-Z world. The pixels are the
colours the original puts on the screen (it renders in gamma space, so no conversion happens there):
  Skybox/Cubemap   texture * _Tint * 2 (unity_ColorSpaceDouble in gamma space) * _Exposure
  Bakery/Skybox    the same sums (its source is not in the build: Bakery's published shader is Skybox/Cubemap
                   with a matrix for the rotation) (inferred)
  Skybox/Procedural  Unity's built-in atmosphere shader (Skybox-Procedural.shader of the built-in shaders
                   archive), evaluated per pixel here instead of per vertex of the sky mesh, with the scene's
                   sun as `_WorldSpaceLightPos0` / `_LightColor0`
"""
import glob
import json
import math
import os
import re
import shutil
import sys

from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
OUT = os.environ.get("RENDER_ASSETS_OUT") or os.path.join(ROOT, "ignored/assets/render20")
SCENES = os.path.join(ROOT, "ignored/re/render/scenes.json")
# Pixels per side of a baked procedural face: the sun disc (2.3 degrees across) is 13 pixels wide.
PROCEDURAL_SIZE = 512


def face_dir(face, u, v):
    """Direction (Unity axes) of the point (u, v) in -1..1, v down, of cube face +X -X +Y -Y +Z -Z."""
    d = ((1, -v, -u), (-1, -v, u), (u, 1, v), (u, -1, -v), (u, -v, 1), (-u, -v, -1))[face]
    n = math.sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
    return (d[0] / n, d[1] / n, d[2] / n)


def rotate(q, v):
    x, y, z, w = q
    c = [y * v[2] - z * v[1], z * v[0] - x * v[2], x * v[1] - y * v[0]]
    d = [y * c[2] - z * c[1], z * c[0] - x * c[2], x * c[1] - y * c[0]]
    return [v[i] + 2 * (w * c[i] + d[i]) for i in range(3)]


# ---- Skybox/Procedural, in gamma space (UNITY_COLORSPACE_GAMMA: COLOR_2_GAMMA(c) = c, COLOR_2_LINEAR(c) = c * c,
# LINEAR_2_OUTPUT(c) = sqrt(c)), on desktop (SKYBOX_COLOR_IN_TARGET_COLOR_SPACE 0). The names are the shader's.
OUTER_RADIUS = 1.025
kCameraHeight = 0.0001
kMIE = 0.0010
kSUN_BRIGHTNESS = 20.0
kMAX_SCATTER = 50.0
kSimpleSundiskIntensityFactor = 27.0
kSunScale = 400.0 * kSUN_BRIGHTNESS
kKmESun = kMIE * kSUN_BRIGHTNESS
kKm4PI = kMIE * 4.0 * 3.14159265
kScale = 1.0 / (OUTER_RADIUS - 1.0)
kScaleOverScaleDepth = kScale / 0.25
SKY_GROUND_THRESHOLD = 0.02


def scale(c):
    x = 1.0 - c
    return 0.25 * math.exp(-0.00287 + x * (0.459 + x * (3.83 + x * (-6.80 + x * 5.25))))


class Procedural:
    def __init__(self, sky, to_sun, light):
        f, c = sky["floats"], sky["colors"]
        if sky["keywords"] != ["_SUNDISK_SIMPLE"]:
            sys.exit("Skybox/Procedural: only the simple sun disc is ported, not %s" % sky["keywords"])
        self.sun, self.sun_size, self.exposure = to_sun, f["_SunSize"], f["_Exposure"]
        tint = c["_SkyTint"]
        wavelength = [w - 0.15 + 0.30 * (1.0 - tint[i]) for i, w in enumerate((0.65, 0.57, 0.475))]
        self.inv = [1.0 / w**4 for w in wavelength]
        rayleigh = 0.0025 * f["_AtmosphereThickness"] ** 2.5
        self.kr_e_sun, self.kr_4pi = rayleigh * kSUN_BRIGHTNESS, rayleigh * 4.0 * 3.14159265
        self.ground = [g * g for g in c["_GroundColor"][:3]]
        # "we want the sun to be always bright even in LDR thus the normalization of the lightColor"
        n = max(0.25, min(1.0, math.sqrt(sum(x * x for x in light))))
        self.light = [x / n for x in light]

    def attenuate(self, scatter):
        s = max(0.0, min(kMAX_SCATTER, scatter))
        return [math.exp(-s * (i * self.kr_4pi + kKm4PI)) for i in self.inv]

    def color(self, eye):
        """The gamma-space colour of the sky along `eye`."""
        sun, inv = self.sun, self.inv
        cam = (0.0, 1.0 + kCameraHeight, 0.0)
        if eye[1] >= 0.0:
            far = math.sqrt(OUTER_RADIUS * OUTER_RADIUS + eye[1] * eye[1] - 1.0) - eye[1]
            height = 1.0 + kCameraHeight
            depth = math.exp(kScaleOverScaleDepth * -kCameraHeight)
            start_offset = depth * scale(eye[1] * cam[1] / height)
            sample_length = far / 2.0
            scaled = sample_length * kScale
            front = [0.0, 0.0, 0.0]
            for k in (0.5, 1.5):
                p = [cam[i] + eye[i] * sample_length * k for i in range(3)]
                h = math.sqrt(p[0] * p[0] + p[1] * p[1] + p[2] * p[2])
                d = math.exp(kScaleOverScaleDepth * (1.0 - h))
                light_angle = (sun[0] * p[0] + sun[1] * p[1] + sun[2] * p[2]) / h
                camera_angle = (eye[0] * p[0] + eye[1] * p[1] + eye[2] * p[2]) / h
                a = self.attenuate(start_offset + d * (scale(light_angle) - scale(camera_angle)))
                front = [front[i] + a[i] * d * scaled for i in range(3)]
            c_in = [front[i] * inv[i] * self.kr_e_sun for i in range(3)]
            c_out = [x * kKmESun for x in front]
        else:
            far = -kCameraHeight / min(-0.001, eye[1])
            pos = [cam[i] + far * eye[i] for i in range(3)]
            depth = math.exp(-kCameraHeight / 0.25)
            camera_scale = scale(-(eye[0] * pos[0] + eye[1] * pos[1] + eye[2] * pos[2]))
            light_scale = scale(sun[0] * pos[0] + sun[1] * pos[1] + sun[2] * pos[2])
            camera_offset = depth * camera_scale
            temp = light_scale + camera_scale
            sample_length = far / 2.0
            p = [cam[i] + eye[i] * sample_length * 0.5 for i in range(3)]
            h = math.sqrt(p[0] * p[0] + p[1] * p[1] + p[2] * p[2])
            d = math.exp(kScaleOverScaleDepth * (1.0 - h))
            a = self.attenuate(d * temp - camera_offset)
            front = [x * d * sample_length * kScale for x in a]
            c_in = [front[i] * (inv[i] * self.kr_e_sun + kKmESun) for i in range(3)]
            c_out = [max(0.0, min(1.0, x)) for x in a]
        ground = [self.exposure * (c_in[i] + self.ground[i] * c_out[i]) for i in range(3)]
        cos = sun[0] * -eye[0] + sun[1] * -eye[1] + sun[2] * -eye[2]
        sky = [self.exposure * x * (0.75 + 0.75 * cos * cos) for x in c_in]
        y = -eye[1] / SKY_GROUND_THRESHOLD
        t = max(0.0, min(1.0, y))
        col = [sky[i] + (ground[i] - sky[i]) * t for i in range(3)]
        if y < 0.0:
            dist = math.sqrt(sum((sun[i] - eye[i]) ** 2 for i in range(3)))
            x = max(0.0, min(1.0, dist / self.sun_size))
            spot = 1.0 - x * x * (3.0 - 2.0 * x)
            for i in range(3):
                disc = kSimpleSundiskIntensityFactor * max(0.0, min(1.0, c_out[i] * kSunScale)) * self.light[i]
                col[i] += disc * spot * spot
        return [math.sqrt(max(0.0, x)) for x in col]

    def bake(self, size):
        im = Image.new("RGB", (size, size * 6))
        px = im.load()
        for face in range(6):
            for y in range(size):
                v = (y + 0.5) / size * 2.0 - 1.0
                for x in range(size):
                    c = self.color(face_dir(face, (x + 0.5) / size * 2.0 - 1.0, v))
                    px[x, face * size + y] = tuple(min(255, int(k * 255.0 + 0.5)) for k in c)
        return im


def procedural(scene):
    sun = scene["lights"][0]
    to_sun = [-c for c in rotate(sun["rotation"], [0.0, 0.0, 1.0])]
    return Procedural(scene["skybox"], to_sun, [c * sun["intensity"] for c in sun["color"]])


def cubemap(sky):
    f, c = sky["floats"], sky["colors"]
    turned = f.get("_Rotation", 0.0) != 0.0 or any(
        c.get(k, v) != v
        for k, v in (("_MatrixRight", [1.0, 0.0, 0.0, 0.0]), ("_MatrixUp", [0.0, 1.0, 0.0, 0.0]), ("_MatrixForward", [0.0, 0.0, 1.0, 0.0]))
    )
    if turned or f.get("_NoTexture", 0.0) or f.get("_Hemispherical", 0.0):
        sys.exit("%s: a turned, untextured or hemispherical sky is not ported" % sky["material"])
    src = os.path.join(EXP, "Cubemap", sky["texture"] + ".png")
    im = Image.open(src).convert("RGB")
    if im.height != im.width * 6:
        sys.exit("%s: expected six faces stacked" % src)
    r, g, b = im.split()
    gain = [c["_Tint"][i] * 2.0 * f["_Exposure"] for i in range(3)]
    return Image.merge("RGB", [ch.point(lambda v, k=k: min(255, int(v * k + 0.5))) for ch, k in zip((r, g, b), gain)])


def test():
    # Face layout: neighbouring faces of the export's cubemaps continue each other under `face_dir`.
    for face, (u, v), other, (ou, ov) in ((4, (1, 0.3), 0, (-1, 0.3)), (0, (1, -0.5), 5, (-1, -0.5)), (2, (0.2, 1), 4, (0.2, -1))):
        a, b = face_dir(face, u, v), face_dir(other, ou, ov)
        assert max(abs(a[i] - b[i]) for i in range(3)) < 1e-9, (face, other)
    # The procedural sky against Unity's own renders of it: the scenes' generated sky reflections
    # (RenderSettings.m_GeneratedSkyboxReflection, exported as Cubemap/ReflectionProbe-0*.png and Cubemap*.png,
    # 128 pixels a face; several scenes share one, and the export does not say whose is whose). Every sun of
    # the build is tried against every one; a sky and its own probe must agree away from the sun disc and the
    # horizon line (which 16-pixel faces smear). This also proves the face layout: a mirrored sun would not fit.
    scenes = json.load(open(SCENES))
    size, probes = 16, {}
    for path in sorted(glob.glob(os.path.join(EXP, "Cubemap", "*.png"))):
        im = Image.open(path).convert("RGB")
        if im.width == 128:
            probes.setdefault(im.tobytes(), (os.path.basename(path), im.resize((size, size * 6), Image.BOX)))
    cells = [(f, x, y, face_dir(f, (x + 0.5) / size * 2 - 1, (y + 0.5) / size * 2 - 1)) for f in range(6) for y in range(size) for x in range(size)]
    fits = []
    for name in sorted({s["sky"] for s in scenes.values() if s["sky"] and s["skybox"]["shader"] == "Skybox/Procedural"}):
        sky = procedural(next(s for s in scenes.values() if s["sky"] == name))
        ours = [(f, x, y, sky.color(d)) for f, x, y, d in cells if abs(d[1]) > 0.15 and sum(d[k] * sky.sun[k] for k in range(3)) < 0.97]
        for probe, small in probes.values():
            err = sum(abs(min(1.0, c[k]) * 255 - small.getpixel((x, f * size + y))[k]) for f, x, y, c in ours for k in range(3))
            fits.append((err / (3 * len(ours)), name, probe))
    fits.sort()
    for err, name, probe in fits[:4]:
        print("%-32s vs Unity's %-22s mean difference %.2f of 255" % (name, probe, err))
    assert fits[0][0] < 2.0, fits[0]
    print("ok")


def main():
    if sys.argv[1:] == ["--test"]:
        return test()
    wanted = set()
    for path in glob.glob(os.path.join(ROOT, "data/original/maps/*.ron")):
        wanted.update(re.findall(r'\bsky: Some\("([^"]+)"\)', open(path).read()))
    if not wanted:
        sys.exit("no map of data/original names a sky: run tools/gen-data.sh first")
    scenes = json.load(open(SCENES))
    os.makedirs(os.path.join(OUT, "sky"), exist_ok=True)
    # The noise the waiting platform dissolves by (BR_Waiting_Platform_Dissolve.mat's second texture).
    shutil.copyfile(os.path.join(EXP, "Texture2D", "death_texture.png"), os.path.join(OUT, "death_texture.png"))
    print("death_texture.png")
    for name in sorted(wanted):
        scene = next(s for s in scenes.values() if s["sky"] == name)
        sky = scene["skybox"]
        if sky["shader"] == "Skybox/Procedural":
            im = procedural(scene).bake(PROCEDURAL_SIZE)
        elif sky["shader"] in ("Skybox/Cubemap", "Bakery/Skybox"):
            im = cubemap(sky)
        else:
            sys.exit("%s: the sky shader %s is not ported" % (name, sky["shader"]))
        im.save(os.path.join(OUT, "sky", name + ".png"), optimize=True)
        print("sky/%s.png  %dx%d  %s" % (name, im.width, im.height, sky["shader"]))


if __name__ == "__main__":
    main()
