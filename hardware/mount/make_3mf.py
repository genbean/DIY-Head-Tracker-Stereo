"""Packs every printed part of the mount onto one plate and writes it as a 3MF: mount.3mf.

    python hardware/mount/make_3mf.py [--bed 220] [--png plate.png]

Each part keeps the print orientation camera.scad exports it in (see the README's parts table), is
dropped onto the bed and may be turned 90 degrees about z. The parts are packed close together by
their footprints (MaxRects, best short side fit), with a wider gap around the parts that print with
supports, so their supports and brims don't run into a neighbour. The whole set is centred on the bed.

Each copy (4 dowels, 2 nuts) is its own object, named after its part, so a slicer lists them all and
supports can be set per part.
"""
import argparse
import math
import struct
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
STL = HERE / "stl"
OUT = HERE / "mount.3mf"

# part, copies. The order only breaks ties in the packing.
PARTS = [("frame", 1), ("yoke", 1), ("case", 1), ("cover", 1), ("kickstand", 1),
         ("knob_kick", 1), ("knob_tilt", 1), ("pin", 1), ("nut", 2), ("dowel", 4), ("plunger", 1)]
# parts with round cross holes that print with supports (README: frame, yoke, case)
SUPPORTED = {"frame", "yoke", "case"}
PAD = 3.0          # clear space kept around each part: 6 mm between two parts
PAD_SUPPORTED = 5  # around a supported part: 8 mm to a neighbour, 10 mm between two supported parts
MARGIN = 5.0       # from the bed's edge


def read_stl(path):
    """Triangles as a list of 3 (x, y, z) tuples; ASCII or binary STL."""
    data = path.read_bytes()
    if data[:5] == b"solid" and b"facet" in data[:400]:
        vs = [tuple(float(t) for t in line.split()[1:4])
              for line in data.decode("ascii").splitlines() if line.lstrip().startswith("vertex")]
        return [vs[i:i + 3] for i in range(0, len(vs), 3)]
    n = struct.unpack_from("<I", data, 80)[0]
    tris = []
    for i in range(n):
        f = struct.unpack_from("<12f", data, 84 + 50 * i)
        tris.append([f[3:6], f[6:9], f[9:12]])
    return tris


class Mesh:
    def __init__(self, name):
        self.name = name
        tris = read_stl(STL / f"{name}.stl")
        lo = [min(v[k] for t in tris for v in t) for k in range(3)]
        hi = [max(v[k] for t in tris for v in t) for k in range(3)]
        self.size = [hi[k] - lo[k] for k in range(3)]
        index, self.vertices, self.triangles = {}, [], []
        for t in tris:   # shift to the origin (on the bed), merge shared vertices
            ids = []
            for v in t:
                key = tuple(round(v[k] - lo[k], 4) for k in range(3))
                if key not in index:
                    index[key] = len(self.vertices)
                    self.vertices.append(key)
                ids.append(index[key])
            if len(set(ids)) == 3:
                self.triangles.append(ids)
        # area touching the bed: a check that the part stands on a face, not an edge or a point
        self.bed_area = 0.0
        for a, b, c in self.triangles:
            p, q, r = self.vertices[a], self.vertices[b], self.vertices[c]
            if max(p[2], q[2], r[2]) < 1e-3:
                self.bed_area += abs((q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])) / 2


def pack(items, w, h):
    """MaxRects, best short side fit, 90 degree turns allowed. items: (key, width, depth).
    Returns {key: (x, y, turned)}, or None if they don't all fit."""
    free = [(0.0, 0.0, w, h)]
    placed = {}
    for key, iw, ih in sorted(items, key=lambda it: (-max(it[1], it[2]), -it[1] * it[2])):
        best = None
        for fx, fy, fw, fh in free:
            for turned, (pw, ph) in ((False, (iw, ih)), (True, (ih, iw))):
                if pw <= fw + 1e-9 and ph <= fh + 1e-9:
                    score = (min(fw - pw, fh - ph), max(fw - pw, fh - ph))
                    if best is None or score < best[0]:
                        best = (score, fx, fy, pw, ph, turned)
        if best is None:
            return None
        _, x, y, pw, ph, turned = best
        placed[key] = (x, y, turned)
        split = []
        for f in free:   # split every free rectangle the new one overlaps
            fx, fy, fw, fh = f
            if x >= fx + fw or x + pw <= fx or y >= fy + fh or y + ph <= fy:
                split.append(f)
                continue
            if x > fx: split.append((fx, fy, x - fx, fh))
            if x + pw < fx + fw: split.append((x + pw, fy, fx + fw - x - pw, fh))
            if y > fy: split.append((fx, fy, fw, y - fy))
            if y + ph < fy + fh: split.append((fx, y + ph, fw, fy + fh - y - ph))
        free = [a for i, a in enumerate(split)   # drop rectangles inside another
                if not any(j != i and a[0] >= b[0] and a[1] >= b[1] and a[0] + a[2] <= b[0] + b[2]
                           and a[1] + a[3] <= b[1] + b[3] and (a != b or j < i)
                           for j, b in enumerate(split))]
    return placed


