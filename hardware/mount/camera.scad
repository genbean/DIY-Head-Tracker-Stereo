// DIY Head Tracker - stereo camera monitor mount (OpenSCAD 2021+)
//
// A monitor-top mount (frame, yoke, kickstand and printed M10 knobs) with a long, low pod for a dual-lens
// OV9281 board, 2560 x 800 (the SVPRO and MMlove listings show the same 80 x 16.5 mm board).
//
// A flat frame lies on the monitor's top with two hooks over the front bezel, far apart and well ahead of
// the camera; its front edge follows a curved monitor's radius (monitor_r). The camera rides in a yoke on the frame's rear pad, behind the monitor, and a kickstand
// under that pad reaches down onto the monitor's back. The camera's weight, behind the monitor, keeps the
// hooks pressed against the bezel and the kickstand on the back.
//
//   frame     : the plate (front bar with the hooks, two arms, the rear pad) and the kickstand's hinge lugs
//               under the pad. Prints upside down, top face on the bed.
//   yoke      : two cheeks and a bridge, glued flat onto the frame's pad. Four printed dowel pins line it up:
//               each sits in blind holes in the pad's top and the bridge's base. Both parts print with those
//               faces on the bed, so the holes open onto the bed and nothing needs support.
//   dowel     : the dowel pins (print 4), standing on end.
//   case      : the camera pod. Its tilt axis runs through its middle, so the camera's weight puts no
//               torque on the tilt lock. It sits between the cheeks' round holes: on its left, the tilt
//               knob screws into a nut in its wall; on its right, the pivot pin goes into a socket in its wall.
//               Four IR LEDs sit in a raised bezel on its front, between the lens guards. It is open at the
//               back and the bottom; the lid closes both. Prints face up, open back on the bed, with
//               supports (the bay under the front wall, the guards' lips).
//   pin       : the right pivot: a round pin glued into the pod, turning in the cheek's round hole. It is a
//               separate part because the pod could not get a moulded stub into a closed hole in a one-piece
//               yoke. Prints head down.
//   cover     : the lid: an L of the back plate and the bay's floor. The floor slides in from the back on a
//               rectangular tongue along each side, in slots in the side walls; a third tongue on its front
//               edge enters a slot in the front wall as the plate seats on the case;
//               four M2 x 8 countersunk screws then hold the plate. Three pressers on its inside push the
//               board forward, by its part-free ends and a clear square at its bottom middle, so the bezels
//               bear on the guards' lips and the board needs no mounting holes (set `holes` if yours has
//               them and you want standoffs as well). The USB cable passes through a round hole in the plate,
//               just above the floor and right of the kickstand lugs, so it drapes clear of them. Prints with the plate's
//               outer face down.
//
// USB: the cable comes in through the round hole in the cover and runs along the pod's floor behind the camera
// board; its jacket stops there and its four wires pass under the camera board's bottom edge (wire_gap) to
// the LED board's "USB IN" pads. A short 4-wire flat cable goes back the same way, at the other side, from
// the LED board's "TO CAMERA" pads to the four through-holes behind the camera's USB-C socket (5V, D-, D+,
// GND); the socket stays empty. Use a USB 2.0 cable (a cut-down USB-A cable will do) and keep D+ and D-
// twisted right up to the board. The socket's edge goes at the top; if the picture comes out upside
// down, rotate it 180 deg in the tracker (that also swaps left and right).
//
// Lenses: fixed in their holders. Each holder is a slim barrel from the board with a wide bezel at its front;
// the bezels pass through bores in the front wall and stand bezel_proud ahead of it, inside printed guard
// rings. A tapered lip on each guard laps the bezel's front face outside the glass and stops the board going
// forward; the cover's pressers push it there. To assemble, slide the board in from the back until the bezels
// stop on the lips, then slide the lid in under it and screw its plate on.
//
// IR LEDs: 4 x 5 mm 850 nm (Vishay TSHG6400) through holes in the front wall, their flanges against the
// wall, soldered to the IR LED and power board (hardware/led-board) right behind them. A raised bezel on the
// front, running between the guards, wraps their bodies up to the domes' base, so they light forward but not
// sideways. The board sits on two pegs on the wall's inside, between the lens holders' barrels; it drives the
// LEDs at a set current, carries a green power light that sits inset in a hole between the middle LEDs, and switches the camera's power
// with a button on its top edge, worked through the top wall by the plunger.
//   plunger   : the power button's plunger. Prints flange down; drop it into its hole from inside.
//   kickstand : a tapered arm with a felt pad recess on its foot. Prints flat.
//   knob_tilt, knob_kick, nut : printed M10 x 1.5 thumbscrews and their hex nuts (print 2 nuts). The nut and
//               the kick knob is short; the tilt knob is longer (it crosses the pod's wide side wall).
//
// Both adjustments are friction locks: loosen the knob, set the angle by hand, tighten.
//   tilt : the knob goes through the left cheek's round hole into a nut in the pod's left wall and clamps
//          the cheek between its head and the pod.
//   kick : the kickstand sits between two lugs; the knob squeezes the lugs onto it (the thin lug flexes).
//
// BOARD SIZE: the bezels, lens glass, board thickness, bezel spacing and reach are measured on an SVPRO board;
// the 80 x 16.5 mm board outline is from the listing, and the bezel's length (bezel_len) is an estimate.
// Measure yours and change the numbers under "camera board" before printing.
//
// Parts: part = "frame" | "yoke" | "case" | "case_usb" (test case) | "cover" | "pin" | "kickstand" | "knob_tilt" | "knob_kick" | "plunger"
//               | "nut" | "assembly" | "exploded"
//   openscad -D 'part="frame"' -o frame.stl camera.scad      (build.sh exports them all)
// Test entry points: part = "checks" (echoes CHECK lines) and "interference" (renders an overlap that
// must come out empty); tests/test_mount.py runs both.
//
// Frame: x = left -> right, y = toward the user, z up. The origin is the monitor's top-front edge, which
// sits in the hooks' inside corner. The camera looks along +y.
//
// Side view, user on the right:
//
//            .-----.
//            |(o o)|-- lenses        <- pod on its tilt axis, in the yoke
//           _|_____|_
//      ====|=========|=================.   <- frame on the monitor top, hooks over the bezel
//          (o)        monitor          |
//            \                         |
//             \                        |
//              o <- kickstand foot     |
//
// Statics: the camera's weight sits behind the monitor's back (checked for 10-30 mm tops at every tilt),
// so the mount wants to rotate backward about the monitor top. The hook lips stop that by pressing on the
// bezel's front, and the kickstand foot, well below the lips, pushes on the back: the two form a couple.

part = "assembly";
show_monitor = true;   // ghost a monitor's top edge in the assembly view
show_cover = true;     // assembly: false to see the board inside
monitor_t = 25;        // assembly: monitor thickness at the top edge
back_slope = 0;        // assembly: its back gets thicker by this much going down (deg)
cam_tilt = -5;         // assembly: camera tilt (deg, positive looks up)
explode = 30;          // exploded view spacing
which = "";            // interference: which pair to intersect
angle = 0;             // interference: tilt or kickstand angle for that pair
piece = "";            // part = "piece": one piece in its assembled place, for the renders (hardware/render)

/* ---- camera board: dual OV9281, SVPRO (measured; the lenses are fixed in their bezels) ---- */
IN         = 25.4;   // the measurements were taken in inches
board_w    = 80;     // board length (x)
board_h    = 16.5;   // board height (z): the bezels overhang its top and bottom edges
board_t    = 0.038 * IN;   // board thickness
baseline   = 2.370 * IN;   // bezel centre to bezel centre; they sit symmetrically about the centre
holes      = [];     // optional M2 standoffs, board-centre coordinates [x, z], e.g. [[-37, 0], [37, 0]]
hole_d     = 2.2;    // board mounting holes (M2); used only for the ghost board
bezel_d    = 0.69 * IN;    // each lens's bezel: the wide front of its holder, which can't be unscrewed
bezel_len  = 6;      // the bezel's wide section, back from its front face (under 0.24")
barrel_d   = 0.53 * IN;  // the slimmer holder behind it, down to the board (measured): the LED board's ends pass it
glass_d    = 0.585 * IN;   // the lens glass in the bezel's front face: the guard's lip stays outside it
bezel_reach = 0.935 * IN;  // bezel front to the board's back face
bezel_proud = 0.165 * IN;  // bezel front ahead of the pod's front face
press_zone = 0.160 * IN;   // the board's back has no parts this close to its two short edges: the cover presses there
back_clear = 7;      // behind the board: its parts, the solder joints and the USB cable lying behind them
board_gap  = 0.4;    // board edge to wall

/* ---- USB: cable soldered to the four through-holes behind the (unused) USB-C socket ---- */
usb_x      = 0;      // socket and pads, centre along the board
sock_h     = 3.2;    // socket height above the board's front face (ghost only)
pads_z     = board_h - 4.5;   // pad row above the board's bottom edge (ghost only): the socket and its
                     // through-holes are at the top edge, which leaves the bottom middle clear for a presser
cable_d    = 4.0;    // cable outside diameter
cable_hole = cable_d + 0.2;   // its round hole through the cover's back plate, just above the floor
cable_x    = 16;     // that hole: right of the kickstand lugs, so the cable drapes clear
usb_plug   = [13.5, 8.0];     // test case only (part = "case_usb"): a hole in the top wall over the camera's
                     // USB-C socket for a plug's moulded body (x, y), so a plain cable plugs in from above

