"""Build led-board.kicad_pcb from board.py, from nothing, with KiCad 9's pcbnew API.

Run with KiCad's own Python (build.sh does):
    "<KiCad 9>/bin/python.exe" hardware/led-board/gen_pcb.py [dump.json]

Every pad is checked against board.pad_at(), so the tracks in board.TRACKS (which end on those
positions) can't drift from the footprints. With a path argument it also writes a JSON dump of pads,
courtyards, tracks and vias, for a quick preview.
"""
import json
import pathlib
import sys

import pcbnew

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import board as B  # noqa: E402
from kicad_dir import kicad_share  # noqa: E402

PCB = HERE / "led-board.kicad_pcb"
FP_LIB = pathlib.Path(pcbnew.__file__).resolve().parents[3] / "share" / "kicad" / "footprints"
if not FP_LIB.is_dir():
    FP_LIB = (kicad_share() or pathlib.Path("KiCad-not-found")) / "footprints"

MM = pcbnew.FromMM
LAYER = {"F.Cu": pcbnew.F_Cu, "B.Cu": pcbnew.B_Cu}

# Design rules: inside JLCPCB's standard (cheapest) 2-layer process, which allows 0.127 mm track and gap,
# 0.3 mm drills, 0.15 mm via ring, 0.3 mm copper to a routed edge, 1.0 mm silkscreen text with a
# 0.153 mm stroke, 0.15 mm silkscreen to pads.
CLEARANCE = 0.2
TRACK_MIN = 0.25
VIA_D, VIA_DRILL = 0.6, 0.3
EDGE_CLEAR = 0.3
HOLE_CLEAR = 0.25
HOLE_TO_HOLE = 0.5
POUR_CLEAR = 0.3
SILK_TEXT, SILK_STROKE, SILK_TO_PAD = 1.0, 0.16, 0.15
CORNER_R = 1.0


def pt(x, y):
    return pcbnew.VECTOR2I(MM(x), MM(y))


def setup_rules(brd):
    ds = brd.GetDesignSettings()
    ds.m_TrackMinWidth = MM(TRACK_MIN)
    ds.m_MinClearance = MM(CLEARANCE)
    ds.m_CopperEdgeClearance = MM(EDGE_CLEAR)
    ds.m_HoleClearance = MM(HOLE_CLEAR)
    ds.m_ViasMinSize = MM(VIA_D)
    ds.m_MinThroughDrill = MM(VIA_DRILL)
    ds.m_HoleToHoleMin = MM(HOLE_TO_HOLE)
    ds.m_MinSilkTextHeight = MM(SILK_TEXT)
    ds.m_MinSilkTextThickness = MM(SILK_STROKE)
    ds.m_SilkClearance = MM(SILK_TO_PAD)
    nc = ds.m_NetSettings.GetDefaultNetclass()
    nc.SetClearance(MM(CLEARANCE))
    nc.SetTrackWidth(MM(TRACK_MIN))
    nc.SetViaDiameter(MM(VIA_D))
    nc.SetViaDrill(MM(VIA_DRILL))


def add_nets(brd):
    nets = {}
    for name in B.NETS:
        n = pcbnew.NETINFO_ITEM(brd, "/" + name)     # as the schematic's labels name them
        brd.Add(n)
        nets[name] = n
    return nets


