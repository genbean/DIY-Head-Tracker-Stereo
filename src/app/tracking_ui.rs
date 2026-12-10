//! Tracking tab: live views with landmarks, 6DOF values, graphs, timing and the jitter test.

use crate::view::{dot, Mapping};
use crate::App;
use eframe::egui::{self, Color32, RichText};
use egui_plot::{Legend, Line, Plot, PlotPoints};
use stereo_headtracker::pipeline::{Cmd, Jitter, Shared};

const AXES: [&str; 6] = ["X", "Y", "Z", "Yaw", "Pitch", "Roll"];
const UNITS: [&str; 6] = ["cm", "cm", "cm", "°", "°", "°"];
const COLOURS: [Color32; 3] = [Color32::from_rgb(240, 110, 100), Color32::from_rgb(110, 200, 120), Color32::from_rgb(110, 160, 250)];

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let sh = app.handle.shared.clone();
    let sh = sh.lock().unwrap();
    app.views.update(ui.ctx(), &sh);

    egui::Panel::right("track_side").default_size(320.0).size_range(260.0..=420.0).show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| side_panel(app, ui, &sh));
    });

    egui::CentralPanel::default().show(ui, |ui| central(app, ui, &sh));
}

pub fn legend_dot(ui: &mut egui::Ui, c: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 4.0, c);
}

fn central(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    let maps = app.views.show(ui, sh.image_size, ui.available_height() * 0.55);
    match maps {
        Some(maps) => draw_overlays(ui, &maps, sh, app.show_all_landmarks),
        None => {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("Waiting for the camera...").size(18.0).weak()));
            ui.add_space(40.0);
        }
    }
    ui.horizontal(|ui| {
        ui.checkbox(&mut app.show_all_landmarks, "Show all 478 landmarks");
        legend_dot(ui, Color32::from_rgb(80, 230, 110));
        ui.label("used for pose");
        legend_dot(ui, Color32::from_rgb(255, 70, 70));
        ui.label("rejected this frame");
        if let Some(p) = sh.track.recenter_progress {
            ui.separator();
            ui.add(egui::ProgressBar::new(p).desired_width(160.0).text("Recentering - hold still"));
        }
    });
    ui.separator();

    // big numbers
    let colw = (ui.available_width() / 6.0 - 8.0).max(60.0);
    let big = (colw / 6.0).clamp(12.0, 22.0);
    ui.horizontal(|ui| {
        for a in 0..6 {
            ui.vertical(|ui| {
                ui.set_width(colw);
                ui.label(RichText::new(AXES[a]).weak());
                let txt = format!("{:+7.2} {}", sh.out[a], UNITS[a]);
                let col = if sh.track.lost { ui.visuals().weak_text_color() } else { ui.visuals().strong_text_color() };
                ui.label(RichText::new(txt).monospace().size(big).color(col));
            });
        }
    });
    if sh.track.lost && sh.track.have_model {
        ui.label(RichText::new("Face lost - holding the last pose").color(Color32::from_rgb(255, 90, 90)).strong());
    }

    // graphs
    let t_end = sh.history.back().map_or(0.0, |h| h.0);
    let series = |a: usize| -> Vec<[f64; 2]> { sh.history.iter().map(|(t, v)| [t - t_end, v[a]]).collect() };
    let w = (ui.available_width() - 10.0) / 2.0;
    let h = ui.available_height().clamp(120.0, 260.0);
    ui.horizontal(|ui| {
        for (title, base, id) in [("Rotation (°)", 3usize, "rot"), ("Translation (cm)", 0usize, "pos")] {
            ui.vertical(|ui| {
                ui.label(title);
                Plot::new(id)
                    .width(w)
                    .height(h - 20.0)
                    .legend(Legend::default())
                    .allow_drag(false)
                    .allow_zoom(false)
                    .allow_scroll(false)
                    .include_x(-10.0)
                    .include_x(0.0)
                    .include_y(if base == 3 { -5.0 } else { -2.0 })
                    .include_y(if base == 3 { 5.0 } else { 2.0 })
                    .show(ui, |p| {
                        for k in 0..3 {
                            p.line(Line::new(AXES[base + k], PlotPoints::from(series(base + k))).color(COLOURS[k]));
                        }
                    });
            });
        }
    });
}

fn draw_overlays(ui: &egui::Ui, maps: &[Mapping; 2], sh: &Shared, all: bool) {
    let painter = ui.painter();
    for v in 0..2 {
        let m = maps[v];
        let p = painter.with_clip_rect(m.rect);
        if all {
            if let Some(lm) = &sh.overlay[v].landmarks {
                for q in lm {
                    dot(&p, m.to_screen(*q), 1.0, Color32::from_rgba_unmultiplied(200, 200, 200, 150));
                }
            }
        }
        for (q, outlier) in &sh.overlay[v].used {
            let c = if *outlier { Color32::from_rgb(255, 70, 70) } else { Color32::from_rgb(80, 230, 110) };
            dot(&p, m.to_screen(*q), 2.5, c);
        }
        if sh.overlay[v].used.is_empty() {
            // no pose yet: show where the face was found
            if let Some(lm) = &sh.overlay[v].landmarks {
                for &i in stereo_headtracker::face::regions::RIGID {
                    dot(&p, m.to_screen(lm[i]), 2.0, Color32::from_rgb(240, 200, 60));
                }
            }
        }
    }
}

