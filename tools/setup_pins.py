"""Writes crates/setup/src/pins.rs: every tool the setup downloads, per OS and CPU, with its URL, size and SHA-256.

Usage:  python3 tools/setup_pins.py          (a developer's tool; needs the internet, standard library only)

The versions are pinned below; this looks up their files and checksums at each tool's official source:
  - Python (astral-sh/python-build-standalone, `install_only_stripped`): SHA256SUMS of the release;
  - the .NET runtime (builds.dotnet.microsoft.com): Microsoft's releases.json gives SHA-512, so each archive is
    downloaded once here, checked against it, and its SHA-256 computed;
  - AssetRipper (its GitHub release): the SHA-256 GitHub gives for each asset (the same as tools/scripts/export_game.py);
  - UnityPy and its dependencies (files.pythonhosted.org): PyPI's JSON API gives size and SHA-256 per file.
"""
import hashlib, json, os, re, sys, urllib.request

PYTHON = ("20261215", "3.12.16")
DOTNET = "10.0.16"
ASSETRIPPER = "2.0.0"
# UnityPy 1.25.4 and what it needs on Python 3.12 (typing_extensions only below 3.11), as `pip install UnityPy==1.25.4`
# chose them; setuptools builds tpk_ar, which has no wheel.
WHEELS = [("UnityPy", "1.25.4"), ("lz4", "4.4.5"), ("brotli", "1.2.1"), ("pillow", "12.3.0"), ("texture2ddecoder", "1.0.6"),
          ("etcpak", "0.9.15"), ("astc-encoder-py", "0.1.12"), ("archspec", "0.2.9"), ("fmod-toolkit", "0.1.3"),
          ("pyfmodex", "0.7.2"), ("fsspec", "2026.9.0"), ("attrs", "26.1.0"), ("setuptools", "84.2.1")]
SDISTS = [("tpk-ar", "0.2.4")]
# (key, python-build-standalone triple, .NET RID, AssetRipper file, wheel platform test)
PLATFORMS = [
    ("linux-x64", "x86_64-unknown-linux-gnu", "linux-x64", "AssetRipper_linux_x64.tar.xz",
     lambda p: p.startswith("manylinux") and p.endswith("_x86_64")),
    ("macos-x64", "x86_64-apple-darwin", "osx-x64", "AssetRipper_mac_x64.tar.xz",
     lambda p: p.startswith("macosx") and p.endswith(("_x86_64", "_universal2"))),
    ("macos-arm64", "aarch64-apple-darwin", "osx-arm64", "AssetRipper_mac_arm64.tar.xz",
     lambda p: p.startswith("macosx") and p.endswith(("_arm64", "_universal2"))),
    ("windows-x64", "x86_64-pc-windows-msvc", "win-x64", "AssetRipper_win_x64.zip", lambda p: p == "win_amd64"),
]
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "setup", "src", "pins.rs")


def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "setup-pins"})) as r:
        return r.read()


def wheel_rank(filename, platform):
    """How well a wheel fits CPython 3.12 on `platform` (lower is better), None if it does not."""
    _, _, py, abi, plat = filename[:-4].split("-")[-5:]
    plats = plat.split(".")
    if plat == "any" and abi == "none" and "py3" in py.split("."):
        return (2, 0)
    if not any(platform(p) for p in plats):
        return None
    universal = all(p.endswith("_universal2") for p in plats if p.startswith("macosx"))
    if py == "cp312" and abi == "cp312":
        return (0, universal)
    if "abi3" in abi.split(".") and re.fullmatch(r"cp3(\d+)", py) and int(py[3:]) <= 12:
        return (1, universal, abi != "abi3")
    return None


