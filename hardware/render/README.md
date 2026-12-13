# Renders

The 3D renders in [docs/images](../../docs/images) are made from the design files, so they can be rebuilt
whenever the mount or the board changes. There are three steps, run from the repository root:

```sh
python hardware/render/export.py      # OpenSCAD pieces (STL) and the KiCad board (GLB) into build/
blender -b --factory-startup -P hardware/render/render.py -- [view ...]   # Cycles renders into build/images/
python hardware/render/annotate.py    # background and part labels, into docs/images/
```

| Script | What it does |
|---|---|
| `export.py` | Runs OpenSCAD on `hardware/mount/camera.scad` with `part="piece"` for each piece, in place in the assembly, and writes `build/info.json` with the positions the renderer needs. Then runs `kicad-cli pcb export glb` on the LED board. Name pieces to export only those. |
| `render.py` | Blender script. Imports the pieces, gives them materials, and renders each view on a transparent background with a shadow-catching floor. For the exploded views it also writes each label's position in the image. |
| `annotate.py` | Puts each render on the page background and draws the part labels and their leader lines. Needs Pillow. |

Views: `assembled_front`, `assembled_back`, `exploded`, `pod_exploded`, `inside`, `led_board_front`,
`led_board_back`. With no view named, `render.py` renders them all.

Requirements:
- OpenSCAD 2021.01 or later;
- KiCad 9 (found the same way as in [led-board](../led-board/README.md), or set `KICAD_DIR`);
- Blender 4.x (Cycles; uses an NVIDIA or AMD GPU if there is one, otherwise the CPU). The Windows installer
  doesn't put it on PATH: run it as `"C:/Program Files/Blender Foundation/Blender 4.3/blender.exe"`;
- Python 3 with Pillow.

`build/` is not kept in git.
