//! Embeds the icon and version info into StereoHeadTracker.exe on Windows, using rc.exe from
//! the Windows SDK. If rc.exe can't be found the build still succeeds, just without an icon.

use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("RC_EXE") {
        return Some(PathBuf::from(p));
    }
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    let bin = Path::new(&pf86).join(r"Windows Kits\10\bin");
    let mut vers: Vec<PathBuf> = std::fs::read_dir(&bin).ok()?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    vers.sort();
    vers.into_iter().rev().map(|v| v.join(r"x64\rc.exe")).find(|p| p.exists())
}

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe not found; building without the app icon");
        return;
    };
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let parts: Vec<&str> = ver.split(['.', '-']).collect();
    let num = |i: usize| parts.get(i).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0).to_string();
    let icon = std::fs::canonicalize("assets/icon.ico").unwrap();
    let icon = icon.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/");
    let rc_src = std::fs::read_to_string("assets/app.rc")
        .unwrap()
        .replace("@ICON@", &icon)
        .replace("@V1@", &num(0))
        .replace("@V2@", &num(1))
        .replace("@V3@", &num(2))
        .replace("@VER@", &ver);
    let rc_file = out_dir.join("app.rc");
    std::fs::write(&rc_file, rc_src).unwrap();
    let out = out_dir.join("app.res");
    let status = Command::new(&rc).arg("/nologo").arg("/fo").arg(&out).arg(&rc_file).status();
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bin=StereoHeadTracker={}", out.display()),
        other => println!("cargo:warning=rc.exe failed ({other:?}); building without the app icon"),
    }
}
