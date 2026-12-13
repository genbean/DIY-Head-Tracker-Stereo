//! Settings and Help tabs.

use crate::ui_kit::{card, form, hint, page, row, FIELD_W, GAP, LABEL_W};
use crate::App;
use eframe::egui::{self, Color32, RichText};
use stereo_headtracker::capture::{list_devices, CameraControl};
use stereo_headtracker::filter::OneEuroParams;
use stereo_headtracker::game::GameProtocol;
use stereo_headtracker::gamelist;
use stereo_headtracker::pipeline::Cmd;
use stereo_headtracker::settings::{self, binding_name, ModePref, Settings, SourceKind};
use stereo_headtracker::source::{startup_control, SourceStatus};
use stereo_headtracker::update;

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
                updates(app, &mut c[1]);
                files(app, &mut c[1]);
            });
        } else {
            camera(app, ui, &src);
            face_tracking(app, ui);
            smoothing(app, ui);
            output(app, ui);
            recenter_key(app, ui);
            before_calibration(app, ui);
            updates(app, ui);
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
                            .on_hover_text(
                                "Set automatically: the app checks the lens order when the camera starts (before calibrating) and during calibration, and swaps the halves if needed",
                            );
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
                            // not manual = automatic, or the camera default if it has no automatic mode
                            let (v, auto) = startup_control(r, *slot);
                            handle.tx.send(Cmd::SetControl(*c, v, auto)).ok();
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
            hint(ui, "Exposure and gain go straight to the camera and are restored at the next start; with Manual off the camera's automatic exposure is used. In a dark pit with IR lighting, use a short manual exposure (sharper when moving) and raise the gain only as needed. Too long an exposure lowers the frame rate shown at the top: on the SVPRO camera, exposure −3 is the longest that keeps 120 fps (−2 gives 97 fps, −1 49 fps, 0 30 fps).");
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
        hint(ui, "Steadiness: lower is steadier when you hold still. Response: higher means less lag when you move quickly.");
    });
}

