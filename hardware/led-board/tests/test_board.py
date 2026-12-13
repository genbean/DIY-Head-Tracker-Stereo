"""Checks on the IR LED and power board: circuit maths and topology (board.py), its KiCad board and the
camera pod it fits."""
import json
import pathlib
import re
import subprocess

import pytest

import board as B
from kicad_dir import kicad_cli

KICAD_CLI = kicad_cli() or "kicad-cli-not-found"   # set KICAD_DIR to KiCad 9's bin folder
HERE = pathlib.Path(B.__file__).parent
PCB = HERE / "led-board.kicad_pcb"
SCAD = HERE.parent / "mount" / "camera.scad"


def NET():
    return {rp: n for n, pads in B.NETS.items() for rp in pads}


def test_currents_per_setting():
    assert abs(B.string_current(40) - 0.040) < 0.004
    assert abs(B.string_current(60) - 0.060) < 0.004
    assert abs(B.string_current(90) - 0.090) < 0.006
    assert B.string_current(90) < 0.100          # TSHG6400 continuous limit


def test_headroom_at_low_usb():
    """At 4.75 V, with 1.8 V LEDs and the MOSFET's drop, every setting still regulates."""
    for s in (40, 60, 90):
        assert B.headroom(B.USB_MIN, B.VF_MAX, s) >= 0.0, s


def test_pass_dissipation():
    assert B.pass_power(B.USB_MAX, B.VF_MIN, 90) < 0.200


def test_every_pad_on_one_net():
    seen = [rp for pads in B.NETS.values() for rp in pads]
    assert len(seen) == len(set(seen))


def test_every_part_pad_is_connected():
    """No part has a pad left off the netlist (SW1 and the wire pads included)."""
    on_nets = {ref for ref, _ in (rp for pads in B.NETS.values() for rp in pads)}
    assert on_nets == {p.ref for p in B.PARTS}


def test_led_strings_on_camera_rail():
    """Each string starts at its inner LED's anode, so both strings end at an outer LED, next to their
    driver parts at the board's ends (string 1: D2 then D1; string 2: D3 then D4)."""
    n = NET()
    assert n[("D2", "2")] == n[("D3", "2")] == "CAM_5V"
    # base resistors hang off each string's middle node, beside the driver
    assert n[("D2", "1")] == n[("D1", "2")] == n[("R1", "1")] == "LED_MID1"
    assert n[("R1", "2")] == n[("Q1", "1")] == n[("Q2", "3")] == "PASS_B1"
    assert n[("R2", "1")] == "LED_MID2" and n[("R2", "2")] == n[("Q3", "1")] == "PASS_B2"
    # pass transistors are BCX56 in SOT-89: 1 B, 2 C (tab), 3 E; sense transistors SOT-23: 1 B, 2 E, 3 C
    assert n[("D1", "1")] == n[("Q1", "2")] == "PASS_C1"
    assert n[("Q1", "3")] == n[("Q2", "1")] == "SENSE1"
    assert n[("D3", "1")] == n[("D4", "2")] == "LED_MID2"
    assert n[("D4", "1")] == n[("Q3", "2")] == "PASS_C2"
    assert n[("Q3", "3")] == n[("Q4", "1")] == "SENSE2"


def test_current_set_by_one_sense_resistor():
    """Hand assembly: each string has one sense resistor, fitted for 60 mA and swapped for 40 or 90 mA
    (no solder jumpers, no parallel options)."""
    n = NET()
    assert not [p for p in B.PARTS if p.ref.startswith("JP")]
    for s, ref in ((1, "R3"), (2, "R4")):
        assert {n[(ref, "1")], n[(ref, "2")]} == {f"SENSE{s}", "GND"}, ref
        assert {r for r, _ in B.NETS[f"SENSE{s}"]} == {ref, ("Q1", "Q3")[s - 1], ("Q2", "Q4")[s - 1]}
    ohms = {p.ref: p.ohms for p in B.PARTS}
    assert ohms["R3"] == ohms["R4"] == B.SENSE_OHMS[60]
    assert sorted(B.SENSE_OHMS) == [40, 60, 90]
    for ohm in B.SENSE_OHMS.values():
        assert ohm in B.E24, ohm                     # standard values the user can buy
    assert not [p for p in B.PARTS if p.dnp]


