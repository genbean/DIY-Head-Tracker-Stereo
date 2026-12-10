//! Settings and Help tabs.

use crate::ui_kit::{card, form, hint, page, row, FIELD_W, GAP, LABEL_W};
use crate::App;
use eframe::egui::{self, Color32, RichText};
use stereo_headtracker::capture::{list_devices, CameraControl};
use stereo_headtracker::filter::OneEuroParams;
use stereo_headtracker::pipeline::Cmd;
use stereo_headtracker::settings::{self, binding_name, ModePref, Settings, SourceKind};
use stereo_headtracker::source::SourceStatus;

/// Wide enough for two columns of cards.
const TWO_COLUMNS_FROM: f32 = 1000.0;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let src = app.handle.shared.lock().unwrap().source.clone();
    page(ui, "settings_page", 1240.0, |ui| {
        if ui.available_width() >= TWO_COLUMNS_FROM {
            ui.columns(2, |c| {
                camera(app, &mut c[0], &src);
                face_tracking(app, &mut c[0]);
                smoothing(app, &mut c[0]);
                output(app, &mut c[1]);
                recenter_key(app, &mut c[1]);
                before_calibration(app, &mut c[1]);
                files(app, &mut c[1]);
            });
        } else {
            camera(app, ui, &src);
            face_tracking(app, ui);
            smoothing(app, ui);
            output(app, ui);
            recenter_key(app, ui);
            before_calibration(app, ui);
            files(app, ui);
        }
    });
}

fn camera(app: &mut App, ui: &mut egui::Ui, src: &SourceStatus) {
    let App { settings: s, devices, handle, .. } = app;
    card(ui, "Camera", |ui| {
        form(ui, "cam", LABEL_W, |ui| {
            row(ui, "Source", |ui| {
                ui.radio_value(&mut s.source, SourceKind::Camera, "Stereo camera");
                ui.radio_value(&mut s.source, SourceKind::Replay, "Saved frames (testing)");
            });
            match s.source {
                SourceKind::Camera => {
                    row(ui, "Device", |ui| {
                        let auto = "Automatic (first stereo camera)";
                        let cur = s.camera_name.clone().unwrap_or_else(|| auto.into());
                        egui::ComboBox::from_id_salt("dev").selected_text(cur).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.camera_name, None, auto);
                            for d in devices.iter() {
                                ui.selectable_value(&mut s.camera_name, Some(d.clone()), d);
                            }
                        });
                        if ui.button("Refresh").clicked() || devices.is_empty() {
                            *devices = list_devices().map(|v| v.into_iter().map(|d| d.name).collect()).unwrap_or_default();
                        }
                    });
                    row(ui, "Video mode", |ui| {
                        let auto = "Automatic (fastest side-by-side)";
                        let cur = s.camera_mode.as_ref().map_or(auto.to_string(), |m| {
                            format!("{} {}x{} @ {:.0} fps", m.format, m.width, m.height, m.fps)
                        });
                        egui::ComboBox::from_id_salt("mode").selected_text(cur).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.camera_mode, None, auto);
                            for m in src.modes.iter().filter(|m| m.height > 0 && m.width as f64 / m.height as f64 > 2.5) {
                                let pref = ModePref { format: m.format.to_string(), width: m.width, height: m.height, fps: m.fps() };
                                ui.selectable_value(&mut s.camera_mode, Some(pref), m.to_string());
                            }
                        });
                    });
                    row(ui, "Lens order", |ui| {
                        ui.checkbox(&mut s.swap_lr, "Swap left / right halves")
                            .on_hover_text("Tick if calibration reports the lenses the wrong way round");
                    });
                    for (c, r) in &src.controls {
                        if !matches!(c, CameraControl::Exposure | CameraControl::Gain) {
                            continue;
                        }
                        let slot = if *c == CameraControl::Exposure { &mut s.exposure } else { &mut s.gain };
                        let mut v = slot.unwrap_or(r.current);
                        let mut manual = slot.is_some();
                        let (toggled, changed) = row(ui, &format!("{c:?}"), |ui| {
                            let t = ui.checkbox(&mut manual, "Manual").changed();
                            let ch = ui.add_enabled(manual, egui::Slider::new(&mut v, r.min..=r.max)).changed();
                            (t, ch)
                        });
                        if changed || toggled {
                            *slot = manual.then_some(v);
                            handle.tx.send(Cmd::SetControl(*c, v, !manual)).ok();
                        }
                    }
                }
                SourceKind::Replay => {
                    row(ui, "Folder", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut s.replay_dir).desired_width(FIELD_W))
                            .on_hover_text("A folder of left_*.png / right_*.png pairs");
                    });
                    row(ui, "Replay speed", |ui| {
                        ui.add(egui::Slider::new(&mut s.replay_fps, 5.0..=240.0).suffix(" fps"));
                    });
                }
            }
            row(ui, "", |ui| {
                if ui.button("Restart camera").clicked() {
                    handle.tx.send(Cmd::RestartSource).ok();
                }
                if !src.name.is_empty() {
                    ui.add(egui::Label::new(RichText::new(format!("Running: {}", src.name)).weak()).truncate());
                }
            });
        });
        if s.source == SourceKind::Camera && !src.controls.is_empty() {
            ui.add_space(4.0);
            hint(ui, "Exposure and gain go straight to the camera and are restored at the next start. In a dark pit with IR lighting, use a short manual exposure (sharper when moving) and raise the gain only as needed.");
        }
    });
}