/* ---- IR LEDs: 5 mm (T-1 3/4), 850 nm, Vishay TSHG6400, through the front wall between the lenses ---- */
led_x      = [-17, -7, 7, 17];   // LED centres along the pod
led_hole   = 5.2;    // through the front wall for the 5 mm body; the LED stops on its flange inside
led_flange = 5.8;    // flange diameter
led_len    = 8.6;    // flange's back face to the dome's tip
led_flange_t = 1.0;  // flange thickness: the LED board sits right behind the flanges
led_d      = 4.9;    // body, and its round dome's diameter
wire_gap   = 1.5;    // under the camera board: the USB wires and the flat cable pass round its bottom edge

/* ---- IR LED and power board (hardware/led-board; board.py holds the originals, tests check they agree) ---- */
// It sits between the front wall and the camera board, between the lens holders, on two pegs moulded on
// the wall's inside. The LEDs stand on its front; its parts and wire pads are on its back.
ledb_w     = 41.6;   // board.py BOARD_W: the bezels slide past its ends as the camera goes in (the first boards
                     // were 46 mm: they go in with the camera instead, see the assembly steps in README.md)
ledb_h     = 16;     // board.py BOARD_H; centred on the optical axis
ledb_t     = 1.6;
ledb_parts = 1.5;    // its back-side parts and trimmed leads, behind the board
peg_x      = [12, -12];   // board.py PEG_X, mirrored (scad x = -KiCad X)
peg_d      = 2.0;    // into the board's 2.3 mm holes
peg_len    = led_flange_t + ledb_t + 0.5;
sot89_q    = [18.5, -4.3, 270, -18.5, 4.25, 90];   // board.py PLACE Q1, Q3 (KiCad X, Y, rotation): the ghosts
                     // of the SOT-89 pass transistors, which KiCad doesn't mesh
ind_x      = 0;      // green power light (board.py IND_X): a 3 mm LED through the front wall
ind_hole   = 3.1;
ind_flange = 3.8;
ind_len    = 5.3;    // its flange's back face to its dome's tip
ind_csk    = 0.8;    // countersink round its hole in the LED bezel, so it shows from the side
// power button: SW1 (Alps SKRTLAE010) on the board's top edge, worked through the top wall by a plunger
btn_x      = 0;      // -board.py SW_ACT_X
sw_act_h   = 1.75;   // board.py SW_ACT_H: actuator centre behind the board's back face
sw_act_proud = 0.29; // board.py SW_ACT_PROUD: actuator face above the board's top edge
sw_travel  = 0.25;   // board.py SW_TRAVEL
sw_body    = [3.9, 3.5, 2.9];   // switch body: along the board, behind it, down from the actuator end
btn_hole   = 3.4;    // through the top wall
plunger_d  = 3.0;    // its shank
plunger_proud = 1.2; // shank's top above the pod's top at rest
plunger_flange_t = 0.8;   // inside, in a pocket in the wall's underside: keeps it in, bears on the actuator
plunger_flange = [6, 3.4];   // flange, along x and y: wide along the pod; it reaches forward only to the
                     // board's back face, so the board's top edge can't stop it
// wires under the camera board's bottom edge (scad x ranges): the USB cable's four wires go to the board's
// "USB IN" pads, the flat cable from its "TO CAMERA" pads to the camera's. Both pass the bottom edge either
// side of the cover's middle presser (0.25" wide), so it doesn't pinch them.
usb_wires_x = [4.0, 4.0 + 7.62 + 1.6];
flat_x     = [-4.0 - 7.62 - 1.6, -4.0];
usb_wire_d = 1.1;
flat_t     = 1.0;

/* ---- pod (camera case) ---- */
edge_r  = 1.5;       // radius on every outside edge
wall    = 2.0;       // front wall
tb_wall = 3.0;       // top wall, and the lid's floor
side_t  = 11;        // side walls: the left one holds the tilt nut, both take a cover screw beside it
cover_t = 2.0;       // the lid's back plate
boss_d  = 5.4;       // board standoffs (only with `holes`)
pilot_d = 1.6;       // M2 cuts its own thread in a 1.6 mm pilot
pilot_depth = 9;     // takes M2 x 6 pan head or M2 x 8 countersunk through the 1.6 mm board
// the lid's floor slides in from the back with a rectangular tongue along each side, in a slot in the side
// wall's inside, and a third along its front edge that enters a slot in the front wall as it seats, so the
// floor is held on three sides and pressing on it doesn't bend it. The tongues' tops are flush with the floor's.
slot_t  = 1.5;       // tongue thickness
slot_d  = 2.0;       // how far the side tongues reach into the side walls
front_d = 1.0;       // and the front tongue into the 2 mm front wall
slot_fit = 0.15;     // sliding clearance per face
lid_gap = 0.3;       // the floor stops this far short of the front wall (and its tongue short of its slot's end):
                     // the back plate seats first
presser_w = 3;       // cover pressers: on the board's back at its two ends, inside press_zone
presser_in = 2;      // presser centre, in from each board end
presser_gap = 0.45;  // the pressers stop this far short of the board's back (0.4 shorter than first printed,
                     // which pressed too hard: the print and the board's own bow take up the rest)
nub_w = 0.25 * IN;   // a third presser, at the middle of the board's back, its bottom edge level with the
nub_h = 0.25 * IN;   // board's: that 0.25" square of the back is clear of parts

/* ---- lens guards and the LED bezel on the pod's front ---- */
bore_fit  = 0.2;     // bezel to its bore through the front wall and the guard, per side
guard_t   = 1.4;     // guard ring's wall round each bezel (it stops just short of the outer IR LEDs' domes)
lip_d     = 15.5;    // the lip over the bezel's front face: its opening, just wider than the glass
lip_land  = 0.3;     // straight land at the opening, then the taper opens forward
lip_t     = 1.6;     // lip thickness at the bore: the guard's front stands this far ahead of the bezel's
lip_taper = 45;      // the taper's half angle (the lenses see 39.5 deg off axis in the corners)
guard_ch  = 0.6;     // chamfer on the guard's outer front edge
ledbz_h   = 12;      // the raised LED bezel between the guards: its height, centred on the axis
ledbz_r   = 1.0;     // its corner radius, seen from the front

/* ---- frame ---- */
bar_t      = 5;              // plate thickness; it lies flat on the monitor top
hook_front = 5;              // front face of the bar and hooks, ahead of the monitor's front face
bar_hw     = 62;             // front bar half width
bar_y0     = -6;             // front bar's back edge
hook_span  = 110;            // hook centre to centre: wide, and far ahead of the camera
hook_w     = 8;              // each hook's width
hook_drop  = 5;              // lip below the monitor's top edge: keep it on the bezel
monitor_r  = 1800;           // curved monitor's radius (1000R = 1000, 1500R, 1800R...), 0 for a flat one
top_chamfer = 1.2;           // on the plate's top edges

/* ---- yoke and tilt ---- */
setback    = 21.5;           // pod's front face behind the monitor's front edge (the bezels stand 4.2 mm ahead of it)
tilt_z     = 38;             // tilt axis (the pod's centre, and the lenses' axis) above the monitor top
tilt_range = [-15, 15];
ch_t       = 6;              // cheek thickness
ch_gap     = 0.2;            // pod side to cheek, each side
ch_r       = 11;             // cheek's rounded top, around the tilt axis
stub_d     = 9.6;            // right pivot pin, glued into the pod's right wall
slot_w     = 10.2;           // its round hole in the right cheek
pin_in     = 6;              // the pin's depth in the pod's wall
pin_hd     = 15;             // its head, outside the cheek
pin_ht     = 2;
vfov       = 2 * atan(400 / 914);   // vertical field: 1280 x 800 per lens at f = 914 px (70 deg horizontal)
diag_half  = atan(norm([640, 400]) / 914);   // half the diagonal field: the corners' rays, 39.5 deg off axis

/* ---- kickstand ---- */
kick_z     = -13;            // kickstand hinge below the monitor top; it sits under the yoke's back edge
monitors   = [10, 20, 30];   // monitor thicknesses at the top edge the checks cover (to ~34 with a vertical back)
kick_y     = -47;            // kickstand hinge axis behind the monitor's front edge
kick_len   = 55;             // hinge axis to foot centre
kick_range = [-30, 80];      // phi: 0 = straight down, positive swings the foot forward
kn_r       = 11;             // hinge lugs and the kickstand's hub
foot_r     = 5;              // foot: a rounded pad
felt_t     = 1;              // recess on the foot's working face for felt, rubber or heat-shrink
kx         = -2;             // the lug stack's offset in x, so it sits centred under the pad
kn_gap     = 0.2;            // per friction face; the knob closes it by flexing the thin lug
kn_t1      = 4;              // knob-side lug (flexes)
kn_tm      = 10;             // kickstand hub
kn_t3      = 8;              // nut-side lug, with the nut pocket

/* ---- printed M10 thumbscrews and nuts ---- */
thr_d    = 10;               // M10 x 1.5, printed
thr_p    = 1.5;
thread_clear = 0.6;          // on the diameter, nut vs bolt (0.3 printed too tight to turn)
hn_af    = 14;               // printed nut across flats
hn_t     = 5;
kh_d     = 20;               // knob head
kh_t     = 8;

/* ---- yoke glued to the frame, lined up by printed dowel pins ---- */
dowel_x  = [-40, -20, 20, 40];   // under the bridge, clear of the kickstand's lugs
dowel_d  = 4;
dowel_fit = 0.15;            // hole clearance per side
dowel_in = 6;                // blind hole depth in the yoke's bridge
dowel_fin = 3.5;             // and in the frame's 5 mm pad

