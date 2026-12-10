//! Curves tab: per-axis response curves (opentrack's "Mapping" window).

use crate::ui_kit::{card, form, hint, page, row, SIDE_LABEL_W};
use crate::App;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use stereo_headtracker::mapping::{eval, AxisCurve, AXIS_NAMES, AXIS_UNITS};

/// Rotation first: that's what people tune most.
const ORDER: [usize; 6] = [3, 4, 5, 0, 1, 2];
const CURVE: Color32 = Color32::from_rgb(90, 170, 255);
const LIVE: Color32 = Color32::from_rgb(255, 200, 80);
const PICK_PX: f32 = 12.0;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let (out, mapped) = {
        let sh = app.handle.shared.lock().unwrap();
        (sh.out, sh.mapped)
    };
    page(ui, "curves_page", 1280.0, |ui| {
        // axis picker
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for &a in &ORDER {
                let c = &app.settings.curves[a];
                let u = AXIS_UNITS[a];
                let label = format!("{}   head {:+.1}{u}  view {:+.1}{u}", AXIS_NAMES[a], out[a], mapped[a]);
                let mut text = RichText::new(label).size(14.0);
                if !c.enabled {
                    text = text.weak().strikethrough();
                }
                if ui.selectable_label(app.curve_axis == a, text).clicked() {
                    app.curve_axis = a;
                    app.curve_drag = None;
                }
            }
        });
        ui.add_space(8.0);
        let side_w = 420.0;
        let a = app.curve_axis;
        ui.horizontal_top(|ui| {
            let canvas_w = (ui.available_width() - side_w - 12.0).max(300.0);
            ui.vertical(|ui| {
                ui.set_width(canvas_w);
                card(ui, &format!("{} response curve", AXIS_NAMES[a]), |ui| {
                    editor(app, ui, a, out[a]);
                    hint(ui, "Drag a point to reshape the curve. Double-click to add a point, right-click a point to remove it. The yellow marker is your head right now.");
                });
            });
            ui.vertical(|ui| {
                ui.set_width(side_w);
                options(app, ui, a, out[a], mapped[a]);
            });
        });
    });
}

fn options(app: &mut App, ui: &mut egui::Ui, a: usize, head: f64, view: f64) {
    let unit = AXIS_UNITS[a];
    let s = &mut app.settings;
    card(ui, "Axis", |ui| {
        ui.spacing_mut().slider_width = 140.0;
        form(ui, "curve_opts", SIDE_LABEL_W, |ui| {
            row(ui, "Head now", |ui| ui.label(RichText::new(format!("{head:+.1} {unit}")).monospace()));
            row(ui, "View now", |ui| ui.label(RichText::new(format!("{view:+.1} {unit}")).monospace().color(LIVE)));
            row(ui, "Send this axis", |ui| ui.checkbox(&mut s.curves[a].enabled, "Enabled"))
                .on_hover_text("Turn off to always send 0, e.g. to ignore roll or leaning");
            row(ui, "Direction", |ui| ui.checkbox(&mut s.invert[a], "Invert"));
            row(ui, "Sides", |ui| ui.checkbox(&mut s.curves[a].asymmetric, "Separate curve for negative"))
                .on_hover_text("E.g. look down less far than up");
            if s.curves[a].asymmetric {
                row(ui, "Editing", |ui| {
                    ui.radio_value(&mut app.curve_neg, false, "Positive");
                    ui.radio_value(&mut app.curve_neg, true, "Negative");
                });
            }
            let max = if a < 3 { 100.0 } else { 180.0 };
            row(ui, "Head range shown", |ui| {
                ui.add(egui::Slider::new(&mut s.curves[a].max_in, 5.0..=max).suffix(format!(" {unit}")).max_decimals(0))
            });
            row(ui, "View range shown", |ui| {
                ui.add(egui::Slider::new(&mut s.curves[a].max_out, 5.0..=max).suffix(format!(" {unit}")).max_decimals(0))
            });
            row(ui, "", |ui| {
                if ui.button("Default").clicked() {
                    s.curves[a] = AxisCurve::defaults()[a].clone();
                    app.curve_drag = None;
                }
                if ui.button("Straight 1:1").clicked() {
                    let c = &mut s.curves[a];
                    let m = c.max_in;
                    *c.points_for_mut(app.curve_neg) = vec![[m, m]];
                    app.curve_drag = None;
                }
            });
        });
    });
    card(ui, "", |ui| {
        hint(ui, "Curves shape what games receive. A steeper curve turns the view further for the same head movement, so you can look behind you while your eyes stay on the screen. Keep the start of the yaw and pitch curves gentle, so small involuntary movements don't shake the view.");
        ui.add_space(4.0);
        hint(ui, "The optional UDP output sends the head pose without curves.");
    });
}

