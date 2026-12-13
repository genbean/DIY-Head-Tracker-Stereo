//! Tracking tab: live views with landmarks, 6DOF values, graphs, timing and the jitter test.

use crate::ui_kit::{card, form, frame, hint, row, SIDE_LABEL_W};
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

    egui::Panel::right("track_side").default_size(350.0).size_range(300.0..=460.0).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| side_panel(app, ui, &sh));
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

    // big numbers, one tile per axis
    let gap = 8.0;
    let tile_w = ((ui.available_width() - 5.0 * gap) / 6.0).max(80.0);
    let big = ((tile_w - 24.0) / 6.0).clamp(12.0, 22.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for a in 0..6 {
            frame(ui).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(tile_w - 22.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(AXES[a]).weak());
                    let txt = format!("{:+7.2} {}", sh.out[a], UNITS[a]);
                    let col = if sh.track.lost { ui.visuals().weak_text_color() } else { ui.visuals().strong_text_color() };
                    ui.label(RichText::new(txt).monospace().size(big).color(col));
                    ui.label(RichText::new(format!("game {:+.1}", sh.mapped[a])).weak().size(12.0))
                        .on_hover_text("After the response curves (Curves tab)");
                });
            });
        }
    });
    ui.add_space(4.0);
    if sh.track.lost && sh.track.have_model {
        let why = if sh.track.lost_reason.is_empty() { String::new() } else { format!(": {}", sh.track.lost_reason) };
        ui.label(RichText::new(format!("Face lost - holding the last pose{why}")).color(Color32::from_rgb(255, 90, 90)).strong());
    } else if sh.track.held {
        ui.label(RichText::new("Blink - holding the pose").weak());
    } else if sh.track.one_lens {
        ui.label(RichText::new("Tracking from one lens (the other has lost the face): distance held").color(Color32::from_rgb(255, 200, 90)));
    }

    // graphs
    let t_end = sh.history.back().map_or(0.0, |h| h.0);
    let series = |a: usize| -> Vec<[f64; 2]> { sh.history.iter().map(|(t, v)| [t - t_end, v[a]]).collect() };
    let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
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

fn value(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).monospace()
}

