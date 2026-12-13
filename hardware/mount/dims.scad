// Dimensioned views of the stereo camera mount, for the README.
//   openscad --projection=ortho --viewall --autocenter --camera=0,0,0,90,0,90,0 -D 'view="side"' -o side.png hardware/mount/dims.scad
// view = "side" (from the right, user on the right) | "front" (from the user) | "top"
include <camera.scad>
part = "none";       // camera.scad draws nothing itself; this file places the assembly
view = "side";
monitor_t = 25;
cam_tilt = 0;

ts = 3.6;            // text size
lw = 0.35;           // line width
C_DIM = "#c0392b";

function fmt(v) = let(r = r1(abs(v))) str(r == round(r) ? round(r) : r);

// 2D drawing primitives. flip is for a drawing plane the viewer sees mirrored left to right: each label is
// drawn mirrored and turned the other way, so it reads normally.
module seg(a, b, w = lw) hull() { translate(a) circle(d = w, $fn = 8); translate(b) circle(d = w, $fn = 8); }
module arrow(p, dir) translate(p) rotate(atan2(dir[1], dir[0])) polygon([[0, 0], [-3, 1], [-3, -1]]);
module label(p, s, a = 0, flip = false) translate(p) rotate(flip ? -a : a) mirror([flip ? 1 : 0, 0])
  text(s, size = ts, halign = "center", valign = "bottom", font = "Liberation Sans");
function upright(a) = a > 90 ? a - 180 : a <= -90 ? a + 180 : a;
// horizontal and vertical dimensions: from (x1, y1) and (x2, y2), the dimension line at yl (or xl)
module hd(x1, y1, x2, y2, yl, s, flip = false) {
  seg([x1, y1 + sign(yl - y1)], [x1, yl + sign(yl - y1) * 1.5]);
  seg([x2, y2 + sign(yl - y2)], [x2, yl + sign(yl - y2) * 1.5]);
  seg([x1, yl], [x2, yl]); arrow([x1, yl], [x1 - x2, 0]); arrow([x2, yl], [x2 - x1, 0]);
  label([(x1 + x2) / 2, yl + 0.8], s, 0, flip);
}
module vd(x1, y1, x2, y2, xl, s, flip = false) {
  seg([x1 + sign(xl - x1), y1], [xl + sign(xl - x1) * 1.5, y1]);
  seg([x2 + sign(xl - x2), y2], [xl + sign(xl - x2) * 1.5, y2]);
  seg([xl, y1], [xl, y2]); arrow([xl, y1], [0, y1 - y2]); arrow([xl, y2], [0, y2 - y1]);
  label([xl - 0.8 * (flip ? -1 : 1), (y1 + y2) / 2], s, 90, flip);
}

phi = kick_angle(monitor_t, 0);
foot = foot_pos(phi);
pod_top = tilt_axis[1] + cz_top / 2;
pod_bot = tilt_axis[1] - cz_top / 2;
pod_f = tilt_axis[0] + (y_front - pv[0]);
pod_b = tilt_axis[0] + (y_back - pv[0]);

module assembly() {
  color(C_PRINT) { frame(); yoke(); kick_placed(phi); }
  color(C_KNOB) { knob_t(true); knob_k(true); nut_k(true); }
  pod_group(cam_tilt);
  %monitor();
}

// drawing planes: 2D (u, v) -> world
module in_yz(x) multmatrix([[0, 0, 1, x], [1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 0, 1]]) linear_extrude(0.2, convexity = 10) children();
module in_xz(y) multmatrix([[1, 0, 0, 0], [0, 0, 1, y], [0, 1, 0, 0], [0, 0, 0, 1]]) linear_extrude(0.2, convexity = 10) children();
module in_xy(z) translate([0, 0, z]) linear_extrude(0.2, convexity = 10) children();

