"""Export every piece of the camera mount, in its assembled place, for render.py.

  python hardware/render/export.py [piece ...]      (default: everything; "led_board" for the KiCad board)

Writes hardware/render/build/ (not kept in git):
  <piece>.stl     each printed part, the camera board's ghost parts, the IR LEDs, cable and monitor,
                  from hardware/mount/camera.scad (part="piece")
  led_board.glb   the IR LED and power board with its components, from KiCad
  info.json       coordinates render.py needs (tilt axis, where the LED board sits)

Needs OpenSCAD (set OPENSCAD to its .com/.exe if it isn't in the usual place) and KiCad 9 (KICAD_DIR).
The knobs and nuts have printed threads and take about half a minute each.
"""
import json
import os
import pathlib
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

HERE = pathlib.Path(__file__).resolve().parent
HW = HERE.parent
SCAD = HW / "mount" / "camera.scad"
PCB = HW / "led-board" / "led-board.kicad_pcb"
BUILD = HERE / "build"
sys.path.insert(0, str(HW / "led-board"))
from kicad_dir import kicad_cli  # noqa: E402

PIECES = ["frame", "yoke", "dowels", "kickstand", "knob_tilt", "knob_kick", "nut_kick", "monitor",
          "case", "cover", "pin", "nut_tilt", "plunger", "ir_leds", "green_led", "cable", "screws", "switch", "sot89",
          "cam_pcb", "cam_holders", "lenses", "lens_glass", "usb_socket", "cam_joints"]


def openscad() -> str:
    env = os.environ.get("OPENSCAD")
    if env:
        return env
    for base in (os.environ.get("ProgramFiles"), os.environ.get("LOCALAPPDATA")):
        if base:
            for p in (pathlib.Path(base) / "OpenSCAD" / "openscad.com", pathlib.Path(base) / "Programs" / "OpenSCAD" / "openscad.com"):
                if p.exists():
                    return str(p)
    return "openscad"


def scad(piece: str) -> str:
    out = BUILD / ("info.echo" if piece == "info" else f"{piece}.stl")
    r = subprocess.run([openscad(), "-D", 'part="piece"', "-D", f'piece="{piece}"', "-o", str(out), str(SCAD)],
                       capture_output=True, text=True)
    if piece == "info":
        text = (out.read_text() if out.exists() else "") + r.stderr
        m = re.search(r'ECHO: "INFO (\{.*\})"', text)
        if not m:
            raise SystemExit(f"no INFO line from OpenSCAD:\n{r.stderr}")
        (BUILD / "info.json").write_text(json.dumps(json.loads(m.group(1).replace('\\"', '"')), indent=2))
        return "info"
    if r.returncode != 0 or not out.exists():
        raise SystemExit(f"OpenSCAD failed on {piece}:\n{r.stderr}")
    return piece


def main(only: list[str]):
    BUILD.mkdir(exist_ok=True)
    pieces = [p for p in PIECES if not only or p in only]
    with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
        for name in pool.map(scad, ["info"] + pieces):
            print(name)
    if only and "led_board" not in only:
        return
    cli = kicad_cli()
    if not cli:
        raise SystemExit("KiCad 9 not found: set KICAD_DIR to its bin folder")
    # the board with its parts, copper, mask and silkscreen; not J2/J3 (the wire pads are footprints of
    # pin headers, which would show plastic headers where wires are soldered)
    # KiCad's library has no 3D model for SW1 (it exits 2 over that but writes the file); the "switch" piece
    # draws it instead. Its LED models stand off the board on their leads, but here the LEDs sit with their
    # flanges on it, so the "ir_leds" and "green_led" pieces draw those.
    glb = BUILD / "led_board.glb"
    glb.unlink(missing_ok=True)
    r = subprocess.run([cli, "pcb", "export", "glb", "-f", "-o", str(glb),
                        "--component-filter", "Q*,R*,C*,U*", "--include-tracks", "--include-pads",
                        "--include-zones", "--include-silkscreen", "--include-soldermask", str(PCB)],
                       capture_output=True, text=True)
    if not glb.exists():
        raise SystemExit(f"KiCad GLB export failed:\n{r.stdout}\n{r.stderr}")
    print("led_board.glb")


if __name__ == "__main__":
    main(sys.argv[1:])