def place_parts(brd, nets):
    pad_net = {rp: n for n, pads in B.NETS.items() for rp in pads}
    for p in B.PARTS:
        lib, name = p.footprint.split(":")
        fp = pcbnew.FootprintLoad(str(FP_LIB / f"{lib}.pretty"), name)
        if fp is None:
            raise SystemExit(f"footprint not found: {p.footprint}")
        brd.Add(fp)
        fp.SetFPID(pcbnew.LIB_ID(lib, name))
        fp.SetPath(pcbnew.KIID_PATH(f"/{B.sym_uuid(p.ref)}"))
        fp.SetReference(p.ref)
        fp.SetValue(p.value)
        fp.SetPosition(pt(p.x, p.y))
        fp.SetOrientationDegrees(p.rot)
        if p.side == "back":
            fp.Flip(fp.GetPosition(), pcbnew.FLIP_DIRECTION_LEFT_RIGHT)
        place_reference(fp, B.REF_TEXT.get(p.ref))
        if p.dnp:
            fp.SetDNP(True)
        # pads: check positions against board.pad_at, then assign nets
        by_num = {}
        for pad in fp.Pads():
            by_num.setdefault(pad.GetNumber(), []).append(pad)
        for num, pads in by_num.items():
            want = sorted(B.pad_at(p.ref, num, i) for i in range(len(pads)))
            got = sorted((round(pcbnew.ToMM(q.GetPosition().x), 3), round(pcbnew.ToMM(q.GetPosition().y), 3))
                         for q in pads)
            for (wx, wy), (gx, gy) in zip(want, got):
                if abs(wx - gx) > 0.01 or abs(wy - gy) > 0.01:
                    raise SystemExit(f"{p.ref} pad {num}: board.py says {want}, KiCad has {got}")
            if (p.ref, num) in pad_net:
                for q in pads:
                    q.SetNet(nets[pad_net[(p.ref, num)]])
            elif (p.ref, num) in B.NC_PINS:
                # the name KiCad gives an unconnected pin's net, so schematic parity matches
                nc = pcbnew.NETINFO_ITEM(brd, f"unconnected-({p.ref}-{B.NC_PINS[(p.ref, num)]}-Pad{num})")
                brd.Add(nc)
                for q in pads:
                    q.SetNet(nc)
            if (p.ref, num) in B.PAD_TRIM:
                for q in pads:
                    trim_pad(fp, q, *B.PAD_TRIM[(p.ref, num)])


def place_reference(fp, at):
    """Print the reference designator where board.REF_TEXT puts it (on the part's own side, mirrored on
    the back so it reads from there), or hide it if REF_TEXT has no place for it."""
    ref = fp.Reference()
    if at is None:
        ref.SetVisible(False)
        return
    x, y, rot = at
    ref.SetVisible(True)
    ref.SetTextSize(pt(SILK_TEXT, SILK_TEXT))
    ref.SetTextThickness(MM(SILK_STROKE))
    ref.SetPosition(pt(x, y))
    ref.SetTextAngleDegrees(rot)


def trim_pad(fp, pad, outer, top, bottom):
    """Shave a rectangular pad (square to the board) by the given mm on its outer, top and bottom sides."""
    bb = pad.GetBoundingBox()
    l, t, r, b = (pcbnew.ToMM(v) for v in (bb.GetLeft(), bb.GetTop(), bb.GetRight(), bb.GetBottom()))
    if pad.GetPosition().x > fp.GetPosition().x:
        r -= outer
    else:
        l += outer
    t, b = t + top, b - bottom
    w, h = r - l, b - t
    if round(pad.GetOrientation().AsDegrees()) % 180:
        w, h = h, w
    pad.SetSize(pt(w, h))
    pad.SetPosition(pt((l + r) / 2, (t + b) / 2))


def add_peg_holes(brd):
    for i, x in enumerate(B.PEG_X):
        fp = pcbnew.FOOTPRINT(brd)
        brd.Add(fp)
        fp.SetReference(f"H{i + 1}")
        fp.SetValue("peg")
        fp.Reference().SetVisible(False)
        fp.Value().SetVisible(False)
        fp.SetAttributes(pcbnew.FP_EXCLUDE_FROM_BOM | pcbnew.FP_EXCLUDE_FROM_POS_FILES | pcbnew.FP_BOARD_ONLY)
        pad = pcbnew.PAD(fp)
        pad.SetAttribute(pcbnew.PAD_ATTRIB_NPTH)
        pad.SetShape(pcbnew.PAD_SHAPE_CIRCLE)
        pad.SetSize(pt(B.PEG_HOLE, B.PEG_HOLE))
        pad.SetDrillSize(pt(B.PEG_HOLE, B.PEG_HOLE))
        pad.SetLayerSet(pcbnew.PAD.UnplatedHoleMask())
        fp.Add(pad)
        fp.SetPosition(pt(-x, 0))


