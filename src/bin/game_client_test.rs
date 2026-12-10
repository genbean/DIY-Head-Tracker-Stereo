//! Acts like a game: loads NPClient64.dll and freetrackclient64.dll from the folder the
//! registry names (as TrackIR / freetrack games do), registers as a TrackIR game, and checks
//! what comes back: signature, decryption, checksum, values.
//!
//!   game_client_test --self [game id]   run the app's writer in this process and check exact values
//!   game_client_test [game id] [--secs=N]  read from a running Stereo Head Tracker (default 5 s)
//!
//! Default game id 1006 (DCS, encrypted). Use 8150 (MSFS 2020) for a plain-data game.
//! `--update-list` first fetches and accepts opentrack's game list (as the Update button does)
//! and, without a game id, then acts as an encrypted game that only that list knows.

#[path = "../../game-dlls/common/ft.rs"]
mod ft;
#[path = "../../game-dlls/common/tir.rs"]
mod tir;

use anyhow::{anyhow, bail, ensure, Result};
use ft::FtData;
use std::time::{Duration, Instant};
use stereo_headtracker::game::{builtin_games, game_table, lookup_game, GameOutput, GameProtocol, FREETRACK_DLL, NPCLIENT_DLL};
use stereo_headtracker::gamelist;
use tir::{cksum, dehance, TirData};
use windows::core::{HSTRING, PCSTR, PCWSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};

#[repr(C)]
struct TirSignature {
    dll: [u8; 200],
    app: [u8; 200],
}

type RegisterFn = unsafe extern "system" fn(u16) -> i32;
type GetDataFn = unsafe extern "system" fn(*mut TirData) -> i32;
type GetSigFn = unsafe extern "system" fn(*mut TirSignature) -> i32;
type FtGetDataFn = unsafe extern "system" fn(*mut FtData) -> i32;

fn reg_path(key: &str) -> Result<String> {
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let (k, v) = (HSTRING::from(key), HSTRING::from("Path"));
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
            .ok()
            .map_err(|e| anyhow!("HKCU\\{key}: {e}"))?;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    Ok(String::from_utf16_lossy(&buf[..n]))
}

fn load(dir: &str, dll: &str) -> Result<windows::Win32::Foundation::HMODULE> {
    let path = format!("{dir}{dll}");
    let h = unsafe { LoadLibraryW(PCWSTR(HSTRING::from(path.as_str()).as_ptr())) }.map_err(|e| anyhow!("loading {path}: {e}"))?;
    println!("loaded {path}");
    Ok(h)
}

fn proc<T>(h: windows::Win32::Foundation::HMODULE, name: &str) -> Result<T> {
    let c = std::ffi::CString::new(name)?;
    let p = unsafe { GetProcAddress(h, PCSTR(c.as_ptr().cast())) }.ok_or_else(|| anyhow!("{name} not exported"))?;
    Ok(unsafe { std::mem::transmute_copy(&p) })
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).replace('\n', " / ")
}

/// Read one TrackIR frame the way a game does: decrypt if the game has a key, verify the checksum.
/// Returns (status, data, was encrypted). Frames before the tracker has handed the game's key
/// to the DLL come unencrypted (as with opentrack); a game drops those, so they are accepted here.
fn read_tir(get: GetDataFn, table: &[u8; 8]) -> Result<(i32, TirData, bool)> {
    let mut d = TirData::default();
    let ret = unsafe { get(&mut d) };
    let check = |mut d: TirData, key: Option<&[u8; 8]>| -> Option<TirData> {
        let n = std::mem::size_of::<TirData>();
        if let Some(k) = key {
            dehance(unsafe { std::slice::from_raw_parts_mut((&raw mut d) as *mut u8, n) }, k);
        }
        let want = d.cksum;
        d.cksum = 0;
        let got = cksum(unsafe { std::slice::from_raw_parts((&raw const d) as *const u8, n) });
        d.cksum = want;
        (got == want).then_some(d)
    };
    if *table != [0; 8] {
        if let Some(d) = check(d, Some(table)) {
            return Ok((ret, d, true));
        }
    }
    match check(d, None) {
        Some(d) => Ok((ret, d, false)),
        None => bail!("checksum mismatch (wrong key or layout?)"),
    }
}