/* ---- derived ---- */
y_front   = 4.5;                                // case frame: front face of the pod
y_fin     = y_front - wall;                     // inside of the front face
y_bz      = y_front + bezel_proud;              // bezel fronts, against the guards' lips
y_guard   = y_bz + lip_t;                       // guards' front faces
y_board_b = y_bz - bezel_reach;                 // board's back face: the cover's pressers push it forward
y_board_f = y_board_b + board_t;
y_cov_in  = y_board_b - back_clear;             // cover's inner face / back of the shell walls
y_back    = y_cov_in - cover_t;                 // back of the pod
y_ledbz   = y_fin - 0.05 + led_len - led_flange_t - led_d / 2;   // LED bezel's face: level with the domes' base
cav_w     = board_w + 2 * board_gap;
cav_up    = max(board_h / 2 + board_gap, bezel_d / 2 + 0.3);     // bay above the axis: the bezels pass through it
cav_h     = wire_gap + board_gap + board_h / 2 + cav_up;
case_hw   = cav_w / 2 + side_t;
cz_f      = tb_wall;                            // case frame: pod bottom at z = 0, the lid's floor top
cz_bb     = cz_f + wire_gap + board_gap;         // board's bottom edge
cz_o      = cz_bb + board_h / 2;                 // optical axis
y_lens    = y_bz;                                // lens fronts (case frame), outside the pod
bore_r    = bezel_d / 2 + bore_fit;              // bezel bore through the front wall and the guard
guard_r   = bore_r + guard_t;
cz_top    = cz_f + cav_h + tb_wall;
pv        = [(y_front + y_back) / 2, cz_top / 2];   // case frame: the tilt axis, at the pod's centre
LENS_X    = [-baseline / 2, baseline / 2];
tilt_axis = [-setback - (y_front - pv[0]), tilt_z];  // world (y, z)
pod_r     = norm([(y_front - y_back) / 2, cz_top / 2]);   // the pod's corners swing on this radius
yb_top    = tilt_z - pod_r - 3;                      // bridge between the cheeks, 3 mm under the pod's corners
ch_in     = case_hw + ch_gap;
ch_out    = ch_in + ch_t;
pad_hw    = ch_out + 1;                              // rear pad, just wider than the yoke
cov_sx    = case_hw - 3;                             // cover screws, in the side walls, outboard of the tilt nut
cov_sz    = cz_top - 3.2;                            // top pair above the knob's bore and the pin's socket,
cov_sz_lo = 3.2;                                     // bottom pair below them
COV       = [for (s = [-1, 1], z = [cov_sz_lo, cov_sz]) [s * cov_sx, z]];
pin_len   = pin_in - 0.3 + ch_gap + ch_t + 0.05;     // pin shank: 0.3 short of its socket's floor, head 0.05 off the cheek
bore_d    = thr_d + 0.6;                        // clearance bore for the knobs
nut_pd    = (hn_af + 0.4) / cos(30);            // nut pocket, across corners
x_nut_t   = -cav_w / 2 - hn_t - 0.2;            // tilt nut's outer face, on its pocket floor in the left wall
x_knob_t  = -ch_out - 0.05 - kh_t;              // tilt knob's head
knob_t_len = x_nut_t + hn_t - (x_knob_t + kh_t);   // shank: to the nut's inner face, short of the board
KM        = [kx - kn_tm / 2, kx + kn_tm / 2];      // kickstand hub, knob-side lug, nut-side lug (x ranges)
KB1       = [KM[0] - kn_gap - kn_t1, KM[0] - kn_gap];
KB3       = [KM[1] + kn_gap, KM[1] + kn_gap + kn_t3];
x_nut_k   = KB3[1] - hn_t - 0.2;                // kick nut's inner face, on its pocket floor
x_knob_k  = KB1[0] - 0.05 - kh_t;
knob_k_len = x_nut_k + hn_t - (x_knob_k + kh_t);
HOOK      = [[0, 1], [0, -hook_drop], [hook_front, -hook_drop], [hook_front, 1]];   // square lip, flat on the bezel
HOLES     = [for (h = holes) [h[0], cz_o + h[1]]];
PRESS_X   = [for (s = [-1, 1]) s * (board_w / 2 - presser_in)];
TILTS     = [for (t = [tilt_range[0]:2.5:tilt_range[1]]) t];
yb_y      = [tilt_axis[0] - 10, tilt_axis[0] + 10];  // bridge between the cheeks
ck_y      = [tilt_axis[0] - 16, tilt_axis[0] + 16];  // cheeks' base
kick_axis = [kick_y, kick_z];                        // world (y, z)
pad_y     = [min(ck_y[0], kick_y - kn_r - 1), ck_y[1]];   // rear pad: under the yoke and over the lugs
dowel_len = dowel_fin + dowel_in - 0.6;              // 0.3 short of each hole's end: room for glue
cav_top   = cz_f + cav_h;                            // inside of the top wall
ledb_f    = y_fin - 0.05 - led_flange_t - 0.05;      // LED board's front face, behind the LED flanges
ledb_b    = ledb_f - ledb_t;
ledb_top  = cz_o + ledb_h / 2;                       // its top edge, where the button is
sw_y      = ledb_b - sw_act_h;                       // the button's actuator (and the plunger's axis)
act_z     = ledb_top + sw_act_proud;                 // actuator face, at rest
pf_z0     = act_z + 0.05;                            // plunger flange's underside (on the actuator: 0.05 gap in the model)
pf_y      = [ledb_b - 0.25 - plunger_flange[1], ledb_b - 0.25];   // flange, behind the board's back face
pocket_top = pf_z0 + plunger_flange_t + 0.4;         // pocket in the top wall's underside, 0.4 of play above the flange
plunger_top = cz_top + plunger_proud;
// a curved monitor's top-front edge comes this far toward the user at x
function sag(x) = monitor_r > 0 ? monitor_r - sqrt(monitor_r * monitor_r - x * x) : 0;

$fn = 48;

/* ---- geometry: the pod on its tilt axis, the kickstand on the monitor's back ---- */
function rot(p, a) = [p[0] * cos(a) - p[1] * sin(a), p[0] * sin(a) + p[1] * cos(a)];
// case-frame (y, z) -> world, pod tilted by tilt (positive = looks up)
function cam_pt(p, tilt) = tilt_axis + rot(p - pv, tilt);
function cam_cg(tilt) = cam_pt([(y_front + y_back) / 2, cz_top / 2], tilt);
function lens_pt(tilt) = cam_pt([y_lens, cz_o], tilt);
// how far (deg) the field's lowest ray passes above the frame's front-top edge
function fov_margin(tilt) = let(l = lens_pt(tilt)) (tilt - vfov / 2) - atan2(bar_t - l[1], hook_front - l[0]);
// the pod's lowest point (its bottom corners, and the guards' bottoms in front of it) above the bridge
function swing_clear(tilt) = min([for (c = [[y_back, 0], [y_front, 0], [y_guard, cz_o - guard_r],
  [y_front, cz_o - guard_r]]) cam_pt(c, tilt)[1]]) - yb_top;
// where the USB cable leaves the cover (world), and how far behind a monitor's back it hangs
function cable_exit(tilt) = cam_pt([y_back, cz_f + cable_d / 2], tilt);

// The monitor's back: a plane through its top-back edge [-T, 0], getting thicker by bs (deg) going down.
function plane_dist(p, T, bs) = -(p[0] + T) * cos(bs) + p[1] * sin(bs);   // > 0 behind the back
function foot_pos(phi) = kick_axis + kick_len * [sin(phi), -cos(phi)];
function kick_gap(phi, T, bs) = plane_dist(foot_pos(phi), T, bs) - foot_r;
// kickstand angle that puts the foot on the back with the frame lying level on the monitor top
function kick_angle(T, bs = 0, lo = -30, hi = 90, n = 40) = n == 0 ? (lo + hi) / 2 :
  let(m = (lo + hi) / 2) kick_gap(m, T, bs) > 0 ? kick_angle(T, bs, m, hi, n - 1) : kick_angle(T, bs, lo, m, n - 1);
// How close anything but the foot comes to the monitor: the arm (a hull of the hub and foot circles) to its
// top-back corner, the hub (and the knob and nut on its axis, which are smaller) and the lugs to its back.
function kick_clear(T, phi, bs = 0) = let(a = kick_axis, f = foot_pos(phi)) min(
  min([for (i = [0:50]) let(t = i / 50) norm([-T, 0] - (a + t * (f - a))) - (kn_r + t * (foot_r - kn_r))]),
  plane_dist(a, T, bs) - kn_r,
  plane_dist([kick_axis[0] + kn_r, 0], T, bs));
// the thickest top the kickstand fits: everything but the foot clears the monitor by 0.5 mm
function t_max(bs) = max([for (T = [10:0.5:60]) if (kick_clear(T, kick_angle(T, bs), bs) > 0.5) T]);
function r1(v) = round(v * 10) / 10;
function r2(v) = round(v * 100) / 100;

