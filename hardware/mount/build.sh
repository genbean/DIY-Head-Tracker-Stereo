#!/bin/sh
# Exports the stereo camera mount STLs and preview images. Run in Git Bash:
#   sh hardware/mount/build.sh
# The knobs and the nut are slow to render (printed threads, about half a minute each).
set -e
cd "$(dirname "$0")"
O="${OPENSCAD:-/c/Program Files/OpenSCAD/openscad.com}"
mkdir -p stl img
for p in frame yoke case case_usb cover pin dowel kickstand knob_tilt knob_kick nut plunger; do
  "$O" -D "part=\"$p\"" -o stl/$p.stl camera.scad 2>&1 | grep -E "WARNING|ERROR|Volumes" || true
done
# every printed part on one plate, in its print orientation, spaced for supports
python make_3mf.py --png img/plate.png
OPT="--imgsize=1400,1000 --colorscheme=Tomorrow --viewall --autocenter"
# 3/4 views of the assembly on a 25 mm monitor, and the exploded parts
"$O" $OPT --camera=0,0,0,62,0,140,0 -o img/view_front.png camera.scad
"$O" $OPT --camera=0,0,0,80,0,-60,0 -o img/view_back.png camera.scad
"$O" $OPT -D 'part="exploded"' --camera=0,0,0,70,0,-130,0 -o img/view_exploded.png camera.scad
"$O" $OPT -D 'part="exploded"' --camera=0,0,0,110,0,-130,0 -o img/view_dowels.png camera.scad
"$O" $OPT -D 'show_cover=false' --camera=0,0,0,75,0,-20,0 -o img/view_inside.png camera.scad
# dimensioned drawings
DOPT="--imgsize=1600,1300 --colorscheme=Tomorrow --viewall --autocenter --projection=ortho"
"$O" $DOPT -D 'view="side"' --camera=0,0,0,90,0,90,0 -o img/dims_side.png dims.scad
"$O" $DOPT -D 'view="front"' --camera=0,0,0,90,0,180,0 -o img/dims_front.png dims.scad
"$O" $DOPT -D 'view="top"' --camera=0,0,0,0,0,0,0 -o img/dims_top.png dims.scad
echo "camera built"
