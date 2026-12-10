//! Stereo Head Tracker: the Windows GUI.
#![windows_subsystem = "windows"]

mod calibration_ui;
mod curves_ui;
mod settings_ui;
mod tracking_ui;
mod ui_kit;
mod view;

use eframe::egui::{self, Color32, RichText};
use stereo_headtracker::gamelist;
use stereo_headtracker::pipeline::{self, Cmd, Handle, Mode, Phase};
use stereo_headtracker::settings::{self, log, Settings, APP_NAME};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Tracking,
    Calibration,
    Curves,
    Settings,
    Help,
}

pub struct App {
    handle: Handle,
    settings: Settings,
    applied: Settings,
    dirty_since: Option<Instant>,
    tab: Tab,
    views: view::StereoView,
    show_all_landmarks: bool,
    learning_key: bool,
    devices: Vec<String>,
    shots: Option<ShotPlan>,
    /// Curves tab: axis being edited, negative side, point being dragged.
    curve_axis: usize,
    curve_neg: bool,
    curve_drag: Option<usize>,
    /// opentrack game list check in progress, and whether the user asked for it.
    game_list_rx: Option<(std::sync::mpsc::Receiver<gamelist::Outcome>, bool)>,
    /// A newer game list, offered in the banner.
    game_list_offer: Option<gamelist::Available>,
    /// Result of the last check, for Settings.
    game_list_status: String,
    /// Size and date of the list in use (cached; None = read again).
    game_list_info: Option<gamelist::Summary>,
}