assert(swing_clear(tilt_range[0]) >= 1 && swing_clear(tilt_range[1]) >= 1, "pod hits the bridge");
assert(yb_top >= bar_t + 4, "bridge too thin: raise tilt_z");
assert(cable_x - cable_d / 2 > KB3[1] + 2, "USB cable drapes onto the kickstand lugs");
assert(cable_x + cable_d / 2 < PRESS_X[1] - presser_w / 2 - 1, "USB cable hole under a cover presser");
assert(barrel_d < bezel_d && glass_d < lip_d && lip_d < bezel_d - 1.5, "the lip must clear the glass and still bear on the bezel's face");
assert(lip_d / 2 >= glass_d / 2 + lip_land * tan(diag_half) && lip_taper >= diag_half, "the guard's lip cuts into the lenses' view");
assert(cz_o - bezel_d / 2 > cz_f + 0.3, "bezels don't pass over the bay's floor");
assert(press_zone >= presser_in + presser_w / 2 + 0.3 && presser_in - presser_w / 2 >= 0, "cover pressers miss the board's part-free ends");
assert(pads_z - 0.8 > nub_h + 0.3, "the cover's middle presser lands on the camera's solder joints");
assert(cable_x - cable_d / 2 > nub_w / 2 + 1, "USB cable hole under the cover's middle presser");
assert(min(usb_wires_x[0], -flat_x[1]) >= nub_w / 2 + 0.5, "the cover's middle presser pinches the wires round the camera board's bottom edge");
assert(x_nut_t + hn_t < -board_w / 2 - 0.3, "tilt knob reaches the board");
assert(cz_top >= nut_pd + 2 * 1.5, "pod too low for the tilt nut: raise tb_wall");
assert(cz_f - slot_t - slot_fit >= 1.2, "the walls' ledges under the lid's tongues are too thin");
assert(cav_w / 2 + slot_d + slot_fit + 1 < cov_sx - pilot_d / 2, "the side slots run into the cover screws");
assert(wall - front_d - slot_fit >= 0.8, "the front wall is too thin behind its slot");
assert(y_board_f + sock_h / 2 + usb_plug[1] / 2 + 1 < sw_y - btn_hole / 2 && y_board_f + sock_h / 2 - usb_plug[1] / 2 > y_cov_in + 1,
       "the test case's USB plug hole runs into the plunger's hole or the case's back");
assert(cov_sx - pilot_d / 2 > -x_nut_t + 1.5, "left cover screws run into the tilt nut pocket");
assert(cov_sz - pilot_d / 2 > pv[1] + bore_d / 2 + 1, "top cover screws run into the knob's bore or the pin's socket");
assert(cov_sz_lo + pilot_d / 2 < pv[1] - bore_d / 2 - 1, "bottom cover screws run into the knob's bore or the pin's socket");
assert(case_hw - pin_in > cav_w / 2 + 1.5, "pin socket breaks into the camera bay");
assert(max([for (x = led_x) abs(x)]) + led_flange / 2 < baseline / 2 - barrel_d / 2 - 0.5, "LEDs run into the lens holders");
assert(max([for (x = led_x) abs(x)]) + led_hole / 2 < baseline / 2 - bore_r - 1, "LEDs too close to the bezel bores");
assert(max([for (x = led_x) abs(x)]) + led_d / 2 + 0.2 <= baseline / 2 - guard_r, "the guards run into the outer IR LEDs' domes");
assert(y_guard >= y_fin - 0.05 + led_len - led_flange_t, "LED domes stand ahead of the guards: the lenses see their side light");
assert(y_bz - bezel_len > y_fin, "bezels' wide section reaches back past the front wall, into the LED board's space");
assert(y_ledbz - (ledb_f + 0.01 + ind_len) > 0.3, "the power light stands proud of the LED bezel");
assert(ledbz_h / 2 < guard_r && ledbz_h > ind_hole + 2 * ind_csk + 2 && ledbz_h > led_hole + 3, "LED bezel's height");
assert(min([for (x = led_x) abs(x)]) - 1.27 - 0.5 > 4.47, "LED leads run into the USB-C socket");
assert(baseline / 2 + bezel_d / 2 <= board_w / 2 + 0.5, "bezels hang off the board's ends");
assert(baseline / 2 + guard_r < case_hw - 2, "guards stick out past the pod's sides");
assert(cz_o + guard_r < cz_top - 0.5 && cz_o - guard_r > 0.5, "guards stick out past the pod's top or bottom");
assert(min([for (p = concat(peg_x, [ind_x]), x = led_x) abs(p - x)]) >= led_flange / 2 + max(peg_d, ind_hole) / 2 + 0.5,
       "a peg or the power light runs into an IR LED's flange");
assert(ledb_w / 2 <= baseline / 2 - barrel_d / 2 - 0.5, "LED board runs into the lens holders");
// the camera goes in from the back with the LED board already on its pegs, so the bezels' wide section
// passes the board's ends on its way to the front wall
assert(ledb_w / 2 <= baseline / 2 - bezel_d / 2 - 0.5, "the bezels catch the LED board's ends as the camera goes in");
assert(ledb_top < cav_top - 0.3 && cz_o - ledb_h / 2 > cz_f + 0.3, "LED board doesn't fit the bay's height");
assert(abs(btn_x) + btn_hole / 2 < cav_w / 2 - 1 && abs(btn_x) + plunger_flange[0] / 2 + 0.3 < cov_sx - pilot_d / 2 - 1,
       "button hole runs into a cover screw or the side walls (and the tilt bore in them)");
assert(pocket_top < cz_top - 0.8, "plunger pocket leaves the top wall too thin");
assert(plunger_d < btn_hole && plunger_flange[0] > btn_hole + 1 &&
       pf_y[0] < sw_y - plunger_d / 2 && pf_y[1] >= sw_y + plunger_d / 2 - 0.01, "plunger flange doesn't hold it in its hole");
assert(max(usb_wire_d, flat_t) <= wire_gap && usb_wires_x[0] > flat_x[1], "wires don't fit under the camera board");

echo(str("pod ", r1(2 * case_hw), " wide x ", r1(y_front - y_back), " deep x ", r1(cz_top), " tall; lenses ",
         r1(baseline), " apart, ", r1(lens_pt(0)[1]), " mm above the monitor top; bezel fronts ", r1(y_lens - y_front),
         " mm proud of the pod, guards ", r1(y_guard - y_front), ", LED bezel ", r1(y_ledbz - y_front), "; lens fronts ",
         r1(-lens_pt(0)[0]), " mm behind the monitor's front at 0 deg"));

/* ---- helpers ---- */
// A prism along x from x0 to x1 with a convex (y, z) profile, every edge rounded to r.
function vsum(v, i = 0) = i >= len(v) ? 0 : v[i] + vsum(v, i + 1);
function ccw(p) = vsum([for (i = [0:len(p) - 1]) p[i][0] * p[(i + 1) % len(p)][1] - p[(i + 1) % len(p)][0] * p[i][1]]) > 0;
function lnrm(e, c) = c ? [-e[1], e[0]] : [e[1], -e[0]];
function inset(p, r) = let(n = len(p), c = ccw(p)) [for (i = [0:n - 1]) let(
  a = p[(i + n - 1) % n], b = p[i], d = p[(i + 1) % n],
  n1 = lnrm((b - a) / norm(b - a), c), n2 = lnrm((d - b) / norm(d - b), c)) b + r * (n1 + n2) / (1 + n1 * n2)];
module rprism(x0, x1, pts, r = edge_r) hull()
  for (q = inset(pts, r), x = [x0 + r, x1 - r]) translate([x, q[0], q[1]]) sphere(r = r, $fn = 24);

M_YZ = [[0, 0, 1, 0], [1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 0, 1]];
// a 2D (y, z) profile extruded along x from x0 to x1
module yz(x0, x1) multmatrix(M_YZ) translate([0, 0, x0]) linear_extrude(x1 - x0, convexity = 6) children();
// the same, for a convex profile, with every edge chamfered by c
module cyz(x0, x1, c = 0.8) hull() { yz(x0, x1) offset(delta = -c) children(); yz(x0 + c, x1 - c) children(); }
module rsq(ys, zs) translate([ys[0], zs[0]]) square([ys[1] - ys[0], zs[1] - zs[0]]);
// place a part built along +z onto an axis a = [y, z], its z = 0 at x
module on_axis(a, x) translate([x, a[0], a[1]]) rotate([0, 90, 0]) children();

/* ---------- printed threads ---------- */
// ISO-like 60 deg profile, single start: the radius at angle 360u around the axis, at the thread's start.
function thr_r(u, d, p) = let(h = 0.5413 * p, R = d / 2)
  u < 0.25 ? R - h : u < 0.5625 ? R - h + (u - 0.25) / 0.3125 * h : u < 0.6875 ? R : R - (u - 0.6875) / 0.3125 * h;
// A threaded rod from z = 0, at least len long. Its length is a whole number of slices (24 per turn), so two
// rods started a whole number of slices apart have the same facets and mate exactly; extra grows the radius.
module thread(d, p, len, extra = 0, n = 36) {
  k = 24; m = ceil(len * k / p);
  linear_extrude(m * p / k, twist = -360 * m / k, slices = m, convexity = 10)
    polygon([for (i = [0:n - 1]) let(u = i / n) (thr_r(u, d, p) + extra) * [cos(360 * u), sin(360 * u)]]);
}

