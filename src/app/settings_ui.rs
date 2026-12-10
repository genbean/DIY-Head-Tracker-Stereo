//! Settings and Help tabs.

use crate::App;
use eframe::egui::{self, Color32, RichText};
use stereo_headtracker::capture::{list_devices, CameraControl};
use stereo_headtracker::filter::OneEuroParams;
use stereo_headtracker::pipeline::Cmd;
use stereo_headtracker::settings::{self, binding_name, ModePref, Settings, SourceKind};

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    ui.heading(title);
}

fn filter_ui(ui: &mut egui::Ui, id: &str, p: &mut OneEuroParams, unit: &str) {
    egui::Grid::new(id).num_columns(2).show(ui, |ui| {
        ui.label("Smoothing when still (min cutoff)");
        ui.add(egui::Slider::new(&mut p.min_cutoff, 0.05..=5.0).logarithmic(true).suffix(" Hz"))
            .on_hover_text("Lower = steadier view, slower to settle");
        ui.end_row();
        ui.label("Speed response (beta)");
        ui.add(egui::Slider::new(&mut p.beta, 0.0..=2.0).logarithmic(true).suffix(format!(" per {unit}/s")))
            .on_hover_text("Higher = less lag during fast head movements");
        ui.end_row();
    });
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let (modes, controls, src_name) = {
        let sh = app.handle.shared.lock().unwrap();
        (sh.source.modes.clone(), sh.source.controls.clone(), sh.source.name.clone())
    };
    let s = &mut app.settings;

    section(ui, "Camera");
    ui.horizontal(|ui| {
        ui.radio_value(&mut s.source, SourceKind::Camera, "Stereo camera");
        ui.radio_value(&mut s.source, SourceKind::Replay, "Replay saved frames (testing)");
    });
    match s.source {
        SourceKind::Camera => {
            ui.horizontal(|ui| {
                ui.label("Device:");
                let cur = s.camera_name.clone().unwrap_or_else(|| "Automatic (first stereo camera)".into());
                egui::ComboBox::from_id_salt("dev").selected_text(cur).width(320.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.camera_name, None, "Automatic (first stereo camera)");
                    for d in &app.devices {
                        ui.selectable_value(&mut s.camera_name, Some(d.clone()), d);
                    }
                });
                if ui.button("Refresh list").clicked() || app.devices.is_empty() {
                    app.devices = list_devices().map(|v| v.into_iter().map(|d| d.name).collect()).unwrap_or_default();
                }
            });
            ui.horizontal(|ui| {
                ui.label("Mode:");
                let cur = s.camera_mode.as_ref().map_or("Automatic (fastest side-by-side)".to_string(), |m| {
                    format!("{} {}x{} @ {:.0} fps", m.format, m.width, m.height, m.fps)
                });
                egui::ComboBox::from_id_salt("mode").selected_text(cur).width(320.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.camera_mode, None, "Automatic (fastest side-by-side)");
                    for m in modes.iter().filter(|m| m.height > 0 && m.width as f64 / m.height as f64 > 2.5) {
                        let pref = ModePref { format: m.format.to_string(), width: m.width, height: m.height, fps: m.fps() };
                        ui.selectable_value(&mut s.camera_mode, Some(pref), m.to_string());
                    }
                });
            });
            if !src_name.is_empty() {
                ui.label(RichText::new(format!("Running: {src_name}")).weak());
            }
            ui.checkbox(&mut s.swap_lr, "Swap left / right halves")
                .on_hover_text("Tick if calibration reports the lenses the wrong way round");
            if !controls.is_empty() {
                ui.label("Image controls (applied straight to the camera; saved for next start):");
                egui::Grid::new("ctl").num_columns(3).show(ui, |ui| {
                    for (c, r) in &controls {
                        if !matches!(c, CameraControl::Exposure | CameraControl::Gain) {
                            continue;
                        }
                        let slot = if *c == CameraControl::Exposure { &mut s.exposure } else { &mut s.gain };
                        let mut v = slot.unwrap_or(r.current);
                        let mut manual = slot.is_some();
                        ui.label(format!("{c:?}"));
                        let changed = ui.add_enabled(manual, egui::Slider::new(&mut v, r.min..=r.max)).changed();
                        let toggled = ui.checkbox(&mut manual, "manual").changed();
                        ui.end_row();
                        if changed || toggled {
                            *slot = manual.then_some(v);
                            app.handle.tx.send(Cmd::SetControl(*c, v, !manual)).ok();
                        }
                    }
                });
                ui.label(RichText::new("In a dark pit with an IR floodlight, use a short manual exposure (sharper when moving) and raise the gain only as needed.").weak());
            }
        }
        SourceKind::Replay => {
            ui.horizontal(|ui| {
                ui.label("Folder with left_*.png / right_*.png:");
                ui.text_edit_singleline(&mut s.replay_dir);
            });
            ui.horizontal(|ui| {
                ui.label("Replay speed:");
                ui.add(egui::Slider::new(&mut s.replay_fps, 5.0..=240.0).suffix(" fps"));
            });
        }
    }
    if ui.button("Restart camera").clicked() {
        app.handle.tx.send(Cmd::RestartSource).ok();
    }

    section(ui, "Face tracking");
    ui.horizontal(|ui| {
        ui.label("Run the face models on:");
        ui.radio_value(&mut s.provider, "directml".to_string(), "GPU (DirectML)");
        ui.radio_value(&mut s.provider, "cpu".to_string(), "CPU");
    });
    ui.checkbox(&mut s.patch_refine, "Sub-pixel patch matching between lenses")
        .on_hover_text("Refines eye corners and nose points in the right image against the left one; reduces depth noise several-fold");
    ui.checkbox(&mut s.auto_recenter, "Recenter automatically when a face is first found");
    egui::Grid::new("trk").num_columns(2).show(ui, |ui| {
        ui.label("Recenter averaging");
        ui.add(egui::Slider::new(&mut s.recenter_frames, 10..=240).suffix(" frames"));
        ui.end_row();
        ui.label("Head rotation centre behind the face");
        ui.add(egui::Slider::new(&mut s.pivot_depth_mm, 0.0..=150.0).suffix(" mm"))
            .on_hover_text("Rotation about the neck should not move the view. About 90-100 mm suits most people.");
        ui.end_row();
    });

    section(ui, "Smoothing (One-Euro filter)");
    ui.checkbox(&mut s.filter_enabled, "Smooth the output");
    ui.label("Rotation");
    filter_ui(ui, "fr", &mut s.filter_rot, "°");
    ui.label("Translation");
    filter_ui(ui, "fp", &mut s.filter_pos, "cm");
    if ui.button("Default smoothing").clicked() {
        let d = Settings::default();
        s.filter_rot = d.filter_rot;
        s.filter_pos = d.filter_pos;
    }
    ui.label(RichText::new("opentrack can add its own filter as well; if you use one there, you can turn this one down.").weak());

    section(ui, "Output to opentrack");
    ui.checkbox(&mut s.udp_enabled, "Send UDP");
    ui.horizontal(|ui| {
        ui.label("Host:");
        ui.add(egui::TextEdit::singleline(&mut s.udp_host).desired_width(140.0));
        ui.label("Port:");
        ui.add(egui::DragValue::new(&mut s.udp_port).range(1..=65535));
    });
    ui.horizontal(|ui| {
        ui.label("Invert:");
        for (k, n) in ["X", "Y", "Z", "Yaw", "Pitch", "Roll"].iter().enumerate() {
            ui.checkbox(&mut s.invert[k], *n);
        }
    });
    ui.label(RichText::new("Signs sent: X+ right, Y+ up, Z+ back (away from the screen); yaw+ turn left, pitch+ look up, roll+ tilt left. Flip any axis here or in opentrack's Output settings.").weak());

    section(ui, "Recenter key");
    ui.horizontal(|ui| {
        let cur = s.recenter_binding.as_ref().map_or("none".to_string(), binding_name);
        ui.label(format!("Current: {cur}"));
        if app.learning_key {
            ui.label(RichText::new("Press a key, or the middle / back / forward mouse button...").color(Color32::YELLOW));
            if ui.button("Cancel").clicked() {
                stereo_headtracker::hotkey::cancel_learning();
                app.learning_key = false;
            }
        } else if ui.button("Set...").clicked() {
            stereo_headtracker::hotkey::begin_learning();
            app.learning_key = true;
        }
        if s.recenter_binding.is_some() && ui.button("Clear").clicked() {
            s.recenter_binding = None;
        }
    });
    ui.label(RichText::new("Works in any window, including the game. The key still reaches the game too.").weak());

    section(ui, "Before calibration");
    egui::Grid::new("nom").num_columns(2).show(ui, |ui| {
        ui.label("Assumed horizontal field of view");
        ui.add(egui::Slider::new(&mut s.nominal_hfov_deg, 30.0..=120.0).suffix("°"));
        ui.end_row();
        ui.label("Assumed lens spacing");
        ui.add(egui::Slider::new(&mut s.nominal_baseline_mm, 20.0..=120.0).suffix(" mm"));
        ui.end_row();
    });

    section(ui, "Files");
    ui.label(format!("Settings, calibration and log: {}", settings::app_data_dir().display()));
    ui.horizontal(|ui| {
        if ui.button("Open folder").clicked() {
            let _ = std::process::Command::new("explorer").arg(settings::app_data_dir()).spawn();
        }
        if ui.button("Reload calibration file").clicked() {
            app.handle.tx.send(Cmd::ReloadCalibration).ok();
        }
        if ui.button("Reset all settings").clicked() {
            *s = Settings::default();
        }
    });
}

