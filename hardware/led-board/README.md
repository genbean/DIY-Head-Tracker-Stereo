# IR LED and power board

A 41.6 × 16 mm board that sits inside the camera pod, between its front wall and the camera board. It does three jobs:

- **Lights your face.** It drives the four TSHG6400 IR LEDs at a set current, from USB's 5 V.
- **Switches the camera.** A button on the pod's top turns the camera on and off without unplugging it. The camera is **always off after you plug it in**, until you press the button. It toggles when you **release** the button.
- **Shows when the camera can see.** A green light on the pod's front is wired to the camera's own power, so it is lit exactly when the camera has power. Nothing can turn the camera on with the light off.

![Front](img/front.png)
![Back](img/back.png)

A block diagram, the power budget and 3D renders of the board are in the [main README](../../README.md#electrical-construction).

## Width

The camera goes into the pod after this board, and its lens bezels (0.69" across, 2.370" apart) slide forward past the board's ends. So the board is 41.6 mm wide, which leaves 0.5 mm between each end and a bezel. The LEDs, the peg holes, the button and the wire pads are where they were, so it fits the same case.

**Boards from the first order are 46 mm wide. Don't trim them.** Copper runs right out to their ends: cutting them to 41.6 mm cuts both IR strings' sense vias, the left driver's (Q3's) emitter pad and C6's ground pad. Even a curved notch just big enough for a bezel would cut the right string's sense track and C6's pad. Fit a 46 mm board with the camera instead. Its ends pass between the lens holders' slim barrels (13 mm across, estimated; it fits if yours are 13.6 mm or less), so it can go in sitting on the camera, behind the bezels; see the camera's [Assembly](../mount/README.md#assembly) section.

## Circuit

The schematic is [led-board.pdf](led-board.pdf). In short:

- **Power switch:** a P-MOSFET (Q5) switches USB 5 V through to the camera, the IR LEDs and the green light. A flip-flop (U1) drives it. The button, debounced and buffered (U2), clocks the flip-flop. A power-on reset holds it off at plug-in.
- **IR LEDs:** two strings of two LEDs. Each string has a constant-current sink (Q1/Q2 and Q3/Q4), so the current doesn't depend on the LEDs or the USB voltage.
- **USB data:** D+ and D− pass from "USB IN" to "TO CAMERA" through an ESD protector (U3, USBLC6-2SC6), which clamps static discharge on them to ground.

## IR current

One resistor per string sets the current: R3 for one string, R4 for the other. Fit both with the same value.

| R3, R4 | Current per string | |
|---|---|---|
| 15 Ω | 40 mA | |
| **10 Ω** | **60 mA** | as ordered |
| 6.8 Ω | 88 mA | brightest; the LEDs' limit is 100 mA |

The BOM includes two of each swap value.

## What to buy

| What | Where |
|---|---|
| The bare board | JLCPCB: upload `fab/led-board-gerbers.zip` |
| Everything else on the board | Mouser: upload `fab/mouser_bom.csv` to Mouser's BOM tool. It includes spares and the swap resistors. |
| One green 3 mm LED | On the Mouser BOM (LTL-4231N) |
| 4-wire flat cable | Under 60 mm per board |
| 4 × TSHG6400 IR LEDs | Not on the Mouser BOM: buy them separately |

**JLCPCB settings:** 2 layers, 1.6 mm, HASL, any colour. Leave everything else at the default. The design fits JLCPCB's standard (cheapest) process, and DRC checks that on every build:
- 0.2 mm gaps and tracks at least 0.25 mm;
- 0.3 mm drills and 0.6 mm vias;
- 0.3 mm from copper to the board edge;
- 1.0 mm silkscreen text.

## Soldering

All the small parts are on the back, the side that faces the camera. They use hand-solderable footprints (0805, SOT-23, SOT-23-5, SOT-23-6, SOT-89). U1 is a TSSOP with 0.65 mm pitch, the hardest part; use flux and solder wick. Every part's reference (R1, Q3, U2…) is printed beside it on the silkscreen, the LEDs' on the front; `fab/assembly-back.pdf` and `fab/assembly-front.pdf` show the same at a larger scale.

1. **U1 and U2 first,** while the board is bare. Check U1's pin 1 dot.
2. **Then U3, the transistors and Q5,** then the resistors and capacitors. U3's pin 1 is marked by a dot or bevel on the chip; match it to the assembly drawing.
3. **SW1 last of the small parts.** Its actuator faces the board's top edge, and its two locating pegs go into the holes.
4. **Wires:**
   - Pass the four USB wires through the "USB IN" pads from the back: 5V red, D− white, D+ green, 0V black. Check your cable's colours with a meter.
   - Pass the flat cable through the "TO CAMERA" pads, in the same order: 5V, D−, D+, 0V.
   - Solder them on the front. Keep those joints flat (under 1 mm), because they face the pod's wall.
5. **LEDs:** these go in with the board in the pod. See the camera's Assembly section. Each LED's cathode (the flat side and the short lead) goes in the square pad marked "K".

**Before closing the pod,** plug in USB with the camera's end of the flat cable still loose. Check these:
- The green light is off at plug-in.
- One press turns the light on.
- There is 5 V on the flat cable's 5V wire only when the light is on.
- The IR LEDs glow in a phone camera (most phone cameras show 850 nm).

## Rebuilding

Edit `board.py`, which holds the circuit, parts, placement and routing, then run this from the repository root:

```sh
sh hardware/led-board/build.sh
```

The board file is rebuilt from `board.py` each time. Vias or tracks added by hand in KiCad belong in `board.py` too (`VIAS`, `TRACKS`): if the board file has any that `board.py` doesn't make, the build stops and lists them instead of overwriting them.

It regenerates the schematic and board and runs ERC and DRC with the schematic-parity check. It stops on any finding. Then it writes the Gerbers, the drill files, the BOM, the placement file, the drawings and the renders. `python -m pytest hardware/led-board/tests` checks the circuit maths, the topology, the Mouser part numbers, the board's fit in the case, and the design rules.
