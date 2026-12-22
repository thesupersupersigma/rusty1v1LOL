//! Finding the game: Steam's libraries on every OS, recognised by what is in the folder, never by its name.
use crate::{Found, Saved, UNITY};
use std::path::{Path, PathBuf};

pub fn find() -> Found {
    let saved = crate::player_dir().and_then(|d| Saved::load(&d).game);
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let registry = if cfg!(windows) {
        registry_steam()
    } else {
        Vec::new()
    };
    let roots = home.map_or(registry.clone(), |h| {
        steam_roots(std::env::consts::OS, &h, registry)
    });
    find_in(saved.as_deref(), &roots)
}

/// The remembered folder first, then every library of every Steam root: the app manifest that names 1v1.LOL, the
/// usual folder name, then every other game folder.
pub fn find_in(saved: Option<&Path>, roots: &[PathBuf]) -> Found {
    let mut candidates: Vec<PathBuf> = saved.into_iter().map(Path::to_path_buf).collect();
    for library in libraries(roots) {
        let apps = library.join("steamapps");
        let common = apps.join("common");
        for manifest in sorted_dir(&apps) {
            let name = manifest
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&manifest) else {
                continue;
            };
            let vdf = parse_vdf(&text);
            let state = vdf.iter().find_map(|(_, v)| v.obj());
            if let Some(state) = state {
                if get(state, "name").and_then(Vdf::str) == Some("1v1.LOL") {
                    if let Some(dir) = get(state, "installdir").and_then(Vdf::str) {
                        candidates.push(common.join(dir));
                    }
                }
            }
        }
        candidates.push(common.join("1v1.LOL"));
        candidates.extend(sorted_dir(&common));
    }
    best(candidates)
}

/// A folder the player picked: the game's folder, its `1v1_LOL_Data` (or a file in it), or a parent of the game's
/// folder (searched two levels down).
pub fn check(picked: &Path) -> Found {
    let picked = if picked.is_file() {
        picked.parent().unwrap_or(picked)
    } else {
        picked
    };
    let mut candidates = vec![picked.to_path_buf()];
    if let Some(parent) = picked.parent() {
        candidates.push(parent.to_path_buf());
    }
    for child in sorted_dir(picked) {
        candidates.push(child.clone());
        candidates.extend(sorted_dir(&child));
    }
    best(candidates)
}

/// The first folder that is the game, else the first that is another build of it.
fn best(candidates: Vec<PathBuf>) -> Found {
    let mut wrong = None;
    for dir in candidates {
        match game_at(&dir) {
            Found::Game(d) => return Found::Game(d),
            w @ Found::WrongBuild { .. } => {
                wrong.get_or_insert(w);
            }
            Found::NotFound => {}
        }
    }
    wrong.unwrap_or(Found::NotFound)
}

/// Whether `dir` holds 1v1.LOL: its player, its code (`1v1.dll`) and a `globalgamemanagers` of the Unity version the
/// pipeline was made with.
pub fn game_at(dir: &Path) -> Found {
    let data = dir.join("1v1_LOL_Data");
    if !dir.join("1v1_LOL.exe").is_file() || !data.join("Managed/1v1.dll").is_file() {
        return Found::NotFound;
    }
    let found = unity_version(&data.join("globalgamemanagers")).unwrap_or_else(|| "unknown".into());
    if found == UNITY {
        Found::Game(dir.to_path_buf())
    } else {
        Found::WrongBuild {
            dir: dir.to_path_buf(),
            found,
        }
    }
}

/// The Unity version a serialized file names near its start (`2022.3.53f1`, NUL-terminated).
fn unity_version(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(4096)
        .read_to_end(&mut head)
        .ok()?;
    head.split(|&b| b == 0).find_map(|s| {
        let s = std::str::from_utf8(s).ok()?;
        let mut parts = s.split('.');
        let ok = parts.next()?.len() == 4
            && s.split('.').count() == 3
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
            && s.as_bytes()[0].is_ascii_digit();
        ok.then(|| s.to_owned())
    })
}

