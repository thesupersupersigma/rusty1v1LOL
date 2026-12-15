# tools

Third-party tools are gitignored. `tools/gen-data.sh` (docs/port/datapack.md) downloads what it needs by itself:

- AssetRipper 2.0.0 for Linux, macOS or Windows: https://github.com/AssetRipper/AssetRipper/releases -> AssetRipper_<os>_<cpu>/
- ICSharpCode.Decompiler 11.2.0.10050 (ILSpy's engine): https://www.nuget.org/packages/ICSharpCode.Decompiler, by dotnet
- UnityPy 1.25.4: https://pypi.org/project/UnityPy/, into target/venv/

For working by hand on Windows (Task 01), re-download into this folder if missing:

- AssetRipper (win x64): https://github.com/AssetRipper/AssetRipper/releases -> AssetRipper_win_x64/
- ILSpy 11.2.0.10050 (x64): https://github.com/icsharpcode/ILSpy/releases -> ILSpy_windows_11.2.0.10050-x64/
- ilspycmd: dotnet tool install -g ilspycmd