fn side_panel(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    ui.add_space(8.0);
    card(ui, "Status", |ui| {
        let or_none = |s: &str| if s.is_empty() { "-".to_string() } else { s.to_string() };
        form(ui, "status", SIDE_LABEL_W, |ui| {
            row(ui, "Camera", |ui| ui.add(egui::Label::new(or_none(&sh.source.name)).truncate()));
            row(ui, "Video mode", |ui| ui.add(egui::Label::new(or_none(&sh.source.mode)).truncate()));
            row(ui, "Camera frame rate", |ui| ui.label(format!("{:.0} fps", sh.source.fps)));
            row(ui, "Processed", |ui| ui.label(format!("{:.0} fps", sh.timings.fps)));
            row(ui, "Face models on", |ui| ui.label(&sh.provider_note));
            if sh.track.have_model {
                row(ui, "Pose points", |ui| {
                    ui.label(format!("{} of {} used", sh.track.inliers, 2 * sh.track.model_points)).on_hover_text(format!(
                        "The head model has {} points ({} picked up while tracking), seen in both lenses; points that disagree with the pose are ignored",
                        sh.track.model_points, sh.track.grown
                    ))
                });
                row(ui, "Pose error", |ui| ui.label(format!("{:.2} px RMS", sh.track.rms_px)));
            } else {
                row(ui, "Pose points", |ui| ui.label("no head model yet"));
            }
        });
        ui.add_space(4.0);
        let col = if sh.calibration_nominal { Color32::from_rgb(255, 200, 90) } else { Color32::from_rgb(150, 220, 150) };
        ui.add(egui::Label::new(RichText::new(&sh.calibration_summary).color(col).size(12.5)).wrap());
    });

    crate::posview_ui::settings_card(app, ui, 105.0);

    card(ui, "Time per frame", |ui| {
        let t = sh.timings;
        form(ui, "timing", SIDE_LABEL_W, |ui| {
            for (name, v, tip) in [
                ("Decode + split", t.decode, "JPEG decode and splitting into left and right"),
                ("Face detector", t.detect, "Only runs while searching for a face"),
                ("Landmarks", t.landmarks, "Face landmark model, both lenses"),
                ("Patch refinement", t.refine, "Sub-pixel matching between lenses"),
                ("Pose solve", t.pose, ""),
                ("Arrival to output", t.latency, "Total time from frame arrival to the pose reaching the game"),
            ] {
                let r = row(ui, name, |ui| ui.label(value(format!("{v:6.2} ms"))));
                if !tip.is_empty() {
                    r.on_hover_text(tip);
                }
            }
            row(ui, "Driver to arrival", |ui| {
                ui.label(value(t.transport.map_or("n/a".into(), |v| format!("{v:6.2} ms"))))
                    .on_hover_text("Camera driver timestamp to frame arrival, when the driver reports one")
            });
        });
    });

    card(ui, "Output", |ui| {
        form(ui, "outputs", SIDE_LABEL_W, |ui| {
            row(ui, "Games", |ui| {
                let g = &sh.game;
                let (txt, col) = if !app.settings.game_output {
                    ("off (see Settings)".to_string(), ui.visuals().weak_text_color())
                } else if g.error.is_some() {
                    ("problem (see Settings)".to_string(), Color32::from_rgb(255, 120, 80))
                } else if let Some((_, name)) = &g.game {
                    (name.clone(), Color32::from_rgb(90, 220, 110))
                } else {
                    ("ready, no TrackIR game yet".to_string(), ui.visuals().text_color())
                };
                ui.add(egui::Label::new(RichText::new(txt).color(col)).truncate())
            });
            if app.settings.udp_enabled {
                row(ui, "UDP to", |ui| ui.label(value(format!("{}:{}", app.settings.udp_host, app.settings.udp_port))));
                row(ui, "Packets sent", |ui| ui.label(value(sh.udp_sent.to_string())));
            }
        });
        if let Some(e) = &sh.udp_error {
            ui.label(RichText::new(e).color(Color32::from_rgb(255, 150, 110)));
        }
        ui.add_space(4.0);
        hint(ui, "freetrack games don't report their name; if the view moves in the game, it's working.");
    });

    card(ui, "Jitter test", |ui| {
        hint(ui, "Hold your head still, then measure how much each axis wobbles.");
        ui.add_space(4.0);
        let running = sh.jitter.as_ref().is_some_and(|j| !j.done);
        ui.add_enabled_ui(!running && sh.track.have_model, |ui| {
            if ui.button("Measure for 5 seconds").clicked() {
                app.send(Cmd::StartJitter(5.0));
            }
        });
        let Some(j) = &sh.jitter else { return };
        ui.add_space(4.0);
        if !j.done {
            let p = (j.started.elapsed().as_secs_f64() / j.seconds).min(1.0) as f32;
            ui.add(egui::ProgressBar::new(p).text("measuring - hold still"));
        } else if j.raw.len() < 10 {
            ui.label("Not enough tracked frames.");
        } else {
            let (r, o) = (Jitter::std(&j.raw), Jitter::std(&j.out));
            egui::Grid::new("jit").num_columns(3).striped(true).spacing([16.0, 4.0]).show(ui, |ui| {
                ui.label(RichText::new("Std dev").weak());
                ui.label(RichText::new("raw").weak());
                ui.label(RichText::new("filtered").weak());
                ui.end_row();
                for a in 0..6 {
                    let (s, k) = if a < 3 { ("mm", 10.0) } else { ("°", 1.0) };
                    ui.label(AXES[a]);
                    ui.label(value(format!("{:6.3} {s}", r[a] * k)));
                    ui.label(value(format!("{:6.3} {s}", o[a] * k)));
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} frames, {} lost", j.raw.len(), j.lost_frames)).weak());
                if ui.button("Copy as text").clicked() {
                    let mut s = format!("Jitter over {} frames ({} lost)\naxis raw filtered\n", j.raw.len(), j.lost_frames);
                    for a in 0..6 {
                        let (u, k) = if a < 3 { ("mm", 10.0) } else { ("deg", 1.0) };
                        s += &format!("{} {:.3} {:.3} {u}\n", AXES[a], r[a] * k, o[a] * k);
                    }
                    ui.ctx().copy_text(s);
                }
            });
        }
    });
}