fn close(a: f32, b: f64, what: &str) -> Result<()> {
    if (a as f64 - b).abs() > 0.05 {
        bail!("{what}: got {a}, expected {b:.3}");
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let self_test = args.iter().any(|a| a == "--self");
    let mut game_id: u16 = args.iter().find_map(|a| a.parse().ok()).unwrap_or(1006);
    stereo_headtracker::gamelist::load_saved();
    if args.iter().any(|a| a == "--update-list") {
        // fetch opentrack's list and accept it, as the Update button does
        match gamelist::spawn_check(true).recv()? {
            gamelist::Outcome::Available(a) => {
                println!("opentrack list: {} new games, {} changed keys; applying ({} games)", a.new_games.len(), a.changed, a.total);
                gamelist::apply(&a)?;
            }
            gamelist::Outcome::UpToDate { games } => println!("opentrack list: up to date ({games} games)"),
            gamelist::Outcome::Skipped => println!("opentrack list: skipped"),
            gamelist::Outcome::Failed(e) => bail!("game list check failed: {e}"),
        }
        let s = gamelist::summary();
        println!("game list in use: {} games, {} encrypted, updated {:?}", s.games, s.encrypted, s.updated);
        if !args.iter().any(|a| a.parse::<u16>().is_ok()) {
            // an encrypted game that only the downloaded list knows
            let builtin = builtin_games();
            let (&id, _) = game_table()
                .iter()
                .find(|(id, g)| g.encrypted() && !builtin.contains_key(id) && **id > 0 && **id < 65536)
                .ok_or_else(|| anyhow!("no encrypted game outside the built-in list"))?;
            game_id = id as u16;
        }
    }
    let (name, table) = lookup_game(game_id as i32).map(|g| (g.name, g.key)).unwrap_or(("unknown".into(), [0; 8]));
    println!("acting as TrackIR game {game_id} ({name}), {}", if table == [0; 8] { "plain data" } else { "encrypted data" });

    let mut writer = if self_test { Some(GameOutput::start(GameProtocol::Both)?) } else { None };

    let np_dir = reg_path(r"Software\NaturalPoint\NATURALPOINT\NPClient Location")?;
    let ft_dir = reg_path(r"Software\Freetrack\FreetrackClient")?;
    println!("registry: NPClient -> {np_dir:?}, freetrack -> {ft_dir:?}");
    ensure!(!np_dir.is_empty() && !ft_dir.is_empty(), "a protocol is turned off in the registry");

    let np = load(&np_dir, NPCLIENT_DLL)?;
    let register: RegisterFn = proc(np, "NP_RegisterProgramProfileID")?;
    let get: GetDataFn = proc(np, "NP_GetData")?;
    let sig: GetSigFn = proc(np, "NP_GetSignature")?;
    let mut s = TirSignature { dll: [0; 200], app: [0; 200] };
    unsafe { sig(&mut s) };
    println!("signature: {:?} | {:?}", text(&s.dll), text(&s.app));
    ensure!(text(&s.dll).starts_with("precise head tracking"), "bad DLL signature");

    unsafe { register(game_id) };
    let ft = load(&ft_dir, FREETRACK_DLL)?;
    let ft_get: FtGetDataFn = proc(ft, "FTGetData")?;

    if let Some(w) = &mut writer {
        // the writer notices the game on its next frame and hands over the key
        let raw = [0.5, 0.25, -1.0, 12.0, -4.0, 2.0];
        let mapped = [1.0, 2.0, 3.0, 10.0, -5.0, 4.0];
        w.send(&mapped, &raw);
        ensure!(w.game().map(|g| g.0) == Some(game_id as i32), "writer did not see the game register");
        println!("writer sees: {:?}", w.game());
        let mut last_frame = None;
        for k in 0..5 {
            w.send(&mapped, &raw);
            let (ret, d, enc) = read_tir(get, &table)?;
            ensure!(enc == (table != [0; 8]), "frame not encrypted as the game expects");
            ensure!(ret == 0 && d.status == 0, "NP_GetData status {ret}/{}", d.status);
            let sc = 16383.0 / 180.0;
            close(d.yaw, -10.0 * sc, "TrackIR yaw (turn right -> negative)")?;
            close(d.pitch, 5.0 * sc, "TrackIR pitch (look down -> positive)")?;
            close(d.roll, 4.0 * sc, "TrackIR roll")?;
            close(d.tx, 10.0 * 16383.0 / 500.0, "TrackIR x")?;
            close(d.ty, 20.0 * 16383.0 / 500.0, "TrackIR y")?;
            close(d.tz, 30.0 * 16383.0 / 500.0, "TrackIR z")?;
            if let Some(f) = last_frame {
                ensure!(d.frame == f + 1, "frame counter did not advance");
            }
            last_frame = Some(d.frame);
            if k == 0 {
                println!("TrackIR frame: {d:?}");
            }
            let mut f: FtData = unsafe { std::mem::zeroed() };
            ensure!(unsafe { ft_get(&mut f) } == 1, "FTGetData failed");
            let r = std::f64::consts::PI / 180.0;
            close(f.yaw, -10.0 * r, "freetrack yaw")?;
            close(f.pitch, 5.0 * r, "freetrack pitch")?;
            close(f.roll, 4.0 * r, "freetrack roll")?;
            close(f.x, 10.0, "freetrack x (mm)")?;
            close(f.z, 30.0, "freetrack z (mm)")?;
            close(f.raw_yaw, -12.0 * r, "freetrack raw yaw")?;
            close(f.raw_x, 5.0, "freetrack raw x (mm)")?;
            if k == 0 {
                println!("freetrack: yaw {:.4} pitch {:.4} roll {:.4} rad, x {:.1} y {:.1} z {:.1} mm, data id {}", f.yaw, f.pitch, f.roll, f.x, f.y, f.z, f.data_id);
            }
        }
        println!("PASS: TrackIR (checksum, {}) and freetrack values match", if table == [0; 8] { "plain" } else { "decrypted with the game key" });
        return Ok(());
    }

    let t0 = Instant::now();
    let (mut n, mut plain_first, mut enc_seen) = (0, 0, false);
    let secs: u64 = args.iter().find_map(|a| a.strip_prefix("--secs=")?.parse().ok()).unwrap_or(5);
    while t0.elapsed() < Duration::from_secs(secs) {
        let (ret, d, enc) = read_tir(get, &table)?;
        if table != [0; 8] {
            if enc {
                enc_seen = true;
            } else {
                ensure!(!enc_seen, "plain frame after encryption had started");
                plain_first += 1;
            }
        }
        let mut f: FtData = unsafe { std::mem::zeroed() };
        unsafe { ft_get(&mut f) };
        if n % 30 == 0 {
            println!(
                "TrackIR status {ret} frame {:6}  yaw {:8.1} pitch {:8.1} roll {:8.1}  x {:7.1} y {:7.1} z {:7.1}  | freetrack yaw {:+6.1}° data id {}",
                d.frame, d.yaw, d.pitch, d.roll, d.tx, d.ty, d.tz, -(f.yaw as f64).to_degrees(), f.data_id
            );
        }
        n += 1;
        std::thread::sleep(Duration::from_millis(16));
    }
    println!("read {n} frames, all checksums OK ({plain_first} plain frames before the key handover)");
    ensure!(table == [0; 8] || enc_seen, "the game's key was never handed over");
    Ok(())
}