/// Screenshot mode for docs and testing (env STEREO_HT_SHOTS=dir): shows each tab for a
/// while, saves a PNG of the window, then closes.
struct ShotPlan {
    dir: std::path::PathBuf,
    steps: Vec<(Tab, f64, &'static str)>,
    idx: usize,
    since: Instant,
    requested: bool,
}

impl ShotPlan {
    fn from_env() -> Option<ShotPlan> {
        let dir = std::path::PathBuf::from(std::env::var_os("STEREO_HT_SHOTS")?);
        let first = std::env::var("STEREO_HT_SHOTS_WAIT").ok().and_then(|v| v.parse().ok()).unwrap_or(12.0);
        let only_calib = std::env::var("STEREO_HT_SHOTS_CALIB").is_ok();
        let steps = if only_calib {
            vec![(Tab::Calibration, first, "calibration")]
        } else {
            vec![(Tab::Tracking, first, "tracking"), (Tab::Curves, 1.5, "curves"), (Tab::Settings, 1.5, "settings"), (Tab::Help, 1.0, "help")]
        };
        Some(ShotPlan { dir, steps, idx: 0, since: Instant::now(), requested: false })
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> App {
        let settings = Settings::load();
        gamelist::load_saved();
        let auto_check = settings.game_list_check && gamelist::check_due();
        let ctx = cc.egui_ctx.clone();
        let ctx2 = cc.egui_ctx.clone();
        stereo_headtracker::hotkey::start(move || ctx2.request_repaint());
        let handle = pipeline::spawn(settings.clone(), Box::new(move || ctx.request_repaint()));
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        ui_kit::apply_style(&cc.egui_ctx);
        App {
            handle,
            applied: settings.clone(),
            settings,
            dirty_since: None,
            tab: Tab::Tracking,
            views: view::StereoView::default(),
            show_all_landmarks: false,
            learning_key: false,
            devices: Vec::new(),
            shots: ShotPlan::from_env(),
            curve_axis: 3,
            curve_neg: false,
            curve_drag: None,
            game_list_rx: auto_check.then(|| (gamelist::spawn_check(false), false)),
            game_list_offer: None,
            game_list_status: String::new(),
            game_list_info: None,
        }
    }

    /// Start a game list check now (Settings > Check now).
    pub fn check_game_list(&mut self) {
        if self.game_list_rx.is_none() {
            self.game_list_status = "Checking...".into();
            self.game_list_rx = Some((gamelist::spawn_check(true), true));
        }
    }

    fn poll_game_list(&mut self) {
        let Some((rx, manual)) = &self.game_list_rx else { return };
        let manual = *manual;
        let Ok(outcome) = rx.try_recv() else { return };
        self.game_list_rx = None;
        self.game_list_status = match outcome {
            gamelist::Outcome::UpToDate { games } => format!("Up to date ({games} games)"),
            gamelist::Outcome::Available(a) => {
                let s = format!("Update available: {} new games", a.new_games.len());
                self.game_list_offer = Some(a);
                s
            }
            gamelist::Outcome::Skipped => "A newer list was skipped".into(),
            gamelist::Outcome::Failed(e) => {
                if manual {
                    format!("Couldn't check: {e}")
                } else {
                    // automatic check: no fuss, try again tomorrow
                    String::new()
                }
            }
        };
    }

    /// Banner offering a newer opentrack game list.
    fn game_list_banner(&mut self, ui: &mut egui::Ui) {
        let Some(a) = &self.game_list_offer else { return };
        let mut text = match (a.new_games.len(), a.changed) {
            (n, 0) => format!("opentrack's game list has {n} TrackIR games this program doesn't know yet."),
            (0, c) => format!("opentrack's game list has updated keys for {c} games."),
            (n, c) => format!("opentrack's game list has {n} TrackIR games this program doesn't know yet, and updated keys for {c}."),
        };
        text.push_str(" Update the list?");
        let examples: Vec<&str> = a.new_games.iter().take(25).map(String::as_str).collect();
        let more = a.new_games.len().saturating_sub(examples.len());
        let tip = if examples.is_empty() {
            String::new()
        } else {
            format!("New: {}{}", examples.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() })
        };
        let mut choice = None;
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(Color32::from_rgb(30, 52, 80))
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(70, 120, 180)))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let l = ui.label(RichText::new(text).color(Color32::WHITE));
                    if !tip.is_empty() {
                        l.on_hover_text(tip);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Skip this version").on_hover_text("Don't ask again until opentrack changes the list").clicked() {
                            choice = Some(2);
                        }
                        if ui.button("Not now").clicked() {
                            choice = Some(1);
                        }
                        if ui.button(RichText::new("Update").strong()).clicked() {
                            choice = Some(0);
                        }
                    });
                });
            });
        ui.add_space(2.0);
        match choice {
            Some(0) => {
                let a = self.game_list_offer.take().unwrap();
                self.game_list_info = None;
                self.game_list_status = match gamelist::apply(&a) {
                    Ok(()) => format!("Updated to {} games. Restart a game that is already running to use it.", a.total),
                    Err(e) => format!("Update failed: {e:#}"),
                };
            }
            Some(1) => self.game_list_offer = None,
            Some(2) => {
                if let Some(a) = self.game_list_offer.take() {
                    gamelist::skip(&a);
                }
                self.game_list_status = "Skipped this version of the list".into();
            }
            _ => {}
        }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.handle.tx.send(c);
    }

    /// Push edited settings to the worker; save to disk once edits pause.
    fn sync_settings(&mut self) {
        if self.settings != self.applied {
            self.applied = self.settings.clone();
            self.send(Cmd::ApplySettings(Box::new(self.settings.clone())));
            self.dirty_since = Some(Instant::now());
        }
        if self.dirty_since.is_some_and(|t| t.elapsed() > Duration::from_millis(800)) {
            self.settings.save();
            self.dirty_since = None;
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let (phase, lost, have_model, recenter, cam_fps, src_name) = {
            let sh = self.handle.shared.lock().unwrap();
            (
                sh.phase.clone(),
                sh.track.lost,
                sh.track.have_model,
                sh.track.recenter_progress,
                sh.source.fps,
                sh.source.name.clone(),
            )
        };
        ui.horizontal(|ui| {
            ui.heading(APP_NAME);
            ui.separator();
            for (t, name) in [(Tab::Tracking, "Tracking"), (Tab::Calibration, "Calibration"), (Tab::Curves, "Curves"), (Tab::Settings, "Settings"), (Tab::Help, "Help")] {
                if ui.selectable_value(&mut self.tab, t, RichText::new(name).size(15.0)).clicked() {
                    let mode = if t == Tab::Calibration { Mode::Calibration } else { Mode::Tracking };
                    self.send(Cmd::SetMode(mode));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let rc = ui.add_sized([110.0, 28.0], egui::Button::new(RichText::new("Recenter").size(16.0).strong()));
                if rc.clicked() {
                    self.send(Cmd::Recenter);
                }
                rc.on_hover_text("Look straight at the screen and hold still for about half a second");
                let (txt, col) = match &phase {
                    Phase::Starting => ("Starting camera...".to_string(), Color32::LIGHT_BLUE),
                    Phase::LoadingModels => ("Loading face models...".to_string(), Color32::LIGHT_BLUE),
                    Phase::Stopped => ("Stopped".to_string(), Color32::GRAY),
                    Phase::Error(_) => ("Camera problem".to_string(), Color32::from_rgb(255, 120, 80)),
                    Phase::Running if self.tab == Tab::Calibration => ("Calibration".to_string(), Color32::LIGHT_BLUE),
                    Phase::Running if recenter.is_some() => {
                        (format!("Recentering {:.0}%", recenter.unwrap_or(0.0) * 100.0), Color32::YELLOW)
                    }
                    Phase::Running if !have_model => ("Waiting for face".to_string(), Color32::YELLOW),
                    Phase::Running if lost => ("LOST - holding last pose".to_string(), Color32::from_rgb(255, 80, 80)),
                    Phase::Running => ("Tracking".to_string(), Color32::from_rgb(90, 220, 110)),
                };
                ui.label(RichText::new(txt).color(col).strong().size(16.0));
                if matches!(phase, Phase::Running) {
                    ui.label(RichText::new(format!("{cam_fps:.0} fps")).weak());
                    ui.add(egui::Label::new(RichText::new(src_name).weak()).truncate());
                }
            });
        });
        if let Phase::Error(e) = phase {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{e}  (retrying every few seconds)")).color(Color32::from_rgb(255, 150, 110)));
                if ui.button("Try again").clicked() {
                    self.send(Cmd::RestartSource);
                }
            });
        }
    }
}

