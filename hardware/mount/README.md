# Stereo camera monitor mount

A monitor-top mount with a long, low pod that holds a dual OV9281 stereo camera board and four IR LEDs. The SVPRO and MMlove listings show the same 80 × 16.5 mm board. Everything is in one OpenSCAD file, [camera.scad](camera.scad).

- **Frame:** lies flat on the monitor's top, with two hooks over the front bezel. Its front edge follows a curved monitor's radius (`monitor_r`, default 1800R; 0 for a flat monitor).
- **Yoke:** glued flat onto the frame's rear pad and lined up by four printed dowel pins; there are no screws.
- **Kickstand:** hinged under the rear pad, it reaches down onto the monitor's back. The camera's weight sits behind the monitor, so the hooks on the front bezel and the kickstand on the back hold the mount without a clamp.
- **Pivots:** the pod turns in round holes in both cheeks. On the left, the printed M10 tilt knob goes into a nut in the pod's wall; on the right, a printed pin is glued into the pod.

![The mount on a monitor](../../docs/images/assembled_front.png)

![The mount, exploded](../../docs/images/exploded.png)

![The pod, exploded](../../docs/images/pod_exploded.png)

![Dimensions, front](img/dims_front.png) ![Dimensions, side](img/dims_side.png)

## Measure the board first

The defaults come from three places:
- **Measured on an SVPRO board:** the bezels, the slim barrels behind them, the lens glass, the board's thickness, the bezel spacing, the bezels' reach to the board's back, and the part-free strips at its ends.
- **From the listing:** the 80 × 16.5 mm board outline.
- **Estimated:** the length of the bezel's wide section (`bezel_len`). Measure it if you can.

Before printing, measure your board and set these values at the top of `camera.scad`. Measurements given in inches are kept in inches there (`0.69 * IN`).

| Parameter | Default | What it is |
|---|---|---|
| `board_w` × `board_h` × `board_t` | 80 × 16.5 × 0.038" | Board length, height and thickness |
| `baseline` | 2.370" (60.2 mm) | Bezel centre to bezel centre |
| `bezel_d` | 0.69" (17.5 mm) | The lens bezel: the wide front of the lens holder, which can't be unscrewed |
| `bezel_len` | 6 mm | Length of the bezel's wide section, back from its front face. It must end ahead of the front wall's inside. |
| `barrel_d` | 0.53" (13.5 mm) | The slimmer holder behind the bezel, down to the board. A 46 mm LED board from the first order fits between the barrels with 0.37 mm to spare at each end. |
| `glass_d` | 0.585" (14.9 mm) | The lens glass in the bezel's face. The guard's lip stays outside it. |
| `bezel_reach` | 0.935" (23.7 mm) | Bezel front to the board's back face |
| `bezel_proud` | 0.165" (4.2 mm) | How far the bezels stand ahead of the pod's front face |
| `press_zone` | 0.160" (4.1 mm) | Part-free strip on the board's back at each short end, where the cover presses |
| `back_clear` | 7 | Behind the board: its parts, the solder joints and the cable |
| `pads_z` | 12 | The USB pad row's height above the board's bottom edge: the socket and its holes are at the top edge |
| `monitor_r` | 1800 | Your monitor's curve radius: 1000 for 1000R, 1500 for 1500R, 0 for flat |

The model's checks fail if the values don't fit together. For example:
- the lip must clear the glass and the lenses' corner rays, and still lap the bezel's face;
- the LED board must clear the barrels, and the guards the outer IR LEDs;
- the pressers must stay inside the part-free strips.

## Lenses

The lenses are fixed in their holders. Each holder is a slim barrel standing on the board, with a wide 0.69" bezel at its front.

- **Bores:** the bezels pass through 17.9 mm bores in the front wall and stand 0.165" ahead of it.
- **Guards:** a printed ring round each bezel protects it. It stands 1.6 mm ahead of the bezel's face.
- **Lip:** each guard has a tapered lip over the bezel's front face. It laps the face by 1 mm, outside the glass, and opens forward at 45° so it doesn't cut into the view (the lenses see 39.5° off axis in the corners). The lips stop the board going forward.
- **Pressers:** three pressers on the cover push the board forward and hold the bezels against the lips. Two press its ends, inside the 0.160" strips that have no parts. The third is a 0.25" square at the middle of the bottom edge, which is also clear of parts. They stop 0.45 mm short of the board's back, so they hold it without bending it; the first print's two were 0.4 mm longer and pressed too hard.

## IR LEDs

Four 850 nm LEDs (Vishay **TSHG6400**, 5 mm, ±27° beam) sit in the front wall between the lenses. They light your face for the tracker in a dark room.

A raised rectangular bezel runs across the front between the two lens guards. Its face is level with the base of the LEDs' domes, so it wraps their bodies: they light forward but not sideways. The guards stand a little ahead of the domes' tips, so the lenses don't see the LEDs' side light.