/* ---------- knobs, nuts and the pivot pin ---------- */
// Knob: fluted head with a chamfered outer face, M10 shank len long; prints head down. The thread starts
// one pitch inside the head. plain = true draws the shank as a plain cylinder (fast, for the assembly views).
module knob(len, plain = false) {
  intersection() {
    linear_extrude(kh_t) difference() {
      circle(d = kh_d, $fn = 72);
      for (i = [0:15]) rotate(i * 22.5) translate([kh_d / 2 + 0.3, 0]) circle(r = 1.4, $fn = 16);
    }
    cylinder(h = kh_t, d1 = kh_d - 2.4, d2 = kh_d - 2.4 + 2 * kh_t, $fn = 72);
  }
  if (plain) translate([0, 0, kh_t - 0.01]) cylinder(d = thr_d, h = len + 0.01);
  else translate([0, 0, kh_t - thr_p]) intersection() {
    thread(thr_d, thr_p, len + thr_p);
    union() {
      cylinder(d = thr_d + 1, h = len + thr_p - 1);
      translate([0, 0, len + thr_p - 1.01]) cylinder(d1 = thr_d + 1, d2 = thr_d - 2, h = 1.01);   // lead-in
    }
  }
}
// Nut: hex, prints flat. s0 = how far along the knob's thread it sits (keeps the two threads in phase in the
// assembly; any value prints the same nut). A corner points along z, as in its pockets.
module nut(s0 = 0, plain = false) difference() {
  cylinder(d = hn_af / cos(30), h = hn_t, $fn = 6);
  if (plain) translate([0, 0, -1]) cylinder(d = thr_d, h = hn_t + 2);
  else {
    translate([0, 0, -s0 - thr_p]) thread(thr_d, thr_p, s0 + hn_t + 3 * thr_p, extra = thread_clear / 2);
    for (z = [-0.01, hn_t + 0.01]) translate([0, 0, z]) mirror([0, 0, z > 0 ? 1 : 0])
      cylinder(d1 = thr_d + 1, d2 = thr_d - 2, h = 1.5);   // countersinks, both faces
  }
}
// Pivot pin: shank from its tip at z = 0, chamfered tip, flat head. Prints head down.
module pin() {
  cylinder(d1 = stub_d - 1, d2 = stub_d, h = 0.5);
  translate([0, 0, 0.49]) cylinder(d = stub_d, h = pin_len - 0.49 + 0.01);
  translate([0, 0, pin_len]) cylinder(d = pin_hd, h = pin_ht);
}
// a knob with its head at x, and its nut at xn on the same axis, threads in phase
module knob_at(a, x, len, plain = false) on_axis(a, x) knob(len, plain);
module nut_at(a, xn, xk, plain = false) on_axis(a, xn) nut(xn - (xk + kh_t - thr_p), plain);
module knob_t(plain = false) knob_at(tilt_axis, x_knob_t, knob_t_len, plain);
module knob_k(plain = false) knob_at(kick_axis, x_knob_k, knob_k_len, plain);
module nut_k(plain = false) nut_at(kick_axis, x_nut_k, x_knob_k, plain);
module nut_t(plain = false) nut_at(pv, x_nut_t, x_knob_t, plain);   // case frame: it rides in the pod
module pin_t() on_axis(pv, case_hw - pin_in + 0.3) pin();           // case frame: glued in the pod

/* ---------- dowel pins (world: from a blind hole in the frame's top into one in the yoke's base) ---------- */
module dowel() {   // chamfered both ends; prints standing on end
  cylinder(d1 = dowel_d - 0.8, d2 = dowel_d, h = 0.4, $fn = 32);
  translate([0, 0, 0.39]) cylinder(d = dowel_d, h = dowel_len - 0.78, $fn = 32);
  translate([0, 0, dowel_len - 0.4]) cylinder(d1 = dowel_d, d2 = dowel_d - 0.8, h = 0.4, $fn = 32);
}
module dowels_placed() for (x = dowel_x) translate([x, tilt_axis[0], bar_t - dowel_fin + 0.3]) dowel();
module dowel_holes(z0, h) for (x = dowel_x) translate([x, tilt_axis[0], z0]) cylinder(d = dowel_d + 2 * dowel_fit, h = h, $fn = 32);

/* ---------- frame: plate with the hooks, the kickstand lugs underneath ---------- */
// a band between y0 and y1 from x0 to x1, following the monitor's curve
module band(x0, x1, y0, y1, n = 48) polygon(concat(
  [for (i = [0:n]) let(x = x0 + (x1 - x0) * i / n) [x, y0 + sag(x)]],
  [for (i = [n:-1:0]) let(x = x0 + (x1 - x0) * i / n) [x, y1 + sag(x)]]));
module plate2d() offset(r = -8) offset(r = 8) union() {   // the closing fillets every inside corner
  offset(r = 3) band(-bar_hw + 3, bar_hw - 3, bar_y0 + 3, hook_front - 3);   // front bar, on the curve
  for (s = [-1, 1]) hull() { translate([s * (bar_hw - 8), -2]) circle(r = 4.5); translate([s * (pad_hw - 5.5), tilt_axis[0] - 4]) circle(r = 4.5); }
  translate([-pad_hw + 5, pad_y[0] + 5]) offset(r = 5) square([2 * pad_hw - 10, pad_y[1] - pad_y[0] - 10]);
}
module plate() {
  n = 4; c = top_chamfer;
  linear_extrude(bar_t - c + 0.01, convexity = 6) plate2d();
  for (i = [0:n - 1]) translate([0, 0, bar_t - c + i * c / n])
    linear_extrude(c / n + (i < n - 1 ? 0.01 : 0), convexity = 6) offset(delta = -(i + 1) * c / n) plate2d();
}
module frame() difference() {
  union() {
    plate();
    // hooks, their inside faces on the monitor's curve, kept inside the plate's outline at its corners
    intersection() {
      translate([0, 0, -hook_drop]) linear_extrude(hook_drop + 1, convexity = 6) intersection() {
        band(-bar_hw - 2, bar_hw + 2, 0, hook_front);
        for (s = [-1, 1]) translate([s * hook_span / 2 - hook_w / 2, -50]) square([hook_w, 100]);
      }
      translate([0, 0, -hook_drop - 1]) linear_extrude(hook_drop + 2, convexity = 6) plate2d();
    }
    // kickstand lugs
    for (r = [KB1, KB3]) cyz(r[0], r[1])
      hull() { rsq([kick_axis[0] - kn_r, kick_axis[0] + kn_r], [-0.01, 1]); translate(kick_axis) circle(r = kn_r); }
  }
  // kickstand bore (round: print with supports) and the nut pocket on the right lug's outside
  yz(KB1[0] - 1, KB3[1] + 1) translate(kick_axis) circle(d = bore_d);
  yz(x_nut_k, KB3[1] + 1) translate(kick_axis) rotate(90) circle(d = nut_pd, $fn = 6);
  // blind dowel holes in the pad's top (they open onto the bed in print)
  dowel_holes(bar_t - dowel_fin, dowel_fin + 1);
}

/* ---------- yoke: two cheeks on a bridge ---------- */
module cheek2d() hull() { rsq(ck_y, [bar_t, bar_t + 1]); translate(tilt_axis) circle(r = ch_r); }
module yoke() difference() {
  union() {
    for (s = [-1, 1]) cyz(s < 0 ? -ch_out : ch_in, s < 0 ? -ch_in : ch_out) cheek2d();
    cyz(-ch_in - 1, ch_in + 1) rsq(yb_y, [bar_t, yb_top]);
  }
  // blind dowel holes in the bridge's base (they open onto the bed in print)
  dowel_holes(bar_t - 0.01, dowel_in + 0.01);
  // round holes (print with supports): the tilt knob's bore on the left, the pivot pin's on the right
  yz(-ch_out - 1, -ch_in + 1) translate(tilt_axis) circle(d = bore_d);
  yz(ch_in - 1, ch_out + 1) translate(tilt_axis) circle(d = slot_w);
}

