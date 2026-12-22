"""Exports the game with AssetRipper 2.0.0, the same way on every computer (docs/port/datapack.md "Any export").

Usage:  python3 tools/scripts/export_game.py <the game's 1v1_LOL_Data folder> <output folder>      (--test: the self-check)
Writes <output>/unity/AssetRipper_export_20261111_234728/ (the Unity project) and <output>/primary/ (meshes as GLB,
textures, sounds), replacing both. Downloads AssetRipper once from its GitHub release into tools/AssetRipper_<os>_<cpu>/
(checksum checked), unless the environment variable ASSETRIPPER names the program (the setup, crates/setup, downloads
it itself). Standard library only.

AssetRipper writes assets in the order it finds the game's files, and a name that is taken gets _0, _1, ... That order
is the file system's (alphabetical on Windows, anything on Linux), and "taken" ignores upper and lower case on Windows
and macOS but not on Linux. So this script hands it the files one by one in alphabetical order, and afterwards gives
the files the names a case-insensitive file system would have given them. An asset's folder and name then mean the same
asset in every export; the GUIDs stay random, and nothing outside one export may use them.
"""
import concurrent.futures, hashlib, io, os, platform, re, shutil, socket, subprocess, sys, tarfile, time, urllib.parse, urllib.request, zipfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
UNITY = "unity/AssetRipper_export_20261111_234728"  # the name of the first export, which every script reads
RELEASE = "https://github.com/AssetRipper/AssetRipper/releases/download/2.0.0/"
BUILDS = {  # (platform.system(), 64-bit ARM): (file, sha256 as the release page gives it)
    ("Linux", False): ("AssetRipper_linux_x64.tar.xz", "6f5d4352d36795b944243eb3ec790ec37dbca6d6756e52605bc8616e042d384e"),
    ("Linux", True): ("AssetRipper_linux_arm64.tar.xz", "8031752621d7fb27addab6108bad8bfbd43546bbb07b36912a987dfb4029c914"),
    ("Darwin", False): ("AssetRipper_mac_x64.tar.xz", "1b3836f135d16845cb57595fadff5739cbb86d28caaf621005b4301dba9b5a56"),
    ("Darwin", True): ("AssetRipper_mac_arm64.tar.xz", "237a6da404bf089c5e5c71a5a9a698c2ea580872292dfa5ce21e25fd1dbe9045"),
    ("Windows", False): ("AssetRipper_win_x64.zip", "9a7ef0e7c5c3ea5b90b4e6d855e2d98d5f7ec8c3f9e26fccbc194c6a7b01baf7"),
    ("Windows", True): ("AssetRipper_win_arm64.zip", "c2c3a335948aa0ecaf26baf22ac77e36993d1a1695b5db291cb63f66872627f1"),
}


def asset_ripper():
    """The path of the program, downloaded if it is not there."""
    build = BUILDS.get((platform.system(), platform.machine().lower() in ("arm64", "aarch64")))
    if not build:
        sys.exit(f"no AssetRipper build for {platform.system()} {platform.machine()}")
    name, sha256 = build
    folder = os.path.join(ROOT, "tools", name.split(".")[0])
    exe = os.path.join(folder, "AssetRipper.GUI.Free" + (".exe" if name.endswith(".zip") else ""))
    if not os.path.isfile(exe):
        print(f"downloading {RELEASE}{name}", flush=True)
        with urllib.request.urlopen(RELEASE + name) as r:
            data = r.read()
        if hashlib.sha256(data).hexdigest() != sha256:
            sys.exit(f"{name}: wrong checksum, nothing unpacked")
        with (zipfile.ZipFile(io.BytesIO(data)) if name.endswith(".zip") else tarfile.open(fileobj=io.BytesIO(data))) as archive:
            archive.extractall(folder)
        os.chmod(exe, 0o755)
    return exe


def game_files(data):
    """What AssetRipper has to load, in the order it finds them on Windows: the code, the game's own files, the bundles."""
    main = [f for f in os.listdir(data) if re.fullmatch(r"globalgamemanagers(\.assets)?|resources\.assets|level\d+|sharedassets\d+\.assets", f)]
    out = [os.path.join(data, f) for f in sorted(main, key=str.upper)]
    for folder, dirs, files in os.walk(os.path.join(data, "StreamingAssets")):
        dirs.sort(key=str.upper)
        out += [os.path.join(folder, f) for f in sorted(files, key=str.upper) if f.endswith(".bundle")]
    return [os.path.join(data, "Managed")] + out


