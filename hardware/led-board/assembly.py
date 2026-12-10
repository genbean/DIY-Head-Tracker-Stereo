"""Write fab/assembly.kicad_pcb: the board moved to the middle of an A4 page, for plotting the assembly
drawings (the real board is centred on 0,0 to keep its coordinates simple, which is the page's corner).

Run with KiCad's Python (build.sh does):  python.exe hardware/led-board/assembly.py
"""
import pathlib
import sys

import pcbnew

HERE = pathlib.Path(__file__).resolve().parent
SRC = HERE / "led-board.kicad_pcb"
OUT = HERE / "fab" / "assembly.kicad_pcb"
PAGE_CENTRE = (148.5, 105.0)       # A4 landscape


def main():
    brd = pcbnew.LoadBoard(str(SRC))
    shift = pcbnew.VECTOR2I(pcbnew.FromMM(PAGE_CENTRE[0]), pcbnew.FromMM(PAGE_CENTRE[1]))
    for items in (brd.GetFootprints(), brd.GetDrawings(), brd.GetTracks(), brd.Zones()):
        for item in items:
            item.Move(shift)
    OUT.parent.mkdir(exist_ok=True)
    pcbnew.SaveBoard(str(OUT), brd)
    print(f"wrote {OUT.relative_to(HERE.parents[1])}")


if __name__ == "__main__":
    sys.exit(main())
