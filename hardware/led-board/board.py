"""IR LED and power board: the single source for its circuit, parts and layout.

gen_sch.py and gen_pcb.py build the KiCad schematic and board from this module; fab.py makes the Gerbers
for JLCPCB (bare board) and the Mouser BOM for hand assembly; the tests check the maths and the topology.
Pure Python: no KiCad import here.

Circuit (see docs/superpowers/specs/2026-12-09-led-board-design.md):
  - USB in (J2) -> VBUS. A 74LVC1G74 flip-flop (U1), clocked by the debounced, Schmitt-buffered button
    (SW1, U2), toggles a P-MOSFET (Q5) that switches VBUS onto CAM_5V. A power-on RC on /CLR keeps it off
    at plug-in. Only the latch lives on VBUS.
  - CAM_5V feeds the camera (J3, with D+/D- passed straight through from J2), the two IR LED strings and
    the green indicator (D5), so the indicator is lit exactly when the camera has power.
  - Each IR string: CAM_5V -> LED -> LED -> pass NPN, held at I = VBE / Rsense by a sense NPN. Solder
    jumpers add parallel sense resistors: about 40 / 60 (as delivered) / 90 mA.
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

R_BASE = 15.0        # always fitted: 40 mA
R_60 = 33.0          # through JP1/JP2 (bridged as delivered): 60 mA
R_90 = 22.0          # through JP3/JP4 (open as delivered): 90 mA with both

# ---- geometry shared with hardware/camera/camera.scad ----
BOARD_W = 46.0
BOARD_H = 16.0
LED_X = (-17, -7, 7, 17)     # camera.scad led_x: D1..D4
IND_X = 0                    # green indicator, between the middle IR LEDs
PEG_X = (-12, 12)            # camera.scad peg_x
PEG_HOLE = 2.3

# SW1, Alps SKRTLAE010 side-push switch (KiCad Button_Switch_SMD:SW_Push_1P1T-MP_NO_Horizontal_Alps_SKRTLAE010)
SW_ACT_X = 0.0       # actuator centre along the board (KiCad X); the button sits over the board's centre
SW_ACT_H = 1.75      # actuator centre above the board's back face (half the 3.5 mm body height)
SW_ACT_PROUD = 0.83  # actuator face beyond the switch body's front, which sits on the board's top edge
SW_TRAVEL = 0.25     # actuator travel to operate (SKRT datasheet)


def _par(*rs: float) -> float:
    return 1.0 / sum(1.0 / r for r in rs)


def sense_ohms(setting: int) -> float:
    """Sense resistance for a jumper setting of 40, 60 or 90 (mA)."""
    return {40: R_BASE, 60: _par(R_BASE, R_60), 90: _par(R_BASE, R_60, R_90)}[setting]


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


R0805 = "Resistor_SMD:R_0805_2012Metric_Pad1.20x1.40mm_HandSolder"
C0805 = "Capacitor_SMD:C_0805_2012Metric_Pad1.18x1.45mm_HandSolder"
SOT23 = "Package_TO_SOT_SMD:SOT-23"
SOT89 = "Package_TO_SOT_SMD:SOT-89-3"
LED5 = "LED_THT:LED_D5.0mm"
LED3 = "LED_THT:LED_D3.0mm"
HDR4 = "Connector_PinHeader_2.54mm:PinHeader_1x04_P2.54mm_Vertical"
JP_CLOSED = "Jumper:SolderJumper-2_P1.3mm_Bridged_RoundedPad1.0x1.5mm"
JP_OPEN = "Jumper:SolderJumper-2_P1.3mm_Open_RoundedPad1.0x1.5mm"

# Yageo RC0805FR-07 thick-film 1% resistors, by value code
_RES = {15.0: "15R", 22.0: "22R", 33.0: "33R", 1e3: "1K", 1.5e3: "1K5", 10e3: "10K", 100e3: "100K"}


def _r(ref, ohms, label):
    code = _RES[ohms]
    return Part(ref, label, R0805, f"RC0805FR-07{code}L", f"603-RC0805FR-07{code}L", "back", ohms=ohms)


def _c(ref, farads, label, mpn, mouser):
    return Part(ref, label, C0805, mpn, mouser, "back", farads=farads)


def _c100n(ref):
    return _c(ref, 100e-9, "100n", "CL21B104KBCNNNC", "187-CL21B104KBCNNNC")


# Hand assembly. Mouser stock checked 2026-12-10, every part in stock:
#   74LVC1G74DP,125 456; SN74LVC1G17DBVR 2,041; DMG2305UX-13 2,959; BCX56-16 120k; MMBT3904LT1G 206k;
#   SKRTLAE010 72; LTL-4231N 33k; Yageo RC0805FR-07 resistors 33k+; GRM21BR61E106KA73L 3.3M;
#   CL21B104KBCNNNC 19k; C0805C105K3RACTU 504k.
# The IR LEDs (D1-D4, Vishay TSHG6400) are the user's own.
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
    _r("R3", 15.0, "15"),
    _r("R4", 15.0, "15"),
    _r("R5", 33.0, "33"),
    _r("R6", 33.0, "33"),
    _r("R7", 22.0, "22"),
    _r("R8", 22.0, "22"),
    Part("JP1", "60mA", JP_CLOSED, None, None, "back"),
    Part("JP2", "60mA", JP_CLOSED, None, None, "back"),
    Part("JP3", "90mA", JP_OPEN, None, None, "back"),
    Part("JP4", "90mA", JP_OPEN, None, None, "back"),
    # power switch and latch
    Part("Q5", "DMG2305UX", SOT23, "DMG2305UX-13", "621-DMG2305UX-13", "back"),
    Part("Q6", "MMBT3904", SOT23, "MMBT3904LT1G", "863-MMBT3904LT1G", "back"),
    _r("R9", 100e3, "100k"),
    _r("R10", 10e3, "10k"),
    _r("R11", 10e3, "10k"),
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


def _string(n: int, da: str, db: str, qp: str, qs: str, rb: str, rs: str, r60: str, r90: str, j60: str, j90: str):
    """One IR string's connections. Pass NPN, SOT-89: 1 B, 2 C (tab), 3 E. Sense NPN, SOT-23: 1 B, 2 E, 3 C.
    LED pads: 1 K, 2 A."""
    return [
        ("CAM_5V", da, "2"), (f"LED_MID{n}", da, "1"), (f"LED_MID{n}", db, "2"), (f"PASS_C{n}", db, "1"),
        (f"PASS_B{n}", qp, "1"), (f"PASS_C{n}", qp, "2"), (f"SENSE{n}", qp, "3"),
        ("CAM_5V", rb, "1"), (f"PASS_B{n}", rb, "2"),
        (f"PASS_B{n}", qs, "3"), (f"SENSE{n}", qs, "1"), ("GND", qs, "2"),
        (f"SENSE{n}", rs, "1"), ("GND", rs, "2"),
        (f"SENSE{n}", j60, "1"), (f"R60_{n}", j60, "2"), (f"R60_{n}", r60, "1"), ("GND", r60, "2"),
        (f"SENSE{n}", j90, "1"), (f"R90_{n}", j90, "2"), (f"R90_{n}", r90, "1"), ("GND", r90, "2"),
    ]


NETS = _nets(
    # USB in and pass-through to the camera (pads 1 5V, 2 D-, 3 D+, 4 GND)
    ("VBUS", "J2", "1"), ("USB_DM", "J2", "2"), ("USB_DP", "J2", "3"), ("GND", "J2", "4"),
    ("CAM_5V", "J3", "1"), ("USB_DM", "J3", "2"), ("USB_DP", "J3", "3"), ("GND", "J3", "4"),
    ("VBUS", "C1", "1"), ("GND", "C1", "2"),
    # power switch: P-MOSFET (SOT-23: 1 G, 2 S, 3 D), gate pulled to VBUS, soft start C2, driven by Q6
    ("GATE", "Q5", "1"), ("VBUS", "Q5", "2"), ("CAM_5V", "Q5", "3"),
    ("GATE", "R9", "1"), ("VBUS", "R9", "2"),
    ("GATE", "C2", "1"), ("VBUS", "C2", "2"),
    ("GATE", "R10", "1"), ("GATE_DRV", "R10", "2"),
    ("Q_BASE", "Q6", "1"), ("GND", "Q6", "2"), ("GATE_DRV", "Q6", "3"),
    ("LATCH_Q", "R11", "1"), ("Q_BASE", "R11", "2"),
    # latch: 74LVC1G74 (1 CLK, 2 D, 3 /Q, 4 GND, 5 Q, 6 /CLR, 7 /PRE, 8 VCC), D = /Q toggles
    ("CLK", "U1", "1"), ("LATCH_QN", "U1", "2"), ("LATCH_QN", "U1", "3"), ("GND", "U1", "4"),
    ("LATCH_Q", "U1", "5"), ("CLR_N", "U1", "6"), ("VBUS", "U1", "7"), ("VBUS", "U1", "8"),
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
    *_string(1, "D1", "D2", "Q1", "Q2", "R1", "R3", "R5", "R7", "JP1", "JP3"),
    *_string(2, "D3", "D4", "Q3", "Q4", "R2", "R4", "R6", "R8", "JP2", "JP4"),
)

_BY_REF = {p.ref: p for p in PARTS}


def rc(r_ref: str, c_ref: str) -> float:
    """Time constant (s) of a resistor and capacitor from PARTS."""
    return _BY_REF[r_ref].ohms * _BY_REF[c_ref].farads