def add_outline(brd):
    w, h, r = B.BOARD_W / 2, B.BOARD_H / 2, CORNER_R

    def seg(a, b):
        s = pcbnew.PCB_SHAPE(brd, pcbnew.SHAPE_T_SEGMENT)
        s.SetLayer(pcbnew.Edge_Cuts)
        s.SetWidth(MM(0.05))
        s.SetStart(pt(*a))
        s.SetEnd(pt(*b))
        brd.Add(s)

    def arc(c, start):
        s = pcbnew.PCB_SHAPE(brd, pcbnew.SHAPE_T_ARC)
        s.SetLayer(pcbnew.Edge_Cuts)
        s.SetWidth(MM(0.05))
        s.SetCenter(pt(*c))
        s.SetStart(pt(*start))
        s.SetArcAngleAndEnd(pcbnew.EDA_ANGLE(90, pcbnew.DEGREES_T), True)
        brd.Add(s)

    seg((-w + r, -h), (w - r, -h))
    seg((w, -h + r), (w, h - r))
    seg((w - r, h), (-w + r, h))
    seg((-w, h - r), (-w, -h + r))
    arc((w - r, -h + r), (w - r, -h))
    arc((w - r, h - r), (w, h - r))
    arc((-w + r, h - r), (-w + r, h))
    arc((-w + r, -h + r), (-w, -h + r))


def add_tracks(brd, nets):
    for net, layer, width, pts in B.TRACKS:
        for a, b in zip(pts, pts[1:]):
            t = pcbnew.PCB_TRACK(brd)
            t.SetStart(pt(*a))
            t.SetEnd(pt(*b))
            t.SetWidth(MM(width))
            t.SetLayer(LAYER[layer])
            t.SetNet(nets[net])
            brd.Add(t)
    for net, x, y in B.VIAS:
        v = pcbnew.PCB_VIA(brd)
        v.SetViaType(pcbnew.VIATYPE_THROUGH)
        v.SetPosition(pt(x, y))
        v.SetLayerPair(pcbnew.F_Cu, pcbnew.B_Cu)
        v.SetWidth(pcbnew.F_Cu, MM(VIA_D))
        v.SetDrill(MM(VIA_DRILL))
        v.SetNet(nets[net])
        brd.Add(v)


def add_hole_keepouts(brd):
    """Rule areas that keep the GND pours clear of every unplated hole (the filler leaves them alone)."""
    import math
    for fp in brd.GetFootprints():
        for pad in fp.Pads():
            if pad.GetAttribute() != pcbnew.PAD_ATTRIB_NPTH:
                continue
            c = pad.GetPosition()
            r = pcbnew.ToMM(pad.GetDrillSize().x) / 2 + POUR_CLEAR + 0.05
            z = pcbnew.ZONE(brd)
            z.SetIsRuleArea(True)
            z.SetLayerSet(pcbnew.LSET.AllCuMask())
            z.SetDoNotAllowCopperPour(True)
            z.SetDoNotAllowTracks(False)
            z.SetDoNotAllowVias(False)
            z.SetDoNotAllowPads(False)
            z.SetDoNotAllowFootprints(False)
            ol = z.Outline()
            ol.NewOutline()
            for i in range(16):
                a = 2 * math.pi * i / 16
                ol.Append(c.x + MM(r * math.cos(a)), c.y + MM(r * math.sin(a)))
            brd.Add(z)


def trim_silk(brd):
    """Drop part-outline silkscreen that would print on another part's exposed copper (the LED and wire
    pads show on both sides), over the board's own text (add_silkscreen first) or a reference designator,
    or off the board."""
    edge = brd.GetBoardEdgesBoundingBox()
    edge.Inflate(-MM(SILK_TO_PAD + 0.05))
    fps = list(brd.GetFootprints())
    texts = [d for d in brd.GetDrawings() if isinstance(d, pcbnew.PCB_TEXT)]
    texts += [f.Reference() for f in fps if f.Reference().IsVisible()]

    def glyphs(t):
        """A label's printed area plus the silk clearance: KiCad's text box is taller than the letters
        (wider, for text turned 90 degrees)."""
        bb = t.GetBoundingBox()
        half = t.GetTextHeight() // 2 + MM(SILK_STROKE / 2 + SILK_TO_PAD)
        c = t.GetTextPos()
        if round(t.GetTextAngle().AsDegrees()) % 180:
            return pcbnew.BOX2I(pcbnew.VECTOR2I(c.x - half, bb.GetTop() - MM(SILK_TO_PAD)),
                                pcbnew.VECTOR2L(2 * half, bb.GetHeight() + MM(2 * SILK_TO_PAD)))
        return pcbnew.BOX2I(pcbnew.VECTOR2I(bb.GetLeft() - MM(SILK_TO_PAD), c.y - half),
                            pcbnew.VECTOR2L(bb.GetWidth() + MM(2 * SILK_TO_PAD), 2 * half))

    for fp in fps:
        silk = pcbnew.B_SilkS if fp.IsFlipped() else pcbnew.F_SilkS
        cu = pcbnew.B_Cu if fp.IsFlipped() else pcbnew.F_Cu
        others = [p for o in fps if o.GetReference() != fp.GetReference() for p in o.Pads() if p.IsOnLayer(cu)]
        labels = [glyphs(t) for t in texts if t.GetLayer() == silk]
        for item in list(fp.GraphicalItems()):
            if item.GetLayer() != silk:
                continue
            if isinstance(item, pcbnew.PCB_SHAPE) and item.GetWidth() < MM(SILK_STROKE):
                item.SetWidth(MM(SILK_STROKE))          # the fab's thinnest printable line
            bb = item.GetBoundingBox()
            bb.Inflate(MM(0.2))
            off_board = not edge.Contains(item.GetBoundingBox())
            if (off_board or any(bb.Intersects(p.GetBoundingBox()) for p in others)
                    or any(item.GetBoundingBox().Intersects(g) for g in labels)):
                fp.Remove(item)