def layout(meshes, bed):
    """Pack into the smallest square that fits, then centre that on the bed.
    Returns [(name, mesh, transform 3x4 rows)], plus the packed square's side."""
    items, pads = [], {}
    for name, copies in PARTS:
        m = meshes[name]
        pad = PAD_SUPPORTED if name in SUPPORTED else PAD
        for i in range(copies):
            key = (name, i)
            pads[key] = pad
            items.append((key, m.size[0] + 2 * pad, m.size[1] + 2 * pad))
    usable = bed - 2 * MARGIN
    side, placed = None, None
    lo, hi = math.sqrt(sum(a * b for _, a, b in items)), usable
    if pack(items, hi, hi) is None:
        sys.exit(f"the parts don't fit on a {bed} mm bed")
    while hi - lo > 0.5:   # bisect for the tightest square
        mid = (lo + hi) / 2
        if pack(items, mid, mid) is None: lo = mid
        else: hi = mid
    side = hi
    placed = pack(items, side, side)
    off = (bed - side) / 2
    out = []
    for (name, i), (x, y, turned) in placed.items():
        m, pad = meshes[name], pads[(name, i)]
        x0, y0 = off + x + pad, off + y + pad
        if turned:   # (x, y) -> (-y, x), then back into the slot
            t = ((0, 1, 0), (-1, 0, 0), (0, 0, 1), (x0 + m.size[1], y0, 0))
        else:
            t = ((1, 0, 0), (0, 1, 0), (0, 0, 1), (x0, y0, 0))
        label = name if dict(PARTS)[name] == 1 else f"{name} {i + 1}"
        out.append((label, m, t))
    return out, side


def write_3mf(placements, path):
    names = sorted({m.name for _, m, _ in placements})
    ids = {}
    parts = ['<?xml version="1.0" encoding="UTF-8"?>\n'
             '<model unit="millimeter" xml:lang="en-US" '
             'xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">\n'
             ' <metadata name="Title">Stereo head tracker camera mount</metadata>\n'
             ' <metadata name="Application">hardware/mount/make_3mf.py</metadata>\n <resources>\n']
    # one mesh per part; each copy is an object of its own built from it (a component)
    for n, name in enumerate(names, 1):
        m = next(m for _, m, _ in placements if m.name == name)
        ids[name] = n
        vs = "".join(f'<vertex x="{x}" y="{y}" z="{z}"/>' for x, y, z in m.vertices)
        ts = "".join(f'<triangle v1="{a}" v2="{b}" v3="{c}"/>' for a, b, c in m.triangles)
        parts.append(f'  <object id="{n}" type="model" name="{name} mesh"><mesh><vertices>{vs}'
                     f'</vertices><triangles>{ts}</triangles></mesh></object>\n')
    build = []
    for k, (label, m, t) in enumerate(placements, len(names) + 1):
        parts.append(f'  <object id="{k}" type="model" name="{label}"><components>'
                     f'<component objectid="{ids[m.name]}"/></components></object>\n')
        mat = " ".join(str(round(v, 4)) for row in t for v in row)
        build.append(f'  <item objectid="{k}" transform="{mat}"/>\n')
    parts.append(" </resources>\n <build>\n" + "".join(build) + " </build>\n</model>\n")
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml",
                   '<?xml version="1.0" encoding="UTF-8"?>\n<Types xmlns="http://schemas.openxmlformats.org/'
                   'package/2006/content-types"><Default Extension="rels" ContentType="application/'
                   'vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" '
                   'ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>\n')
        z.writestr("_rels/.rels",
                   '<?xml version="1.0" encoding="UTF-8"?>\n<Relationships xmlns="http://schemas.'
                   'openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" '
                   'Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>'
                   '</Relationships>\n')
        z.writestr("3D/3dmodel.model", "".join(parts))


def plot(placements, bed, side, path):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.collections import PolyCollection
    fig, ax = plt.subplots(figsize=(8, 8), dpi=110)
    ax.add_patch(plt.Rectangle((0, 0), bed, bed, fill=False, ec="0.6"))
    off = (bed - side) / 2
    ax.add_patch(plt.Rectangle((off, off), side, side, fill=False, ec="0.85", ls="--"))
    for label, m, t in placements:
        pts = [(x * t[0][0] + y * t[1][0] + t[3][0], x * t[0][1] + y * t[1][1] + t[3][1])
               for x, y, _ in m.vertices]
        polys = [[pts[a], pts[b], pts[c]] for a, b, c in m.triangles]
        col = "#2f6690" if m.name in SUPPORTED else "#46505a"
        ax.add_collection(PolyCollection(polys, facecolors=col, edgecolors="none"))
        cx = sum(p[0] for p in pts) / len(pts)
        cy = sum(p[1] for p in pts) / len(pts)
        ax.text(cx, cy, label, ha="center", va="center", color="white", fontsize=7,
                bbox=dict(fc="black", alpha=0.45, lw=0, pad=1))
    ax.set_xlim(-2, bed + 2); ax.set_ylim(-2, bed + 2); ax.set_aspect("equal")
    ax.set_title(f"mount.3mf on a {bed:g} mm bed (blue: print with supports)")
    fig.tight_layout(); fig.savefig(path); plt.close(fig)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bed", type=float, default=220, help="square bed size, mm (default 220)")
    ap.add_argument("--png", help="also draw the plate, seen from above, to this file")
    a = ap.parse_args()
    meshes = {name: Mesh(name) for name, _ in PARTS}
    for name, m in meshes.items():
        if m.bed_area < 5:
            sys.exit(f"{name} touches the bed over only {m.bed_area:.1f} mm^2")
    placements, side = layout(meshes, a.bed)
    write_3mf(placements, OUT)
    if a.png:
        plot(placements, a.bed, side, a.png)
    print(f"{OUT.name}: {len(placements)} parts packed into {side:.0f} x {side:.0f} mm, "
          f"centred on a {a.bed:g} mm bed")


if __name__ == "__main__":
    main()
