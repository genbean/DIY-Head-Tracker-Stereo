"""IR LED and power board: the single source for its circuit, parts and layout.

gen_sch.py and gen_pcb.py build the KiCad schematic and board from this module; fab.py makes the Gerbers
for JLCPCB (bare board) and the Mouser BOM for hand assembly; the tests check the maths and the topology.
Pure Python: no KiCad import here.

Circuit (the schematic is led-board.pdf):
  - USB in (J2) -> VBUS. A 74LVC1G74 flip-flop (U1), clocked by the debounced, Schmitt-buffered button
    (SW1, U2), toggles a P-MOSFET (Q5) that switches VBUS onto CAM_5V. A power-on RC on /CLR keeps it off
    at plug-in. Only the latch lives on VBUS.
  - CAM_5V feeds the camera (J3, with D+/D- passed straight through from J2), the two IR LED strings and
    the green indicator (D5), so the indicator is lit exactly when the camera has power.
  - A USBLC6-2SC6 (U3) clamps static discharge on D+ and D- (each runs through the chip, pin to pin) to
    GND, with its VBUS pin on CAM_5V, so the always-on rail still feeds only the latch.
  - Each IR string: CAM_5V -> LED -> LED -> pass NPN, held at I = VBE / Rsense by a sense NPN. The one
    sense resistor sets the current: 10 ohm (as delivered) 60 mA; swap it for 15 ohm (40 mA) or 6.8 ohm
    (88 mA).
"""
from dataclasses import dataclass

# ---- current-sink and switch maths ----
VBE = 0.6            # sense transistor's base-emitter voltage at its operating point
VF_MAX = 1.8         # TSHG6400 at 100 mA, maximum
VF_MIN = 1.3         # low-current, low-spread LED (for the pass transistor's worst-case heat)
VCE_SAT_MIN = 0.3    # pass transistor's least Vce to stay in regulation
USB_MIN = 4.75
USB_MAX = 5.25
RDS_ON = 0.1         # DMG2305UX at Vgs = -4.5 V: 52 mOhm typical, with margin
CAM_I_MAX = 0.35     # camera's assumed worst-case draw until measured

E24 = {round(m * 10 ** k, 6) for k in range(0, 7) for m in (
    1.0, 1.1, 1.2, 1.3, 1.5, 1.6, 1.8, 2.0, 2.2, 2.4, 2.7, 3.0, 3.3, 3.6, 3.9, 4.3, 4.7, 5.1, 5.6, 6.2, 6.8, 7.5,
    8.2, 9.1)}
SENSE_OHMS = {40: 15.0, 60: 10.0, 90: 6.8}   # R3/R4, by setting (mA); 60 as delivered

# ---- geometry shared with hardware/mount/camera.scad ----
# The camera's lens bezels (0.69" across, 2.370" apart) slide forward past the board's ends as the camera
# goes into the pod, so the board stops 0.5 mm short of them: 2 * (30.099 - 8.763 - 0.5) = 41.67 mm.
# The first boards were 46 mm wide, with copper too near their ends to trim; README.md says how to fit one.
BOARD_W = 41.6
BOARD_H = 16.0
LED_X = (-17, -7, 7, 17)     # camera.scad led_x: D1..D4
IND_X = 0                    # green indicator, between the middle IR LEDs
PEG_X = (-12, 12)            # camera.scad peg_x
PEG_HOLE = 2.3

# SW1, Alps SKRTLAE010 side-push switch (KiCad Button_Switch_SMD:SW_Push_1P1T-MP_NO_Horizontal_Alps_SKRTLAE010)
SW_ACT_X = 0.0       # actuator centre along the board (KiCad X); the button sits over the board's centre
SW_ACT_H = 1.75      # actuator centre above the board's back face (half the 3.5 mm body height)
SW_ACT_PROUD = 0.29  # actuator face beyond the board's top edge. The body's front sits 0.54 mm inside the
                     # edge; its mounting pads are trimmed (PAD_TRIM) to keep 0.3 mm of copper to the edge.
SW_TRAVEL = 0.25     # actuator travel to operate (SKRT datasheet)


def sense_ohms(setting: int) -> float:
    """Sense resistance for a setting of 40, 60 or 90 (mA): the value fitted as R3/R4."""
    return SENSE_OHMS[setting]


def string_current(setting: int) -> float:
    """Amps through one IR LED string."""
    return VBE / sense_ohms(setting)


def switch_drop(setting: int) -> float:
    """Volts lost across the power MOSFET with the camera and both strings on."""
    return RDS_ON * (CAM_I_MAX + 2 * string_current(setting))