The LEDs are soldered to the [IR LED and power board](../led-board/README.md). That board sits on two pegs on the front wall's inside, between the lens holders' barrels and right behind the LEDs' flanges. It does three things:
- It drives the LEDs at a set current: 60 mA per string as built.
- It carries a green power light. The light sits inset, 0.9 mm below the LED bezel's face, in a 3.1 mm hole between the middle LEDs, with a countersink so it shows from the side.
- It switches the camera's power with a button on its top edge. A plunger through the pod's top wall presses that button.

The camera is off whenever the green light is off.

**Checks before relying on them:**
- **IR-cut filter:** if your lenses block infrared, the LEDs won't help. Point a TV remote at the camera and press a button. If the image doesn't show it flashing, the lenses are filtering IR.
- **Visible glow:** 850 nm shows a faint red glow. The 940 nm **TSAL6400** is invisible, but the OV9281 is likely less sensitive at 940 nm.

## USB cable (soldered)

The USB cable goes to the LED board, which passes it on to the camera through its power switch.

The camera board has four through-holes on its back, right behind the USB-C socket. They're labelled 5V, D−, D+ and GND; check that on your board. Leave the USB-C socket empty.

**Wiring:**
1. Use a USB 2.0 cable; a cut-down USB-A cable works. Stop its jacket on the pod's floor, behind the camera board.
2. Run its four wires under the camera board's bottom edge, right of centre (seen from the back), to the LED board's "USB IN" pads. Keep D+ and D− twisted as far as you can.
3. Run a short 4-wire flat cable from the LED board's "TO CAMERA" pads back under the camera board's bottom edge, left of centre, up the board's back to the camera's four holes at its top edge, in the same order.
4. Keep both sets of wires at least 4 mm either side of the centre where they pass the bottom edge. The cover's middle presser bears on the 0.25" square there.

The gap under the camera board is 1.5 mm (`wire_gap`), so the wires and the flat cable must lie flat there.

**Route:** behind the camera board, the cable lies along the pod's floor and leaves through a round hole in the lid's back plate, just above the floor and 16 mm right of centre. From there it runs back over the frame's pad and drops off its back edge, clear of the centred kickstand and its knob.

**Orientation:** put the socket's edge at the top, so the bottom middle is free for the cover's middle presser. If the picture comes out upside down, rotate it 180° in the tracker; that also swaps left and right.

## Parts and printing

The STLs are in `stl/`. All parts print in PLA or PETG.

[`mount.3mf`](mount.3mf) has every part on one plate, ready to slice. It includes all 4 dowels and both nuts. Each part:
- is in its print orientation from the table below, flat on the bed;
- is a separate object, named after its part, so supports can be set per part;
- has a gap around it: 6 mm between parts, 8 mm next to a supported part (frame, yoke, case) and 10 mm between two of those, for their supports and brims.

The parts take up 180 × 180 mm, centred on a 220 mm bed. `python make_3mf.py --bed 256` repacks them for another bed size.

![The parts on one plate](img/plate.png)
 The round cross holes in the frame (kickstand bore), yoke (cheek holes) and case (knob bore, pin socket) need supports. The case prints face up, its open back on the bed, so it also needs supports in the bay under the front wall and under the guards' lips; supports from the build plate reach all of them. Nothing else needs supports.

| Part | Orientation | Notes |
|---|---|---|
| `frame` | Top face down | Hooks 110 mm apart on the monitor's curve; 4 blind dowel holes in the pad's top; kickstand lugs underneath; support the kickstand bore |
| `yoke` | Bridge down | Four blind dowel holes in the bridge's base, opening onto the bed; support the two cheek holes |
| `dowel` | On end | Print 4. 4 mm × 8.9 mm pins with chamfered ends. |
| `case` | Face up, open back down | Open at the back and the bottom; the floor's slots run up the side walls' insides and across the front wall's. Support the bay under the front wall, the guards' lips, the knob bore and the pin socket |
| `case_usb` | Face up, open back down | Test case, for trying the camera before you have the LED board. It is the case plus a 13.5 × 8 mm hole in the top wall over the camera's USB-C socket, so an ordinary USB-C cable plugs in from above; the plug's moulded body passes down through the wall. Not on the print plate. Supports as for `case` |
| `cover` | Back plate's outer face down | The lid: an L of the back plate and the floor, which stands up from the plate. It needs no supports. 4 × M2 × 8 countersunk screws; a round hole in the plate for the cable |
| `pin` | Head down | Right pivot. It goes through the right cheek's round hole and is glued into the case. |
| `kickstand` | Flat | Add felt or rubber in the foot recess |
| `knob_tilt`, `knob_kick` | Head down | Printed M10 × 1.5 thumbscrews |
| `nut` | Flat | Print 2. One goes in the pod's left wall, one in the kickstand's right lug. |
| `plunger` | Flange down | The power button's plunger. It drops into its hole in the case's top wall from inside. |

The case and cover meet on square edges. Only their outside edges are rounded.

