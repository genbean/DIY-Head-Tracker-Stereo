//! Game output: the freetrack 2.0 and TrackIR protocols, implemented the way opentrack's
//! "freetrack 2.0 Enhanced" output does it (port of opentrack's proto-ft and csv lookup,
//! ISC licence, (c) Stanislaw Halik and Wim Vriend).
//!
//! The pose goes into a named shared-memory block, `FT_SharedMem`. Games load
//! `NPClient64.dll` (TrackIR) or `freetrackclient64.dll` (freetrack) from the folder that
//! the registry names, and those DLLs (built from `game-dlls/`) read the block. A TrackIR
//! game writes its ID into the block. If the game is one of the newer ones that expects
//! encrypted data, we write back its 8-byte key, and the DLL encrypts with it.

use crate::settings::{self, log};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::Win32::System::Threading::CreateMutexW;

pub const FT_HEAP: &str = "FT_SharedMem";
pub const FT_MUTEX: &str = "FT_Mutext";
pub const NPCLIENT_DLL: &str = "NPClient64.dll";
pub const FREETRACK_DLL: &str = "freetrackclient64.dll";
pub const DUMMY_EXE: &str = "TrackIR.exe";

const FREETRACK_KEY: &str = r"Software\Freetrack\FreetrackClient";
const NPCLIENT_KEY: &str = r"Software\NaturalPoint\NATURALPOINT\NPClient Location";

/// Layout of the shared memory block (FTData + FTHeap in opentrack's fttypes.h).
#[repr(C)]
pub struct FtData {
    pub data_id: u32,
    pub cam_width: i32,
    pub cam_height: i32,
    /// Pose after curves: yaw, pitch, roll in radians; x, y, z in mm.
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Pose before curves, same units.
    pub raw_yaw: f32,
    pub raw_pitch: f32,
    pub raw_roll: f32,
    pub raw_x: f32,
    pub raw_y: f32,
    pub raw_z: f32,
    /// LED point positions (unused).
    pub points: [f32; 8],
}

#[repr(C)]
pub struct FtHeap {
    pub data: FtData,
    pub game_id: i32,
    pub table: [u8; 8],
    pub game_id2: i32,
}

const _: () = assert!(std::mem::size_of::<FtData>() == 92);
const _: () = assert!(std::mem::size_of::<FtHeap>() == 108);
const _: () = assert!(std::mem::offset_of!(FtHeap, table) % 4 == 0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GameProtocol {
    /// Both TrackIR and freetrack (opentrack's default).
    #[default]
    Both,
    TrackIr,
    Freetrack,
}

impl GameProtocol {
    fn npclient(self) -> bool {
        self != GameProtocol::Freetrack
    }
    fn freetrack(self) -> bool {
        self != GameProtocol::TrackIr
    }
}

/// Built-in TrackIR game IDs: (ID, name, protocol version, key). Version V160 games read plain
/// data. Newer games read data encrypted with the 8-byte key packed into the last column.
/// Entries are from opentrack's "facetracknoir supported games.csv"; the full, current list
/// can be fetched from opentrack at run time (see `gamelist`).
const GAMES: &[(i32, &str, &str, &str)] = &[
    (10601, "ArmA", "V160", "0018F2F27A57631A40F200"),
    (7503, "ArmA 3", "V170", "001BB69411ABD4E2B39900"),
    (7502, "ArmA 2", "V170", "02ADEB3616B3A44F05B900"),
    (8310, "Arma Reforger", "V160", "0356F469821FD4D45B5000"),
    (2304, "Combat Flight Simulator 3", "V160", "00420EC5F763AB21CA7310"),
    (5901, "Condor: The Competitive Soaring Simulator", "V160", "004670A8B762DA623A1300"),
    (1006, "DCS", "V170", "0058F688FC9B0556868F00"),
    (13602, "Euro Truck Simulator", "V160", "00721B4BFF8B3EA3296600"),
    (13603, "American Truck Simulator", "V160", "0243F6F5140400655ED300"),
    (1901, "Falcon BMS", "V160", "008F157D78A3B962E55000"),
    (8901, "Free Falcon 4.0: Allied Force", "V160", "0090656DD6793CA9325900"),
    (1902, "Free Falcon 5", "V160", "00911038C3AAB32590E900"),
    (1001, "IL-2 Forgotten Battles ACE Pacific Fighters", "V160", "00B722FD79137100621100"),
    (1008, "IL-2 Sturmovik: Battle of Stalingrad", "V170", "02CA4D5368D1FD2DF2AE00"),
    (14101, "iRacing", "V160", "00C0103AF1AA730A236900"),
    (7401, "rFactor", "V160", "013AEF7A8F4B8AA0495200"),
    (7402, "rFactor2", "V170", "02BCBFF3A86D34DA24C000"),
    (7403, "rFactor Pro", "V170", "02BD175198D74BE8E89600"),
    (8140, "Assetto Corsa Competizione", "V160", "0342E4E8A3BB50E1518200"),
    (3450, "Star Citizen", "V170", "02CDF4CE4E343EC6B4A200"),
    (3475, "Elite: Dangerous", "V170", "02CFA9485EECA12E18BE00"),
    (2901, "X-Cockpit for X-Plane", "V160", "01CA1C76F8BF4852999300"),
    (7701, "X-Plane", "V160", "01CB3FD0FC9D90FB943300"),
    (10101, "X-Plane 6DOF Plugin", "V160", "01CCA15F28AF7963596300"),
    (11301, "X-Plane Pilot View", "V160", "01CD79EC0E28EFA953CA00"),
    (3001, "X-Tower for X-Plane", "V160", "01CE05B390EA872AAF3200"),
    (2302, "Flight Simulator 2002", "V160", "01D21F7650E254B4514B00"),
    (2303, "Flight Simulator 2004", "V160", "01D3E91BAAB385B2362E00"),
    (2305, "Flight Simulator X", "V160", "01D41C31F42FAF32603600"),
    (20440, "Prepar3D", "V160", "01D6DA768CE8AA43D8DC00"),
    (20725, "KAI Flight Simulator", "V160", "01DCC522132A5C01EDE500"),
    (8145, "FlyInside Flight Simulator", "V160", "034570BE736C991E163800"),
    (8150, "MS Flight Simulator 2020", "V160", "034918ED4805F1FA4B7200"),
    (8151, "MS Flight Simulator 2024", "V160", "0365965F5BA1AE0E41F600"),
];

/// Unpack a key column the way opentrack's csv.cpp does: 11 hex bytes, of which bytes 2..10
/// are the 8 key bytes in a shuffled order.
fn parse_key(s: &str) -> Option<[u8; 8]> {
    if s.len() != 22 {
        return None;
    }
    let b: Vec<u8> = (0..11).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16)).collect::<Result<_, _>>().ok()?;
    Some([b[5], b[4], b[3], b[2], b[9], b[8], b[7], b[6]])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameEntry {
    pub name: String,
    /// Encryption key; all zero = the game reads plain data.
    pub key: [u8; 8],
}