def headroom(vusb: float, vf: float, setting: int) -> float:
    """Volts the pass transistor has above its least Vce; >= 0 means the string still regulates."""
    return vusb - switch_drop(setting) - 2 * vf - VBE - VCE_SAT_MIN


def pass_power(vusb: float, vf: float, setting: int) -> float:
    """Watts in one pass transistor (worst case: ignores the switch's drop)."""
    return (vusb - 2 * vf - VBE) * string_current(setting)


@dataclass
class Part:
    ref: str
    value: str
    footprint: str
    mpn: str | None           # manufacturer's part number (None: user-supplied or copper only)
    mouser: str | None        # Mouser part number
    side: str                 # "front" (wall side) or "back" (camera side)
    x: float = 0.0            # KiCad board mm, origin at the board's centre on the optical axis
    y: float = 0.0
    rot: float = 0.0
    ohms: float | None = None
    farads: float | None = None
    dnp: bool = False         # not fitted as delivered (still bought, so it can be fitted later)


R0805 = "Resistor_SMD:R_0805_2012Metric_Pad1.20x1.40mm_HandSolder"
C0805 = "Capacitor_SMD:C_0805_2012Metric_Pad1.18x1.45mm_HandSolder"
SOT23 = "Package_TO_SOT_SMD:SOT-23"
SOT89 = "Package_TO_SOT_SMD:SOT-89-3"
SOT23_6 = "Package_TO_SOT_SMD:SOT-23-6"
LED5 = "LED_THT:LED_D5.0mm"
LED3 = "LED_THT:LED_D3.0mm"
HDR4 = "Connector_PinHeader_2.54mm:PinHeader_1x04_P2.54mm_Vertical"

# Yageo RC0805FR-07 thick-film 1% resistors, by value code
_RES = {6.8: "6R8", 10.0: "10R", 15.0: "15R", 1e3: "1K", 1.5e3: "1K5", 10e3: "10K", 100e3: "100K"}


def _r(ref, ohms, label, dnp=False):
    code = _RES[ohms]
    return Part(ref, label, R0805, f"RC0805FR-07{code}L", f"603-RC0805FR-07{code}L", "back", ohms=ohms, dnp=dnp)


def _c(ref, farads, label, mpn, mouser):
    return Part(ref, label, C0805, mpn, mouser, "back", farads=farads)


def _c100n(ref):
    return _c(ref, 100e-9, "100n", "CL21B104KBCNNNC", "187-CL21B104KBCNNNC")


# Hand assembly. Mouser stock checked 2026-12-10, every part in stock:
#   74LVC1G74DP,125 456; SN74LVC1G17DBVR 2,041; DMG2305UX-13 2,959; BCX56-16 120k; MMBT3904LT1G 206k;
#   SKRTLAE010 72; LTL-4231N 33k; Yageo RC0805FR-07 resistors 33k+; GRM21BR61E106KA73L 3.3M;
#   CL21B104KBCNNNC 19k; C0805C105K3RACTU 504k; USBLC6-2SC6 about 180k per a stock aggregator.
#   RC0805FR-0710RL (the fitted 10 ohm) about 300k per a stock
#   aggregator; the optional 15 ohm and 6.8 ohm swaps (fab/mouser_bom.csv) were not checked.
# The IR LEDs (D1-D4, Vishay TSHG6400) are bought separately, so they are not on the Mouser BOM.
PARTS: list[Part] = [
    # IR LEDs (the user's) and the green indicator
    Part("D1", "TSHG6400", LED5, None, None, "front"),
    Part("D2", "TSHG6400", LED5, None, None, "front"),
    Part("D3", "TSHG6400", LED5, None, None, "front"),
    Part("D4", "TSHG6400", LED5, None, None, "front"),
    Part("D5", "Green 3mm", LED3, "LTL-4231N", "859-LTL-4231N", "front"),
    # IR current sinks: BCX56 pass (SOT-89, 500 mW), MMBT3904 sense
    Part("Q1", "BCX56-16", SOT89, "BCX56-16", "637-BCX56-16", "back"),
    Part("Q2", "MMBT3904", SOT23, "MMBT3904LT1G", "863-MMBT3904LT1G", "back"),
    Part("Q3", "BCX56-16", SOT89, "BCX56-16", "637-BCX56-16", "back"),
    Part("Q4", "MMBT3904", SOT23, "MMBT3904LT1G", "863-MMBT3904LT1G", "back"),
    _r("R1", 1e3, "1k"),
    _r("R2", 1e3, "1k"),
    _r("R3", SENSE_OHMS[60], "10"),
    _r("R4", SENSE_OHMS[60], "10"),
    # power switch and latch
    Part("Q5", "DMG2305UX", SOT23, "DMG2305UX-13", "621-DMG2305UX-13", "back"),
    _r("R10", 10e3, "10k"),
    _r("R12", 100e3, "100k"),
    _r("R13", 100e3, "100k"),
    _r("R14", 1.5e3, "1.5k"),
    _c("C1", 10e-6, "10u", "GRM21BR61E106KA73L", "81-GRM21BR61E106KA3L"),
    _c100n("C2"),
    _c100n("C3"),
    _c100n("C4"),
    _c100n("C5"),
    _c("C6", 1e-6, "1u", "C0805C105K3RACTU", "80-C0805C105K3R"),
    Part("U1", "74LVC1G74", "Package_SO:TSSOP-8_3x3mm_P0.65mm", "74LVC1G74DP,125", "771-LVC1GDP125", "back"),
    Part("U2", "74LVC1G17", "Package_TO_SOT_SMD:SOT-23-5", "SN74LVC1G17DBVR", "595-SN74LVC1G17DBVR", "back"),
    # USB ESD protection: 1, 6 I/O1; 3, 4 I/O2; 2 GND; 5 VBUS (each I/O pair joined inside the chip)
    Part("U3", "USBLC6-2SC6", SOT23_6, "USBLC6-2SC6", "511-USBLC6-2SC6", "back"),
    Part("SW1", "SKRTLAE010", "Button_Switch_SMD:SW_Push_1P1T-MP_NO_Horizontal_Alps_SKRTLAE010",
         "SKRTLAE010", "688-SKRTLA", "back"),
    # wires: USB cable in, flat cable to the camera
    Part("J2", "USB IN", HDR4, None, None, "back"),
    Part("J3", "TO CAMERA", HDR4, None, None, "back"),
]