def free_memory():
    """Bytes of memory free now, 0 when it cannot be told."""
    try:
        if platform.system() == "Windows":
            import ctypes

            class Status(ctypes.Structure):
                _fields_ = [("length", ctypes.c_uint32), ("load", ctypes.c_uint32)] + [
                    (n, ctypes.c_uint64) for n in ("total", "free", "page_total", "page_free", "virtual", "virtual_free", "extended")]

            status = Status(length=ctypes.sizeof(Status))
            return status.free if ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status)) else 0
        if platform.system() == "Darwin":  # free and reusable pages are not one number there: half of what is built in
            return int(subprocess.check_output(["/usr/sbin/sysctl", "-n", "hw.memsize"])) // 2
        with open("/proc/meminfo") as fh:
            return int(re.search(r"^MemAvailable:\s*(\d+) kB", fh.read(), re.M)[1]) * 1024
    except (OSError, ValueError, TypeError, subprocess.SubprocessError):
        return 0


class Export:
    """One AssetRipper, headless (it is a small web server on this computer), that loads `files` and writes `command`'s
    export into `folder`."""

    def __init__(self, exe, command, folder, files, log):
        self.command, self.folder, self.files, self.log = command, folder, files, log
        with socket.socket() as s:  # a free port
            s.bind(("127.0.0.1", 0))
            self.port = str(s.getsockname()[1])
        with open(log, "w") as out:
            self.ripper = subprocess.Popen([exe, "--headless", "--port", self.port, "--log", "--log-path", log + ".txt"], stdout=out, stderr=out)

    def post(self, command, paths):
        body = urllib.parse.urlencode([("Path", p) for p in paths]).encode()
        urllib.request.urlopen(f"http://127.0.0.1:{self.port}/{command}", body).read()  # answers when the work is done

    def run(self):
        for _ in range(120):
            if self.ripper.poll() is not None:
                raise RuntimeError(f"AssetRipper stopped at once, see {self.log}")
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{self.port}/").read()
                break
            except OSError:
                time.sleep(1)
        self.post("LoadFile", self.files)
        print(f"   {self.command}", flush=True)
        self.post("Export/" + self.command, [self.folder])

    def progress(self):
        """0 to 1: loading is about a sixth, then the assets it counts in its log."""
        try:
            with open(self.log + ".txt", "rb") as fh:
                fh.seek(max(0, os.path.getsize(self.log + ".txt") - 20000))
                last = re.findall(rb"ExportProgress : \((\d+)/(\d+)\)", fh.read())
        except OSError:
            last = []
        return 1 / 6 + 5 / 6 * int(last[-1][0]) / int(last[-1][1]) if last else 0.05

    def stop(self):
        self.ripper.terminate()
        self.ripper.wait()


def export(exe, jobs):
    """Runs each (command, folder, files, log), side by side when there is memory for two (each takes 5 to 7 GB), and
    prints `@progress <0 to 1>` lines, which the setup shows."""
    at_once = 2 if free_memory() >= 16 * 2**30 else 1
    waiting, running, done = list(jobs), [], 0
    with concurrent.futures.ThreadPoolExecutor(len(jobs)) as pool:
        try:
            while waiting or running:
                while waiting and len(running) < at_once:
                    e = Export(exe, *waiting.pop(0))
                    running.append((e, pool.submit(e.run)))
                time.sleep(1)
                for e, work in running[:]:
                    if work.done():
                        work.result()  # raises what went wrong
                        e.stop()
                        running.remove((e, work))
                        done += 1
                print(f"@progress {(done + sum(e.progress() for e, _ in running)) / len(jobs):.3f}", flush=True)
        finally:
            for e, _ in running:  # a stopped one ends its thread's request too
                e.stop()


def logged_names(log):
    """The assets' own names, as AssetRipper's log gives them, with what it replaces in a file name replaced."""
    with open(log, encoding="utf-8", errors="replace") as fh:
        names = re.findall(r"^ExportProgress : \(\d+/\d+\) Exporting '(.*)'$", fh.read(), re.M)
    return {re.sub(r'[/:,\[\]\x00-\x1f]', "_", n.replace("(Clone)", "").replace("(Instance)", "").strip()) for n in names}