def test_indicator_on_camera_rail():
    """The green LED is lit by the camera's own 5 V and nothing else."""
    n = NET()
    assert n[("D5", "2")] == n[("J3", "1")] == n[("Q5", "3")] == "CAM_5V"
    assert n[("D5", "1")] == "IND_K"
    assert {ref for ref, _ in B.NETS["IND_K"]} == {"D5", "R14"}


def test_only_latch_on_vbus():
    vbus = {ref for ref, _ in B.NETS["VBUS"]}
    assert vbus == {"J2", "C1", "Q5", "C2", "U1", "C3", "R12", "U2", "C5", "R13"}


def test_usb_passthrough():
    n = NET()
    for pad, name in (("2", "USB_DM"), ("3", "USB_DP"), ("4", "GND")):
        assert n[("J2", pad)] == n[("J3", pad)] == name
    assert n[("J2", "1")] == "VBUS" and n[("J3", "1")] == "CAM_5V"
    # nothing on the data pair but the wire pads and the ESD protector
    assert {ref for ref, _ in B.NETS["USB_DM"] + B.NETS["USB_DP"]} == {"J2", "J3", "U3"}


def test_esd_protection():
    """U3 (USBLC6-2SC6) clamps both data lines to GND; each line runs through one of its I/O pin pairs. Its
    VBUS pin sits on the camera's switched rail, so the always-on rail still feeds only the latch."""
    n = NET()
    assert n[("U3", "1")] == n[("U3", "6")] == "USB_DM"
    assert n[("U3", "3")] == n[("U3", "4")] == "USB_DP"
    assert n[("U3", "2")] == "GND" and n[("U3", "5")] == "CAM_5V"
    # flow-through: each line's track runs pad to pad across the chip, so both pads sit on the line itself
    for net, a, b in (("USB_DM", "6", "1"), ("USB_DP", "4", "3")):
        pts = [pt for t in B.TRACKS if t[0] == net for pt in t[3]]
        i = pts.index(B.pad_at("U3", a))
        assert pts[i + 1] == B.pad_at("U3", b), net


def test_latch_toggles_and_powers_up_off():
    n = NET()
    assert n[("U1", "2")] == n[("U1", "3")] == "LATCH_QN"       # D = /Q: each clock toggles
    assert n[("U1", "6")] == "CLR_N" and n[("U1", "7")] == "VBUS"
    # /Q drives the P-MOSFET's gate through the soft-start resistor: /Q high (cleared, off) -> gate at VBUS
    assert n[("R10", "1")] == "LATCH_QN" and n[("R10", "2")] == n[("Q5", "1")] == "GATE"
    assert {ref for ref, _ in B.NETS["GATE"]} == {"R10", "Q5", "C2"}


def test_power_on_clear_outlasts_debounce():
    """At plug-in the debounce node charges and gives a rising clock edge; /CLR must still be low then."""
    assert B.rc("R13", "C6") >= 5 * B.rc("R12", "C4")
    assert 0.005 <= B.rc("R12", "C4") <= 0.03


def test_soft_start():
    assert 0.0005 <= B.rc("R10", "C2") <= 0.005


def test_every_bought_part_has_a_mouser_number():
    """Everything is bought from Mouser except the IR LEDs (bought separately) and the wire pads (copper only)."""
    for p in B.PARTS:
        supplied = p.ref in ("D1", "D2", "D3", "D4") or p.ref.startswith("J")
        assert (p.mouser is None) == supplied, p
        assert (p.mpn is None) == supplied, p
        assert p.side == ("front" if p.ref.startswith("D") else "back"), p


