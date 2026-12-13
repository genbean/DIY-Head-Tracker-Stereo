"""Checks on hardware/mount/camera.scad (stereo pod), run through OpenSCAD's command line.

The model echoes `CHECK <name> k=v ...` lines from part="checks"; part="interference" renders an
overlap between two parts that must come out empty.
"""
import os
import re
import subprocess
import tempfile
from functools import lru_cache
from pathlib import Path

import pytest

SCAD = Path(__file__).resolve().parent.parent / "camera.scad"
OPENSCAD = os.environ.get("OPENSCAD", "C:/Program Files/OpenSCAD/openscad.com")


def run_scad(*defines, out_ext="echo"):
    """Run OpenSCAD with -D defines, exporting to a temp file. Returns (stdout + stderr, output path)."""
    out = Path(tempfile.mkdtemp()) / f"out.{out_ext}"
    args = [OPENSCAD]
    for d in defines:
        args += ["-D", d]
    r = subprocess.run(args + ["-o", str(out), str(SCAD)], capture_output=True, text=True)
    return r.stdout + r.stderr, out


@lru_cache(maxsize=1)
def _checks():
    _, out = run_scad('part="checks"')
    rows = []
    text = out.read_text(encoding="utf-8") if out.exists() else ""
    for m in re.finditer(r"CHECK (\w+)((?: [\w]+=-?[\d.e+-]+)*)", text):
        row = {"name": m.group(1)}
        for k, v in re.findall(r"(\w+)=(-?[\d.e+-]+)", m.group(2)):
            row[k] = float(v)
        rows.append(row)
    return tuple(rows)


def checks(name):
    return [c for c in _checks() if c["name"] == name]


def render(part, *defines):
    text, _ = run_scad(f'part="{part}"', *defines, out_ext="stl")
    return text


def test_kickstand_reaches():
    """10, 20 and 30 mm tops, back vertical or 15 deg: the foot lands on the back inside the hinge's range."""
    rows = checks("kick")
    assert {(r["T"], r["bs"]) for r in rows} == {(t, b) for t in (10, 20, 30) for b in (0, 15)}
    for c in rows:
        assert -30 <= c["phi"] <= 80, c               # inside the hinge's range
        assert c["foot_z"] < -10, c                   # foot well below the hook lips: the two make a couple
        assert c["clear"] > 0.5, c                    # only the foot touches: arm, hub and knob clear the monitor


def test_fov_clears_frame():
    """Across the tilt range the camera's lowest ray passes over the frame's front edge."""
    rows = checks("fov")
    assert {r["tilt"] for r in rows} == {-15, 0, 15}
    assert all(r["margin"] >= 0 for r in rows), rows


def test_cg_behind_monitor_back():
    """The camera's weight sits behind the thickest monitor's back at every tilt, so it loads the hooks."""
    rows = checks("cg")
    assert {(r["T"], r["tilt"]) for r in rows} == {(t, a) for t in (10, 20, 30) for a in (-15, 15)}
    assert all(r["cg_y"] < -r["T"] for r in rows), rows


def test_cable_behind_monitor():
    """The USB cable leaves the cover behind the monitor's back at every tilt, for 10-30 mm tops."""
    rows = checks("cable")
    assert {r["T"] for r in rows} == {10, 20, 30}
    assert all(r["clear"] > 0 for r in rows), rows


def test_led_board_clears_camera():
    """The LED board's back-side parts clear the camera's USB-C socket, and the button (the tallest part)
    clears anything on the camera board as tall as that socket."""
    rows = checks("ledb")
    assert len(rows) == 1 and rows[0]["gap_to_camera"] >= 1.0 and rows[0]["sw_gap"] >= 0.5, rows


def test_plunger_operates_button():
    """The plunger still stands proud of the pod when the switch has operated, so a finger can work it."""
    rows = checks("plunger")
    assert len(rows) == 1 and rows[0]["travel_left"] > 0.3, rows


def test_wires_fit_under_camera_board():
    """The USB wires and the flat cable pass under the camera board's bottom edge, side by side."""
    rows = checks("wires")
    assert len(rows) == 1 and rows[0]["gap"] >= 0 and rows[0]["apart"] > 0, rows


def test_camera_fits_guards():
    """The measured camera: bezels 0.165" proud of the pod, 0.935" from their fronts to the board's back; the
    guards' lips lap the bezels' faces but stay outside the glass; the cover presses inside the board's
    0.160" part-free ends; the green light sits inset and the IR LEDs' domes stand clear of the LED bezel."""
    rows = checks("camera")
    assert len(rows) == 1, rows
    c = rows[0]
    assert abs(c["proud"] - 0.165 * 25.4) < 0.01 and abs(c["reach"] - 0.935 * 25.4) < 0.01, c
    assert c["lap"] >= 0.8 and c["glass_clear"] > 0, c
    assert c["press_in"] <= 0.160 * 25.4 - 0.3, c
    # the end pressers stop 0.45 short of the board (0.4 shorter than first printed); the middle one is 0.25" square
    assert abs(c["press_gap"] - 0.45) < 0.01 and abs(c["nub_w"] - 6.35) < 0.01 and abs(c["nub_h"] - 6.35) < 0.01, c
    assert c["ind_inset"] > 0.3 and abs(c["dome"] - 2.45) < 0.01, c