def _nets(*conns: tuple[str, str, str]) -> dict[str, list[tuple[str, str]]]:
    nets: dict[str, list[tuple[str, str]]] = {}
    for net, ref, pad in conns:
        nets.setdefault(net, []).append((ref, pad))
    return nets


def _string(n: int, da: str, db: str, qp: str, qs: str, rb: str, rs: str):
    """One IR string's connections: CAM_5V -> da -> db -> pass NPN. Pass NPN, SOT-89: 1 B, 2 C (tab), 3 E.
    Sense NPN, SOT-23: 1 B, 2 E, 3 C. LED pads: 1 K, 2 A.
    The base resistor hangs off the string's middle node, which keeps it beside the driver: about 3.4 V
    there gives ~2 mA of base drive, plenty for 90 mA, and adds only that to the first LED."""
    return [
        ("CAM_5V", da, "2"), (f"LED_MID{n}", da, "1"), (f"LED_MID{n}", db, "2"), (f"PASS_C{n}", db, "1"),
        (f"PASS_B{n}", qp, "1"), (f"PASS_C{n}", qp, "2"), (f"SENSE{n}", qp, "3"),
        (f"LED_MID{n}", rb, "1"), (f"PASS_B{n}", rb, "2"),
        (f"PASS_B{n}", qs, "3"), (f"SENSE{n}", qs, "1"), ("GND", qs, "2"),
        (f"SENSE{n}", rs, "1"), ("GND", rs, "2"),
    ]


