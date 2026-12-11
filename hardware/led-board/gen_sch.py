"""Write led-board.kicad_sch from board.py: one symbol per part, every pin tied to its net by a label.

Run with any Python 3:  python hardware/led-board/gen_sch.py

Symbols are copied from KiCad 9's own libraries into the file, so it opens anywhere. Each symbol's UUID is
board.sym_uuid(ref), which gen_pcb.py also gives the footprint, so DRC's schematic-parity check can pair
them.
"""
import pathlib
import re
import sys
import uuid

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import board as B  # noqa: E402
from kicad_dir import kicad_share  # noqa: E402

SCH = HERE / "led-board.kicad_sch"
SYM_LIB = (kicad_share() or pathlib.Path("KiCad-not-found")) / "symbols"   # set KICAD_DIR to KiCad 9's bin folder
G = 2.54

# symbol (library, name) by part
SYMBOL = {
    "D": ("Device", "LED"), "R": ("Device", "R"), "C": ("Device", "C"),
    "Q1": ("Transistor_BJT", "Q_NPN_BCE"), "Q3": ("Transistor_BJT", "Q_NPN_BCE"),     # BCX56: 1 B, 2 C, 3 E
    "Q2": ("Transistor_BJT", "Q_NPN_BEC"), "Q4": ("Transistor_BJT", "Q_NPN_BEC"),     # MMBT3904: 1 B, 2 E, 3 C
    "Q5": ("Transistor_FET", "Q_PMOS_GSD"),
    "U1": ("74xGxx", "74AUC1G74"),     # same 8-pin pinout as the 74LVC1G74 (DP/DC packages)
    "U2": ("74xGxx", "74LVC1G17"),
    # the SOT-23-6 USBLC6-2SC6 symbol only extends this one, with the same pins
    "U3": ("Power_Protection", "USBLC6-2P6"),
    "SW1": ("Switch", "SW_Push"),
    "J": ("Connector_Generic", "Conn_01x04"),
    "FLG": ("power", "PWR_FLAG"),
}

# Symbol positions in grid units (2.54 mm), four blocks left to right on A3
POS = {
    # USB in and pass-through
    "J2": (15, 20), "J3": (15, 32), "C1": (25, 20), "U3": (22, 44),
    # power button, latch and switch
    "SW1": (42, 20), "R12": (50, 20), "C4": (56, 20), "C5": (62, 20),
    "U2": (45, 35), "U1": (62, 35), "C3": (75, 35),
    "R13": (42, 50), "C6": (48, 50), "R10": (56, 50), "C2": (62, 50), "Q5": (71, 50),
    # IR strings
    "D2": (89, 25), "D1": (99, 25), "R1": (108, 25), "Q1": (117, 25), "Q2": (127, 25), "R3": (137, 25),
    "D3": (89, 45), "D4": (99, 45), "R2": (108, 45), "Q3": (117, 45), "Q4": (127, 45), "R4": (137, 45),
    # indicator
    "D5": (153, 25), "R14": (153, 35),
}
FLAGS = {"#FLG01": ("VBUS", (25, 30)), "#FLG02": ("GND", (31, 30))}
TITLES = [("USB in, pass-through and ESD protection", 9, 12), ("Power button, latch and switch", 38, 12),
          ("IR LED strings (60 mA: R3, R4 = 10 R; 40 mA: 15 R; 88 mA: 6.8 R)", 85, 12),
          ("Power indicator", 148, 12)]


def u(*key):
    return str(uuid.uuid5(uuid.NAMESPACE_URL, "diy-head-tracker/led-board/sch/" + "/".join(map(str, key))))


def symbol_for(ref):
    for key in (ref, ref.rstrip("0123456789")):
        if key in SYMBOL:
            return SYMBOL[key]
    raise KeyError(ref)


def lib_block(lib, name):
    """The library's symbol definition, renamed lib:name for the schematic's lib_symbols."""
    text = (SYM_LIB / f"{lib}.kicad_sym").read_text(encoding="utf-8")
    i = text.find(f'\n\t(symbol "{name}"\n')
    if i < 0:
        raise SystemExit(f"symbol not found: {lib}:{name}")
    i = text.index("(", i)
    depth, j = 0, i
    while True:
        depth += {"(": 1, ")": -1}.get(text[j], 0)
        if depth == 0:
            break
        j += 1
    block = text[i:j + 1]
    return block.replace(f'(symbol "{name}"', f'(symbol "{lib}:{name}"', 1)


def pins(block):
    """{number: (x, y, angle, name)} in the symbol's own frame (y up)."""
    out = {}
    for m in re.finditer(r'\(pin \w+ \w+\s*\(at ([-\d.]+) ([-\d.]+) ([-\d.]+)\)[\s\S]*?\(name "([^"]*)"'
                         r'[\s\S]*?\(number "([^"]*)"', block):
        out[m.group(5)] = (float(m.group(1)), float(m.group(2)), int(float(m.group(3))), m.group(4))
    return out


def fmt(v):
    return f"{round(v, 4):g}"


