# tools

Third-party tools are gitignored. `tools/gen-data.sh` (the setup, `crates/setup`; docs/port/datapack.md) downloads
what it needs by itself, pinned and checksum-checked (`crates/setup/src/pins.rs`, written by `tools/setup_pins.py`):

- AssetRipper 2.0.0 for Linux, macOS or Windows: https://github.com/AssetRipper/AssetRipper/releases -> AssetRipper_<os>_<cpu>/
- Python 3.12 (python-build-standalone) with UnityPy 1.25.4 and its packages from pypi.org, into target/setup-tools/python/
  (`target/setup-tools/python/bin/python3 -I tools/scripts/<script>.py` runs one script by hand)
- ICSharpCode.Decompiler 11.2.0.10050 (ILSpy's engine): https://www.nuget.org/packages/ICSharpCode.Decompiler, by
  `dotnet publish` of `tools/dotnet/decompile/`

For working by hand on Windows (Task 01), re-download into this folder if missing:

- AssetRipper (win x64): https://github.com/AssetRipper/AssetRipper/releases -> AssetRipper_win_x64/
- ILSpy 11.2.0.10050 (x64): https://github.com/icsharpcode/ILSpy/releases -> ILSpy_windows_11.2.0.10050-x64/
- ilspycmd: dotnet tool install -g ilspycmd