fn side_panel(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    ui.heading("Status");
    egui::Grid::new("status").num_columns(2).striped(true).show(ui, |ui| {
        ui.label("Camera");
        ui.add(egui::Label::new(&sh.source.name).truncate());
        ui.end_row();
        ui.label("Mode");
        ui.add(egui::Label::new(&sh.source.mode).truncate());
        ui.end_row();
        ui.label("Camera frame rate");
        ui.label(format!("{:.0} fps", sh.source.fps));
        ui.end_row();
        ui.label("Processed");
        ui.label(format!("{:.0} fps", sh.timings.fps));
        ui.end_row();
        ui.label("Face models on");
        ui.label(&sh.provider_note);
        ui.end_row();
        ui.label("Pose points");
        ui.label(if sh.track.have_model {
            format!("{} in model, {} inliers, {:.2} px RMS", sh.track.model_points, sh.track.inliers, sh.track.rms_px)
        } else {
            "no face model yet".into()
        });
        ui.end_row();
    });
    ui.add_space(6.0);
    ui.label(RichText::new(&sh.calibration_summary).color(if sh.calibration_nominal {
        Color32::from_rgb(255, 200, 90)
    } else {
        Color32::from_rgb(150, 220, 150)
    }));

    ui.separator();
    ui.heading("Time per frame");
    let t = sh.timings;
    egui::Grid::new("timing").num_columns(2).striped(true).show(ui, |ui| {
        for (name, v) in [
            ("Decode + split", t.decode),
            ("Face detector (only when searching)", t.detect),
            ("Landmarks, both lenses", t.landmarks),
            ("Patch refinement", t.refine),
            ("Pose solve", t.pose),
            ("Frame arrival to UDP send", t.latency),
        ] {
            ui.label(name);
            ui.label(format!("{v:.2} ms"));
            ui.end_row();
        }
        ui.label("Driver stamp to arrival");
        ui.label(t.transport.map_or("not reported".into(), |v| format!("{v:.2} ms")));
        ui.end_row();
    });

    ui.separator();
    ui.heading("opentrack output");
    ui.label(if app.settings.udp_enabled {
        format!("UDP to {}:{}  -  {} packets", app.settings.udp_host, app.settings.udp_port, sh.udp_sent)
    } else {
        "UDP output off (Settings)".into()
    });
    if let Some(e) = &sh.udp_error {
        ui.label(RichText::new(e).color(Color32::from_rgb(255, 150, 110)));
    }
    ui.label(RichText::new("In opentrack choose Input: \"UDP over network\", port 4242.").weak());

    ui.separator();
    ui.heading("Jitter test");
    ui.label("Hold your head still, then:");
    let running = sh.jitter.as_ref().is_some_and(|j| !j.done);
    ui.add_enabled_ui(!running && sh.track.have_model, |ui| {
        if ui.button("Measure for 5 seconds").clicked() {
            app.send(Cmd::StartJitter(5.0));
        }
    });
    if let Some(j) = &sh.jitter {
        if !j.done {
            let p = (j.started.elapsed().as_secs_f64() / j.seconds).min(1.0) as f32;
            ui.add(egui::ProgressBar::new(p).text("measuring - hold still"));
        } else if j.raw.len() < 10 {
            ui.label("Not enough tracked frames.");
        } else {
            let (r, o) = (Jitter::std(&j.raw), Jitter::std(&j.out));
            egui::Grid::new("jit").num_columns(3).striped(true).show(ui, |ui| {
                ui.label("Std dev");
                ui.label("raw");
                ui.label("filtered");
                ui.end_row();
                for a in 0..6 {
                    let (s, k) = if a < 3 { ("mm", 10.0) } else { ("°", 1.0) };
                    ui.label(AXES[a]);
                    ui.label(format!("{:.3} {s}", r[a] * k));
                    ui.label(format!("{:.3} {s}", o[a] * k));
                    ui.end_row();
                }
            });
            ui.label(format!("{} frames, {} lost", j.raw.len(), j.lost_frames));
            if ui.button("Copy as text").clicked() {
                let mut s = format!("Jitter over {} frames ({} lost)\naxis raw filtered\n", j.raw.len(), j.lost_frames);
                for a in 0..6 {
                    let (u, k) = if a < 3 { ("mm", 10.0) } else { ("deg", 1.0) };
                    s += &format!("{} {:.3} {:.3} {u}\n", AXES[a], r[a] * k, o[a] * k);
                }
                ui.ctx().copy_text(s);
            }
        }
    }
}