fn editor(app: &mut App, ui: &mut egui::Ui, a: usize, head: f64) {
    let neg = app.settings.curves[a].asymmetric && app.curve_neg;
    let c = &mut app.settings.curves[a];
    let (max_in, max_out) = (c.max_in.max(1.0), c.max_out.max(1.0));
    let w = ui.available_width();
    let h = (w * 0.62).clamp(260.0, 520.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click_and_drag());
    let plot = Rect::from_min_max(rect.min + Vec2::new(48.0, 8.0), rect.max - Vec2::new(12.0, 28.0));
    let to_screen = |p: [f64; 2]| {
        Pos2::new(
            plot.left() + (p[0] / max_in) as f32 * plot.width(),
            plot.bottom() - (p[1] / max_out) as f32 * plot.height(),
        )
    };
    let from_screen = |q: Pos2| {
        [
            ((q.x - plot.left()) / plot.width()) as f64 * max_in,
            ((plot.bottom() - q.y) / plot.height()) as f64 * max_out,
        ]
    };

    // interaction
    let nearest = |pts: &[[f64; 2]], q: Pos2| -> Option<usize> {
        pts.iter()
            .enumerate()
            .map(|(k, p)| (k, to_screen(*p).distance(q)))
            .filter(|(_, d)| *d < PICK_PX)
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map(|(k, _)| k)
    };
    let pts = c.points_for_mut(neg);
    if resp.drag_started() {
        app.curve_drag = resp.interact_pointer_pos().and_then(|q| nearest(pts, q));
    }
    if let (Some(k), true, Some(q)) = (app.curve_drag, resp.dragged(), resp.interact_pointer_pos()) {
        if k < pts.len() {
            let [x, y] = from_screen(q);
            let lo = if k == 0 { 0.0 } else { pts[k - 1][0] } + max_in * 0.01;
            let hi = if k + 1 < pts.len() { pts[k + 1][0] - max_in * 0.01 } else { max_in * 2.0 };
            pts[k] = [x.clamp(lo, hi.max(lo)), y.clamp(0.0, max_out * 2.0)];
        }
    }
    if resp.drag_stopped() {
        app.curve_drag = None;
    }
    if resp.double_clicked() {
        if let Some(q) = resp.interact_pointer_pos() {
            if nearest(pts, q).is_none() && plot.contains(q) {
                let [x, y] = from_screen(q);
                if x > max_in * 0.01 {
                    pts.push([x, y.max(0.0)]);
                    pts.sort_by(|p, r| p[0].total_cmp(&r[0]));
                }
            }
        }
    }
    if resp.secondary_clicked() && pts.len() > 1 {
        if let Some(k) = resp.interact_pointer_pos().and_then(|q| nearest(pts, q)) {
            pts.remove(k);
        }
    }
    let hovered = resp.hover_pos().and_then(|q| nearest(pts, q));
    if hovered.is_some() || app.curve_drag.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    // drawing
    let p = ui.painter_at(rect);
    let v = ui.visuals().clone();
    let grid = Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color);
    let label_col = v.weak_text_color();
    p.rect_filled(plot, 4.0, if v.dark_mode { Color32::from_gray(22) } else { Color32::from_gray(252) });
    let font = FontId::proportional(11.0);
    for i in 0..=6 {
        let f = i as f64 / 6.0;
        let x = to_screen([f * max_in, 0.0]).x;
        let y = to_screen([0.0, f * max_out]).y;
        p.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], grid);
        p.line_segment([Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)], grid);
        p.text(Pos2::new(x, plot.bottom() + 4.0), Align2::CENTER_TOP, format!("{:.0}", f * max_in), font.clone(), label_col);
        p.text(Pos2::new(plot.left() - 6.0, y), Align2::RIGHT_CENTER, format!("{:.0}", f * max_out), font.clone(), label_col);
    }
    p.text(Pos2::new(plot.right(), rect.bottom() - 2.0), Align2::RIGHT_BOTTOM, format!("head {}", AXIS_UNITS[a]), font.clone(), label_col);
    p.text(Pos2::new(rect.left() + 2.0, plot.top()), Align2::LEFT_TOP, "view", font.clone(), label_col);
    // 1:1 reference
    let one = max_in.min(max_out);
    p.extend(egui::Shape::dashed_line(&[to_screen([0.0, 0.0]), to_screen([one, one])], Stroke::new(1.0, label_col), 6.0, 5.0));
    // the curve
    let curve: Vec<Pos2> = (0..=240)
        .map(|i| {
            let x = i as f64 / 240.0 * max_in;
            let y = eval(pts, x).min(max_out * 1.05);
            to_screen([x, y])
        })
        .collect();
    p.add(egui::Shape::line(curve, Stroke::new(2.5, CURVE)));
    for (k, q) in pts.iter().enumerate() {
        let s = to_screen(*q);
        let active = Some(k) == app.curve_drag || Some(k) == hovered;
        p.circle_filled(s, if active { 7.0 } else { 5.5 }, if active { Color32::WHITE } else { CURVE });
        p.circle_stroke(s, if active { 7.0 } else { 5.5 }, Stroke::new(1.5, Color32::from_gray(20)));
    }
    if let Some(k) = app.curve_drag.or(hovered) {
        if let Some(q) = pts.get(k) {
            let s = to_screen(*q);
            let txt = format!("head {:.1}{u}, view {:.1}{u}", q[0], q[1], u = AXIS_UNITS[a]);
            p.text(s + Vec2::new(10.0, -10.0), Align2::LEFT_BOTTOM, txt, FontId::proportional(13.0), v.strong_text_color());
        }
    }
    // live head position on this side
    let x = if neg { -head } else { head };
    if x >= 0.0 || !c.asymmetric {
        let x = x.abs().min(max_in);
        let y = eval(c.points_for(neg), x).min(max_out);
        let s = to_screen([x, y]);
        p.line_segment([Pos2::new(s.x, plot.bottom()), s], Stroke::new(1.0, LIVE.gamma_multiply(0.6)));
        p.circle_filled(s, 5.0, LIVE);
    }
}