def rename_as_windows(root, names):
    """Gives every file under `root` the name AssetRipper would have given it on a case-insensitive file system.
    `names`: the assets' own names, to tell the 2nd `Gold` (Gold_0) from the asset called Gold_0."""
    renamed = 0
    for folder, _, files in os.walk(root):
        # In the order they were written (names that differ in case only are never written in the same instant; numbered
        # ones can be: then the number, so the length, decides). A .meta file goes with its asset.
        assets = sorted((f for f in files if f[:-5] not in files or not f.endswith(".meta")),
                        key=lambda f: (os.stat(os.path.join(folder, f)).st_mtime_ns, len(f), f))
        exact, taken, moves = set(assets), set(), []
        for f in assets:
            stem, ext = os.path.splitext(f)
            number = re.fullmatch(r"(.*)_(\d+)", stem, re.S)
            if number and number[1] + ext in exact and stem not in names:  # AssetRipper's own number
                stem = number[1]
            stem = re.sub(r'["<>|*?\\]', "_", stem)  # not allowed on Windows
            new, n = stem + ext, 0
            while new.upper() in taken:
                new, n = f"{stem}_{n}{ext}", n + 1
            taken.add(new.upper())
            if new != f:
                moves += [(f + m, new + m) for m in ("", ".meta") if f + m in files]
        for a, _ in moves:
            os.rename(os.path.join(folder, a), os.path.join(folder, a + ".moving"))
        for a, b in moves:
            os.rename(os.path.join(folder, a + ".moving"), os.path.join(folder, b))
        renamed += len(moves)
    print(f"   {renamed} files renamed in {root}")


def main(data, out):
    data, out = os.path.realpath(data), os.path.abspath(out)
    unity, primary = os.path.join(out, UNITY), os.path.join(out, "primary")
    exe = os.environ.get("ASSETRIPPER") or asset_ripper()
    for folder in (unity, primary):
        shutil.rmtree(folder + ".part", ignore_errors=True)
        os.makedirs(folder + ".part")
    files, logs = game_files(data), [os.path.join(out, f"assetripper{n}.log") for n in ("", "-primary")]
    # The second without the game's code (the first of `files`): it would only decompile all of it, minutes for
    # nothing, as no mesh, texture or sound needs it.
    export(exe, [("UnityProject", unity + ".part", files, logs[0]), ("PrimaryContent", primary + ".part", files[1:], logs[1])])
    names = set().union(*(logged_names(log + ".txt") for log in logs))
    for folder, last in ((unity, "ExportedProject/Assets/Resources/ModesProperties.asset"), (primary, "Assets/Resources/PolyPlayer.glb")):
        if not os.path.isfile(os.path.join(folder + ".part", last)):
            sys.exit(f"the export is incomplete, see {out}/assetripper*.log.txt")
        rename_as_windows(folder + ".part", names)
        # Only a finished export gets the name the other scripts look for.
        shutil.rmtree(folder, ignore_errors=True)
        os.rename(folder + ".part", folder)


def test():
    import tempfile
    with tempfile.TemporaryDirectory() as tmp:
        # What Linux makes of the names pickaxe, Pickaxe, pickaxe, Pickaxe, a?, p, p_1 (its own name), in this order.
        for i, f in enumerate(("pickaxe.asset", "Pickaxe.asset", "pickaxe_0.asset", "Pickaxe_0.asset", "a?.asset", "p.asset", "p_1.asset")):
            for name in (f, f + ".meta"):
                with open(os.path.join(tmp, name), "w") as fh:
                    fh.write(str(i))
                os.utime(os.path.join(tmp, name), ns=(i * 10**9, i * 10**9))
        rename_as_windows(tmp, {"pickaxe", "Pickaxe", "a?", "p", "p_1"})
        got = {}
        for name in os.listdir(tmp):
            with open(os.path.join(tmp, name)) as fh:
                got[name] = fh.read()
    want = {"pickaxe": "0", "Pickaxe_0": "1", "pickaxe_1": "2", "Pickaxe_2": "3", "a_": "4", "p": "5", "p_1": "6"}
    assert got == {name + ext: i for name, i in want.items() for ext in (".asset", ".asset.meta")}, got
    print("ok")


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        sys.exit(test())
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