def set_project_severities():
    """The footprints differ from their library copies on purpose (trim_silk), so DRC need not say so."""
    pro = HERE / "led-board.kicad_pro"
    data = json.loads(pro.read_text(encoding="utf-8"))
    data["board"]["design_settings"]["rule_severities"]["lib_footprint_mismatch"] = "ignore"
    pro.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def write_rules():
    """Project DRC rules beyond the board setup's: the switch's own locating holes may sit at JLCPCB's
    0.2 mm minimum from its (trimmed) pads rather than the board-wide 0.25 mm, and the wire pads may take
    one thermal spoke where the USB pair passes them."""
    (HERE / "led-board.kicad_dru").write_text(
        "(version 1)\n"
        "(rule \"SW1 land pattern\"\n"
        "  (condition \"A.memberOfFootprint('SW1') && B.memberOfFootprint('SW1')\")\n"
        "  (constraint hole_clearance (min 0.2mm)))\n"
        "(rule \"wire pads\"\n"
        "  (condition \"A.memberOfFootprint('J2') || A.memberOfFootprint('J3')\")\n"
        "  (constraint min_resolved_spokes 1))\n")


def add_gnd_pours(brd, nets):
    w, h = B.BOARD_W / 2, B.BOARD_H / 2
    for layer in (pcbnew.F_Cu, pcbnew.B_Cu):
        z = pcbnew.ZONE(brd)
        z.SetLayer(layer)
        z.SetNet(nets["GND"])
        z.SetLocalClearance(MM(POUR_CLEAR))
        z.SetMinThickness(MM(0.25))
        z.SetPadConnection(pcbnew.ZONE_CONNECTION_THERMAL)
        z.SetThermalReliefGap(MM(0.3))
        z.SetThermalReliefSpokeWidth(MM(0.4))
        z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS)
        ol = z.Outline()
        ol.NewOutline()
        for x, y in ((-w, -h), (w, -h), (w, h), (-w, h)):
            ol.Append(MM(x), MM(y))
        brd.Add(z)


def fill_zones():
    """Fill the pours on the saved board, reloaded with its project and rules: a board built in memory has
    no DRC rules loaded, so its fill ignores the copper-to-edge clearance and differs from KiCad's own."""
    brd = pcbnew.LoadBoard(str(PCB))
    brd.BuildConnectivity()
    pcbnew.ZONE_FILLER(brd).Fill(brd.Zones())
    pcbnew.SaveBoard(str(PCB), brd)


def add_text(brd, text, x, y, back=True, size=0.8, rot=0):
    t = pcbnew.PCB_TEXT(brd)
    t.SetText(text)
    t.SetPosition(pt(x, y))
    t.SetLayer(pcbnew.B_SilkS if back else pcbnew.F_SilkS)
    t.SetTextSize(pt(size, size))
    t.SetTextThickness(MM(SILK_STROKE))
    t.SetTextAngleDegrees(rot)
    if back:
        t.SetMirrored(True)
    brd.Add(t)


def add_silkscreen(brd):
    for text, x, y, back, size, rot in getattr(B, "SILK", []):
        add_text(brd, text, x, y, back, size, rot)