@pytest.mark.parametrize("part", ["frame", "yoke", "case", "case_usb", "cover", "pin", "dowel", "kickstand", "knob_tilt", "knob_kick", "nut",
                                  "plunger"])
def test_parts_render(part):
    out = render(part)
    assert re.search(r"Volumes:\s+2\s", out) and "ERROR" not in out and "WARNING" not in out, out[-2000:]


def _plate():
    """mount.3mf's build: [(object name, mesh name, (x0, y0, x1, y1) footprint, lowest z)]."""
    import xml.etree.ElementTree as ET
    import zipfile
    ns = {"m": "http://schemas.microsoft.com/3dmanufacturing/core/2015/02"}
    with zipfile.ZipFile(SCAD.parent / "mount.3mf") as z:
        root = ET.fromstring(z.read("3D/3dmodel.model"))
    objs = {o.get("id"): o for o in root.iterfind("m:resources/m:object", ns)}
    out = []
    for item in root.iterfind("m:build/m:item", ns):
        obj = objs[item.get("objectid")]
        mesh = objs[obj.find("m:components/m:component", ns).get("objectid")]
        t = [float(v) for v in item.get("transform").split()]
        pts = [(float(v.get("x")), float(v.get("y")), float(v.get("z")))
               for v in mesh.iterfind("m:mesh/m:vertices/m:vertex", ns)]
        xs = [x * t[0] + y * t[3] + z * t[6] + t[9] for x, y, z in pts]
        ys = [x * t[1] + y * t[4] + z * t[7] + t[10] for x, y, z in pts]
        zs = [x * t[2] + y * t[5] + z * t[8] + t[11] for x, y, z in pts]
        out.append((obj.get("name"), mesh.get("name").removesuffix(" mesh"),
                    (min(xs), min(ys), max(xs), max(ys)), min(zs)))
    return out


def test_plate_3mf():
    """mount.3mf holds every printed part, as many as the build needs, flat on a 220 mm bed and spaced
    apart: 6 mm between parts, 8 mm from a part that prints with supports, 10 mm between two of those."""
    import sys
    sys.path.insert(0, str(SCAD.parent))
    import make_3mf as M
    plate = _plate()
    counts = {}
    for _, mesh, _, _ in plate:
        counts[mesh] = counts.get(mesh, 0) + 1
    assert counts == dict(M.PARTS)
    for name, mesh, (x0, y0, x1, y1), zmin in plate:
        assert abs(zmin) < 1e-3 and M.MARGIN - 1e-3 <= min(x0, y0) and max(x1, y1) <= 220 - M.MARGIN + 1e-3, name
    pad = lambda mesh: M.PAD_SUPPORTED if mesh in M.SUPPORTED else M.PAD
    for i, (na, ma, a, _) in enumerate(plate):
        for nb, mb, b, _ in plate[i + 1:]:
            gap = max(b[0] - a[2], a[0] - b[2], b[1] - a[3], a[1] - b[3])
            assert gap >= pad(ma) + pad(mb) - 1e-3, (na, nb, gap)


def test_plate_3mf_up_to_date():
    """The 3MF's meshes are the current STLs (rerun make_3mf.py after build.sh)."""
    import sys
    import xml.etree.ElementTree as ET
    import zipfile
    sys.path.insert(0, str(SCAD.parent))
    import make_3mf as M
    ns = {"m": "http://schemas.microsoft.com/3dmanufacturing/core/2015/02"}
    with zipfile.ZipFile(SCAD.parent / "mount.3mf") as z:
        root = ET.fromstring(z.read("3D/3dmodel.model"))
    for o in root.iterfind("m:resources/m:object", ns):
        if o.find("m:mesh", ns) is None:
            continue
        m = M.Mesh(o.get("name").removesuffix(" mesh"))
        got = sorted((float(v.get("x")), float(v.get("y")), float(v.get("z")))
                     for v in o.iterfind("m:mesh/m:vertices/m:vertex", ns))
        assert got == sorted(m.vertices), m.name
        assert len(o.findall("m:mesh/m:triangles/m:triangle", ns)) == len(m.triangles), m.name


@pytest.mark.parametrize("which,angle", [
    ("knob_tilt", 0),     # knob vs yoke, pod, its nut, the pin and the camera board
    ("knob_kick", 0),     # knob vs frame, its nut and the kickstand
    ("pin", 0),           # the pivot pin in its socket and the right cheek's hole
    ("yoke_frame", 0),    # the yoke on the frame, and the dowel pins in their holes
    ("pod", -15), ("pod", 15),       # pod, pin, LEDs and the button plunger swinging in the yoke
    ("kick", -30), ("kick", 80),     # kickstand at both ends of its range
    ("board", 0),         # boards, lens holders, lenses, solder joints, LEDs and plunger in the closed pod
])
def test_no_interference(which, angle):
    out = render("interference", f'which="{which}"', f"angle={angle}")
    assert f"CHECK interference which={which}" in out, out[-2000:]
    assert re.search(r"top level object is empty|no top level geometry", out, re.I), out[-2000:]
