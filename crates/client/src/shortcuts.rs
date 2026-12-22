//! Shortcuts to the game on the desktop and in the Start menu (Windows), when the player ticked the box on the setup
//! screen. Made by the system's own shell object, through PowerShell: no unsafe code, no crate.
use std::path::Path;
use std::process::Command;

/// The site's favicon (our own drawing) as an icon file: the program itself has none.
const ICON: &[u8] = include_bytes!("../icon/rusty1v1.ico");

/// The paths come in through the environment, so nothing in them can be read as a command.
const SCRIPT: &str = "$ErrorActionPreference = 'Stop'
$shell = New-Object -ComObject WScript.Shell
foreach ($place in 'Desktop', 'Programs') {
  $folder = [Environment]::GetFolderPath($place)
  if (-not $folder) { continue }
  $link = $shell.CreateShortcut((Join-Path $folder 'rusty1v1LOL.lnk'))
  $link.TargetPath = $env:RUSTY1V1_EXE
  $link.WorkingDirectory = Split-Path $env:RUSTY1V1_EXE
  $link.IconLocation = $env:RUSTY1V1_ICON
  $link.Description = '1v1.LOL rewritten in Rust'
  $link.Save()
}";

/// Adds (or renews) both shortcuts to this program; its icon goes into the player folder `dir`.
pub fn add(dir: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let icon = dir.join("rusty1v1.ico");
    std::fs::write(&icon, ICON).map_err(|e| format!("{}: {e}", icon.display()))?;
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("RUSTY1V1_EXE", exe)
        .env("RUSTY1V1_ICON", icon);
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // CREATE_NO_WINDOW
    let out = c.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}