/* ---------- pod: camera box on its tilt axis (case frame: bottom at z = 0) ---------- */
// The front: a guard ring round each bezel, with a tapered lip over the bezel's front face that stops the
// board going forward (the cover's pressers push it there), and between the guards a raised LED bezel whose
// face is level with the IR LEDs' domes' base, so they light forward but not sideways. The green power
// light sits inset in it.
// It prints face up, open back on the bed: support the bay under the front wall and the guards' lips, and the
// round holes across it (knob bore, pin socket).
module guard() {   // round a bezel, along +z from the pod's front face (z = 0), less its bore
  h = y_guard - y_front + edge_r;
  translate([0, 0, -edge_r]) {
    cylinder(r = guard_r, h = h - guard_ch, $fn = 96);
    translate([0, 0, h - guard_ch - 0.01]) cylinder(r1 = guard_r, r2 = guard_r - guard_ch, h = guard_ch + 0.01, $fn = 96);
  }
}
module guard_bore() {   // the bezel's bore up to its front face, then the lip's opening: a land, then the taper
  translate([0, 0, -wall - 1]) cylinder(r = bore_r, h = wall + 1 + bezel_proud, $fn = 96);
  translate([0, 0, bezel_proud - 0.01]) cylinder(d = lip_d, h = lip_land + 0.02, $fn = 96);
  t = lip_t - lip_land;
  translate([0, 0, bezel_proud + lip_land])
    cylinder(d1 = lip_d, d2 = lip_d + 2 * (t + 1) * tan(lip_taper), h = t + 1, $fn = 96);
}
module ledbz2d() offset(r = ledbz_r) offset(delta = -ledbz_r) square([baseline, ledbz_h], center = true);
// the lid's floor tongues, and (grown by c) the case's slots for them: one along each side, from y0 to y1,
// and one along the front edge, reaching to y1 + front_d. Their tops are flush with the floor's.
module tongues(y0, y1, c = 0) {
  e = cav_w / 2 - slot_fit;   // the floor's side edges
  for (m = [0, 1]) mirror([m, 0, 0])
    translate([e - 0.01 - c, y0, cz_f - slot_t - c]) cube([slot_d + slot_fit + 0.01 + 2 * c, y1 - y0, slot_t + 2 * c]);
  translate([-e - c, y1 - 0.01, cz_f - slot_t - c]) cube([2 * e + 2 * c, front_d + 0.01 + c, slot_t + 2 * c]);
}
module case_body() difference() {
  union() {
    difference() {
      union() {
        intersection() {   // shell: rounded edges, but square where it meets the cover
          rprism(-case_hw, case_hw, [[y_cov_in - 2 * edge_r, 0], [y_front, 0], [y_front, cz_top], [y_cov_in - 2 * edge_r, cz_top]]);
          translate([-case_hw - 1, y_cov_in, -1]) cube([2 * case_hw + 2, y_front - y_cov_in + 1, cz_top + 2]);
        }
        // the guards, and the raised LED bezel running between them (its ends lie inside them)
        for (x = LENS_X) translate([x, y_front, cz_o]) rotate([-90, 0, 0]) guard();
        translate([0, y_front - 0.01, cz_o]) rotate([-90, 0, 0]) linear_extrude(y_ledbz - y_front + 0.01) ledbz2d();
      }
      // camera bay, open at the back and the bottom (the lid's floor closes it), and the slots for the floor's tongues
      translate([-cav_w / 2, y_cov_in - 1, -1]) cube([cav_w, y_fin - y_cov_in + 1, cz_f + cav_h + 1]);
      tongues(y_cov_in - 1, y_fin, slot_fit);
      // the bezels' bores through the front wall and the guards, with the lips
      for (x = LENS_X) translate([x, y_front, cz_o]) rotate([-90, 0, 0]) guard_bore();
      // IR LEDs, pushed through from inside, and the green power light between them
      for (x = led_x) translate([x, y_fin - 1, cz_o]) rotate([-90, 0, 0]) cylinder(d = led_hole, h = y_ledbz - y_fin + 2, $fn = 32);
      translate([ind_x, y_fin - 1, cz_o]) rotate([-90, 0, 0]) {
        cylinder(d = ind_hole, h = y_ledbz - y_fin + 2, $fn = 32);
        translate([0, 0, y_ledbz - y_fin + 1 - ind_csk]) cylinder(d1 = ind_hole, d2 = ind_hole + 2 * ind_csk + 0.02, h = ind_csk + 0.01, $fn = 32);
      }
      // power button: the plunger's hole through the top wall, and the pocket under it for its flange
      translate([btn_x, sw_y, cav_top - 1]) cylinder(d = btn_hole, h = tb_wall + 2, $fn = 32);
      translate([btn_x - plunger_flange[0] / 2 - 0.3, pf_y[0] - 0.3, cav_top - 0.01])
        cube([plunger_flange[0] + 0.6, pf_y[1] - pf_y[0] + 0.6, pocket_top - cav_top + 0.01]);
      // cover screw pilots
      for (c = COV) translate([c[0], y_cov_in - 0.01, c[1]]) rotate([-90, 0, 0]) cylinder(d = pilot_d, h = 8, $fn = 16);
    }
    // optional standoffs from the back of the front face to the board (they print standing)
    for (h = HOLES) translate([h[0], y_fin + 0.01, h[1]]) rotate([90, 0, 0]) cylinder(d = boss_d, h = y_fin - y_board_f + 0.01);
    // pegs for the LED board, chamfered tips (they print standing)
    for (x = peg_x) translate([x, y_fin + 0.01, cz_o]) rotate([90, 0, 0]) {
      cylinder(d = peg_d, h = peg_len - 0.3 + 0.01, $fn = 24);
      translate([0, 0, peg_len - 0.3]) cylinder(d1 = peg_d, d2 = peg_d - 0.6, h = 0.3, $fn = 24);
    }
  }
  for (h = HOLES) translate([h[0], y_board_f - 0.01, h[1]]) rotate([-90, 0, 0]) cylinder(d = pilot_d, h = pilot_depth, $fn = 16);

  // pivot pin's socket in the right wall (a glue fit)
  yz(case_hw - pin_in, case_hw + 1) translate(pv) circle(d = stub_d + 0.15);
  // tilt nut pocket, open to the bay (a corner along z: the flat above it in print is a short bridge),
  // and the knob's bore through the left wall
  translate([x_nut_t, pv[0], pv[1]]) rotate([0, 90, 0]) cylinder(d = nut_pd, h = -cav_w / 2 - x_nut_t + 1, $fn = 6);
  yz(-case_hw - 1, -cav_w / 2 + 0.01) translate(pv) circle(d = bore_d);
}

/* ---------- test case: for trying the camera before the LED board exists ---------- */
// The case with a hole through its top wall over the camera's USB-C socket (on the board's front face, at its
// top edge, facing up), big enough for a plug's moulded body to pass down through the wall into the socket.
module case_usb() difference() {
  case_body();
  translate([usb_x - usb_plug[0] / 2, y_board_f + sock_h / 2 - usb_plug[1] / 2, cav_top - 1]) cube([usb_plug[0], usb_plug[1], tb_wall + 2]);
}

/* ---------- cover: the lid, an L of the back plate and the bay's floor ---------- */
// The floor slides in from the back on its two side tongues until its front tongue enters the front wall's
// slot and the back plate seats on the case; four screws then hold the plate. Prints with the plate's outer face down and the floor standing up from it.
module cover() difference() {
  union() {
    intersection() {   // rounded edges, but square where it meets the case
      rprism(-case_hw, case_hw, [[y_back, 0], [y_cov_in + 2 * edge_r, 0], [y_cov_in + 2 * edge_r, cz_top], [y_back, cz_top]]);
      translate([-case_hw - 1, y_back - 1, -1]) cube([2 * case_hw + 2, y_cov_in - y_back + 1, cz_top + 2]);
    }
    // the floor, from the plate to just short of the front wall, and its tongues: one along each side, one
    // along the front edge
    translate([-cav_w / 2 + slot_fit, y_cov_in - 0.01, 0]) cube([cav_w - 2 * slot_fit, y_fin - lid_gap - y_cov_in + 0.01, cz_f]);
    tongues(y_cov_in - 0.01, y_fin - lid_gap);
    // pressers: push the board forward by its part-free ends and the clear square at its bottom middle, so
    // the bezels bear on the guards' lips
    for (x = PRESS_X) translate([x - presser_w / 2, y_cov_in - 0.01, cz_bb + 1]) cube([presser_w, y_board_b - presser_gap - y_cov_in + 0.01, board_h - 2]);
    translate([-nub_w / 2, y_cov_in - 0.01, cz_bb]) cube([nub_w, y_board_b - presser_gap - y_cov_in + 0.01, nub_h]);
  }
  // M2 countersunk screws
  for (c = COV) translate([c[0], y_back - 1, c[1]]) rotate([-90, 0, 0]) {
    cylinder(d = 2.4, h = cover_t + 2, $fn = 24);
    translate([0, 0, 1 - 0.01]) cylinder(d1 = 4.4, d2 = 2.4, h = 1.0, $fn = 32);
    cylinder(d = 4.4, h = 1, $fn = 32);
  }
  // the USB cable's round hole through the back plate, just above the floor: thread the bare-wire end
  // through it before soldering
  translate([cable_x, y_back - 1, cz_f + cable_hole / 2]) rotate([-90, 0, 0]) cylinder(d = cable_hole, h = cover_t + 1.01, $fn = 32);
}

/* ---------- power button plunger (case frame, at rest on the switch) ---------- */
// Flange under the top wall, in its pocket: wider than the hole so the plunger can't fall out, and behind
// the LED board only, so the board's top edge can't stop it. The shank comes up through the hole and stands
// plunger_proud above the pod. Drop it into its hole from inside before fitting the board. Prints flange down.
module plunger() {
  translate([btn_x - plunger_flange[0] / 2, pf_y[0], pf_z0]) cube([plunger_flange[0], pf_y[1] - pf_y[0], plunger_flange_t]);
  translate([btn_x, sw_y, pf_z0 + plunger_flange_t - 0.01]) {
    h = plunger_top - (pf_z0 + plunger_flange_t) + 0.01;
    cylinder(d = plunger_d, h = h - 0.5, $fn = 32);
    translate([0, 0, h - 0.5 - 0.01]) cylinder(d1 = plunger_d, d2 = plunger_d - 1, h = 0.51, $fn = 32);   // rounded-off top
  }
}

/* ---------- kickstand ---------- */
// Side profile with the hinge at the origin and the arm hanging straight down; kn_tm thick along +z, which is
// also how it prints.
module kick2d() hull() { circle(r = kn_r); translate([0, -kick_len]) circle(r = foot_r); }
module kickstand() difference() {
  c = 0.8;
  hull() { linear_extrude(kn_tm) offset(delta = -c) kick2d(); translate([0, 0, c]) linear_extrude(kn_tm - 2 * c) kick2d(); }
  translate([0, 0, -1]) cylinder(d = bore_d, h = kn_tm + 2);
  // felt / rubber recess on the foot's working face (the side that meets the monitor)
  translate([0, -kick_len, 1.5]) linear_extrude(kn_tm - 3) intersection() {
    difference() { circle(r = foot_r + 1); circle(r = foot_r - felt_t); }
    polygon([[0, 0], 10 * [cos(-100), sin(-100)], 10 * [cos(-60), sin(-60)], 10 * [cos(-30), sin(-30)], 10 * [cos(5), sin(5)]]);
  }
}