fn face_tracking(app: &mut App, ui: &mut egui::Ui) {
    let s = &mut app.settings;
    card(ui, "Face tracking", |ui| {
        form(ui, "trk", LABEL_W, |ui| {
            row(ui, "Run face models on", |ui| {
                ui.radio_value(&mut s.provider, "directml".to_string(), "GPU (DirectML)");
                ui.radio_value(&mut s.provider, "cpu".to_string(), "CPU");
            });
            row(ui, "Lens matching", |ui| {
                ui.checkbox(&mut s.patch_refine, "Sub-pixel patch refinement").on_hover_text(
                    "Refines eye corners and nose points in the right image against the left one; reduces depth noise several-fold",
                );
            });
            row(ui, "Auto recenter", |ui| {
                ui.checkbox(&mut s.auto_recenter, "When a face is first found");
            });
            row(ui, "Recenter averaging", |ui| {
                ui.add(egui::Slider::new(&mut s.recenter_frames, 10..=240).suffix(" frames"));
            });
            row(ui, "Pivot depth", |ui| {
                ui.add(egui::Slider::new(&mut s.pivot_depth_mm, 0.0..=150.0).suffix(" mm"));
            });
        });
        ui.add_space(4.0);
        hint(ui, "Pivot depth is how far behind your face your head turns. Turning should not move the view sideways; 90-100 mm suits most people.");
    });
}

fn filter_rows(ui: &mut egui::Ui, name: &str, p: &mut OneEuroParams, unit: &str, enabled: bool) {
    row(ui, &format!("{name}: steadiness"), |ui| {
        ui.add_enabled(enabled, egui::Slider::new(&mut p.min_cutoff, 0.05..=5.0).logarithmic(true).suffix(" Hz"))
            .on_hover_text("Lower = steadier view, slower to settle");
    });
    row(ui, &format!("{name}: response"), |ui| {
        ui.add_enabled(enabled, egui::Slider::new(&mut p.beta, 0.0..=2.0).logarithmic(true).suffix(format!(" per {unit}/s")))
            .on_hover_text("Higher = less lag during fast head movements");
    });
}

fn smoothing(app: &mut App, ui: &mut egui::Ui) {
    let s = &mut app.settings;
    card(ui, "Smoothing", |ui| {
        form(ui, "smooth", LABEL_W, |ui| {
            row(ui, "One-Euro filter", |ui| {
                ui.checkbox(&mut s.filter_enabled, "Smooth the output");
            });
            filter_rows(ui, "Rotation", &mut s.filter_rot, "°", s.filter_enabled);
            filter_rows(ui, "Position", &mut s.filter_pos, "cm", s.filter_enabled);
            row(ui, "", |ui| {
                if ui.button("Restore defaults").clicked() {
                    let d = Settings::default();
                    s.filter_rot = d.filter_rot;
                    s.filter_pos = d.filter_pos;
                }
            });
        });
        ui.add_space(4.0);
        hint(ui, "Steadiness: lower is steadier when you hold still. Response: higher means less lag when you move quickly. opentrack can filter as well; if you use its filter, turn this one down.");
    });
}

fn output(app: &mut App, ui: &mut egui::Ui) {
    let s = &mut app.settings;
    card(ui, "Output to opentrack", |ui| {
        form(ui, "out", LABEL_W, |ui| {
            row(ui, "UDP", |ui| {
                ui.checkbox(&mut s.udp_enabled, "Send pose to opentrack");
            });
            row(ui, "Host", |ui| {
                ui.add(egui::TextEdit::singleline(&mut s.udp_host).desired_width(140.0));
                ui.add_space(8.0);
                ui.label("Port");
                ui.add(egui::DragValue::new(&mut s.udp_port).range(1..=65535));
            });
            row(ui, "Invert position", |ui| {
                for k in 0..3 {
                    ui.checkbox(&mut s.invert[k], ["X", "Y", "Z"][k]);
                }
            });
            row(ui, "Invert rotation", |ui| {
                for k in 3..6 {
                    ui.checkbox(&mut s.invert[k], ["Yaw", "Pitch", "Roll"][k - 3]);
                }
            });
        });
        ui.add_space(4.0);
        hint(ui, "Sent as X+ right, Y+ up, Z+ back (away from the screen); yaw+ turn left, pitch+ look up, roll+ tilt left. Flip an axis here or in opentrack's Output settings. In opentrack choose Input: \"UDP over network\" with the same port.");
    });
}