def prop(name, value, x, y, hide=False, angle=0):
    h = " (hide yes)" if hide else ""
    return (f'\t\t(property "{name}" "{value}" (at {fmt(x)} {fmt(y)} {angle})\n'
            f'\t\t\t(effects (font (size 1.27 1.27)){h}))\n')


def label(net, x, y, pin_angle):
    # the label runs away from the symbol: pin angle 0 points into the body from the left, and so on
    angle, just = {0: (180, "right"), 180: (0, "left"), 270: (90, "left"), 90: (270, "right")}[pin_angle]
    return (f'\t(label "{net}" (at {fmt(x)} {fmt(y)} {angle})\n'
            f'\t\t(effects (font (size 1.27 1.27)) (justify {just} bottom))\n'
            f'\t\t(uuid "{u("label", net, fmt(x), fmt(y))}"))\n')


def instance(ref, lib_id, x, y, value, footprint, extra, pin_nums, sym_uuid, in_bom=True, on_board=True):
    out = (f'\t(symbol (lib_id "{lib_id}") (at {fmt(x)} {fmt(y)} 0) (unit 1)\n'
           f'\t\t(exclude_from_sim no) (in_bom {"yes" if in_bom else "no"}) '
           f'(on_board {"yes" if on_board else "no"}) (dnp no)\n'
           f'\t\t(uuid "{sym_uuid}")\n')
    # reference and value clear of the pin labels: right of transistors, below connectors
    rx, ry, vx, vy = {"Q": (7.5, -1.3, 7.5, 1.3), "J": (0, -6, 0, 8.5)}.get(ref[0], (3.5, -5.5, 3.5, 6.5))
    out += prop("Reference", ref, x + rx, y + ry)
    out += prop("Value", value, x + vx, y + vy)
    out += prop("Footprint", footprint, x, y, hide=True)
    out += prop("Datasheet", "", x, y, hide=True)
    for k, v in extra:
        out += prop(k, v, x, y, hide=True)
    for n in pin_nums:
        out += f'\t\t(pin "{n}" (uuid "{u("pin", ref, n)}"))\n'
    out += (f'\t\t(instances (project "led-board" (path "/{ROOT}" (reference "{ref}") (unit 1)))))\n')
    return out


ROOT = u("root")


def main():
    pad_net = {rp: n for n, pads in B.NETS.items() for rp in pads}
    used = sorted({symbol_for(p.ref) for p in B.PARTS} | {SYMBOL["FLG"]})
    blocks = {f"{lib}:{name}": lib_block(lib, name) for lib, name in used}
    body = ""
    for p in B.PARTS:
        lib, name = symbol_for(p.ref)
        lib_id = f"{lib}:{name}"
        x, y = (c * G for c in POS[p.ref])
        pp = pins(blocks[lib_id])
        extra = [("MPN", p.mpn or ""), ("Mouser", p.mouser or "")]
        body += instance(p.ref, lib_id, x, y, p.value, p.footprint, extra, sorted(pp), B.sym_uuid(p.ref))
        for num, (px, py, pa, _) in pp.items():
            ax, ay = x + px, y - py
            net = pad_net.get((p.ref, num))
            if net:
                body += label(net, ax, ay, pa)
            elif name != "74LVC1G17":       # its pin 1 is a no-connect pin already
                body += f'\t(no_connect (at {fmt(ax)} {fmt(ay)}) (uuid "{u("nc", p.ref, num)}"))\n'
    flag_pins = pins(blocks["power:PWR_FLAG"])
    for ref, (net, (gx, gy)) in FLAGS.items():
        x, y = gx * G, gy * G
        body += instance(ref, "power:PWR_FLAG", x, y, "PWR_FLAG", "", [], sorted(flag_pins), u("flag", ref),
                         in_bom=False, on_board=False)
        body += (f'\t(wire (pts (xy {fmt(x)} {fmt(y)}) (xy {fmt(x)} {fmt(y + G)}))\n'
                 f'\t\t(stroke (width 0) (type default)) (uuid "{u("wire", ref)}"))\n')
        body += label(net, x, y + G, 90)
    for text, gx, gy in TITLES:
        body += (f'\t(text "{text}" (exclude_from_sim no) (at {fmt(gx * G)} {fmt(gy * G)} 0)\n'
                 f'\t\t(effects (font (size 2 2) (bold yes)) (justify left bottom))\n'
                 f'\t\t(uuid "{u("title", text)}"))\n')
    out = ('(kicad_sch (version 20250114) (generator "gen_sch") (generator_version "9.0")\n'
           f'\t(uuid "{ROOT}")\n\t(paper "A3")\n'
           '\t(title_block (title "IR LED and power board") (company "DIY Head Tracker Stereo")\n'
           '\t\t(comment 1 "Generated by gen_sch.py from board.py: edit board.py, not this file"))\n'
           '\t(lib_symbols\n' + "".join(blocks[k] + "\n" for k in sorted(blocks)) + '\t)\n'
           + body +
           '\t(sheet_instances (path "/" (page "1")))\n\t(embedded_fonts no)\n)\n')
    SCH.write_text(out, encoding="utf-8")
    print(f"wrote {SCH.relative_to(HERE.parents[1])}")


if __name__ == "__main__":
    main()
