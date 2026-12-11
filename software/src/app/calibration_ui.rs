//! Calibration wizard: print the board, capture poses, solve, save.

use crate::ui_kit::{card, form, hint, row, SIDE_LABEL_W};
use crate::view::{dot, line};
use crate::App;
use eframe::egui::{self, Color32, RichText};
use stereo_headtracker::calib::BoardSpec;
use stereo_headtracker::pipeline::{Cmd, Shared};
use stereo_headtracker::settings::{self, log};
use std::path::PathBuf;

/// Write the printable boards (if missing) and return their folder.
pub fn boards_dir(spec: &BoardSpec) -> anyhow::Result<PathBuf> {
    let d = settings::app_data_dir().join("boards");
    std::fs::create_dir_all(&d)?;
    let tag = format!("{}x{}_{}mm", spec.cols, spec.rows, spec.square_mm.round());
    let a4 = d.join(format!("checkerboard_{tag}_A4.pdf"));
    if !a4.exists() {
        // always print at the nominal 25 mm; the square size field corrects for printer scaling
        let s = BoardSpec { square_mm: 25.0, ..*spec };
        s.write_pdf(&a4, 297.0, 210.0, "A4 landscape")?;
        s.write_pdf(&d.join(format!("checkerboard_{tag}_Letter.pdf")), 279.4, 215.9, "US Letter landscape")?;
        s.write_png(&d.join(format!("checkerboard_{tag}_300dpi.png")), 300.0, 10.0)?;
    }
    Ok(d)
}

fn open(path: &std::path::Path) {
    if let Err(e) = std::process::Command::new("explorer").arg(path).spawn() {
        log(format!("opening {}: {e}", path.display()));
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let sh = app.handle.shared.clone();
    let sh = sh.lock().unwrap();
    app.views.update(ui.ctx(), &sh);

    egui::Panel::right("calib_side").default_size(400.0).size_range(320.0..=500.0).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| steps(app, ui, &sh));
    });

    egui::CentralPanel::default().show(ui, |ui| central(app, ui, &sh));
}

fn central(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    let maps = app.views.show(ui, sh.image_size, ui.available_height() - 80.0);
    if let Some(maps) = maps {
        let painter = ui.painter();
        // captured poses (left lens)
        let pl = painter.with_clip_rect(maps[0].rect);
        for q in &sh.calib.coverage {
            for k in 0..4 {
                let a = maps[0].to_screen([q[k][0] as f32, q[k][1] as f32]);
                let b = maps[0].to_screen([q[(k + 1) % 4][0] as f32, q[(k + 1) % 4][1] as f32]);
                line(&pl, a, b, Color32::from_rgba_unmultiplied(90, 160, 255, 160), 1.5);
            }
        }
        let spec = app.settings.board;
        for v in 0..2 {
            let p = painter.with_clip_rect(maps[v].rect);
            if let Some(c) = &sh.calib.detected[v] {
                for j in 0..spec.rows {
                    let hue = j as f32 / spec.rows as f32;
                    let col = egui::ecolor::Hsva::new(hue, 0.9, 1.0, 1.0).into();
                    for i in 0..spec.cols {
                        let k = j * spec.cols + i;
                        let s = maps[v].to_screen([c[k][0] as f32, c[k][1] as f32]);
                        dot(&p, s, 2.5, col);
                        if i + 1 < spec.cols {
                            let s2 = maps[v].to_screen([c[k + 1][0] as f32, c[k + 1][1] as f32]);
                            line(&p, s, s2, col, 1.5);
                        }
                    }
                }
                // mark the origin corner
                let o = maps[v].to_screen([c[0][0] as f32, c[0][1] as f32]);
                p.circle_stroke(o, 7.0, egui::Stroke::new(2.0, Color32::WHITE));
            }
        }
        let flash = sh.calib.last_capture.is_some_and(|t| t.elapsed().as_secs_f32() < 0.4);
        if flash {
            for m in &maps {
                painter.rect_stroke(m.rect, 0.0, egui::Stroke::new(5.0, Color32::from_rgb(90, 230, 120)), egui::StrokeKind::Inside);
            }
            ui.ctx().request_repaint();
        }
    } else {
        ui.label(RichText::new("Waiting for the camera...").size(18.0).weak());
    }
    ui.horizontal(|ui| {
        let ok = |b: bool| if b { RichText::new("found").color(Color32::from_rgb(90, 230, 120)) } else { RichText::new("not found").color(Color32::from_rgb(255, 120, 100)) };
        ui.label("Board in left lens:");
        ui.label(ok(sh.calib.detected[0].is_some()));
        ui.label("  right lens:");
        ui.label(ok(sh.calib.detected[1].is_some()));
        ui.separator();
        ui.add(egui::ProgressBar::new(sh.calib.still).desired_width(140.0).text("hold still"));
        ui.label(RichText::new(format!("detector {:.0} ms", sh.calib.detect_ms)).weak());
    });
}

fn wrapped(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(text).wrap());
}