/// Where Steam may be installed for `os` (`std::env::consts::OS`), `registry` (Windows) first.
pub fn steam_roots(os: &str, home: &Path, registry: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut roots = registry;
    match os {
        "windows" => {
            roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
            roots.push(PathBuf::from(r"C:\Program Files\Steam"));
        }
        "macos" => roots.push(home.join("Library/Application Support/Steam")),
        _ => {
            for r in [
                ".steam/steam",
                ".steam/root",
                ".local/share/Steam",
                ".var/app/com.valvesoftware.Steam/.local/share/Steam",
                "snap/steam/common/.local/share/Steam",
            ] {
                roots.push(home.join(r));
            }
        }
    }
    roots
}

/// Steam's folder from the registry (`reg query`: no unsafe code, no crate).
fn registry_steam() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for (key, value) in [
        (r"HKCU\Software\Valve\Steam", "SteamPath"),
        (r"HKLM\SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
    ] {
        let mut command = std::process::Command::new("reg");
        command.args(["query", key, "/v", value]);
        crate::run::no_window(&mut command);
        let Ok(o) = command.output() else { continue };
        let text = String::from_utf8_lossy(&o.stdout);
        // `    SteamPath    REG_SZ    c:/program files (x86)/steam`
        if let Some(path) = text
            .lines()
            .find_map(|l| l.split_once("REG_SZ").map(|(_, p)| p.trim()))
        {
            // The player reads this path on the setup screen.
            out.push(PathBuf::from(path.replace('/', r"\")));
        }
    }
    out
}

/// Every library of the Steam roots that exist (a root is its own first library), each once.
fn libraries(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    let mut add = |dir: PathBuf, out: &mut Vec<PathBuf>| {
        let key = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if dir.is_dir() && !seen.contains(&key) {
            seen.push(key);
            out.push(dir);
        }
    };
    for root in roots {
        add(root.clone(), &mut out);
        for file in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
            let Ok(text) = std::fs::read_to_string(root.join(file)) else {
                continue;
            };
            for (_, top) in parse_vdf(&text) {
                for (key, v) in top.obj().unwrap_or(&[]) {
                    if !key.bytes().all(|b| b.is_ascii_digit()) {
                        continue;
                    }
                    // Old format: "1" "D:\\SteamLibrary"; new: "0" { "path" "..." ... }.
                    let path = v
                        .str()
                        .or_else(|| v.obj().and_then(|o| get(o, "path")?.str()));
                    if let Some(p) = path {
                        add(PathBuf::from(p), &mut out);
                    }
                }
            }
        }
    }
    out
}

/// A folder's entries, sorted; nothing when it cannot be read.
fn sorted_dir(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Valve's KeyValues text (`.vdf`, `.acf`).
#[derive(Clone, Debug, PartialEq)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    fn str(&self) -> Option<&str> {
        match self {
            Vdf::Str(s) => Some(s),
            Vdf::Obj(_) => None,
        }
    }
    fn obj(&self) -> Option<&[(String, Vdf)]> {
        match self {
            Vdf::Obj(o) => Some(o),
            Vdf::Str(_) => None,
        }
    }
}

/// A key's value; keys ignore case, as Steam's do.
fn get<'a>(obj: &'a [(String, Vdf)], key: &str) -> Option<&'a Vdf> {
    obj.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

/// Parses as much as it can: quoted or bare words, `{ }`, `//` comments, `[$WIN32]` conditions (ignored),
/// `\"`, `\\`, `\n`, `\t` escapes. A broken file gives what came before the break.
pub fn parse_vdf(text: &str) -> Vec<(String, Vdf)> {
    let mut tokens = tokens(text).into_iter().peekable();
    fn object(t: &mut std::iter::Peekable<std::vec::IntoIter<Token>>) -> Vec<(String, Vdf)> {
        let mut out = Vec::new();
        while let Some(token) = t.next() {
            let key = match token {
                Token::Word(w) => w,
                Token::Close => break,
                Token::Open => continue,
            };
            match t.next() {
                Some(Token::Word(v)) => out.push((key, Vdf::Str(v))),
                Some(Token::Open) => out.push((key, Vdf::Obj(object(t)))),
                _ => break,
            }
        }
        out
    }
    object(&mut tokens)
}

enum Token {
    Word(String),
    Open,
    Close,
}

fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => out.push(Token::Open),
            '}' => out.push(Token::Close),
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '[' => {
                for c in chars.by_ref() {
                    if c == ']' {
                        break;
                    }
                }
            }
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(o) => s.push(o),
                            None => break,
                        },
                        _ => s.push(c),
                    }
                }
                out.push(Token::Word(s));
            }
            c if c.is_whitespace() => {}
            c => {
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() || matches!(n, '{' | '}' | '"') {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                out.push(Token::Word(s));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder under the target dir, removed first.
    pub(crate) fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rusty1v1-setup-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A fake game: the player, `1v1.dll` and a `globalgamemanagers` of `version`.
    pub(crate) fn fake_game(dir: &Path, version: &str) {
        std::fs::create_dir_all(dir.join("1v1_LOL_Data/Managed")).unwrap();
        std::fs::write(dir.join("1v1_LOL.exe"), b"MZ").unwrap();
        std::fs::write(dir.join("1v1_LOL_Data/Managed/1v1.dll"), b"MZ").unwrap();
        let mut ggm = vec![0u8; 0x30];
        ggm.extend_from_slice(version.as_bytes());
        ggm.extend_from_slice(&[0, 0x13, 0, 0, 0]);
        std::fs::write(dir.join("1v1_LOL_Data/globalgamemanagers"), ggm).unwrap();
    }

    /// A path as Steam writes it into a `.vdf`: with `\\` for `\`.
    fn vdf_path(path: &Path) -> String {
        path.display().to_string().replace('\\', r"\\")
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn vdf_formats() {
        let new = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/a/b\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"1\"\t\"2\"\n\t\t}\n\t}\n}\n";
        let v = parse_vdf(new);
        let lib = v[0].1.obj().unwrap();
        assert_eq!(
            get(lib[0].1.obj().unwrap(), "PATH").unwrap().str(),
            Some("/a/b")
        );
        // Old format, odd spacing, a comment, a condition, escapes and a bare word.
        let old = "// made by Steam\r\n\"LibraryFolders\"{\"TimeNextStatsReport\"  \"1\" \"1\"\"D:\\\\Steam Library\" [$WIN32]\n bare {}  \"q\" \"a\\\"b\" }";
        let v = parse_vdf(old);
        let o = v[0].1.obj().unwrap();
        assert_eq!(get(o, "1").unwrap().str(), Some(r"D:\Steam Library"));
        assert_eq!(get(o, "bare"), Some(&Vdf::Obj(vec![])));
        assert_eq!(get(o, "q").unwrap().str(), Some("a\"b"));
        // Broken: what came before the break.
        let v = parse_vdf("\"a\" { \"k\" \"v\" \"cut");
        assert_eq!(v[0].1.obj().unwrap()[0], ("k".into(), Vdf::Str("v".into())));
        assert!(parse_vdf("").is_empty() && parse_vdf("}}}{{").is_empty());
    }

    #[test]
    fn unity_version_read() {
        let dir = temp("version");
        fake_game(&dir, UNITY);
        assert_eq!(game_at(&dir), Found::Game(dir.clone()));
        fake_game(&dir, "2021.3.1f1");
        assert_eq!(
            game_at(&dir),
            Found::WrongBuild {
                dir: dir.clone(),
                found: "2021.3.1f1".into()
            }
        );
        std::fs::write(dir.join("1v1_LOL_Data/globalgamemanagers"), b"").unwrap();
        assert_eq!(
            game_at(&dir),
            Found::WrongBuild {
                dir: dir.clone(),
                found: "unknown".into()
            }
        );
        std::fs::remove_file(dir.join("1v1_LOL.exe")).unwrap();
        assert_eq!(game_at(&dir), Found::NotFound);
    }

    #[test]
    fn roots_per_os() {
        let home = Path::new("/h");
        let reg = vec![PathBuf::from("c:/program files (x86)/steam")];
        let win = steam_roots("windows", home, reg.clone());
        assert_eq!(win[0], reg[0]);
        assert_eq!(win[1], PathBuf::from(r"C:\Program Files (x86)\Steam"));
        assert_eq!(
            steam_roots("macos", home, vec![]),
            [home.join("Library/Application Support/Steam")]
        );
        let linux = steam_roots("linux", home, vec![]);
        assert!(linux.contains(&home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam")));
        assert!(linux.contains(&home.join("snap/steam/common/.local/share/Steam")));
    }

    #[test]
    fn finds_in_libraries() {
        let t = temp("libraries");
        // Linux: Steam in ~/.local/share/Steam with ~/.steam/steam a link to it; the game in a second library,
        // renamed, named by its app manifest; a third library holds a wrong build.
        let home = t.join("home");
        let steam = home.join(".local/share/Steam");
        let lib2 = t.join("disk2/Games");
        let lib3 = t.join("disk3");
        write(
            &steam.join("steamapps/libraryfolders.vdf"),
            &format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"PATH\" \"{}\" }}\n\"2\"\t{{\"path\"\"{}\"}} \"3\" {{ \"path\" \"{}\" }} }}",
                vdf_path(&steam),
                vdf_path(&lib3),
                vdf_path(&lib2),
                vdf_path(&t.join("missing"))
            ),
        );
        #[cfg(unix)]
        {
            std::fs::create_dir_all(home.join(".steam")).unwrap();
            std::os::unix::fs::symlink(&steam, home.join(".steam/steam")).unwrap();
        }
        fake_game(&lib3.join("steamapps/common/1v1.LOL"), "2020.1.0f1");
        write(
            &lib2.join("steamapps/appmanifest_2305790.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"2305790\"\n\t\"name\"\t\t\"1v1.LOL\"\n\t\"installdir\"\t\t\"My Game\"\n}",
        );
        let game = lib2.join("steamapps/common/My Game");
        fake_game(&game, UNITY);
        let roots = steam_roots("linux", &home, vec![]);
        assert_eq!(find_in(None, &roots), Found::Game(game.clone()));
        // Without the manifest the scan of common/ still finds it (the wrong build is only a fallback).
        std::fs::remove_file(lib2.join("steamapps/appmanifest_2305790.acf")).unwrap();
        assert_eq!(find_in(None, &roots), Found::Game(game.clone()));
        // The remembered folder goes first.
        let saved = t.join("elsewhere");
        fake_game(&saved, UNITY);
        assert_eq!(find_in(Some(&saved), &roots), Found::Game(saved.clone()));
        // Only the wrong build left.
        std::fs::remove_dir_all(&game).unwrap();
        assert!(
            matches!(find_in(None, &roots), Found::WrongBuild { found, .. } if found == "2020.1.0f1")
        );
        // No Steam at all.
        assert_eq!(find_in(None, &[t.join("nothing")]), Found::NotFound);
    }

    #[test]
    fn finds_on_macos_and_windows_layouts() {
        let t = temp("layouts");
        let home = t.join("home");
        let mac = home.join("Library/Application Support/Steam");
        fake_game(&mac.join("steamapps/common/1v1.LOL"), UNITY);
        assert_eq!(
            find_in(None, &steam_roots("macos", &home, vec![])),
            Found::Game(mac.join("steamapps/common/1v1.LOL"))
        );
        // Windows: the registry's folder, an old-format libraryfolders.vdf in config/.
        let reg = t.join("Steam");
        let lib = t.join("D/SteamLibrary");
        write(
            &reg.join("config/libraryfolders.vdf"),
            &format!(
                "\"LibraryFolders\"\n{{\n\t\"TimeNextStatsReport\"\t\t\"1\"\n\t\"1\"\t\t\"{}\"\n}}",
                vdf_path(&lib)
            ),
        );
        fake_game(&lib.join("steamapps/common/1v1.LOL"), UNITY);
        assert_eq!(
            find_in(None, &steam_roots("windows", &home, vec![reg])),
            Found::Game(lib.join("steamapps/common/1v1.LOL"))
        );
    }

    #[test]
    fn check_picked_folders() {
        let t = temp("check");
        let game = t.join("Steam/steamapps/common/1v1.LOL");
        fake_game(&game, UNITY);
        assert_eq!(check(&game), Found::Game(game.clone()));
        assert_eq!(check(&game.join("1v1_LOL_Data")), Found::Game(game.clone()));
        assert_eq!(check(&game.join("1v1_LOL.exe")), Found::Game(game.clone()));
        assert_eq!(
            check(&t.join("Steam/steamapps/common")),
            Found::Game(game.clone())
        );
        assert_eq!(check(&t.join("Steam/steamapps")), Found::Game(game.clone()));
        assert_eq!(check(&t.join("nowhere")), Found::NotFound);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folders_are_skipped() {
        use std::os::unix::fs::PermissionsExt;
        let t = temp("unreadable");
        let locked = t.join("common/locked");
        std::fs::create_dir_all(&locked).unwrap();
        let game = t.join("common/zz game");
        fake_game(&game, UNITY);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let found = check(&t.join("common"));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(found, Found::Game(game));
    }
}
