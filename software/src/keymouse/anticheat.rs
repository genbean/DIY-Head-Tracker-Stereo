//! Finding anti-cheat software for a game, so key and mouse output can stay off for it.
//!
//! Two kinds of evidence:
//! - **Running anti-cheat processes.** Most anti-cheats (Easy Anti-Cheat, BattlEye, EA's...)
//!   start and stop with their game, so one running while the game is in front belongs to it.
//!   Riot Vanguard runs all the time once installed, so it only counts for Riot's own games.
//! - **Anti-cheat files in the game's folder** (or the folders above it, where Unreal games keep
//!   them), such as `EasyAntiCheat\`, `BattlEye\`, `start_protected_game.exe`.
//!
//! Finding nothing does not prove a game has no anti-cheat: some are built into the game itself
//! or run on the server (Valve Anti-Cheat, for one, can't be seen from outside). The app says so.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The anti-cheat's name.
    pub name: &'static str,
    /// What showed it ("process BEService.exe is running", "folder EasyAntiCheat").
    pub evidence: String,
}

/// Anti-cheat processes: (lower-case file name, anti-cheat, only for these games (empty = any game)).
const PROCESSES: &[(&str, &str, &[&str])] = &[
    ("easyanticheat.exe", "Easy Anti-Cheat", &[]),
    ("easyanticheat_eos.exe", "Easy Anti-Cheat", &[]),
    ("beservice.exe", "BattlEye", &[]),
    ("beservice_x64.exe", "BattlEye", &[]),
    ("eaanticheat.gameservice.exe", "EA anti-cheat", &[]),
    ("faceit.exe", "FACEIT anti-cheat", &[]),
    ("faceitservice.exe", "FACEIT anti-cheat", &[]),
    ("pnkbstra.exe", "PunkBuster", &[]),
    ("pnkbstrb.exe", "PunkBuster", &[]),
    ("gamemon.des", "nProtect GameGuard", &[]),
    ("gamemon64.des", "nProtect GameGuard", &[]),
    ("xcoronahost.xem", "XIGNCODE3", &[]),
    ("sguard64.exe", "Anti-Cheat Expert (ACE)", &[]),
    ("sguardsvc64.exe", "Anti-Cheat Expert (ACE)", &[]),
    ("vgc.exe", "Riot Vanguard", &["valorant-win64-shipping.exe", "valorant.exe", "league of legends.exe", "leagueclient.exe"]),
];

/// Lower-case name fragments of anti-cheat files and folders in a game's install.
const FILE_MARKERS: &[(&str, &str)] = &[
    ("easyanticheat", "Easy Anti-Cheat"),
    ("start_protected_game", "Easy Anti-Cheat"),
    ("battleye", "BattlEye"),
    ("eaanticheat", "EA anti-cheat"),
    ("pnkbstr", "PunkBuster"),
    ("punkbuster", "PunkBuster"),
    ("gameguard", "nProtect GameGuard"),
    ("xigncode", "XIGNCODE3"),
    ("equ8", "EQU8"),
    ("anticheatexpert", "Anti-Cheat Expert (ACE)"),
];

/// Anti-cheat among the running processes (lower-case file names) that applies to `game_exe`.
pub fn from_processes(running: &[String], game_exe: &str) -> Vec<Finding> {
    let game = super::exe_file_name(game_exe);
    let mut out: Vec<Finding> = Vec::new();
    for (proc_name, ac, games) in PROCESSES {
        if !games.is_empty() && !games.contains(&game.as_str()) {
            continue;
        }
        if running.iter().any(|r| r == proc_name) && !out.iter().any(|f| f.name == *ac) {
            out.push(Finding { name: ac, evidence: format!("{proc_name} is running") });
        }
    }
    out
}

/// Anti-cheat among file and folder names found around a game (any case).
pub fn from_file_names(names: &[String]) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    for n in names {
        let l = n.to_lowercase();
        let hit = FILE_MARKERS
            .iter()
            .find(|(m, _)| l.contains(m))
            .map(|(_, ac)| *ac)
            // BattlEye games are started through "<game>_BE.exe"
            .or_else(|| l.ends_with("_be.exe").then_some("BattlEye"));
        if let Some(ac) = hit {
            if !out.iter().any(|f| f.name == ac) {
                out.push(Finding { name: ac, evidence: format!("\"{n}\" in the game's folder") });
            }
        }
    }
    out
}

/// The folders to look in for a game: its own and up to three above it, stopping at a drive
/// root or a library folder that holds many games (`steamapps\common`, `Epic Games`...).
pub fn game_folders(exe: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut dir = exe.parent();
    while let Some(d) = dir {
        let name = d.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if name.is_empty() || ["common", "epic games", "games", "program files", "program files (x86)", "steamlibrary", "gog galaxy"].contains(&name.as_str()) {
            break;
        }
        out.push(d.to_path_buf());
        if out.len() == 4 {
            break;
        }
        dir = d.parent();
    }
    out
}

/// Look through a game's folders on disk.
pub fn scan_game_folders(exe: &Path) -> Vec<Finding> {
    let mut names = Vec::new();
    for d in game_folders(exe) {
        if let Ok(rd) = std::fs::read_dir(&d) {
            names.extend(rd.flatten().take(500).map(|e| e.file_name().to_string_lossy().into_owned()));
        }
    }
    from_file_names(&names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn running_anticheat_is_found() {
        let f = from_processes(&s(&["explorer.exe", "beservice_x64.exe", "game.exe"]), "game.exe");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].name, "BattlEye");
        assert!(from_processes(&s(&["explorer.exe", "steam.exe"]), "game.exe").is_empty());
        // two EAC processes are one finding
        assert_eq!(from_processes(&s(&["easyanticheat.exe", "easyanticheat_eos.exe"]), "x.exe").len(), 1);
    }

    #[test]
    fn vanguard_only_counts_for_riot_games() {
        let running = s(&["vgc.exe"]);
        assert!(from_processes(&running, r"C:\Games\Other\other.exe").is_empty());
        assert_eq!(from_processes(&running, r"C:\Riot Games\VALORANT\live\VALORANT.exe")[0].name, "Riot Vanguard");
    }

    #[test]
    fn anticheat_files_are_found() {
        let f = from_file_names(&s(&["Engine", "EasyAntiCheat", "Game.exe", "start_protected_game.exe"]));
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].name, "Easy Anti-Cheat");
        assert_eq!(from_file_names(&s(&["DayZ_x64.exe", "DayZ_BE.exe"]))[0].name, "BattlEye");
        assert!(from_file_names(&s(&["Game.exe", "Data", "readme.txt", "bear.exe"])).is_empty());
    }

    #[test]
    fn game_folders_stop_at_the_library() {
        let f = game_folders(Path::new(r"D:\SteamLibrary\steamapps\common\Some Game\Game\Binaries\Win64\Game-Win64-Shipping.exe"));
        let names: Vec<_> = f.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["Win64", "Binaries", "Game", "Some Game"]);
        let f = game_folders(Path::new(r"C:\Games\Thing\thing.exe"));
        assert_eq!(f.len(), 1);
    }
}