def main():
    pypi = {}
    for name, version in WHEELS + SDISTS:
        pypi[name] = json.loads(get(f"https://pypi.org/pypi/{name}/{version}/json"))["urls"]
    sums = dict(line.split()[::-1] for line in get(
        f"https://github.com/astral-sh/python-build-standalone/releases/download/{PYTHON[0]}/SHA256SUMS").decode().splitlines()
        if line.strip())
    releases = json.loads(get(f"https://builds.dotnet.microsoft.com/dotnet/release-metadata/{DOTNET[:4]}/releases.json"))
    runtime = next(r["runtime"] for r in releases["releases"] if r["release-version"] == DOTNET)
    ripper = {a["name"]: a for a in json.loads(get(
        f"https://api.github.com/repos/AssetRipper/AssetRipper/releases/tags/{ASSETRIPPER}"))["assets"]}

    out = ["// Written by tools/setup_pins.py (run it again to change a version): every download of the setup, per",
           "// platform. Do not edit by hand.", "",
           "/// What a download is, which says where it goes and how it is unpacked.",
           "#[derive(Clone, Copy, Debug, PartialEq)]",
           "pub enum Kind {", "    Python,", "    Dotnet,", "    AssetRipper,", "    /// A wheel or source package for pip.",
           "    Package,", "}", "", "pub struct Pin {", "    pub kind: Kind,", "    pub url: &'static str,",
           "    pub bytes: u64,", "    pub sha256: &'static str,", "}", "",
           f'pub const PYTHON: &str = "{PYTHON[1]}";', f'pub const DOTNET: &str = "{DOTNET}";',
           f'pub const ASSETRIPPER: &str = "{ASSETRIPPER}";', "",
           "pub const PINS: &[(&str, &[Pin])] = &["]
    for key, triple, rid, ripper_file, platform in PLATFORMS:
        pins = []
        name = f"cpython-{PYTHON[1]}+{PYTHON[0]}-{triple}-install_only_stripped.tar.gz"
        size = int(urllib.request.urlopen(urllib.request.Request(
            f"https://github.com/astral-sh/python-build-standalone/releases/download/{PYTHON[0]}/{name.replace('+', '%2B')}",
            method="HEAD", headers={"User-Agent": "setup-pins"})).headers["Content-Length"])
        pins.append(("Python", f"https://github.com/astral-sh/python-build-standalone/releases/download/{PYTHON[0]}/"
                     + name.replace("+", "%2B"), size, sums[name]))
        f = next(f for f in runtime["files"] if f["rid"] == rid and f["name"] == f"dotnet-runtime-{rid}"
                 + (".zip" if rid.startswith("win") else ".tar.gz"))
        data = get(f["url"])
        if hashlib.sha512(data).hexdigest() != f["hash"].lower():
            sys.exit(f"{f['url']}: not the SHA-512 Microsoft gives")
        pins.append(("Dotnet", f["url"], len(data), hashlib.sha256(data).hexdigest()))
        a = ripper[ripper_file]
        pins.append(("AssetRipper", a["browser_download_url"], a["size"], a["digest"].split(":")[1]))
        for name, _ in WHEELS:
            ranked = sorted((wheel_rank(u["filename"], platform), u["filename"], u) for u in pypi[name]
                            if u["packagetype"] == "bdist_wheel" and wheel_rank(u["filename"], platform) is not None)
            if not ranked:
                sys.exit(f"no {name} wheel for {key}")
            u = ranked[0][2]
            pins.append(("Package", u["url"], u["size"], u["digests"]["sha256"]))
        for name, _ in SDISTS:
            u = next(u for u in pypi[name] if u["packagetype"] == "sdist")
            pins.append(("Package", u["url"], u["size"], u["digests"]["sha256"]))
        out.append(f'    ("{key}", &[')
        for kind, url, size, sha in pins:
            out += ["        Pin {", f"            kind: Kind::{kind},", f'            url: "{url}",',
                    f"            bytes: {size},", f'            sha256: "{sha}",', "        },"]
        out.append("    ]),")
        print(f"{key}: {len(pins)} files, {sum(p[2] for p in pins) / 1e6:.1f} MB")
    out.append("];")
    with open(OUT, "w", encoding="utf-8") as fh:
        fh.write("\n".join(out) + "\n")
    print(f"wrote {os.path.normpath(OUT)}")


if __name__ == "__main__":
    main()