/* ---------- placement ---------- */
module pod_placed(tilt) translate([0, tilt_axis[0], tilt_axis[1]]) rotate([tilt, 0, 0]) translate([0, -pv[0], -pv[1]]) children();
module kick_placed(phi) multmatrix(M_YZ) translate([kick_axis[0], kick_axis[1], KM[0]]) rotate([0, 0, phi]) kickstand();

/* ---------- ghosts for the assembly ---------- */
// a lens holder: the slim barrel from the board, then the wide bezel, its front 0.01 short of the guard's lip
module holder_ghost(x) translate([x, y_board_f - 0.01, cz_o]) rotate([-90, 0, 0])
  cylinder(d = barrel_d, h = y_bz - bezel_len - y_board_f + 0.02, $fn = 48);
module bezel_ghost(x) translate([x, y_bz - bezel_len, cz_o]) rotate([-90, 0, 0]) difference() {
  cylinder(d = bezel_d, h = bezel_len - 0.01, $fn = 96);
  translate([0, 0, bezel_len - 0.6]) cylinder(d = glass_d, h = 1, $fn = 96);   // the glass sits a little back
}
module board_ghost() {
  color("DarkGreen") difference() {
    translate([-board_w / 2, y_board_b, cz_o - board_h / 2]) cube([board_w, board_t, board_h]);
    for (h = HOLES) translate([h[0], y_board_b - 1, h[1]]) rotate([-90, 0, 0]) cylinder(d = hole_d, h = board_t + 2, $fn = 16);
  }
  for (x = LENS_X) {
    color("DimGray") holder_ghost(x);
    color("Black") bezel_ghost(x);
  }
  color("Silver") translate([usb_x - 4.47, y_board_f, cz_bb + board_h - 7.35]) cube([8.94, sock_h, 7.35]);   // USB-C socket (unused), at the top edge
  color("Gold") for (i = [-1.5:1:1.5]) translate([usb_x + i * 2.54, y_board_b + 0.01, cz_bb + pads_z])
    rotate([90, 0, 0]) cylinder(d = 1.6, h = 1.5, $fn = 12);                                          // solder joints
}
// the IR LEDs (case frame): flange against the front wall's inside, body and dome through it
module led_ghost() color("LightSteelBlue") for (x = led_x) translate([x, y_fin - 0.05, cz_o]) rotate([-90, 0, 0]) {
  translate([0, 0, -1]) cylinder(d = led_flange, h = 1, $fn = 24);
  cylinder(d = 4.9, h = led_len - 1 - 2.45, $fn = 24);
  translate([0, 0, led_len - 1 - 2.45]) sphere(d = 4.9, $fn = 24);
}
// the IR LED and power board (case frame): the board on its pegs, its back-side parts as a slab, the
// button (SW1) on its top edge and the green power light (D5) on its front, through the wall
module ledb_ghost() {
  color("DarkGreen") difference() {
    translate([-ledb_w / 2, ledb_b, cz_o - ledb_h / 2]) cube([ledb_w, ledb_t, ledb_h]);
    for (x = peg_x) translate([x, ledb_b - 1, cz_o]) rotate([-90, 0, 0]) cylinder(d = 2.3, h = ledb_t + 2, $fn = 24);
  }
  color("DimGray") difference() {
    translate([-ledb_w / 2 + 1, ledb_b - ledb_parts, cz_o - ledb_h / 2 + 1]) cube([ledb_w - 2, ledb_parts - 0.01, ledb_h - 2]);
    for (x = peg_x) translate([x, ledb_b - ledb_parts - 1, cz_o]) rotate([-90, 0, 0]) cylinder(d = 3.2, h = ledb_parts + 2, $fn = 24);
  }
  color("WhiteSmoke") {
    translate([btn_x - sw_body[0] / 2, ledb_b - sw_body[1], ledb_top - 0.54 - sw_body[2]]) cube(sw_body);
    translate([btn_x - 0.75, sw_y - 0.6, ledb_top - 0.55]) cube([1.5, 1.2, 0.55 + sw_act_proud]);   // actuator
  }
  color("LimeGreen") translate([ind_x, ledb_f + 0.01, cz_o]) rotate([-90, 0, 0]) {
    cylinder(d = ind_flange, h = 1, $fn = 24);
    cylinder(d = 3.0, h = 1 + 2.8, $fn = 24);
    translate([0, 0, 3.8]) sphere(d = 3.0, $fn = 24);
  }
}
// the soldered USB cable (case frame; assembly views only): its jacket ends on the floor behind the camera
// board, where its wires turn under the board to the LED board; out through the cover.s hole, back over
// the frame's pad and down behind the monitor
module cable_ghost(len = 45) color("Black") {
  r = cable_d / 2 - 0.05; yc = y_board_b - 1.5 - cable_d / 2; zf = cz_f + cable_d / 2;
  yp = pv[0] + pad_y[0] - 3 - tilt_axis[0]; zp = pv[1] + bar_t - tilt_axis[1] + r + 0.5;   // over the pad's back edge
  P = [[(usb_wires_x[0] + usb_wires_x[1]) / 2, yc, zf], [cable_x, yc, zf], [cable_x, y_back - 4, zf], [cable_x, y_back - 8, zp + 2],
       [cable_x, yp + 3, zp], [cable_x, yp, zp - 3], [cable_x, yp, -len]];
  for (i = [0:len(P) - 2]) hull() { translate(P[i]) sphere(r = r, $fn = 16); translate(P[i + 1]) sphere(r = r, $fn = 16); }
}
module monitor() {   // in slices along its curve
  d = 90; w = 200; n = 40;
  for (i = [0:n - 1]) let(x = -w / 2 + i * w / n) translate([x, sag(x + w / n / 2), 0])
    rotate([90, 0, 90]) linear_extrude(w / n + 0.01)
      polygon([[0, 0], [0, -d], [-monitor_t - d * tan(back_slope), -d], [-monitor_t, 0]]);
}
C_PRINT = "#46505a"; C_POD = "#2f6690"; C_KNOB = "#f08c28";
module pod_group(tilt, cover_off = 0) pod_placed(tilt) {
  color(C_POD) case_body();
  if (show_cover) color(C_POD) translate([0, -cover_off, 0]) cover();
  color(C_KNOB) nut_t(true);
  color(C_POD) pin_t();
  board_ghost();
  led_ghost();
  ledb_ghost();
  color(C_KNOB) plunger();
  if (show_cover && cover_off == 0) cable_ghost();
}