HAND_SOLDER_FOOTPRINTS = {
    "Resistor_SMD:R_0805_2012Metric_Pad1.20x1.40mm_HandSolder",
    "Capacitor_SMD:C_0805_2012Metric_Pad1.18x1.45mm_HandSolder",
    "Package_TO_SOT_SMD:SOT-23", "Package_TO_SOT_SMD:SOT-23-5", "Package_TO_SOT_SMD:SOT-23-6",
    "Package_TO_SOT_SMD:SOT-89-3",
    "Package_SO:TSSOP-8_3x3mm_P0.65mm",
    "Button_Switch_SMD:SW_Push_1P1T-MP_NO_Horizontal_Alps_SKRTLAE010",
}


def test_surface_parts_are_hand_solderable():
    """Hand assembly: 0805 passives with hand-solder pads, nothing finer than 0.65 mm pitch."""
    for p in B.PARTS:
        if p.ref.startswith(("R", "C", "Q", "U", "SW")):
            assert p.footprint in HAND_SOLDER_FOOTPRINTS, p


# ---- layout ----

def scad_list(name):
    m = re.search(rf"^{name}\s*=\s*\[([^\]]*)\]", SCAD.read_text(), re.M)
    return tuple(float(v) for v in m.group(1).split(","))


def test_leds_match_case():
    """Each LED is centred (midway between its pads) on its hole in the case; the indicator on the axis."""
    assert B.LED_X == scad_list("led_x")
    for i, ref in enumerate(("D1", "D2", "D3", "D4")):
        (x1, y1), (x2, y2) = B.pad_at(ref, "1"), B.pad_at(ref, "2")
        assert abs((x1 + x2) / 2 + B.LED_X[i]) < 1e-6 and y1 == y2 == 0, ref
    (x1, _), (x2, _) = B.pad_at("D5", "1"), B.pad_at("D5", "2")
    assert abs((x1 + x2) / 2 - B.IND_X) < 1e-6


def test_board_fits():
    assert B.BOARD_W / 2 <= 24 - 0.5 and B.BOARD_H <= 16.0


def test_usb_pair_routing():
    """Short and on one layer. D- climbs over U3's top row and D+ through its bottom row, so D- is the
    longer by about 8 mm (about 50 ps): small beside USB 2.0's 2 ns bit."""
    pair = [t for t in B.TRACKS if t[0] in ("USB_DP", "USB_DM")]
    assert pair and all(t[1] == "B.Cu" for t in pair)
    assert not [v for v in B.VIAS if v[0] in ("USB_DP", "USB_DM")]
    for net in ("USB_DP", "USB_DM"):
        length = sum(((x2 - x1) ** 2 + (y2 - y1) ** 2) ** 0.5
                     for t in pair if t[0] == net for (x1, y1), (x2, y2) in zip(t[3], t[3][1:]))
        assert length <= 27.0, (net, length)


def test_rules_within_jlcpcb_standard_process():
    """The board's own rules are no tighter than JLCPCB's cheapest 2-layer process, so DRC passing means
    the board needs no paid upgrade: 0.127 mm track and gap, 0.3 mm drill, 0.15 mm via ring, 0.3 mm copper
    to edge, 0.5 mm between holes, 1.0 mm / 0.153 mm silkscreen text."""
    ds = json.loads((HERE / "led-board.kicad_pro").read_text())["board"]["design_settings"]
    r = ds["rules"]
    assert r["min_clearance"] >= 0.127 and r["min_track_width"] >= 0.127
    assert r["min_through_hole_diameter"] >= 0.3
    assert (r["min_via_diameter"] - r["min_through_hole_diameter"]) / 2 >= 0.15
    assert r["min_copper_edge_clearance"] >= 0.3
    assert r["min_hole_to_hole"] >= 0.5
    assert r["min_text_height"] >= 1.0 and r["min_text_thickness"] >= 0.153
    assert r["min_silk_clearance"] >= 0.15
    text = PCB.read_text()
    vias = re.findall(r"\(via\s+\(at [^)]*\)\s+\(size ([\d.]+)\)\s+\(drill ([\d.]+)\)", text)
    assert vias and all(float(s) >= 0.6 and float(d) >= 0.3 for s, d in vias)