fn output(app: &mut App, ui: &mut egui::Ui) {
    let game = app.handle.shared.lock().unwrap().game.clone();
    let info = app.game_list_info.get_or_insert_with(gamelist::summary);
    let list = match &info.updated {
        Some(d) => format!("{} games ({} encrypted), opentrack list from {d}", info.games, info.encrypted),
        None => format!("{} games ({} encrypted), built-in list", info.games, info.encrypted),
    };
    let checking = app.game_list_rx.is_some();
    let status = app.game_list_status.clone();
    let mut check_now = false;
    let s = &mut app.settings;
    card(ui, "Game output", |ui| {
        form(ui, "game", LABEL_W, |ui| {
            row(ui, "Send to games", |ui| {
                ui.checkbox(&mut s.game_output, "TrackIR / freetrack");
            });
            row(ui, "Protocol", |ui| {
                ui.add_enabled_ui(s.game_output, |ui| {
                    ui.radio_value(&mut s.game_protocol, GameProtocol::Both, "Both");
                    ui.radio_value(&mut s.game_protocol, GameProtocol::TrackIr, "TrackIR");
                    ui.radio_value(&mut s.game_protocol, GameProtocol::Freetrack, "freetrack");
                });
            });
            row(ui, "Status", |ui| {
                let (txt, col) = if !s.game_output {
                    ("Off".to_string(), Color32::GRAY)
                } else if let Some(e) = &game.error {
                    (format!("Problem: {e}"), Color32::from_rgb(255, 120, 80))
                } else if let Some((id, name)) = &game.game {
                    (format!("Connected: {name} ({id})"), Color32::from_rgb(90, 220, 110))
                } else if game.active {
                    ("Ready, waiting for a game".to_string(), Color32::LIGHT_BLUE)
                } else {
                    ("Starting...".to_string(), Color32::LIGHT_BLUE)
                };
                ui.add(egui::Label::new(RichText::new(txt).color(col)).wrap());
            });
            row(ui, "TrackIR game list", |ui| {
                ui.add(egui::Label::new(list).wrap());
            });
            row(ui, "", |ui| {
                ui.checkbox(&mut s.game_list_check, "Check opentrack's list for updates")
                    .on_hover_text("At start, at most once a day. Fetches the list from GitHub; nothing is sent about you or your games.");
                if ui.add_enabled(!checking, egui::Button::new("Check now")).clicked() {
                    check_now = true;
                }
            });
            if !status.is_empty() {
                row(ui, "", |ui| {
                    ui.add(egui::Label::new(RichText::new(&status).weak()).wrap());
                });
            }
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
        hint(ui, "Start this program before the game. Games that support TrackIR or freetrack (DCS, MSFS, X-Plane, IL-2, iRacing, Elite Dangerous, ETS2, Arma...) pick up head tracking by themselves; TrackIR games show their name above once connected. Set how far the view turns in the Curves tab. Close opentrack or TrackIR software while this runs: only one tracker can feed games at a time.");
        if !game.dll_dir.is_empty() {
            ui.add_space(2.0);
            hint(ui, format!("Game DLLs: {}", game.dll_dir));
        }
    });
    card(ui, "UDP output (optional)", |ui| {
        form(ui, "udp", LABEL_W, |ui| {
            row(ui, "UDP", |ui| {
                ui.checkbox(&mut s.udp_enabled, "Also send by UDP");
            });
            row(ui, "Host", |ui| {
                ui.add_enabled(s.udp_enabled, egui::TextEdit::singleline(&mut s.udp_host).desired_width(140.0));
                ui.add_space(8.0);
                ui.label("Port");
                ui.add_enabled(s.udp_enabled, egui::DragValue::new(&mut s.udp_port).range(1..=65535));
            });
        });
        ui.add_space(4.0);
        hint(ui, "Only needed to feed another program, such as opentrack (Input: \"UDP over network\"). Sends the head pose without curves: X+ right, Y+ up, Z+ back (cm); yaw+ turn right, pitch+ look up, roll+ tilt right (degrees).");
    });
    if check_now {
        app.check_game_list();
    }
}

fn recenter_key(app: &mut App, ui: &mut egui::Ui) {
    let App { settings: s, learning_key, learn, .. } = app;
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
                    *learn = None;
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
        let n = stereo_headtracker::hotkey::reinstalls();
        if n > 0 {
            hint(ui, format!("Windows stopped passing keys to this app {n} time(s); it was put back each time (see the log)."));
        }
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

fn updates(app: &mut App, ui: &mut egui::Ui) {
    let busy = app.update_checking();
    let found = app.update_found.as_ref().map(|r| r.tag.clone());
    let status = app.update_status.clone();
    let install = app.install.describe();
    let (mut check_now, mut update_now, mut open_page) = (false, false, false);
    let s = &mut app.settings;
    card(ui, "Program updates", |ui| {
        form(ui, "upd", LABEL_W, |ui| {
            row(ui, "Version", |ui| {
                ui.label(RichText::new(update::CURRENT).strong());
                ui.add(egui::Label::new(RichText::new(install).weak()).truncate());
            });
            row(ui, "", |ui| {
                ui.checkbox(&mut s.update_check, "Check for a new version at start")
                    .on_hover_text("Asks GitHub for the latest release. Nothing is sent about you, and nothing is installed without asking.");
            });
            row(ui, "", |ui| {
                if ui.add_enabled(!busy, egui::Button::new("Check for updates")).clicked() {
                    check_now = true;
                }
                if let Some(tag) = &found {
                    if ui.add_enabled(!busy, egui::Button::new(RichText::new(format!("Update to {tag}...")).strong())).clicked() {
                        update_now = true;
                    }
                }
                if ui.button("All releases").on_hover_text(update::RELEASES_PAGE).clicked() {
                    open_page = true;
                }
            });
            if !status.is_empty() {
                row(ui, "", |ui| {
                    ui.add(egui::Label::new(RichText::new(&status).weak()).wrap());
                });
            }
        });
    });
    if check_now {
        app.check_for_update();
    }
    if update_now {
        app.offer_update();
    }
    if open_page {
        if let Err(e) = update::open_url(update::RELEASES_PAGE) {
            app.update_status = format!("{e:#}");
        }
    }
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
                "Calibration tab: follow its four steps. It tells you where to hold the printed board, captures the poses by itself, grades the result and checks it live before you save. Tracking works before this, just less accurately.",
                "In a dark pit, light your face with the 850 nm IR LEDs; set a short manual exposure in Settings.",
                "Leave this program running and start your sim. Games with TrackIR or freetrack support connect by themselves (Settings > Game output shows which one).",
                "Sit normally, look at the centre of the screen and press Recenter (or your recenter key).",
                "Curves tab: set how far the view turns for a given head movement.",
                "Drifted in your chair? Turn on \"Position window\" (top right): a small window on top of the game shows where your head is compared with the centre, so you can sit back into place instead of recentering.",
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
            ui.add(egui::Label::new("Each frame, a face detector and the MediaPipe 478-point face landmark model run on both lenses (on the GPU through DirectML). Only rigid points are used for pose: eye corners, nose, cheekbones and lower forehead - not lips, jaw, eyebrows or eyelids, so talking and blinking don't move the view. At Recenter those points are triangulated into a 3D model of your face. Each frame the head pose is found by minimising the reprojection error of that model in both images at once, with robust weights that ignore bad points. A One-Euro filter then smooths it, the response curves shape it, and the result goes to the game through the TrackIR and freetrack interfaces (the same way opentrack does it).").wrap());
        });
        card(ui, "If tracking is poor", |ui| {
            for t in [
                "Green dots should sit on your eye corners, nose and cheeks in both views. Red dots are rejected points.",
                "\"LOST\" means the face wasn't found in one of the lenses: check lighting and that your whole face is in both views.",
                "Large Pose RMS (several px) usually means the calibration doesn't match the camera: run the calibration again.",
                "Use the Jitter test while holding still to compare settings.",
            ] {
                ui.horizontal_top(|ui| {
                    ui.label("•");
                    ui.add(egui::Label::new(t).wrap());
                });
            }
        });
        card(ui, "Licences", |ui| {
            ui.add(egui::Label::new("Face models: Google MediaPipe Face Detection and Face Landmarker, Apache-2.0 (see models\\README.md and LICENSE-Apache-2.0.txt). ONNX Runtime: MIT. DirectML: Microsoft redistributable. Game output ported from opentrack / FaceTrackNoIR (ISC licence, see LICENSE-ISC-opentrack.txt). TrackIR is a trademark of NaturalPoint, which does not endorse this program.").wrap());
            ui.add_space(GAP / 2.0);
            hint(ui, format!("Version {}", env!("CARGO_PKG_VERSION")));
        });
    });
}