impl App {
    fn run_shots(&mut self, ctx: &egui::Context) {
        let Some(plan) = &mut self.shots else { return };
        if plan.idx >= plan.steps.len() {
            if plan.since.elapsed().as_secs_f64() > 1.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        let (tab, wait, name) = plan.steps[plan.idx];
        if self.tab != tab {
            self.tab = tab;
            let mode = if tab == Tab::Calibration { Mode::Calibration } else { Mode::Tracking };
            let _ = self.handle.tx.send(Cmd::SetMode(mode));
        }
        if !plan.requested && plan.since.elapsed().as_secs_f64() > wait {
            plan.requested = true;
            let path = plan.dir.join(format!("{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                let r = image::save_buffer(&path, &rgba, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ExtendedColorType::Rgba8);
                log(format!("screenshot {}: {r:?}", path.display()));
            })));
        } else if plan.requested && plan.since.elapsed().as_secs_f64() > wait + 0.7 {
            plan.idx += 1;
            plan.requested = false;
            plan.since = Instant::now();
        }
        ctx.request_repaint();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.learning_key {
            if let Some(b) = stereo_headtracker::hotkey::take_learned() {
                self.settings.recenter_binding = Some(b);
                self.learning_key = false;
            } else if !stereo_headtracker::hotkey::is_learning() {
                self.learning_key = false;
            }
        }
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            self.game_list_banner(ui);
            ui.add_space(2.0);
        });
        self.poll_game_list();
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Tracking => tracking_ui::show(self, ui),
            Tab::Calibration => calibration_ui::show(self, ui),
            Tab::Curves => curves_ui::show(self, ui),
            Tab::Settings => settings_ui::show(self, ui),
            Tab::Help => settings_ui::help(ui),
        });
        self.sync_settings();
        self.run_shots(ui.ctx());
        // keep graphs moving even if no frames arrive
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.settings.save();
        log("exit");
    }
}

fn icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../../assets/icon.png")).map(|i| i.to_rgba8());
    match img {
        Ok(i) => egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() },
        Err(_) => egui::IconData::default(),
    }
}

fn main() -> eframe::Result {
    log(format!("{APP_NAME} {} starting; data in {}", env!("CARGO_PKG_VERSION"), settings::app_data_dir().display()));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1360.0, 900.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