NETS = _nets(
    # USB in and pass-through to the camera (pads 1 5V, 2 D-, 3 D+, 4 GND)
    ("VBUS", "J2", "1"), ("USB_DM", "J2", "2"), ("USB_DP", "J2", "3"), ("GND", "J2", "4"),
    ("CAM_5V", "J3", "1"), ("USB_DM", "J3", "2"), ("USB_DP", "J3", "3"), ("GND", "J3", "4"),
    ("VBUS", "C1", "1"), ("GND", "C1", "2"),
    # ESD protection: D- through I/O1 (6 -> 1), D+ through I/O2 (4 -> 3)
    ("USB_DM", "U3", "6"), ("USB_DM", "U3", "1"), ("USB_DP", "U3", "4"), ("USB_DP", "U3", "3"),
    ("GND", "U3", "2"), ("CAM_5V", "U3", "5"),
    # power switch: P-MOSFET (SOT-23: 1 G, 2 S, 3 D) driven from the latch's /Q (0-5 V on VBUS) through
    # R10, with C2 to VBUS for soft start. /Q high (cleared at plug-in) holds the gate at VBUS: off.
    ("GATE", "Q5", "1"), ("VBUS", "Q5", "2"), ("CAM_5V", "Q5", "3"),
    ("GATE", "C2", "1"), ("VBUS", "C2", "2"),
    ("LATCH_QN", "R10", "1"), ("GATE", "R10", "2"),
    # latch: 74LVC1G74 (1 CLK, 2 D, 3 /Q, 4 GND, 5 Q, 6 /CLR, 7 /PRE, 8 VCC), D = /Q toggles
    ("CLK", "U1", "1"), ("LATCH_QN", "U1", "2"), ("LATCH_QN", "U1", "3"), ("GND", "U1", "4"),
    ("CLR_N", "U1", "6"), ("VBUS", "U1", "7"), ("VBUS", "U1", "8"),
    ("VBUS", "C3", "1"), ("GND", "C3", "2"),
    # button debounce and Schmitt buffer: 74LVC1G17 (1 NC, 2 A, 3 GND, 4 Y, 5 VCC)
    ("BTN", "SW1", "1"), ("GND", "SW1", "2"),
    ("BTN", "R12", "1"), ("VBUS", "R12", "2"),
    ("BTN", "C4", "1"), ("GND", "C4", "2"),
    ("BTN", "U2", "2"), ("GND", "U2", "3"), ("CLK", "U2", "4"), ("VBUS", "U2", "5"),
    ("VBUS", "C5", "1"), ("GND", "C5", "2"),
    # power-on clear: holds Q low (camera off) until well after the debounce node has settled
    ("CLR_N", "R13", "1"), ("VBUS", "R13", "2"),
    ("CLR_N", "C6", "1"), ("GND", "C6", "2"),
    # indicator: lit from the camera's own rail
    ("CAM_5V", "D5", "2"), ("IND_K", "D5", "1"), ("IND_K", "R14", "1"), ("GND", "R14", "2"),
    # each string starts at its inner LED, so it ends at an outer LED beside its driver parts
    *_string(1, "D2", "D1", "Q1", "Q2", "R1", "R3"),
    *_string(2, "D3", "D4", "Q3", "Q4", "R2", "R4"),
)

_BY_REF = {p.ref: p for p in PARTS}


def sym_uuid(ref: str) -> str:
    """The schematic symbol's UUID, also the board footprint's path, so the two stay linked."""
    import uuid
    return str(uuid.uuid5(uuid.NAMESPACE_URL, f"diy-head-tracker/led-board/{ref}"))


def rc(r_ref: str, c_ref: str) -> float:
    """Time constant (s) of a resistor and capacitor from PARTS."""
    return _BY_REF[r_ref].ohms * _BY_REF[c_ref].farads


# ---- layout ----
# KiCad board mm, viewed from the front (wall side): origin at the board's centre on the optical axis,
# X = -(camera.scad x), Y = -(camera.scad z - axis), so +Y is down. Back-side parts are mirrored in X.

# Pad centres in each footprint's own frame (KiCad 9 libraries), in KiCad's pad order.
PAD_TABLE: dict[str, dict[str, list[tuple[float, float]]]] = {
    LED5: {"1": [(0.0, 0.0)], "2": [(2.54, 0.0)]},
    LED3: {"1": [(0.0, 0.0)], "2": [(2.54, 0.0)]},
    SOT23: {"1": [(-0.9375, -0.95)], "2": [(-0.9375, 0.95)], "3": [(0.9375, 0.0)]},
    SOT89: {"1": [(-1.95, -1.5)], "2": [(-1.8625, 0.0)], "3": [(-1.95, 1.5)]},
    R0805: {"1": [(-1.0, 0.0)], "2": [(1.0, 0.0)]},
    C0805: {"1": [(-1.0375, 0.0)], "2": [(1.0375, 0.0)]},
    HDR4: {str(i + 1): [(0.0, 2.54 * i)] for i in range(4)},
    "Package_SO:TSSOP-8_3x3mm_P0.65mm": {
        "1": [(-2.15, -0.975)], "2": [(-2.15, -0.325)], "3": [(-2.15, 0.325)], "4": [(-2.15, 0.975)],
        "5": [(2.15, 0.975)], "6": [(2.15, 0.325)], "7": [(2.15, -0.325)], "8": [(2.15, -0.975)]},
    "Package_TO_SOT_SMD:SOT-23-5": {
        "1": [(-1.1375, -0.95)], "2": [(-1.1375, 0.0)], "3": [(-1.1375, 0.95)],
        "4": [(1.1375, 0.95)], "5": [(1.1375, -0.95)]},
    SOT23_6: {
        "1": [(-1.1375, -0.95)], "2": [(-1.1375, 0.0)], "3": [(-1.1375, 0.95)],
        "4": [(1.1375, 0.95)], "5": [(1.1375, 0.0)], "6": [(1.1375, -0.95)]},
    "Button_Switch_SMD:SW_Push_1P1T-MP_NO_Horizontal_Alps_SKRTLAE010": {
        "": [(-2.12, 0.0), (2.12, 0.0)],                  # locating holes (NPTH)
        "1": [(-1.23, -0.9), (1.23, -0.9)], "2": [(0.0, -0.9)], "MP": [(-1.85, 1.05), (1.85, 1.05)]},
}


