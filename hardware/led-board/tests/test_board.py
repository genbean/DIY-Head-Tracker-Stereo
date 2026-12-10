"""Checks on the IR LED and power board: circuit maths and topology (board.py), and later its KiCad
files and the camera pod it fits."""
import board as B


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
    """No part has a pad left off the netlist (SW1 and the jumpers included)."""
    on_nets = {ref for ref, _ in (rp for pads in B.NETS.values() for rp in pads)}
    assert on_nets == {p.ref for p in B.PARTS}


def test_led_strings_on_camera_rail():
    n = NET()
    assert n[("D1", "2")] == n[("D3", "2")] == n[("R1", "1")] == "CAM_5V"
    assert n[("D1", "1")] == n[("D2", "2")] == "LED_MID1"
    # pass transistors are BCX56 in SOT-89: 1 B, 2 C (tab), 3 E; sense transistors SOT-23: 1 B, 2 E, 3 C
    assert n[("D2", "1")] == n[("Q1", "2")] == "PASS_C1"
    assert n[("Q1", "3")] == n[("Q2", "1")] == "SENSE1"
    assert n[("D3", "1")] == n[("D4", "2")] == "LED_MID2"
    assert n[("D4", "1")] == n[("Q3", "2")] == "PASS_C2"
    assert n[("Q3", "3")] == n[("Q4", "1")] == "SENSE2"


def test_indicator_on_camera_rail():
    """The green LED is lit by the camera's own 5 V and nothing else."""
    n = NET()
    assert n[("D5", "2")] == n[("J3", "1")] == n[("Q5", "3")] == "CAM_5V"
    assert n[("D5", "1")] == "IND_K"
    assert {ref for ref, _ in B.NETS["IND_K"]} == {"D5", "R14"}


def test_only_latch_on_vbus():
    vbus = {ref for ref, _ in B.NETS["VBUS"]}
    assert vbus == {"J2", "C1", "Q5", "R9", "C2", "U1", "C3", "R12", "U2", "C5", "R13"}


def test_usb_passthrough():
    n = NET()
    for pad, name in (("2", "USB_DM"), ("3", "USB_DP"), ("4", "GND")):
        assert n[("J2", pad)] == n[("J3", pad)] == name
    assert n[("J2", "1")] == "VBUS" and n[("J3", "1")] == "CAM_5V"
    assert len(B.NETS["USB_DM"]) == len(B.NETS["USB_DP"]) == 2     # nothing else on the data pair


def test_latch_toggles_and_powers_up_off():
    n = NET()
    assert n[("U1", "2")] == n[("U1", "3")] == "LATCH_QN"       # D = /Q: each clock toggles
    assert n[("U1", "6")] == "CLR_N" and n[("U1", "7")] == "VBUS"
    assert n[("U1", "5")] == "LATCH_Q"
    assert n[("R11", "1")] == "LATCH_Q" and n[("R11", "2")] == n[("Q6", "1")] == "Q_BASE"
    assert n[("Q6", "3")] == "GATE_DRV" and n[("Q5", "1")] == "GATE"


def test_power_on_clear_outlasts_debounce():
    """At plug-in the debounce node charges and gives a rising clock edge; /CLR must still be low then."""
    assert B.rc("R13", "C6") >= 5 * B.rc("R12", "C4")
    assert 0.005 <= B.rc("R12", "C4") <= 0.03


def test_soft_start():
    assert 0.0005 <= B.rc("R10", "C2") <= 0.005


def test_every_bought_part_has_a_mouser_number():
    """Everything is bought from Mouser except the user's IR LEDs, and the pads and jumpers (copper only)."""
    for p in B.PARTS:
        supplied = p.ref in ("D1", "D2", "D3", "D4") or p.ref.startswith("J")
        assert (p.mouser is None) == supplied, p
        assert (p.mpn is None) == supplied, p
        assert p.side == ("front" if p.ref.startswith("D") else "back"), p


HAND_SOLDER_FOOTPRINTS = {
    "Resistor_SMD:R_0805_2012Metric_Pad1.20x1.40mm_HandSolder",
    "Capacitor_SMD:C_0805_2012Metric_Pad1.18x1.45mm_HandSolder",
    "Package_TO_SOT_SMD:SOT-23", "Package_TO_SOT_SMD:SOT-23-5", "Package_TO_SOT_SMD:SOT-89-3",
    "Package_SO:TSSOP-8_3x3mm_P0.65mm",
    "Button_Switch_SMD:SW_Push_1P1T-MP_NO_Horizontal_Alps_SKRTLAE010",
}


def test_surface_parts_are_hand_solderable():
    """Hand assembly: 0805 passives with hand-solder pads, nothing finer than 0.65 mm pitch."""
    for p in B.PARTS:
        if p.ref.startswith(("R", "C", "Q", "U", "SW")):
            assert p.footprint in HAND_SOLDER_FOOTPRINTS, p