impl GameEntry {
    pub fn encrypted(&self) -> bool {
        self.key != [0; 8]
    }
}

pub type GameTable = BTreeMap<i32, GameEntry>;

fn entry(name: &str, version: &str, key: &str) -> GameEntry {
    // opentrack: V160 games and malformed keys get no encryption
    let key = if version == "V160" { [0; 8] } else { parse_key(key).unwrap_or([0; 8]) };
    GameEntry { name: name.chars().take(120).collect(), key }
}

/// The games this program ships with.
pub fn builtin_games() -> GameTable {
    GAMES.iter().map(|&(id, name, version, key)| (id, entry(name, version, key))).collect()
}

/// Parse opentrack's "facetracknoir supported games.csv" exactly as its csv.cpp reads it:
/// `;`-separated, 8 columns (No; name; protocol; version; verified; by; TrackIR ID; key),
/// other lines skipped, the first line for an ID wins.
pub fn parse_game_csv(text: &str) -> GameTable {
    let mut t = GameTable::new();
    for line in text.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let c: Vec<&str> = line.split(';').collect();
        if c.len() != 8 {
            continue;
        }
        // opentrack compares the ID column as text with the decimal ID
        let Ok(id) = c[6].parse::<i32>() else { continue };
        if id.to_string() != c[6] {
            continue;
        }
        t.entry(id).or_insert_with(|| entry(c[1], c[3], c[7]));
    }
    t
}

static ACTIVE: RwLock<Option<Arc<GameTable>>> = RwLock::new(None);
static TABLE_GEN: AtomicU64 = AtomicU64::new(0);

/// The game table in use: the built-in games unless a newer list has been loaded.
pub fn game_table() -> Arc<GameTable> {
    if let Some(t) = ACTIVE.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return t.clone();
    }
    let t = Arc::new(builtin_games());
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = Some(t.clone());
    t
}

/// Replace the game table; a connected TrackIR game is looked up again on the next frame.
pub fn set_game_table(t: GameTable) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(t));
    TABLE_GEN.fetch_add(1, Ordering::SeqCst);
}

/// Name and encryption key for a TrackIR game ID.
pub fn lookup_game(id: i32) -> Option<GameEntry> {
    game_table().get(&id).cloned()
}

/// Folder holding NPClient64.dll and friends: next to the exe when installed, otherwise
/// the game-dlls build output (when running from the source tree).
pub fn dll_dir() -> PathBuf {
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        if dir.join(NPCLIENT_DLL).exists() {
            return dir;
        }
    }
    settings::resource_dir().join(r"game-dlls\target\release")
}