def to_board(x: float, y: float, rot: float, back: bool, dx: float, dy: float) -> tuple[float, float]:
    """A footprint-frame point (dx, dy) on the board, for a footprint at (x, y) rotated rot degrees
    (KiCad: counter-clockwise on screen) and, on the back, mirrored in X."""
    import math
    a = math.radians(rot)
    rx = dx * math.cos(a) + dy * math.sin(a)
    ry = -dx * math.sin(a) + dy * math.cos(a)
    return (round(x + (-rx if back else rx), 4), round(y + ry, 4))


def pad_at(ref: str, num: str, i: int = 0) -> tuple[float, float]:
    """Board position of pad num of part ref (i picks among pads sharing a number, as SW1's)."""
    p = _BY_REF[ref]
    dx, dy = PAD_TABLE[p.footprint][num][i]
    return to_board(p.x, p.y, p.rot, p.side == "back", dx, dy)


# (x, y, rotation) of each part's footprint origin. An LED's origin is its pad 1 (cathode).
# Regions of the back: string 1 top right, string 2 bottom left, the latch top left, the power switch
# right of the button, the USB pair and the camera's rail along the bottom middle.
PLACE: dict[str, tuple[float, float, float]] = {
    # front: IR LEDs centred on camera.scad led_x (D1 turned round so string 1 ends beside its driver)
    "D1": (-LED_X[0] + 1.27, 0.0, 180), "D2": (-LED_X[1] - 1.27, 0.0, 0),
    "D3": (-LED_X[2] - 1.27, 0.0, 0), "D4": (-LED_X[3] - 1.27, 0.0, 0),
    "D5": (IND_X - 1.27, 0.0, 0),
    # wire pads along the bottom edge: J2 (USB in) on the left, pads 1..4 to +X; J3 (camera) on the right,
    # pads 1..4 to -X, so D+/D- nest without crossing
    "J2": (-10.16, 6.7, 270), "J3": (10.16, 6.7, 90),
    # button on the top edge, actuator up (-Y)
    "SW1": (SW_ACT_X, -BOARD_H / 2 + 1.75, 180),
    # power switch, right of the button: drain straight down onto D2's anode (CAM_5V)
    "Q5": (8.27, -3.6, 270), "C2": (8.27, -6.7, 180), "R10": (5.3, -4.0, 90),
    # latch: the two gates left of the button, their parts in two rows to the left (R13 a little high, so
    # its reference fits between it and D4's pads)
    "U1": (-7.3, -2.3, 0), "U2": (-5.3, -6.0, 0),
    "C5": (-9.35, -6.55, 0), "R12": (-13.3, -6.55, 180), "C4": (-17.3, -6.55, 0),
    "C3": (-12.25, -3.0, 0), "R13": (-16.15, -3.15, 0), "C6": (-19.6, -2.8, 90),
    "C1": (-6.6, 2.2, 0), "R14": (-0.3, 2.9, 270),
    # ESD protector between the USB pair's arches, right of R14: D- through its top row, D+ its bottom
    "U3": (4.6, 2.45, 0),
    # string 1 (top right): pass transistor's tab over D1's cathode; R3 a little low, so Q2's reference
    # fits above it
    # (Q1 and Q3 sit 0.35 and 1.4 mm in from where they were on the 46 mm board; Q2 and R2 stand upright
    # to make room for them)
    "Q1": (18.5, -4.3, 270), "Q2": (13.98, -6.0, 90), "R1": (11.2, -5.5, 90), "R3": (14.0, -2.6, 0),
    # string 2 (bottom left)
    "Q3": (-18.5, 4.25, 90), "Q4": (-13.9, 6.2, 0), "R2": (-14.9, 2.55, 270), "R4": (-11.6, 3.1, 180),
}
for _ref, (_x, _y, _r) in PLACE.items():
    _BY_REF[_ref].x, _BY_REF[_ref].y, _BY_REF[_ref].rot = _x, _y, _r

# Pads trimmed from KiCad's land pattern, mm off each side in board terms: (ref, num): (outer, top, bottom).
# "outer" is the side away from the footprint's centre in X. SW1's locating holes sit 0.075 mm from pad 1
# and 0.15 mm from the mounting pads; JLCPCB's standard process wants 0.2 mm of copper clear of a hole,
# and 0.3 mm clear of the board edge.
PAD_TRIM = {("SW1", "1"): (0.13, 0.0, 0.0), ("SW1", "MP"): (0.0, 0.06, 0.06)}
# Pins left unconnected on purpose, by (ref, pad): their symbol pin names
NC_PINS = {("U1", "5"): "Q", ("U2", "1"): "NC"}