pub fn help(ui: &mut egui::Ui) {
    ui.heading("Getting started");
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
        ui.label(format!("{}. {t}", n + 1));
    }
    ui.add_space(8.0);
    ui.heading("How it works");
    ui.label("Each frame, a face detector and the MediaPipe 478-point face landmark model run on both lenses (on the GPU through DirectML). Only rigid points are used for pose: eye corners, nose, cheekbones and lower forehead - not lips, jaw, eyebrows or eyelids, so talking and blinking don't move the view. At Recenter those points are triangulated into a 3D model of your face. Each frame the head pose is found by minimising the reprojection error of that model in both images at once, with robust weights that ignore bad points. A One-Euro filter then smooths it, and six numbers go to opentrack by UDP.");
    ui.add_space(8.0);
    ui.heading("If tracking is poor");
    for t in [
        "Green dots should sit on your eye corners, nose and cheeks in both views. Red dots are rejected points.",
        "\"LOST\" means the face wasn't found in one of the lenses: check lighting and that your whole face is in both views.",
        "Large Pose RMS (several px) usually means the calibration doesn't match the camera: recalibrate, and check Swap left/right.",
        "Use the Jitter test while holding still to compare settings.",
    ] {
        ui.label(format!("• {t}"));
    }
    ui.add_space(8.0);
    ui.heading("Licences");
    ui.label("Face models: Google MediaPipe Face Detection and Face Landmarker, Apache-2.0 (see models\\README.md and LICENSE-Apache-2.0.txt). ONNX Runtime: MIT. DirectML: Microsoft redistributable.");
    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
}