fn set_registry_path(key: &str, value: &str) -> Result<()> {
    let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let wkey = HSTRING::from(key);
    let name = HSTRING::from("Path");
    let err = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(wkey.as_ptr()),
            PCWSTR(name.as_ptr()),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    };
    err.ok().with_context(|| format!("writing HKCU\\{key}"))
}

/// Point games at our DLLs (or clear the pointer for a protocol that is turned off).
fn register_dlls(proto: GameProtocol, dir: &Path) -> Result<()> {
    let mut location = dir.to_string_lossy().replace('\\', "/");
    if !location.ends_with('/') {
        location.push('/');
    }
    set_registry_path(FREETRACK_KEY, if proto.freetrack() { &location } else { "" })?;
    set_registry_path(NPCLIENT_KEY, if proto.npclient() { &location } else { "" })?;
    Ok(())
}

pub struct GameOutput {
    mapping: HANDLE,
    mutex: HANDLE,
    heap: *mut FtHeap,
    last_game_id: i32,
    table_gen: u64,
    game: Option<(i32, String)>,
    dummy: Option<Child>,
    pub dll_dir: PathBuf,
}

// The block is only touched through atomics; the handles are plain kernel handles.
unsafe impl Send for GameOutput {}

fn atomic_u32(p: *mut u32) -> &'static AtomicU32 {
    unsafe { &*(p as *const AtomicU32) }
}

fn store_f32(p: *mut f32, v: f32) {
    atomic_u32(p.cast()).store(v.to_bits(), Ordering::SeqCst);
}