P = pad_at
_W_PWR = 0.5         # VBUS, CAM_5V, string currents
_W_LED = 0.4
_W_SIG = 0.25
_W_USB = 0.3         # D+/D-: 0.3 mm wide, 0.2 mm apart

# Tracks: (net, layer, width mm, points); vias: (net, x, y).
TRACKS: list[tuple[str, str, float, list[tuple[float, float]]]] = [
    # USB pair on the back, nested arches over the GND pads, each running through the ESD protector
    # (pin to pin under its body); its GND and CAM_5V pins, between the arches, drop to vias
    ("USB_DM", "B.Cu", _W_USB, [P("J2", "2"), (-7.62, 4.95), (1.6, 4.95), (1.6, 1.5), P("U3", "6"),
                                P("U3", "1"), (7.8, 1.5), (7.8, 6.0), P("J3", "2")]),
    ("USB_DP", "B.Cu", _W_USB, [P("J2", "3"), (-5.08, 5.45), (2.3, 5.45), (2.3, 3.4), P("U3", "4"),
                                P("U3", "3"), (5.7375, 5.45), (5.08, 6.1), P("J3", "3")]),
    ("CAM_5V", "B.Cu", _W_SIG, [P("U3", "5"), (2.3, 2.45)]),
    ("GND", "B.Cu", _W_SIG, [P("U3", "2"), (7.0, 2.45), (7.0, 3.25)]),
    # VBUS: J2 -> C1 -> up between D3 and D5 -> via -> front, along under the latch to the power switch
    ("VBUS", "B.Cu", _W_PWR, [P("J2", "1"), (-9.0, 3.6), (-6.4, 3.6), (-5.5625, 2.9), P("C1", "1"),
                              (-4.3, 2.2), (-3.5, 1.4), (-3.5, -1.2)]),
    ("VBUS", "F.Cu", _W_PWR, [(-3.5, -1.2), (-3.5, -4.6)]),
    ("VBUS", "F.Cu", _W_PWR, [(-17.15, -4.6), (-3.5, -4.6)]),
    ("VBUS", "F.Cu", _W_PWR, [(-3.5, -4.25), (10.0, -4.25), (10.0, -3.4)]),
    ("VBUS", "B.Cu", _W_SIG, [(-9.6, -4.6), P("U1", "8"), P("U1", "7")]),
    ("VBUS", "B.Cu", _W_SIG, [(-9.45, -3.0), P("C3", "1")]),
    ("VBUS", "B.Cu", _W_SIG, [(-9.6, -4.6), (-8.3125, -5.9), P("C5", "1"), P("U2", "5")]),
    ("VBUS", "B.Cu", _W_SIG, [(-12.3, -4.6), P("R12", "2")]),
    ("VBUS", "B.Cu", _W_SIG, [(-17.15, -4.6), P("R13", "2")]),
    ("VBUS", "B.Cu", _W_PWR, [(10.0, -3.4), P("Q5", "2"), P("C2", "2")]),
    # power switch
    ("GATE", "B.Cu", _W_SIG, [P("R10", "2"), P("Q5", "1"), P("C2", "1")]),
    ("CAM_5V", "B.Cu", _W_PWR, [P("Q5", "3"), P("D2", "2")]),
    ("LED_MID1", "B.Cu", _W_SIG, [P("R1", "1"), (11.2, -3.0)]),
    ("LED_MID1", "F.Cu", _W_SIG, [(11.2, -3.0), (11.2, -1.9)]),
    # camera rail on the front: J3 and the three LED anodes it feeds
    ("CAM_5V", "F.Cu", 0.6, [P("J3", "1"), (10.16, 2.2), (-5.73, 2.2), P("D3", "2")]),
    ("CAM_5V", "F.Cu", 0.6, [P("D2", "2"), (8.27, 2.2)]),
    ("CAM_5V", "F.Cu", _W_LED, [P("D5", "2"), (1.27, 2.2)]),
    # latch
    ("BTN", "B.Cu", _W_SIG, [P("U2", "2"), (-3.0, -6.0), (-2.95, -4.9), (-1.225, -4.9), (-1.225, -5.35)]),
    ("BTN", "B.Cu", _W_SIG, [P("R12", "1"), P("C4", "1")]),
    ("BTN", "B.Cu", _W_SIG, [(-15.28, -6.55), (-15.28, -5.5)]),
    ("BTN", "F.Cu", _W_SIG, [(-15.28, -5.5), (-2.95, -5.5), (-2.55, -5.1), (2.3, -5.1)]),
    # SW1's second pad 1 (joined to the first inside the switch, wired too so the netlist matches)
    ("BTN", "B.Cu", _W_SIG, [P("SW1", "1", 1), (2.3, -5.1)]),
    ("CLK", "B.Cu", _W_SIG, [P("U2", "4"), (-5.6, -4.2), P("U1", "1")]),
    ("CLR_N", "B.Cu", _W_SIG, [P("U1", "6"), (-10.3, -1.975), (-10.6, -1.65), (-19.6, -1.65),
                               P("C6", "1")]),
    ("CLR_N", "B.Cu", _W_SIG, [(-15.15, -1.65), P("R13", "1")]),
    ("LATCH_QN", "B.Cu", _W_SIG, [P("U1", "2"), (-4.4, -2.625), (-4.4, -1.975), P("U1", "3")]),
    ("LATCH_QN", "B.Cu", _W_SIG, [(-4.4, -2.3), (4.6, -2.3), P("R10", "1")]),
    ("GND", "B.Cu", _W_SIG, [P("U1", "4"), (-4.4, -0.9)]),
    ("GND", "B.Cu", _W_SIG, [P("SW1", "2"), (0.0, -3.4)]),
    # indicator
    ("IND_K", "B.Cu", _W_SIG, [P("D5", "1"), P("R14", "1")]),
    ("GND", "B.Cu", _W_SIG, [P("R14", "2"), (0.9, 3.9)]),
    # string 1: D2 -> D1 on the front, driver top right
    ("LED_MID1", "F.Cu", _W_LED, [P("D2", "1"), (5.73, -1.9), (15.73, -1.9), P("D1", "2")]),
    ("PASS_C1", "B.Cu", _W_PWR, [(18.5, -2.8), P("D1", "1")]),
    ("PASS_B1", "B.Cu", _W_SIG, [P("R1", "2"), (11.95, -6.25), (13.98, -6.25), P("Q1", "1")]),
    ("PASS_B1", "B.Cu", _W_SIG, [(13.98, -6.25), P("Q2", "3")]),
    ("SENSE1", "B.Cu", _W_SIG, [P("Q2", "1"), P("R3", "1"), (16.55, -3.0)]),
    # over to the front and back again, round Q1's tab, then up the strip between the tab and the edge
    ("SENSE1", "F.Cu", _W_SIG, [(16.55, -3.0), (20.0, -3.0)]),
    ("SENSE1", "B.Cu", _W_SIG, [(20.0, -3.0), P("Q1", "3")]),
    ("GND", "B.Cu", _W_SIG, [P("Q2", "2"), P("R3", "2")]),
    ("GND", "B.Cu", _W_SIG, [P("R3", "2"), (12.3, -3.0)]),
    # string 2: D3 -> D4 on the back, driver bottom left
    ("LED_MID2", "B.Cu", _W_LED, [P("D3", "1"), (-9.3, 1.85), (-15.73, 1.85), P("D4", "2")]),
    ("LED_MID2", "B.Cu", _W_LED, [(-14.9, 1.85), P("R2", "1")]),
    ("PASS_C2", "B.Cu", _W_PWR, [(-18.5, 2.5), P("D4", "1")]),
    ("PASS_B2", "B.Cu", _W_SIG, [P("R2", "2"), (-14.9, 6.2), P("Q3", "1")]),
    ("SENSE2", "B.Cu", _W_SIG, [P("Q4", "1"), (-12.6, 4.4), P("R4", "1")]),
    ("SENSE2", "F.Cu", _W_SIG, [(-12.6, 4.4), (-20.0, 4.4)]),
    ("SENSE2", "B.Cu", _W_SIG, [(-20.0, 4.4), P("Q3", "3")]),
    ("GND", "B.Cu", _W_SIG, [P("Q4", "2"), (-11.95, 7.35)]),
    ("GND", "B.Cu", _W_SIG, [P("R4", "2"), (-9.7, 2.75)]),
]
# Silkscreen text: (text, x, y, back, size mm, rotation). Pin names on both sides of the wire pads, a
# "K" by every LED's cathode on both sides (bar D3's back, which U1 would hide; D2's back K sits above
# its pad, clear of U3). Two-character pin names
# ("0V" is ground) so 1.0 mm text stays apart on the 2.54 mm pitch.
_PIN_NAMES = ("5V", "D-", "D+", "0V")
SILK: list[tuple[str, float, float, bool, float, float]] = [
    ("USB IN", -6.35, 3.86, False, 1.0, 0), ("TO CAMERA", 6.35, 3.86, False, 1.0, 0),
    *[(name, P(j, str(i + 1))[0], 5.18 if not back else 4.5, back, 1.0, 0)
      for j in ("J2", "J3") for i, name in enumerate(_PIN_NAMES) for back in (False, True)],
    *[("K", P(d, "1")[0], -3.7, False, 1.0, 0) for d in ("D1", "D2", "D3", "D4")],
    ("K", P("D5", "1")[0], -2.8, False, 1.0, 0),
    ("K", P("D1", "1")[0], 1.6, True, 1.0, 0), ("K", P("D2", "1")[0], -1.6, True, 1.0, 0),
    ("K", P("D4", "1")[0], 1.6, True, 1.0, 0),
    ("K", P("D5", "1")[0], -1.6, True, 1.0, 0),
    # title along the front's top edge, either side of the button's locating holes
    ("STEREO HEAD TRACKER", -11.85, -6.9, False, 1.0, 0), ("IR LED BOARD", 12.6, -6.9, False, 1.0, 0),
]