/* ---------- output ---------- */
if (part == "frame") translate([0, 0, bar_t]) rotate([180, 0, 0]) frame();               // top face down
else if (part == "yoke") translate([0, 0, -bar_t]) yoke();                                // bridge down
else if (part == "dowel") dowel();                                                       // on end: print 4
else if (part == "case") translate([0, 0, -y_cov_in]) rotate([90, 0, 0]) case_body();    // face up, open back down
else if (part == "case_usb") translate([0, 0, -y_cov_in]) rotate([90, 0, 0]) case_usb(); // the test case, the same way
else if (part == "cover") translate([0, 0, -y_back]) rotate([90, 0, 0]) cover();          // outer face down
else if (part == "kickstand") kickstand();                                               // flat
else if (part == "pin") translate([0, 0, pin_len + pin_ht]) rotate([180, 0, 0]) pin();    // head down
else if (part == "knob_tilt") knob(knob_t_len);                                          // head down
else if (part == "knob_kick") knob(knob_k_len);
else if (part == "nut") nut();                                                           // flat
else if (part == "plunger") translate([-btn_x, -sw_y, -pf_z0]) plunger();                // flange down
else if (part == "interference") {
  if (which == "knob_tilt") {
    echo("CHECK interference which=knob_tilt");
    intersection() { knob_t(); union() { yoke(); pod_placed(0) { case_body(); cover(); nut_t(); pin_t(); board_ghost(); } } }
  }
  if (which == "knob_kick") {
    echo("CHECK interference which=knob_kick");
    intersection() { knob_k(); union() { frame(); nut_k(); kick_placed(0); } }
  }
  if (which == "pin") {   // the pivot pin in its socket and the right cheek's hole
    echo("CHECK interference which=pin");
    intersection() { pod_placed(0) pin_t(); union() { yoke(); frame(); pod_placed(0) { case_body(); cover(); board_ghost(); } } }
  }
  if (which == "yoke_frame") {   // the yoke on the frame, and the dowels in both parts' holes
    echo("CHECK interference which=yoke_frame");
    union() { intersection() { yoke(); frame(); } intersection() { dowels_placed(); union() { yoke(); frame(); kick_placed(0); } } }
  }
  if (which == "pod") {
    echo("CHECK interference which=pod");
    intersection() { pod_placed(angle) { case_body(); cover(); pin_t(); led_ghost(); plunger(); } union() { yoke(); frame(); knob_t(true); } }
  }
  if (which == "kick") {
    echo("CHECK interference which=kick");
    intersection() { kick_placed(angle); union() { frame(); yoke(); knob_k(true); nut_k(true); } }
  }
  if (which == "board") {   // both boards, holders, lenses, solder joints, LEDs and the plunger in the closed pod
    echo("CHECK interference which=board");
    union() {
      intersection() { union() { board_ghost(); led_ghost(); ledb_ghost(); plunger(); } union() { case_body(); cover(); nut_t(true); } }
      intersection() { ledb_ghost(); union() { board_ghost(); led_ghost(); plunger(); } }
      intersection() { plunger(); board_ghost(); }
    }
  }
}
else if (part == "checks") {
  for (T = monitors, bs = [0, 15]) let(phi = kick_angle(T, bs))
    echo(str("CHECK kick T=", T, " bs=", bs, " phi=", r2(phi), " foot_z=", r2(foot_pos(phi)[1]),
             " clear=", r2(kick_clear(T, phi, bs))));
  for (t = [tilt_range[0], 0, tilt_range[1]]) echo(str("CHECK fov tilt=", t, " margin=", r2(fov_margin(t))));
  for (T = monitors, t = tilt_range) echo(str("CHECK cg T=", T, " tilt=", t, " cg_y=", r2(cam_cg(t)[0])));
  for (t = tilt_range) echo(str("CHECK swing tilt=", t, " clear=", r2(swing_clear(t))));
  // the cable leaves the cover this far behind each monitor's back (it then drapes off the pad behind it)
  for (T = monitors) echo(str("CHECK cable T=", T, " clear=", r2(-T - max([for (t = TILTS) cable_exit(t)[0]]) - cable_d / 2)));
  // LED board: its parts to the camera's USB-C socket, and its button to anything on the camera board as
  // tall as that socket
  echo(str("CHECK ledb gap_to_camera=", r2(ledb_b - ledb_parts - (y_board_f + sock_h)),
           " sw_gap=", r2(ledb_b - sw_body[1] - (y_board_f + sock_h))));
  // the plunger's top above the pod's top once the switch has operated
  echo(str("CHECK plunger travel_left=", r2(plunger_proud - sw_travel)));
  echo(str("CHECK wires gap=", r2(wire_gap - max(usb_wire_d, flat_t)), " apart=", r2(usb_wires_x[0] - flat_x[1])));
  // the camera against the guards' lips: bezels' stand-out, bezel front to the board's back (where the pressers
  // stop), how far the lip laps the bezel's face, the lip's opening outside the glass, the pressers' inner
  // edge in from the board's end, the green light's inset and the IR LEDs' domes above the LED bezel
  echo(str("CHECK camera proud=", r2(y_bz - y_front), " reach=", r2(y_bz - y_board_b), " lap=", r2(bezel_d / 2 - lip_d / 2),
           " glass_clear=", r2(lip_d / 2 - glass_d / 2), " press_in=", r2(presser_in + presser_w / 2),
           " press_gap=", r2(presser_gap), " nub_w=", r2(nub_w), " nub_h=", r2(nub_h),
           " ind_inset=", r2(y_ledbz - (ledb_f + 0.01 + ind_len)), " dome=", r2(y_fin - 0.05 + led_len - led_flange_t - y_ledbz)));
  for (T = [10, 15, 20, 25, 30])
    echo(str("TABLE kickstand angle for a ", T, " mm top: ", round(kick_angle(T, 0)), " deg (vertical back), ",
             round(kick_angle(T, 15)), " deg (back 15 deg)"));
  echo(str("TABLE knob shanks: tilt ", r1(knob_t_len), " mm, kickstand ", r1(knob_k_len), " mm; LED domes ",
           r1(led_len - 1 - wall), " mm proud of the pod; frame's front edge on the curve: hooks ", r2(sag(hook_span / 2)),
           " mm, ends ", r2(sag(bar_hw)), " mm ahead of the centre"));
  echo(str("TABLE thickest monitor top: ", t_max(0), " mm (vertical back), ", t_max(15), " mm (back 15 deg)"));
}
else if (part == "assembly") {
  phi = kick_angle(monitor_t, back_slope);
  echo(str("assembly: ", monitor_t, " mm monitor, kickstand at ", r1(phi), " deg, camera tilt ", cam_tilt, " deg"));
  color(C_PRINT) { frame(); yoke(); dowels_placed(); kick_placed(phi); }
  color(C_KNOB) { knob_t(true); knob_k(true); nut_k(true); }
  pod_group(cam_tilt);
  if (show_monitor) %monitor();
}
else if (part == "exploded") {
  phi = kick_angle(monitor_t, back_slope);
  color(C_PRINT) {
    frame();
    translate([0, 0, explode]) yoke();
    translate([0, 0, -explode / 2]) dowels_placed();
    translate([0, 0, -explode]) kick_placed(phi);
  }
  color(C_KNOB) {
    translate([-explode, 0, explode]) knob_t(true);
    translate([-explode, 0, -explode]) knob_k(true);
    translate([explode, 0, -explode]) nut_k(true);
  }
  translate([0, 0, 2 * explode]) pod_group(0, explode / 2);
}
else if (part == "piece") {
  // One piece at a time, in world coordinates as assembled, the pod level (tilt 0), for hardware/render.
  // piece = "info" echoes the coordinates the renderer needs instead.
  phi = kick_angle(monitor_t, back_slope);
  if (piece == "info") echo(str("INFO {\"tilt_axis\": [", tilt_axis[0], ", ", tilt_axis[1], "], \"kick_axis\": [",
    kick_axis[0], ", ", kick_axis[1], "], \"ledb_front\": ", cam_pt([ledb_f, cz_o], 0)[0], ", \"axis_z\": ",
    cam_pt([ledb_f, cz_o], 0)[1], ", \"case_hw\": ", case_hw, ", \"pod_depth\": ", y_front - y_back,
    ", \"pod_h\": ", cz_top, ", \"monitor_t\": ", monitor_t, "}"));
  if (piece == "frame") frame();
  if (piece == "yoke") yoke();
  if (piece == "dowels") dowels_placed();
  if (piece == "kickstand") kick_placed(phi);
  if (piece == "knob_tilt") knob_t();
  if (piece == "knob_kick") knob_k();
  if (piece == "nut_kick") nut_k();
  if (piece == "monitor") {   // one smooth piece: the top 90 mm of a 400 mm wide monitor, on its curve
    a = monitor_r > 0 ? 2 * asin(200 / monitor_r) : 0;
    if (monitor_r > 0) translate([0, monitor_r, 0]) rotate([0, 0, -90 - a / 2]) rotate_extrude(angle = a, $fn = 2000)
      polygon([[monitor_r, 0], [monitor_r, -90], [monitor_r + monitor_t + 90 * tan(back_slope), -90], [monitor_r + monitor_t, 0]]);
    else translate([-200, -monitor_t, -90]) cube([400, monitor_t, 90]);
  }
  pod_placed(0) {
    if (piece == "case") case_body();
    if (piece == "cover") cover();
    if (piece == "pin") pin_t();
    if (piece == "nut_tilt") nut_t();
    if (piece == "plunger") plunger();
    if (piece == "ir_leds") led_ghost();
    if (piece == "cable") cable_ghost();
    if (piece == "green_led") translate([ind_x, ledb_f + 0.01, cz_o]) rotate([-90, 0, 0]) {
      cylinder(d = ind_flange, h = 1, $fn = 32);
      cylinder(d = 3.0, h = 1 + 2.8, $fn = 32);
      translate([0, 0, 3.8]) sphere(d = 3.0, $fn = 32);
    }
    // Q1 and Q3 (BCX56, SOT-89) on the LED board's back: KiCad doesn't mesh their 3D model. Positions from
    // sot89_q; scad x = -X, z = axis - Y. Turned 270 their leads point up (-Y), turned 90 down.
    if (piece == "sot89") for (i = [0, 3]) let(q = [for (j = [0:2]) sot89_q[i + j]], s = q[2] == 270 ? 1 : -1)
      translate([-q[0], ledb_b, cz_o - q[1]]) {
        translate([-2.25, -1.5, -1.25]) cube([4.5, 1.5, 2.5]);
        for (dx = [-1.5, 0, 1.5]) translate([dx - 0.25, -0.4, s > 0 ? 1.2 : -2.0]) cube([0.5, 0.4, 0.8]);   // leads
      }
    if (piece == "switch") {   // SW1 on the LED board's top edge (KiCad has no 3D model for it)
      translate([btn_x - sw_body[0] / 2, ledb_b - sw_body[1], ledb_top - 0.54 - sw_body[2]]) cube(sw_body);
      translate([btn_x - 0.75, sw_y - 0.6, ledb_top - 0.55]) cube([1.5, 1.2, 0.55 + sw_act_proud]);
    }
    if (piece == "screws") for (c = COV) translate([c[0], y_back, c[1]]) rotate([-90, 0, 0]) difference() {
      union() { cylinder(d1 = 4.2, d2 = 2, h = 1.1, $fn = 32); cylinder(d = 2, h = 8, $fn = 16); }
      translate([-0.25, -1.5, -0.01]) cube([0.5, 3, 0.6]);   // slot
    }
    // the camera board, as a ghost: PCB, lens holders, lens barrels and rings, glass, USB-C socket, joints
    if (piece == "cam_pcb") translate([-board_w / 2, y_board_b, cz_o - board_h / 2]) cube([board_w, board_t, board_h]);
    if (piece == "cam_holders") for (x = LENS_X) holder_ghost(x);
    if (piece == "lenses") for (x = LENS_X) bezel_ghost(x);
    if (piece == "lens_glass") for (x = LENS_X) translate([x, y_bz - 2.8, cz_o]) rotate([-90, 0, 0])
      scale([1, 1, 0.3]) sphere(d = glass_d - 0.2, $fn = 64);
    if (piece == "usb_socket") translate([usb_x - 4.47, y_board_f, cz_bb + board_h - 7.35]) cube([8.94, sock_h, 7.35]);
    if (piece == "cam_joints") for (i = [-1.5:1:1.5]) translate([usb_x + i * 2.54, y_board_b + 0.01, cz_bb + pads_z])
      rotate([90, 0, 0]) cylinder(d = 1.6, h = 1.5, $fn = 12);
  }
}