def test_references_on_silkscreen():
    """Every part bar the wire pads (named "USB IN" / "TO CAMERA") has its reference printed on its own
    side; DRC (test_drc_clean) checks them against pads, holes and other text."""
    parts = {p.ref: p for p in B.PARTS}
    assert set(B.REF_TEXT) == set(parts) - {"J2", "J3"}
    fields = re.findall(r'\(property "Reference" "(\w+)"\s+\(at [^)]*\)\s+\(layer "([FB])\.SilkS"\)\s+(\(hide yes\))?',
                        PCB.read_text())
    shown = {ref: layer for ref, layer, hidden in fields if not hidden}
    assert set(shown) == set(B.REF_TEXT)
    for ref, layer in shown.items():
        assert layer == ("B" if parts[ref].side == "back" else "F"), ref


@pytest.mark.skipif(not pathlib.Path(KICAD_CLI).exists(), reason="needs KiCad 9")
def test_drc_clean(tmp_path):
    out = tmp_path / "drc.json"
    subprocess.run([KICAD_CLI, "pcb", "drc", "--format", "json", "--severity-all", "--schematic-parity",
                    "-o", str(out), str(PCB)], check=True, capture_output=True)
    r = json.loads(out.read_text())
    assert r["violations"] == [] and r["unconnected_items"] == [], r
    assert r["schematic_parity"] == [], r["schematic_parity"]


@pytest.mark.skipif(not pathlib.Path(KICAD_CLI).exists(), reason="needs KiCad 9")
def test_erc_clean(tmp_path):
    out = tmp_path / "erc.json"
    subprocess.run([KICAD_CLI, "sch", "erc", "--format", "json", "--severity-all", "-o", str(out),
                    str(HERE / "led-board.kicad_sch")], check=True, capture_output=True)
    r = json.loads(out.read_text())
    assert all(s["violations"] == [] for s in r["sheets"]), r


def test_mouser_bom():
    """Every bought part is on the BOM once, with spares, and nothing else is."""
    import csv
    import fab
    rows = fab.bom_rows()
    fitted = [r for r in rows if r["Designators"]]
    refs = sorted(ref for r in fitted for ref in r["Designators"].split())
    assert refs == sorted(p.ref for p in B.PARTS if p.mouser)
    for r in fitted:
        assert int(r["Order qty"]) > int(r["Qty per board"]) == len(r["Designators"].split())
    assert len({r["Mouser Part Number"] for r in rows}) == len(rows)
    swaps = {r["Manufacturer Part Number"] for r in rows if not r["Designators"]}
    assert swaps == {"RC0805FR-0715RL", "RC0805FR-076R8L"}
    with (HERE / "fab" / "mouser_bom.csv").open(newline="", encoding="utf-8") as f:
        assert list(csv.DictReader(f)) == rows, "fab/mouser_bom.csv is stale: run build.sh"


def test_gerber_zip_complete():
    import zipfile
    import fab
    with zipfile.ZipFile(HERE / "fab" / "led-board-gerbers.zip") as z:
        names = set(z.namelist())
    assert names == {f"led-board-{n}" for n in fab.LAYER_FILES + fab.DRILL_FILES}


def scad_num(name):
    return float(re.search(rf"^{name}\s*=\s*(-?[\d.]+)", SCAD.read_text(), re.M).group(1))


def test_case_matches_board():
    """camera.scad's copies of the board's sizes and positions agree with board.py (scad x = -KiCad X)."""
    assert sorted(scad_list("peg_x")) == sorted(-x for x in B.PEG_X)
    assert B.PEG_HOLE - scad_num("peg_d") >= 0.2
    assert scad_num("ind_x") == -B.IND_X
    assert scad_num("btn_x") == -B.SW_ACT_X
    assert (scad_num("ledb_w"), scad_num("ledb_h")) == (B.BOARD_W, B.BOARD_H)
    # the renders' SOT-89 ghosts (KiCad doesn't mesh that package) stand where Q1 and Q3 are placed
    assert scad_list("sot89_q") == (*B.PLACE["Q1"], *B.PLACE["Q3"])
    assert (scad_num("sw_act_h"), scad_num("sw_act_proud"), scad_num("sw_travel")) == \
        (B.SW_ACT_H, B.SW_ACT_PROUD, B.SW_TRAVEL)