# Reference designators on the silkscreen, 1.0 mm text on the part's own side: ref: (x, y, rotation), the
# text's centre in board mm. Each sits in a free spot nearest its own part (found by a search over the
# board, then fixed here so a layout change can't move them unseen); the LEDs' read "Dn K" across the
# front. J2 and J3 go without: their "USB IN" / "TO CAMERA" and pin names say more. gen_pcb.py drops
# any part outline under a reference, and DRC checks them against pads, holes and other text.
REF_TEXT: dict[str, tuple[float, float, float]] = {
    # front: the LEDs
    "D1": (16.3, -3.55, 0), "D2": (3.75, -3.55, 0), "D3": (-10.7, -3.55, 0), "D4": (-16.4, -3.55, 0),
    "D5": (-2.2, 2.6, 0),
    # back, string 1 and the power switch
    "Q1": (18.5, -1.6, 0), "Q2": (15.6, -6.85, 0), "R1": (11.4, -2.6, 90), "R3": (13.95, -0.7, 90),
    "Q5": (9.97, -1.7, 90), "C2": (5.27, -7.1, 0), "R10": (3.8, -4.7, 90), "SW1": (2.3, -3.09, 90),
    # back, the latch
    "U1": (-3.5, -0.3, 0), "U2": (-3.2, -3.8, 0), "C3": (-11.15, -4.5, 0), "C4": (-16.6, -4.9, 0),
    "C5": (-8.75, -5.05, 0), "C6": (-19.6, -5.2, 0), "R12": (-14.1, -5.05, 0), "R13": (-16.65, -1.65, 0),
    # back, USB, indicator and string 2
    "C1": (-3.6, 3.1, 0), "U3": (3.5, 0.35, 0), "R14": (-2.8, 1.7, 0),
    "Q3": (-19.9, -0.2, 90), "Q4": (-15.45, 5.0, 0), "R2": (-14.0, -0.15, 90), "R4": (-10.1, 1.1, 90),
}