def dump(brd, path):
    out = {"pads": [], "courtyards": [], "tracks": [], "vias": []}
    for fp in brd.GetFootprints():
        back = fp.IsFlipped()
        cy = fp.GetCourtyard(pcbnew.B_CrtYd if back else pcbnew.F_CrtYd).BBox()
        out["courtyards"].append({"ref": fp.GetReference(), "back": back,
                                  "box": [pcbnew.ToMM(cy.GetLeft()), pcbnew.ToMM(cy.GetTop()),
                                          pcbnew.ToMM(cy.GetRight()), pcbnew.ToMM(cy.GetBottom())]})
        for pad in fp.Pads():
            bb = pad.GetBoundingBox()
            out["pads"].append({"ref": fp.GetReference(), "num": pad.GetNumber(), "net": pad.GetNetname(),
                                "tht": pad.GetAttribute() in (pcbnew.PAD_ATTRIB_PTH, pcbnew.PAD_ATTRIB_NPTH),
                                "back": back, "x": pcbnew.ToMM(pad.GetPosition().x),
                                "y": pcbnew.ToMM(pad.GetPosition().y),
                                "box": [pcbnew.ToMM(bb.GetLeft()), pcbnew.ToMM(bb.GetTop()),
                                        pcbnew.ToMM(bb.GetRight()), pcbnew.ToMM(bb.GetBottom())]})
    for net, layer, width, pts in B.TRACKS:
        out["tracks"].append({"net": net, "layer": layer, "w": width, "pts": pts})
    for net, x, y in B.VIAS:
        out["vias"].append({"net": net, "x": x, "y": y})
    pathlib.Path(path).write_text(json.dumps(out))


def hand_edits():
    """Vias and track segments in the board file that board.py doesn't make: added by hand in KiCad, and
    lost if the file were rebuilt. Each wants a line in board.VIAS or board.TRACKS."""
    if not PCB.exists():
        return []

    def key(*v):
        return tuple(round(c, 3) if isinstance(c, float) else c for c in v)

    vias = {key(net, x, y) for net, x, y in B.VIAS}
    segs = {key(net, layer, w, *min(a, b), *max(a, b))
            for net, layer, w, pts in B.TRACKS for a, b in zip(pts, pts[1:])}
    old = pcbnew.LoadBoard(str(PCB))
    extra = []
    for t in old.GetTracks():
        net = t.GetNetname().lstrip("/")
        mm = lambda p: (pcbnew.ToMM(p.x), pcbnew.ToMM(p.y))  # noqa: E731
        if isinstance(t, pcbnew.PCB_VIA):
            x, y = mm(t.GetPosition())
            if key(net, x, y) not in vias:
                extra.append(f'via:   ("{net}", {x:g}, {y:g})')
        else:
            a, b = mm(t.GetStart()), mm(t.GetEnd())
            layer, w = old.GetLayerName(t.GetLayer()), pcbnew.ToMM(t.GetWidth())
            if isinstance(t, pcbnew.PCB_ARC) or key(net, layer, w, *min(a, b), *max(a, b)) not in segs:
                extra.append(f'track: ("{net}", "{layer}", {w:g}, [({a[0]:g}, {a[1]:g}), ({b[0]:g}, {b[1]:g})])')
    return extra


def main():
    args = [a for a in sys.argv[1:] if a != "--force"]
    extra = hand_edits()
    if extra and "--force" not in sys.argv:
        raise SystemExit(f"{PCB.name} has copper that board.py doesn't make (added in KiCad?), which a rebuild "
                         "would delete:\n  " + "\n  ".join(extra) +
                         "\nAdd it to board.VIAS / board.TRACKS, or rerun with --force to drop it.")
    brd = pcbnew.NewBoard(str(PCB))
    setup_rules(brd)
    nets = add_nets(brd)
    place_parts(brd, nets)
    add_peg_holes(brd)
    add_outline(brd)
    add_silkscreen(brd)
    trim_silk(brd)
    add_tracks(brd, nets)
    add_hole_keepouts(brd)
    add_gnd_pours(brd, nets)
    write_rules()
    pcbnew.SaveBoard(str(PCB), brd)
    set_project_severities()
    fill_zones()
    print(f"wrote {PCB.relative_to(HERE.parents[1])}")
    if args:
        dump(brd, args[0])


if __name__ == "__main__":
    main()
