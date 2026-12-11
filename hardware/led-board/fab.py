"""Write the ordering files from board.py and the exported gerbers:

  fab/mouser_bom.csv          one row per Mouser part, with spares, ready for Mouser's BOM upload
  fab/led-board-gerbers.zip   copper, mask, silkscreen, paste, outline and both drill files for JLCPCB

Run with any Python 3 after build.sh has exported fab/gerbers/:  python hardware/led-board/fab.py
"""
import csv
import pathlib
import sys
import zipfile

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import board as B  # noqa: E402

FAB = HERE / "fab"
GERBERS = FAB / "gerbers"
BOM = FAB / "mouser_bom.csv"
ZIP = FAB / "led-board-gerbers.zip"
COLUMNS = ["Mouser Part Number", "Manufacturer Part Number", "Description", "Designators", "Qty per board",
           "Order qty"]
# Gerber layers JLCPCB needs (KiCad's Protel extensions) and the two drill files
LAYER_FILES = ["F_Cu.gtl", "B_Cu.gbl", "F_Mask.gts", "B_Mask.gbs", "F_Silkscreen.gto", "B_Silkscreen.gbo",
               "F_Paste.gtp", "B_Paste.gbp", "Edge_Cuts.gm1"]
DRILL_FILES = ["PTH.drl", "NPTH.drl"]
# The swap resistors for the other IR currents (R3, R4: 15 ohm for 40 mA, 6.8 ohm for 88 mA)
SWAPS = {40: "40 mA", 90: "88 mA"}


def spares(p: B.Part) -> int:
    """Extra parts to order: two of anything small enough to lose, one of the rest."""
    small = p.footprint.split(":")[1].startswith(("R_0805", "C_0805", "SOT-23"))
    return 2 if small else 1


PACKAGE = {B.R0805: "0805", B.C0805: "0805", B.SOT23: "SOT-23", B.SOT89: "SOT-89", B.LED3: "3 mm through-hole",
           "Package_SO:TSSOP-8_3x3mm_P0.65mm": "TSSOP-8", "Package_TO_SOT_SMD:SOT-23-5": "SOT-23-5",
           B.SOT23_6: "SOT-23-6",
           "Button_Switch_SMD:SW_Push_1P1T-MP_NO_Horizontal_Alps_SKRTLAE010": "side-push SMD"}
KIND = {"R": "resistor", "C": "capacitor", "D": "LED", "Q": "transistor", "U": "logic", "S": "switch",
        "U3": "USB ESD protection"}


def describe(p: B.Part) -> str:
    value = f"{p.value} ohm" if p.ref[0] == "R" else p.value
    k = KIND.get(p.ref, KIND[p.ref[0]])
    kind = "" if k.lower() in value.lower() else " " + k
    return f"{value}{kind}, {PACKAGE[p.footprint]}"


def bom_rows() -> list[dict[str, str]]:
    groups: dict[str, list[B.Part]] = {}
    for p in B.PARTS:
        if p.mouser:
            groups.setdefault(p.mouser, []).append(p)
    rows = []
    for mouser, parts in groups.items():
        p = parts[0]
        n = len(parts)
        rows.append({"Mouser Part Number": mouser, "Manufacturer Part Number": p.mpn,
                     "Description": describe(p), "Designators": " ".join(q.ref for q in parts),
                     "Qty per board": str(n), "Order qty": str(n + spares(p))})
    for setting, label in SWAPS.items():
        code = B._RES[B.SENSE_OHMS[setting]]
        rows.append({"Mouser Part Number": f"603-RC0805FR-07{code}L",
                     "Manufacturer Part Number": f"RC0805FR-07{code}L",
                     "Description": f"{B.SENSE_OHMS[setting]:g} ohm resistor, 0805 (optional: R3 R4 for {label})",
                     "Designators": "", "Qty per board": "0", "Order qty": "2"})
    return rows


def write_bom():
    FAB.mkdir(exist_ok=True)
    with BOM.open("w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, COLUMNS)
        w.writeheader()
        w.writerows(bom_rows())
    print(f"wrote {BOM.relative_to(HERE.parents[1])}")


def write_zip():
    files = [GERBERS / f"led-board-{name}" for name in LAYER_FILES + DRILL_FILES]
    missing = [f.name for f in files if not f.exists()]
    if missing:
        raise SystemExit(f"missing from {GERBERS}: {missing} (run build.sh)")
    with zipfile.ZipFile(ZIP, "w", zipfile.ZIP_DEFLATED) as z:
        for f in files:
            z.write(f, f.name)
    print(f"wrote {ZIP.relative_to(HERE.parents[1])}")


if __name__ == "__main__":
    write_bom()
    write_zip()