assembly();
color(C_DIM) {
  if (view == "side") in_yz(70) {          // seen from +x: y to the right, z up
    vd(pod_f, tilt_axis[1], 0, 0, 22, str(fmt(tilt_axis[1]), " lens above monitor top"));
    vd(pod_f, pod_top, 0, 0, 40, str(fmt(pod_top), " overall above top"));
    vd(hook_front, -hook_drop, hook_front, 0, 12, fmt(hook_drop));
    hd(0, 0, pod_f, pod_top, pod_top + 10, fmt(-pod_f));
    hd(0, 0, tilt_axis[0], pod_top, pod_top + 20, str(fmt(-tilt_axis[0]), " tilt axis = camera CG"));
    hd(hook_front, -hook_drop, pad_y[0], 0, -96, str(fmt(hook_front - pad_y[0]), " frame depth"));
    hd(0, 0, kick_axis[0], kick_axis[1], -86, fmt(-kick_axis[0]));
    vd(kick_axis[0], kick_axis[1], pad_y[0], 0, -84, fmt(-kick_axis[1]));
    // kickstand arm length, along the arm
    let(u = (foot - kick_axis) / norm(foot - kick_axis), n = [u[1], -u[0]], o = 16) {
      seg(kick_axis + n * (kn_r + 1), kick_axis + n * (o + 1.5));
      seg(foot + n * (foot_r + 1), foot + n * (o + 1.5));
      seg(kick_axis + n * o, foot + n * o);
      arrow(kick_axis + n * o, -u); arrow(foot + n * o, u);
      let(ra = upright(atan2(u[1], u[0])), up = [-sin(ra), cos(ra)])
        label((kick_axis + foot) / 2 + n * (o + 1 + (up * n < 0 ? ts : 0)), str(fmt(kick_len), " kickstand"), ra);
    }
    label([pod_b - 24, tilt_axis[1] - ts / 2], "tilt -15 to +15 deg", 0);
    label([-monitor_t / 2, -40], str(monitor_t, " mm monitor"), 90);
  }
  if (view == "front") in_xz(40) {         // seen from +y: x to the left, z up
    f = true;
    hd(-hook_span / 2, -hook_drop, hook_span / 2, -hook_drop, -100, str(hook_span, " hook centres"), f);
    hd(-bar_hw, 0, bar_hw, 0, -110, str(2 * bar_hw, " frame width"), f);
    hd(LENS_X[0], tilt_axis[1], LENS_X[1], tilt_axis[1], pod_top + 8, str(fmt(baseline), " lens spacing"), f);
    hd(-case_hw, pod_top, case_hw, pod_top, pod_top + 18, fmt(2 * case_hw), f);
    hd(-ch_out, tilt_axis[1] + ch_r, ch_out, tilt_axis[1] + ch_r, pod_top + 28, str(fmt(2 * ch_out), " yoke"), f);
    hd(x_knob_t, tilt_axis[1], ch_out, tilt_axis[1] + ch_r, pod_top + 38, str(fmt(ch_out - x_knob_t), " with knob"), f);
    vd(case_hw, pod_bot, case_hw, pod_top, ch_out + 8, fmt(cz_top), f);
    vd(bar_hw, 0, ch_out, pod_top, -bar_hw - 16, str(fmt(pod_top), " above monitor top"), f);  // outboard of the knob
  }
  if (view == "top") in_xy(90) {           // seen from +z: x to the right, y up
    hd(-bar_hw, hook_front, bar_hw, hook_front, hook_front + 10, str(2 * bar_hw, " frame width"));
    hd(-pad_hw, pad_y[0], pad_hw, pad_y[0], pad_y[0] - 10, str(2 * pad_hw, " rear pad"));
    vd(bar_hw, hook_front, pad_hw, pad_y[0], bar_hw + 12, str(fmt(hook_front - pad_y[0]), " frame depth"));
    vd(-bar_hw, 0, -pad_hw, tilt_axis[0], -bar_hw - 12, str(fmt(-tilt_axis[0]), " to tilt axis"));
    label([0, hook_front + 20], str("monitor front edge at 0; hooks ", hook_span, " apart"), 0);
  }
}