fn recenter_key(app: &mut App, ui: &mut egui::Ui) {
    let App { settings: s, learning_key, .. } = app;
    card(ui, "Recenter key", |ui| {
        form(ui, "key", LABEL_W, |ui| {
            row(ui, "Key or mouse button", |ui| {
                let cur = s.recenter_binding.as_ref().map_or("none".to_string(), binding_name);
                ui.label(RichText::new(cur).strong());
                if *learning_key {
                    if ui.button("Cancel").clicked() {
                        stereo_headtracker::hotkey::cancel_learning();
                        *learning_key = false;
                    }
                } else if ui.button("Set...").clicked() {
                    stereo_headtracker::hotkey::begin_learning();
                    *learning_key = true;
                }
                if s.recenter_binding.is_some() && !*learning_key && ui.button("Clear").clicked() {
                    s.recenter_binding = None;
                }
            });
            if *learning_key {
                row(ui, "", |ui| {
                    ui.label(RichText::new("Press a key, or the middle / back / forward mouse button...").color(Color32::YELLOW));
                });
            }
        });
        ui.add_space(4.0);
        hint(ui, "Works in any window, including the game, and the game still receives the key.");
    });
}

fn before_calibration(app: &mut App, ui: &mut egui::Ui) {
    let s = &mut app.settings;
    card(ui, "Before calibration", |ui| {
        form(ui, "nom", LABEL_W, |ui| {
            row(ui, "Field of view", |ui| {
                ui.add(egui::Slider::new(&mut s.nominal_hfov_deg, 30.0..=120.0).suffix("°"));
            });
            row(ui, "Lens spacing", |ui| {
                ui.add(egui::Slider::new(&mut s.nominal_baseline_mm, 20.0..=120.0).suffix(" mm"));
            });
        });
        ui.add_space(4.0);
        hint(ui, "Rough values used only until a calibration is saved.");
    });
}

fn files(app: &mut App, ui: &mut egui::Ui) {
    let App { settings: s, handle, .. } = app;
    card(ui, "Files", |ui| {
        let dir = settings::app_data_dir();
        form(ui, "files", LABEL_W, |ui| {
            row(ui, "Data folder", |ui| {
                ui.add(egui::Label::new(dir.display().to_string()).truncate())
                    .on_hover_text("Settings, calibration and log");
            });
            row(ui, "", |ui| {
                if ui.button("Open folder").clicked() {
                    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                }
                if ui.button("Reload calibration").clicked() {
                    handle.tx.send(Cmd::ReloadCalibration).ok();
                }
                if ui.button("Reset all settings").clicked() {
                    *s = Settings::default();
                }
            });
        });
    });
}

pub fn help(ui: &mut egui::Ui) {
    page(ui, "help_page", 860.0, |ui| {
        card(ui, "Getting started", |ui| {
            for (n, t) in [
                "Plug in the stereo camera and mount it on top of the monitor, lenses level, facing you.",
                "Calibration tab: print the board, capture about 20 poses, run the calibration and save it.",
                "In a dark pit, light your face with the 850 nm IR LEDs; set a short manual exposure in Settings.",
                "Start opentrack. Input: \"UDP over network\", port 4242. Output: freetrack 2.0 / TrackIR for your sim.",
                "Sit normally, look at the centre of the screen and press Recenter (or your recenter key).",
                "Use opentrack's Mapping curves to set how far the view turns.",
            ]
            .iter()
            .enumerate()
            {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(format!("{}.", n + 1)).strong());
                    ui.add(egui::Label::new(*t).wrap());
                });
            }
        });
        card(ui, "How it works", |ui| {
            ui.add(egui::Label::new("Each frame, a face detector and the MediaPipe 478-point face landmark model run on both lenses (on the GPU through DirectML). Only rigid points are used for pose: eye corners, nose, cheekbones and lower forehead - not lips, jaw, eyebrows or eyelids, so talking and blinking don't move the view. At Recenter those points are triangulated into a 3D model of your face. Each frame the head pose is found by minimising the reprojection error of that model in both images at once, with robust weights that ignore bad points. A One-Euro filter then smooths it, and six numbers go to opentrack by UDP.").wrap());
        });
        card(ui, "If tracking is poor", |ui| {
            for t in [
                "Green dots should sit on your eye corners, nose and cheeks in both views. Red dots are rejected points.",
                "\"LOST\" means the face wasn't found in one of the lenses: check lighting and that your whole face is in both views.",
                "Large Pose RMS (several px) usually means the calibration doesn't match the camera: recalibrate, and check Swap left/right.",
                "Use the Jitter test while holding still to compare settings.",
            ] {
                ui.horizontal_top(|ui| {
                    ui.label("•");
                    ui.add(egui::Label::new(t).wrap());
                });
            }
        });
        card(ui, "Licences", |ui| {
            ui.add(egui::Label::new("Face models: Google MediaPipe Face Detection and Face Landmarker, Apache-2.0 (see models\\README.md and LICENSE-Apache-2.0.txt). ONNX Runtime: MIT. DirectML: Microsoft redistributable.").wrap());
            ui.add_space(GAP / 2.0);
            hint(ui, format!("Version {}", env!("CARGO_PKG_VERSION")));
        });
    });
}