VIAS: list[tuple[str, float, float]] = [
    ("VBUS", -3.5, -1.2), ("VBUS", 10.0, -3.4), ("VBUS", -9.6, -4.6), ("VBUS", -12.3, -4.6),
    ("VBUS", -17.15, -4.6),
    ("BTN", -15.28, -5.5), ("BTN", -2.95, -5.5), ("BTN", 2.3, -5.1), ("LED_MID1", 11.2, -3.0),
    ("SENSE1", 16.55, -3.0), ("SENSE1", 20.0, -3.0),
    ("SENSE2", -12.6, 4.4), ("SENSE2", -20.0, 4.4),
    ("GND", -4.4, -0.9), ("GND", 0.0, -3.4), ("GND", 0.9, 3.9), ("GND", 12.3, -3.0),
    ("GND", -11.95, 7.35), ("GND", -9.7, 2.75),
    ("CAM_5V", 2.3, 2.45), ("GND", 7.0, 3.25),      # U3's, onto the front's camera rail and GND pour
    # the latch capacitors' patches of back pour (C3, C4 and C6's, and C5's), which the VBUS and BTN
    # tracks fence off: down to the front pour, above where VBUS and BTN cross it
    ("GND", -19.3, -5.5), ("GND", -11.15, -6.9),
    # stitching vias placed by hand in KiCad, in the back pour between string 2's parts and D3/D4. The
    # first two moved for the 41.6 mm board, from (-18.0, 2.2) and (-14.1, 1.1), which Q3 and R2 now cover.
    ("GND", -20.0, 1.3), ("GND", -13.6, 1.1), ("GND", -10.2, 1.06066),
]
