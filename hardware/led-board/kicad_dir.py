"""Find KiCad 9's bin folder: $KICAD_DIR if set, else the per-user or all-users install, else kicad-cli on PATH."""
import os
import pathlib
import shutil


def kicad_bin() -> pathlib.Path | None:
    env = os.environ.get("KICAD_DIR")
    candidates = [pathlib.Path(env)] if env else []
    for base in (os.environ.get("LOCALAPPDATA"), os.environ.get("ProgramFiles")):
        if base:
            candidates += [pathlib.Path(base) / "Programs" / "KiCad" / "9.0" / "bin",
                           pathlib.Path(base) / "KiCad" / "9.0" / "bin"]
    on_path = shutil.which("kicad-cli")
    if on_path:
        candidates.append(pathlib.Path(on_path).parent)
    return next((c for c in candidates if (c / "kicad-cli.exe").exists() or (c / "kicad-cli").exists()), None)


def kicad_share() -> pathlib.Path | None:
    """KiCad's share/kicad folder (symbols, footprints, 3D models)."""
    b = kicad_bin()
    return b.parent / "share" / "kicad" if b else None


def kicad_cli() -> str | None:
    b = kicad_bin()
    if not b:
        return None
    exe = b / "kicad-cli.exe"
    return str(exe if exe.exists() else b / "kicad-cli")
