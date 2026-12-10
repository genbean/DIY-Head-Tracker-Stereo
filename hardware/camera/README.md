# Stereo camera monitor mount

This is the stereo version of the IR camera mount in `DIY-Head-Tracker-IR-camera/camera`. It uses the same frame, yoke and kickstand, with a long, low pod that holds a dual OV9281 board and four IR LEDs. The SVPRO and MMlove listings show the same 80 × 16.5 mm board.

Changes from the IR mount:
- **Frame:** its front edge follows a curved monitor's radius (`monitor_r`, default 1800R; 0 for a flat monitor).
- **Yoke:** glued flat onto the frame and lined up by four printed dowel pins; there are no screws.
- **Pivots:** the pod turns in round holes in both cheeks. On the left, the printed M10 tilt knob goes into a nut in the pod's wall; on the right, a printed pin is glued into the pod.

![front](img/view_front.png) ![back](img/view_back.png)

![exploded, from below](img/view_dowels.png)

![dimensions, front](img/dims_front.png) ![dimensions, side](img/dims_side.png)

## Measure the board first

The defaults come from two places:
- **Stated on the MMlove listing's drawing:** the 80 × 16.5 mm board, and 20 mm from the board's front face to the front of the lenses.
- **Scaled from its product photos (roughly):** the lens spacing, holder and lens sizes.

Before printing, measure your board and set these values at the top of `camera.scad`:

| Parameter | Default | What it is |
|---|---|---|
| `board_w` × `board_h` × `board_t` | 80 × 16.5 × 1.6 | Board length, height and thickness |
| `baseline` | 64 | Lens centre to lens centre |
| `holder_w`, `holder_h` | 16, 10 | Lens holder: square size, and height above the board. The front wall bears on its face. |
| `barrel_d`, `lens_hole` | 13, 14 | Lens barrel between holder and front ring, and the front wall's hole for it |
| `ring_d`, `ring_len` | 20, 7 | The lens's wide front ring. It sits outside the pod. |
| `lens_len` | 20 | Board front face to lens front |
| `back_clear` | 7 | Behind the board: its parts, the solder joints and the cable |
| `pads_z` | 4.5 | The USB pad row's height above the board's bottom edge |
| `monitor_r` | 1800 | Your monitor's curve radius: 1000 for 1000R, 1500 for 1500R, 0 for flat |

The model's checks fail if the values don't fit together:
- the hole must pass the barrel but stay smaller than the holder;
- the rings must clear the front wall and stay inside the pod's width.

## Lenses

The lens front rings are about 20 mm across, wider than the board is tall. So they sit outside the pod, 8 mm proud of its front face, as on the IR mount.

The front wall bears on the four lens holders' front faces, and each lens's narrower barrel passes through a 14 mm hole.

## IR LEDs

Four 850 nm LEDs sit in the front wall between the lenses. They light your face for the tracker in a dark room.

| Qty | Part | Notes |
|---|---|---|
| 4 (buy 6) | Vishay **TSHG6400** | 5 mm, 850 nm, ±27° beam |
| 2 | 33 Ω ¼ W resistor | One per string |

**Wiring:**
- Make two strings, each 5 V → 33 Ω → LED → LED → GND, and wire the two strings in parallel.
- Each string, and so each LED, carries about 60 mA, well under the LEDs' 100 mA limit. The two strings together draw about 120 mA from USB.
- The datasheet gives 1.6 V typical and 1.8 V maximum per LED at 100 mA.
- Take 5 V and GND from the same pads as the USB cable.

**Fitting:**
1. Push each LED through its 5.2 mm hole from inside, until its flange stops against the wall.
2. Add a drop of glue inside to hold it.
3. Bend the leads down. The wires go under the board's bottom edge (`wire_gap`, 1.5 mm) to its back.

**Checks before relying on them:**
- **IR-cut filter:** if your lenses block infrared, the LEDs won't help. Point a TV remote at the camera and press a button. If the image doesn't show it flashing, the lenses are filtering IR.
- **Visible glow:** 850 nm shows a faint red glow. The 940 nm **TSAL6400** is invisible, but the OV9281 is likely less sensitive at 940 nm.

## USB cable (soldered)

The board has four through-holes on its back, right behind the USB-C socket. They're labelled 5V, D−, D+ and GND; check that on your board.

**Wiring:**
1. Solder a USB 2.0 cable to them; a cut-down USB-A cable works.
2. Keep D+ and D− twisted right up to the board.
3. Leave the USB-C socket empty.

