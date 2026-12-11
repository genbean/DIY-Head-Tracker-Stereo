#!/bin/sh
# Rebuild everything for the IR LED and power board from board.py: schematic, board, checks, ordering
# files and pictures. Run from Git Bash in the repository root:  sh hardware/led-board/build.sh
set -e
# KiCad 9's bin folder: $KICAD if set, else the per-user or all-users install
if [ -z "$KICAD" ]; then
  for d in "$(cygpath -u "$LOCALAPPDATA")/Programs/KiCad/9.0/bin" "$(cygpath -u "$PROGRAMFILES")/KiCad/9.0/bin"; do
    if [ -x "$d/kicad-cli.exe" ]; then KICAD="$d"; break; fi
  done
fi
if [ -z "$KICAD" ]; then echo "KiCad 9 not found: set KICAD to its bin folder"; exit 1; fi
export KICAD_DIR="$KICAD"
CLI="$KICAD/kicad-cli.exe"
D=hardware/led-board
PCB=$D/led-board.kicad_pcb
SCH=$D/led-board.kicad_sch

python $D/gen_sch.py
"$KICAD/python.exe" $D/gen_pcb.py

# checks: any ERC or DRC finding, or a schematic/board mismatch, stops the build
"$CLI" sch erc --severity-all --exit-code-violations -o $D/fab/erc.rpt $SCH
"$CLI" pcb drc --severity-all --schematic-parity --exit-code-violations -o $D/fab/drc.rpt $PCB

# ordering files
rm -rf $D/fab/gerbers
mkdir -p $D/fab/gerbers
"$CLI" pcb export gerbers --subtract-soldermask -o $D/fab/gerbers/ \
  -l F.Cu,B.Cu,F.Mask,B.Mask,F.Silkscreen,B.Silkscreen,F.Paste,B.Paste,Edge.Cuts $PCB
"$CLI" pcb export drill --excellon-separate-th -o $D/fab/gerbers/ $PCB
"$CLI" pcb export pos --format csv --units mm --side both -o $D/fab/led-board-pos.csv $PCB

# drawings: schematic, and where each part goes (back seen from the back, front from the front)
"$CLI" sch export pdf -o $D/led-board.pdf $SCH
"$KICAD/python.exe" $D/assembly.py
ASM=$D/fab/assembly.kicad_pcb
"$CLI" pcb export pdf --mode-single --mirror --sp --ev -l B.Fab,Edge.Cuts -o $D/fab/assembly-back.pdf $ASM
"$CLI" pcb export pdf --mode-single --sp --ev -l F.Fab,Edge.Cuts -o $D/fab/assembly-front.pdf $ASM
rm -f $ASM $D/fab/assembly.kicad_prl $D/fab/assembly.kicad_pro
"$CLI" pcb render --side top --width 1600 --height 700 --zoom 2 -o $D/img/front.png $PCB > /dev/null
"$CLI" pcb render --side bottom --width 1600 --height 700 --zoom 2 -o $D/img/back.png $PCB > /dev/null

python $D/fab.py
echo "led board built"