impl GameOutput {
    pub fn start(proto: GameProtocol) -> Result<GameOutput> {
        let dll_dir = dll_dir();
        let size = std::mem::size_of::<FtHeap>() as u32;
        let name = HSTRING::from(FT_HEAP);
        let mutex_name = HSTRING::from(FT_MUTEX);
        let (mapping, mutex, heap) = unsafe {
            let mapping = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, size, PCWSTR(name.as_ptr()))
                .context("creating the FT_SharedMem block")?;
            let view: MEMORY_MAPPED_VIEW_ADDRESS = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, size as usize);
            if view.Value.is_null() {
                let _ = CloseHandle(mapping);
                return Err(anyhow!("mapping the FT_SharedMem block failed"));
            }
            let mutex = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())).unwrap_or_default();
            (mapping, mutex, view.Value as *mut FtHeap)
        };
        let table_gen = TABLE_GEN.load(Ordering::SeqCst);
        let mut out = GameOutput { mapping, mutex, heap, last_game_id: -1, table_gen, game: None, dummy: None, dll_dir };
        unsafe {
            let d = &raw mut (*heap).data;
            atomic_u32(&raw mut (*d).data_id).store(1, Ordering::SeqCst);
            atomic_u32((&raw mut (*d).cam_width).cast()).store(100, Ordering::SeqCst);
            atomic_u32((&raw mut (*d).cam_height).cast()).store(250, Ordering::SeqCst);
            out.store_table(0, [0; 8]);
        }
        if !out.dll_dir.join(NPCLIENT_DLL).exists() || !out.dll_dir.join(FREETRACK_DLL).exists() {
            log(format!("game output: DLLs missing in {}", out.dll_dir.display()));
        }
        register_dlls(proto, &out.dll_dir)?;
        if proto.npclient() {
            out.start_dummy();
        }
        log(format!("game output started ({proto:?}), DLLs in {}", out.dll_dir.display()));
        Ok(out)
    }

    fn start_dummy(&mut self) {
        let exe = self.dll_dir.join(DUMMY_EXE);
        let exe = if exe.exists() { exe } else { settings::resource_dir().join(r"target\release").join(DUMMY_EXE) };
        match std::process::Command::new(&exe).arg(std::process::id().to_string()).spawn() {
            Ok(c) => self.dummy = Some(c),
            Err(e) => log(format!("starting {}: {e}", exe.display())),
        }
    }

    unsafe fn store_table(&mut self, game_id2: i32, table: [u8; 8]) {
        let h = self.heap;
        let ints = [i32::from_le_bytes(table[0..4].try_into().unwrap()), i32::from_le_bytes(table[4..8].try_into().unwrap())];
        let t = (&raw mut (*h).table) as *mut i32;
        for (k, v) in ints.iter().enumerate() {
            (*(t.add(k) as *const AtomicI32)).store(*v, Ordering::SeqCst);
        }
        (*((&raw mut (*h).game_id2) as *const AtomicI32)).store(game_id2, Ordering::SeqCst);
    }

    /// Write one pose. `mapped` is after the curves, `raw` before; both in our units
    /// (cm, degrees, opentrack's sign convention).
    pub fn send(&mut self, mapped: &[f64; 6], raw: &[f64; 6]) {
        const D2R: f64 = std::f64::consts::PI / 180.0;
        // Falcon BMS makes a "bump" when pitch crosses exactly 90 (opentrack's workaround)
        let pitch_deg = if (mapped[4] - 90.0).abs() < 0.15 { 89.86 } else { mapped[4] };
        unsafe {
            let h = self.heap;
            let d = &raw mut (*h).data;
            store_f32(&raw mut (*d).x, (mapped[0] * 10.0) as f32);
            store_f32(&raw mut (*d).y, (mapped[1] * 10.0) as f32);
            store_f32(&raw mut (*d).z, (mapped[2] * 10.0) as f32);
            store_f32(&raw mut (*d).yaw, (-mapped[3] * D2R) as f32);
            store_f32(&raw mut (*d).pitch, (-pitch_deg * D2R) as f32);
            store_f32(&raw mut (*d).roll, (mapped[5] * D2R) as f32);
            store_f32(&raw mut (*d).raw_yaw, (-raw[3] * D2R) as f32);
            store_f32(&raw mut (*d).raw_pitch, (raw[4] * D2R) as f32);
            store_f32(&raw mut (*d).raw_roll, (raw[5] * D2R) as f32);
            store_f32(&raw mut (*d).raw_x, (raw[0] * 10.0) as f32);
            store_f32(&raw mut (*d).raw_y, (raw[1] * 10.0) as f32);
            store_f32(&raw mut (*d).raw_z, (raw[2] * 10.0) as f32);

            let id = (*((&raw mut (*h).game_id) as *const AtomicI32)).load(Ordering::SeqCst);
            let data_id = atomic_u32(&raw mut (*d).data_id);
            let gen = TABLE_GEN.load(Ordering::SeqCst);
            if gen != self.table_gen {
                // game list updated: look the connected game up again
                self.table_gen = gen;
                self.last_game_id = -1;
            }
            if id != self.last_game_id {
                let (name, table) = match lookup_game(id) {
                    Some(g) => (g.name, g.key),
                    None => (format!("Unknown game (TrackIR ID {id})"), [0; 8]),
                };
                self.store_table(id, table);
                data_id.store(0, Ordering::SeqCst);
                self.last_game_id = id;
                if id != 0 {
                    log(format!("game connected: {name} (ID {id}, {})", if table == [0; 8] { "plain" } else { "encrypted" }));
                    self.game = Some((id, name));
                } else {
                    self.game = None;
                }
            } else {
                data_id.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    /// The TrackIR game that has registered, if any (freetrack games don't identify themselves).
    pub fn game(&self) -> Option<&(i32, String)> {
        self.game.as_ref()
    }
}

impl Drop for GameOutput {
    fn drop(&mut self) {
        if let Some(mut c) = self.dummy.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.heap.cast() });
            let _ = CloseHandle(self.mapping);
            if !self.mutex.is_invalid() {
                let _ = CloseHandle(self.mutex);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_unpacking_matches_opentrack() {
        // "0058F688FC9B0556868F00" -> sscanf order: fuzz fuzz t3 t2 t1 t0 t7 t6 t5 t4 fuzz
        let k = parse_key("0058F688FC9B0556868F00").unwrap();
        assert_eq!(k, [0x9B, 0xFC, 0x88, 0xF6, 0x8F, 0x86, 0x56, 0x05]);
        let b = builtin_games();
        assert_eq!(b[&1006].name, "DCS");
        assert!(b[&1006].encrypted());
        assert!(!b[&8150].encrypted(), "MSFS is a V160 (plain) game");
        assert!(!b.contains_key(&424242));
    }

    #[test]
    fn csv_parsing_matches_opentrack_rules() {
        let csv = "No;Game Name;Game protocol;Supported since;Verified;By;INTERNATIONAL_ID;FTN_ID\r\n\
                   88;DCS;FreeTrack20;V170;V;EmBeES;1006;0058F688FC9B0556868F00\r\n\
                   89;DCS again;FreeTrack20;V170;;;1006;00000000000000000000FF\r\n\
                   841;MS Flight Simulator 2020;FreeTrack20;V160;;;8150;034918ED4805F1FA4B7200\n\
                   900;Too few columns;FreeTrack20;V170;;1234;0058F688FC9B0556868F00\n\
                   901;Short key;FreeTrack20;V170;;;4321;0058F688\n\
                   902;Padded ID;FreeTrack20;V170;;;0777;0058F688FC9B0556868F00\n";
        let t = parse_game_csv(csv);
        assert_eq!(t.len(), 3, "{t:?}");
        assert_eq!(t[&1006], builtin_games()[&1006], "first line for an ID wins");
        assert!(!t[&8150].encrypted());
        assert!(!t[&4321].encrypted(), "malformed key means no encryption");
        assert!(!t.contains_key(&777));
    }
}