**The lid:** the cover is an L-shaped lid. Its back plate and the pod's floor are one piece. The floor has a rectangular tongue, 1.5 mm thick and flush with its top, on three edges:
- **Sides:** each side tongue reaches 2 mm into a slot in the side wall's inside.
- **Front:** the front tongue reaches 1 mm into a slot along the bottom of the front wall.

Slide the lid in from the back on the side tongues until the front tongue enters its slot and the plate seats on the case. The floor is then held on three sides, so pressing on the pod's bottom doesn't bend it. The floor's front edge stops 0.3 mm short of the front wall. There is 0.15 mm of clearance on each face. If the lid is tight, sand the tongues rather than the slots.

The top wall and the floor are 3 mm thick; the front wall is 2 mm.

**Gluing the yoke to the frame:**
- For PETG, use epoxy; superglue doesn't hold well on it. For PLA, epoxy or superglue both work.
- The dowels sit in blind holes: 3.5 mm deep in the frame's pad and 6 mm deep in the yoke's bridge. The holes have 0.15 mm clearance per side, and the dowels stop 0.3 mm short of each hole's end, to leave room for glue.
- The dowel holes need no supports. Both parts print with their holed face on the bed, so each hole's roof is a short 4.3 mm bridge.
- Clamp the yoke square to the frame while the glue sets.

## Assembly

1. Glue the four dowels into the yoke's base, then glue the yoke onto the frame with the dowels in its holes, and let the glue cure.
2. Solder the small parts, the USB wires and the flat cable to the LED board (see its README).
3. Drop the plunger into its hole in the case's top wall from inside, shank up.
4. Push the four IR LEDs and the green LED through their front-wall holes from inside, until their flanges stop against the wall.
5. Lower the LED board over their leads and onto its two pegs, so it rests on the flanges. Square pads ("K") take the cathodes. Solder the leads from the back, trim them to 1.5 mm or less, and put a dab of glue on each peg.
6. Solder the flat cable's other end to the camera board's four holes.
7. Drop a nut into its pocket inside the case's left wall.
8. Slide the camera board in from the back, bezels first, until the bezels stop on the guards' lips. The wires run under the camera board's bottom edge.
   - With a 46 mm LED board from the first order, the bezels can't pass its ends ([why](../led-board/README.md#width)), so it goes in with the camera. In step 5, solder the LEDs' leads but skip the glue, then draw the LED board, with its LEDs, back out of the case. After step 6, sit the LED board between the lens holders' barrels, behind the bezels, as far from the camera board as it will sit in the case. Put a dab of glue on each peg, then slide the camera and the LED board in together. The LEDs find their holes and the board its pegs as the bezels reach the lips.
9. Before soldering, thread the cable's bare-wire end through the round hole in the lid's back plate, from outside. Its jacket ends on the floor. Slide the lid in from the back, its floor under the camera board and its tongues in the side walls' slots, until its front edge enters the front wall's slot and the plate seats on the case. Keep the wires on top of the floor as it goes in. Fit the 4 screws. The lid's three pressers push on the board's ends and the middle of its bottom edge, and hold the bezels against the lips.
10. Set the case between the cheeks, lined up with their holes.
11. Push the pin through the right cheek's round hole into the case's socket, with a little glue on the pin's tip only.
12. Screw the tilt knob through the left cheek into the nut.
13. For the kickstand, put the other nut in the right lug's pocket, the kickstand between the lugs, and the kick knob through from the left.

The pivot is a separate pin because the yoke is one rigid piece. A stub moulded on the case could only enter a closed hole if the case slid 6 mm sideways, and the other cheek is in the way.

If the board rattles, put a little foam tape on the pressers.

## Geometry (from `part="checks"`)

- **Pod:** 102.8 wide × 28.6 deep × 25.2 tall. Ahead of its face: the LED bezel 3.1 mm, the bezels 4.2 mm, the LED domes 5.6 mm and the guards 5.8 mm.
- **Lenses:** 60.2 mm apart, 38.5 mm above the monitor top. The pod's face is 21.5 mm behind the monitor's front edge, so the lens fronts are 17.3 mm behind it.
- **Tilt:** −15° to +15°.
  - The lowest view ray clears the frame's front edge by 13° at −15°.
  - The pod clears the yoke's bridge by 6.5 mm.
- **Weight:** the camera's centre of gravity sits 35.8 mm behind the monitor's front edge. That is behind the back of any top up to 30 mm thick, which keeps the hooks loaded; thicker tops still work, with less margin.
- **Monitor fit:** tops up to 35 mm thick with a vertical back, or 31.5 mm with a back leaning 15°.
- **Curve:** on an 1800R monitor the frame's front edge comes 0.84 mm forward at the hooks.

## Build and test

```sh
sh hardware/mount/build.sh             # STLs into stl/, images into img/
python -m pytest hardware/mount/tests  # geometry checks and interference renders
```

The renders above come from [hardware/render](../render/README.md).