**Route:** the cable lies along the pod's floor behind the board and snaps into a groove in the cover's bottom edge, 16 mm right of centre. From there it runs back over the frame's pad and drops off its back edge, clear of the centred kickstand and its knob.

**Orientation:** put the socket's edge at the bottom. If the picture comes out upside down, rotate it 180° in the tracker; that also swaps left and right.

## Parts and printing

The STLs are in `stl/`. All parts print in PLA or PETG. The round cross holes in the frame (kickstand bore), yoke (cheek holes) and case (knob bore, pin socket) need supports; nothing else does.

| Part | Orientation | Notes |
|---|---|---|
| `frame` | Top face down | Hooks 110 mm apart on the monitor's curve; 4 blind dowel holes in the pad's top; kickstand lugs underneath; support the kickstand bore |
| `yoke` | Bridge down | Four blind dowel holes in the bridge's base, opening onto the bed; support the two cheek holes |
| `dowel` | On end | Print 4. 4 mm × 8.9 mm pins with chamfered ends. |
| `case` | Front face down | Support the knob bore and the pin socket |
| `cover` | Outer face down | 4 × M2 × 8 countersunk screws; the cable groove is in its bottom edge |
| `pin` | Head down | Right pivot. It goes through the right cheek's round hole and is glued into the case. |
| `kickstand` | Flat | Add felt or rubber in the foot recess |
| `knob_tilt`, `knob_kick` | Head down | Printed M10 × 1.5 thumbscrews |
| `nut` | Flat | Print 2. One goes in the pod's left wall, one in the kickstand's right lug. |

The case and cover meet on square edges. Only their outside edges are rounded.

**Gluing the yoke to the frame:**
- For PETG, use epoxy; superglue doesn't hold well on it. For PLA, epoxy or superglue both work.
- The dowels sit in blind holes: 3.5 mm deep in the frame's pad and 6 mm deep in the yoke's bridge. The holes have 0.15 mm clearance per side, and the dowels stop 0.3 mm short of each hole's end, to leave room for glue.
- The dowel holes need no supports. Both parts print with their holed face on the bed, so each hole's roof is a short 4.3 mm bridge.
- Clamp the yoke square to the frame while the glue sets.

## Assembly

1. Glue the four dowels into the yoke's base, then glue the yoke onto the frame with the dowels in its holes, and let the glue cure.
2. Solder the USB cable and the LED strings to the board.
3. Push the LEDs into the front wall from inside.
4. Drop a nut into its pocket inside the case's left wall.
5. Unscrew both lenses from their holders, then lay the board in from the back. The holders go against the front wall and the LED wires run under the board's bottom edge.
6. Fit the cover with its 4 screws. Its two pressers push on the board's ends. Snap the cable into the groove.
7. Screw the lenses back in through the front and focus them.
8. Set the case between the cheeks, lined up with their holes.
9. Push the pin through the right cheek's round hole into the case's socket, with a little glue on the pin's tip only.
10. Screw the tilt knob through the left cheek into the nut.
11. For the kickstand, put the other nut in the right lug's pocket, the kickstand between the lugs, and the kick knob through from the left.

The pivot is a separate pin because the yoke is one rigid piece. A stub moulded on the case could only enter a closed hole if the case slid 6 mm sideways, and the other cheek is in the way.

If the board rattles, put a little foam tape on the pressers.

## Geometry (from `part="checks"`)

- **Pod:** 102.8 wide × 22.6 deep × 22.8 tall. The lens fronts stand 8 mm ahead of it, and the LED domes 5.6 mm.
- **Lenses:** 38.8 mm above the monitor top. The pod's face is 21.5 mm behind the monitor's front edge, so the lens fronts are 13.5 mm behind it.
- **Tilt:** −15° to +15°.
  - The lowest view ray clears the frame's front edge by 17.9° at −15°.
  - The pod clears the yoke's bridge by 5.1 mm.
- **Weight:** the camera's centre of gravity sits 32.8 mm behind the monitor's front edge. That is behind the back of any top up to 30 mm thick, which keeps the hooks loaded; thicker tops still work, with less margin.
- **Monitor fit:** tops up to 35 mm thick with a vertical back, or 31.5 mm with a back leaning 15°.
- **Curve:** on an 1800R monitor the frame's front edge comes 0.84 mm forward at the hooks.

## Build and test

```sh
sh hardware/camera/build.sh             # STLs into stl/, images into img/
python -m pytest hardware/camera/tests  # geometry checks and interference renders
```