fn steps(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    ui.add_space(8.0);
    card(ui, "1.  Print the board", |ui| {
        wrapped(ui, "A 10 × 7 checkerboard with 25 mm squares. Print it at 100 % (\"Actual size\"), then glue it flat to stiff card or foam board.");
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| match boards_dir(&app.settings.board) {
            Ok(d) => {
                let tag = format!("{}x{}_25mm", app.settings.board.cols, app.settings.board.rows);
                if ui.button("Open A4 PDF").clicked() {
                    open(&d.join(format!("checkerboard_{tag}_A4.pdf")));
                }
                if ui.button("Open Letter PDF").clicked() {
                    open(&d.join(format!("checkerboard_{tag}_Letter.pdf")));
                }
                if ui.button("Show folder").clicked() {
                    open(&d);
                }
            }
            Err(e) => {
                ui.label(format!("Could not write the board files: {e:#}"));
            }
        });
        ui.add_space(4.0);
        form(ui, "board", SIDE_LABEL_W, |ui| {
            row(ui, "Measured square size", |ui| {
                ui.add(egui::DragValue::new(&mut app.settings.board.square_mm).range(5.0..=100.0).speed(0.01).suffix(" mm").max_decimals(2));
            });
        });
        hint(ui, "Measure 10 squares along the long side with a ruler and divide by 10. This sets the scale of every distance.");
    });

    card(ui, "2.  Capture board poses", |ui| {
        wrapped(ui, "Hold the board 40–90 cm from the camera so it is fully visible in both lenses. Move it to every part of the image and tilt it about 30° up, down, left and right. Each time you hold it still for half a second, a pose is captured.");
        ui.add_space(4.0);
        let n = sh.calib.captures;
        let col = if n >= 15 { Color32::from_rgb(90, 230, 120) } else if n >= 8 { Color32::YELLOW } else { ui.visuals().strong_text_color() };
        form(ui, "capture", SIDE_LABEL_W, |ui| {
            row(ui, "Poses captured", |ui| {
                ui.label(RichText::new(n.to_string()).strong().size(16.0).color(col));
                ui.label(RichText::new("aim for 20, at least 8").weak());
            });
            row(ui, "Capture", |ui| {
                let mut auto = sh.calib.auto;
                if ui.checkbox(&mut auto, "Automatic").changed() {
                    app.send(Cmd::CalibSetAuto(auto));
                }
                if ui.button("Capture now").clicked() {
                    app.send(Cmd::CalibCapture);
                }
            });
            row(ui, "", |ui| {
                if ui.button("Undo last").clicked() {
                    app.send(Cmd::CalibUndo);
                }
                if ui.button("Clear all").clicked() {
                    app.send(Cmd::CalibClear);
                }
            });
        });
        hint(ui, "Blue outlines on the left image show where you have captured. Fill the corners too: that is where lens distortion is strongest.");
    });

    card(ui, "3.  Calibrate", |ui| {
        ui.horizontal(|ui| {
            ui.add_enabled_ui(sh.calib.captures >= 8 && !sh.calib.running, |ui| {
                if ui.button(RichText::new("Run calibration").strong()).clicked() {
                    app.send(Cmd::CalibRun);
                }
            });
            if sh.calib.running {
                ui.spinner();
                ui.label("Solving...");
            }
        });
        if !sh.calib.message.is_empty() {
            wrapped(ui, &sh.calib.message);
        }
        let Some(o) = &sh.calib.result else { return };
        let c = &o.calib;
        let good = |v: f64| if v < 0.3 { Color32::from_rgb(90, 230, 120) } else if v < 0.6 { Color32::YELLOW } else { Color32::from_rgb(255, 110, 90) };
        ui.add_space(6.0);
        form(ui, "calres", SIDE_LABEL_W, |ui| {
            row(ui, "Reprojection error", |ui| {
                ui.label(RichText::new(format!("{:.3} px", c.rms)).strong().color(good(c.rms)));
                ui.label(RichText::new(format!("L {:.3} / R {:.3}", c.rms_left, c.rms_right)).weak());
            });
            row(ui, "Lens spacing", |ui| ui.label(format!("{:.2} mm", c.baseline_mm())));
            row(ui, "Focal length L / R", |ui| ui.label(format!("{:.1} / {:.1} px", c.left.f(), c.right.f())));
            let hfov = 2.0 * (c.width as f64 / 2.0 / c.left.fx).atan().to_degrees();
            row(ui, "Field of view", |ui| ui.label(format!("{hfov:.1}°")));
            row(ui, "Principal point L", |ui| ui.label(format!("{:.1}, {:.1}", c.left.cx, c.left.cy)));
            row(ui, "Distortion k1, k2 L", |ui| ui.label(format!("{:.4}, {:.4}", c.left.dist[0], c.left.dist[1])));
            row(ui, "Poses used", |ui| ui.label(format!("{} of {}", c.views, o.per_view_rms.len())));
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Error per pose").weak());
        let maxv = o.per_view_rms.iter().copied().filter(|v| v.is_finite()).fold(0.5, f64::max);
        for (k, v) in o.per_view_rms.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{:>2}", k + 1)).monospace());
                if v.is_finite() {
                    let w = ui.available_width();
                    ui.add(egui::ProgressBar::new((v / maxv) as f32).desired_width(w).fill(good(*v)).text(format!("{v:.2} px")));
                } else {
                    ui.label(RichText::new("dropped (outlier)").weak());
                }
            });
        }
        for w in &o.warnings {
            ui.add(egui::Label::new(RichText::new(format!("Warning: {w}")).color(Color32::from_rgb(255, 190, 90))).wrap());
        }
        ui.add_space(8.0);
        if ui.button(RichText::new("Save calibration").strong().size(16.0)).clicked() {
            app.send(Cmd::CalibSave);
        }
        hint(ui, format!("Saved to {}", settings::calibration_path().display()));
    });

    card(ui, "", |ui| hint(ui, &sh.calibration_summary));
}
