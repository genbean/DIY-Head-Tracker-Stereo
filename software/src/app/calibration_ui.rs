//! Calibration wizard: print the board, capture poses, solve, check and save.
//!
//! Every step says what the app is doing and what the user should do, and the result is graded
//! twice: from the solve (fit, poses, coverage, lens spacing) and live, by measuring the board
//! with the calibration.

use crate::ui_kit::{card, form, hint, row, SIDE_LABEL_W};
use crate::view::{dot, line};
use crate::App;
use eframe::egui::{self, Color32, RichText};
use stereo_headtracker::calib::guide::{Grade, GuideKind, Target, GOAL_POSES, MIN_POSES, TARGETS};
use stereo_headtracker::calib::BoardSpec;
use stereo_headtracker::pipeline::{Cmd, Shared};
use stereo_headtracker::settings::{self, log};
use std::path::PathBuf;

/// File name part of the printable boards: always the nominal 25 mm squares they are printed
/// with (the measured square size only corrects for printer scaling).
pub fn board_tag(spec: &BoardSpec) -> String {
    format!("{}x{}_25mm", spec.cols, spec.rows)
}

/// Write the printable boards (once per run, so older files get this version's print settings)
/// and return their folder.
pub fn boards_dir(spec: &BoardSpec) -> anyhow::Result<PathBuf> {
    static WRITTEN: std::sync::Mutex<Option<(usize, usize)>> = std::sync::Mutex::new(None);
    let d = settings::app_data_dir().join("boards");
    std::fs::create_dir_all(&d)?;
    let tag = board_tag(spec);
    let a4 = d.join(format!("checkerboard_{tag}_A4.pdf"));
    let mut written = WRITTEN.lock().unwrap();
    if *written != Some((spec.cols, spec.rows)) || !a4.exists() {
        let s = BoardSpec { square_mm: 25.0, ..*spec };
        let files: [(PathBuf, Box<dyn Fn(&std::path::Path) -> anyhow::Result<()>>); 3] = [
            (a4.clone(), Box::new(move |p| s.write_pdf(p, 297.0, 210.0, "A4 landscape"))),
            (d.join(format!("checkerboard_{tag}_Letter.pdf")), Box::new(move |p| s.write_pdf(p, 279.4, 215.9, "US Letter landscape"))),
            (d.join(format!("checkerboard_{tag}_300dpi.png")), Box::new(move |p| s.write_png(p, 300.0, 10.0))),
        ];
        for (path, write) in files {
            // a file open in a PDF viewer can't be replaced: keep the old one then
            if let Err(e) = write(&path) {
                if !path.exists() {
                    return Err(e);
                }
            }
        }
        *written = Some((spec.cols, spec.rows));
    }
    Ok(d)
}

fn open(path: &std::path::Path) {
    if let Err(e) = std::process::Command::new("explorer").arg(path).spawn() {
        log(format!("opening {}: {e}", path.display()));
    }
}

const GREEN: Color32 = Color32::from_rgb(90, 230, 120);
const LIGHT_GREEN: Color32 = Color32::from_rgb(170, 230, 110);
const YELLOW: Color32 = Color32::from_rgb(240, 210, 80);
const ORANGE: Color32 = Color32::from_rgb(255, 170, 80);
const RED: Color32 = Color32::from_rgb(255, 110, 90);
const BLUE: Color32 = Color32::from_rgb(120, 180, 255);

fn grade_colour(g: Grade) -> Color32 {
    match g {
        Grade::Excellent => GREEN,
        Grade::Good => LIGHT_GREEN,
        Grade::Usable => YELLOW,
        Grade::Poor => RED,
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let sh = app.handle.shared.clone();
    let sh = sh.lock().unwrap();
    app.views.update(ui.ctx(), &sh);

    egui::Panel::right("calib_side").default_size(420.0).size_range(340.0..=520.0).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| steps(app, ui, &sh));
    });

    egui::CentralPanel::default().show(ui, |ui| central(app, ui, &sh));
}

/// Which step the user is on: 1 print, 2 capture, 3 calibrate, 4 check and save.
fn current_step(sh: &Shared) -> usize {
    match &sh.calib.result {
        Some(_) => 4,
        None if sh.calib.captures >= GOAL_POSES || (sh.calib.captures >= 12 && sh.calib.targets.next().is_none()) => 3,
        None if sh.calib.captures > 0 || sh.calib.detected.iter().any(|d| d.is_some()) => 2,
        None => 1,
    }
}

fn central(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    // what to do now, in large type above the pictures
    let (col, text) = match (sh.display.is_some(), sh.calib.guide_kind) {
        (false, _) => (BLUE, "Waiting for the camera...".to_string()),
        (true, Some(GuideKind::Searching)) | (true, None) => (BLUE, sh.calib.guide.clone()),
        (true, Some(GuideKind::Adjust)) => (ORANGE, sh.calib.guide.clone()),
        (true, Some(GuideKind::Hold)) => (YELLOW, sh.calib.guide.clone()),
        (true, Some(GuideKind::Captured)) | (true, Some(GuideKind::Ready)) => (GREEN, sh.calib.guide.clone()),
    };
    let (col, text) = if sh.calib.result.is_some() && !sh.calib.saved {
        (BLUE, "Calibration solved: see its grade on the right. Hold the board in view to check it live, then press Save calibration.".to_string())
    } else if sh.calib.saved {
        (GREEN, "Calibration saved and in use. You can hold the board up at any time to check it.".to_string())
    } else {
        (col, text)
    };
    crate::ui_kit::frame(ui).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // room for two lines and the hold-still bar, so the pictures below stay put as the
        // message changes
        let s = ui.spacing();
        ui.set_min_height(2.0 * 25.0 + s.item_spacing.y + s.interact_size.y);
        ui.add(egui::Label::new(RichText::new(text).size(18.0).color(col)).wrap());
        if sh.calib.guide_kind == Some(GuideKind::Hold) && sh.calib.result.is_none() {
            ui.add(egui::ProgressBar::new(sh.calib.still).desired_width(260.0).text("hold still"));
        }
    });
    ui.add_space(6.0);

    let maps = app.views.show(ui, sh.image_size, ui.available_height() - 60.0);
    if let Some(maps) = maps {
        let painter = ui.painter();
        let pl = painter.with_clip_rect(maps[0].rect);
        // the picture's thirds: covered ones tinted, the suggested next one outlined
        if sh.calib.result.is_none() {
            let (w, h) = (sh.image_size.0 as f32, sh.image_size.1 as f32);
            let next = sh.calib.targets.next();
            for r in 0..3 {
                for c in 0..3 {
                    let a = maps[0].to_screen([w * c as f32 / 3.0, h * r as f32 / 3.0]);
                    let b = maps[0].to_screen([w * (c + 1) as f32 / 3.0, h * (r + 1) as f32 / 3.0]);
                    let rect = egui::Rect::from_two_pos(a, b);
                    if sh.calib.targets.has(Target::Cell(r, c)) {
                        pl.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(60, 200, 100, 40));
                    }
                    pl.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, Color32::from_white_alpha(40)), egui::StrokeKind::Inside);
                    if next == Some(Target::Cell(r, c)) {
                        let t = ui.input(|i| i.time) as f32;
                        let alpha = (150.0 + 100.0 * (t * 4.0).sin()) as u8;
                        pl.rect_stroke(rect.shrink(2.0), 4.0, egui::Stroke::new(3.0, Color32::from_rgba_unmultiplied(255, 220, 80, alpha)), egui::StrokeKind::Inside);
                        ui.ctx().request_repaint();
                    }
                }
            }
        }
        // captured poses (left lens)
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
                painter.rect_stroke(m.rect, 0.0, egui::Stroke::new(5.0, GREEN), egui::StrokeKind::Inside);
            }
            ui.ctx().request_repaint();
        }
    }
    ui.horizontal(|ui| {
        // fixed widths: "found" / "not found" and the timing change every frame, and the
        // text after them mustn't move
        let fixed = |ui: &mut egui::Ui, w: f32, t: RichText| {
            let h = ui.spacing().interact_size.y;
            ui.allocate_ui_with_layout(egui::vec2(w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(w);
                ui.label(t);
            });
        };
        let ok = |b: bool| if b { RichText::new("found").color(GREEN) } else { RichText::new("not found").color(RED) };
        ui.label("Board in left lens:");
        fixed(ui, 64.0, ok(sh.calib.detected[0].is_some()));
        ui.label("right lens:");
        fixed(ui, 64.0, ok(sh.calib.detected[1].is_some()));
        ui.separator();
        fixed(ui, 84.0, RichText::new(format!("detector {:.0} ms", sh.calib.detect_ms)).weak());
        if sh.calib.result.is_none() {
            ui.separator();
            ui.label(RichText::new("Green thirds: covered. Yellow outline: put the board there next.").weak());
        }
    });
}

fn wrapped(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(text).wrap());
}

/// "You:" / "The app:" lines that open each step.
fn you(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new("You:").strong());
        wrapped(ui, text);
    });
}

fn the_app(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new("App:").strong());
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    });
}

fn step_title(n: usize, title: &str, current: usize) -> String {
    let state = if n < current {
        "  (done)"
    } else if n == current {
        "  (now)"
    } else {
        ""
    };
    format!("Step {n} of 4: {title}{state}")
}

/// A small square mark drawn as a shape (the UI font has no check-mark glyphs): filled when
/// done, outlined when not.
fn mark(ui: &mut egui::Ui, done: bool, colour: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    let r = r.translate(egui::vec2(0.0, 2.0));
    if done {
        ui.painter().rect_filled(r, 2.0, colour);
    } else {
        ui.painter().rect_stroke(r, 2.0, egui::Stroke::new(1.5, Color32::GRAY), egui::StrokeKind::Inside);
    }
}

/// A round coloured dot, for graded lines.
fn grade_dot(ui: &mut egui::Ui, colour: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center() + egui::vec2(0.0, 3.0), 5.0, colour);
}

fn grade_line(ui: &mut egui::Ui, g: Grade, text: &str) {
    ui.horizontal_top(|ui| {
        grade_dot(ui, grade_colour(g));
        wrapped(ui, text);
    });
}

/// A step's card. Once the user is past it, only a one-line summary shows, with the full step
/// folded away underneath, so the current step stays in view.
fn section(ui: &mut egui::Ui, n: usize, title: &str, current: usize, summary: &str, body: impl FnOnce(&mut egui::Ui)) {
    card(ui, &step_title(n, title, current), |ui| {
        if n < current {
            hint(ui, summary);
            egui::CollapsingHeader::new("Show this step").id_salt(("calib_step", n)).show(ui, body);
        } else {
            body(ui);
        }
    });
}

fn steps(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    let step = current_step(sh);
    ui.add_space(8.0);
    let s1 = format!("Board printed; square size {:.2} mm.", app.settings.board.square_mm);
    section(ui, 1, "Print the board", step, &s1, |ui| step1(app, ui));
    let s2 = format!("{} poses, covering {} of {} positions and angles.", sh.calib.captures, sh.calib.targets.count(), sh.calib.targets.total());
    // fold step 2 only once there is a result (step 3 can start while poses are still being added)
    section(ui, 2, "Capture board poses", if sh.calib.result.is_some() { 3 } else { 2 }, &s2, |ui| step2(app, ui, sh));
    card(ui, &step_title(3, "Calibrate", step), |ui| step3(app, ui, sh));
    card(ui, &step_title(4, "Check and save", step), |ui| step4(app, ui, sh));
    card(ui, "In use now", |ui| hint(ui, &sh.calibration_summary));
}

fn step1(app: &mut App, ui: &mut egui::Ui) {
    {
        you(ui, "Print the board at 100 % (\"Actual size\", not \"Fit\" or \"Shrink to printable area\"). Glue or tape it completely flat to stiff card or foam board: a wavy board spoils the calibration.");
        the_app(ui, "Made the board files: open one below.");
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| match boards_dir(&app.settings.board) {
            Ok(d) => {
                let tag = board_tag(&app.settings.board);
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
        let board = app.settings.board;
        let (nl, ns) = board.squares_across();
        let spans = &mut app.settings.board_spans_mm;
        if spans.iter().all(|&v| v <= 0.0) {
            // not measured yet: show what the current square size means
            *spans = [board.square_mm * nl as f64, board.square_mm * ns as f64];
        }
        let mut changed = false;
        form(ui, "board", SIDE_LABEL_W, |ui| {
            for (k, (side, n)) in [("Long side", nl), ("Short side", ns)].into_iter().enumerate() {
                row(ui, &format!("{side}, all {n} squares"), |ui| {
                    let mut mm = spans[k];
                    let mut inch = mm / 25.4;
                    let a = ui.add(egui::DragValue::new(&mut mm).range(20.0..=1500.0).speed(0.1).suffix(" mm").max_decimals(1));
                    ui.label("=");
                    let b = ui.add(
                        egui::DragValue::new(&mut inch)
                            .range(1.0..=60.0)
                            .speed(0.01)
                            .suffix(" in")
                            .max_decimals(4)
                            .custom_parser(stereo_headtracker::calib::board::parse_inches),
                    )
                    .on_hover_text("Type decimals or ruler fractions: 9.4375, 9 7/16 or 9-7/16");
                    if a.changed() {
                        spans[k] = mm;
                        changed = true;
                    } else if b.changed() {
                        spans[k] = inch * 25.4;
                        changed = true;
                    }
                });
            }
            row(ui, "Square size", |ui| ui.label(RichText::new(format!("{:.2} mm", board.square_mm)).weak()));
        });
        if changed {
            if let Some(sq) = board.square_from_spans(spans[0], spans[1]) {
                app.settings.board.square_mm = sq.clamp(5.0, 100.0);
            }
        }
        hint(
            ui,
            &format!(
                "With a ruler, measure from the outside edge of the first square to the outside edge of the last, along each side. \
                 True to size that's {:.0} mm ({:.2} in) and {:.0} mm ({:.2} in). If your printer shrank the page, enter what you \
                 measured: the calibration is just as accurate. The app works out the square size from both sides. It only affects \
                 distances (how far you move), not angles.",
                nl as f64 * 25.0,
                nl as f64 * 25.0 / 25.4,
                ns as f64 * 25.0,
                ns as f64 * 25.0 / 25.4
            ),
        );
    }
}

fn step2(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    {
        you(ui, "Hold the board 50–70 cm from the camera with all of it in view of both lenses. Follow the instruction above the pictures: move it to each highlighted part of the picture, tilt it, and bring it nearer and further. Hold it still for half a second at each place.");
        the_app(ui, "Finds the board in both lenses on every frame. When you hold it still somewhere new, it captures that pose (the pictures flash green) and outlines it in blue.");
        ui.add_space(6.0);
        let n = sh.calib.captures;
        let cov = &sh.calib.targets;
        let col = if n >= 15 { GREEN } else if n >= MIN_POSES { YELLOW } else { ui.visuals().strong_text_color() };
        form(ui, "capture", SIDE_LABEL_W, |ui| {
            row(ui, "Poses captured", |ui| {
                ui.label(RichText::new(n.to_string()).strong().size(16.0).color(col));
                ui.label(RichText::new(format!("aim for {GOAL_POSES}, at least {MIN_POSES}")).weak());
            });
            row(ui, "Coverage", |ui| {
                let f = cov.count() as f32 / cov.total() as f32;
                let c = if f >= 0.85 { GREEN } else if f >= 0.6 { YELLOW } else { ORANGE };
                ui.add(egui::ProgressBar::new(f).desired_width(170.0).fill(c).text(format!("{} of {}", cov.count(), cov.total())));
            });
        });
        ui.add_space(4.0);
        // the checklist: picture thirds as a small grid, then angles and distances
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Positions").weak());
                egui::Grid::new("cells").spacing([6.0, 6.0]).show(ui, |ui| {
                    for r in 0..3 {
                        for c in 0..3 {
                            mark(ui, cov.has(Target::Cell(r, c)), GREEN);
                        }
                        ui.end_row();
                    }
                });
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Angles and distances").weak());
                for t in TARGETS.iter().filter(|t| !matches!(t, Target::Cell(..))) {
                    let done = cov.has(*t);
                    ui.horizontal(|ui| {
                        mark(ui, done, GREEN);
                        ui.label(RichText::new(t.label()).color(if done { GREEN } else { Color32::GRAY }));
                    });
                }
            });
        });
        ui.add_space(6.0);
        form(ui, "capture_ctl", SIDE_LABEL_W, |ui| {
            row(ui, "Capture", |ui| {
                let mut auto = sh.calib.auto;
                if ui.checkbox(&mut auto, "Automatic").on_hover_text("Capture by itself whenever the board is held still at a new place").changed() {
                    app.send(Cmd::CalibSetAuto(auto));
                }
                if ui.button("Capture now").clicked() {
                    app.send(Cmd::CalibCapture);
                }
            });
            row(ui, "", |ui| {
                if ui.button("Undo last").on_hover_text("Remove the last pose, e.g. if the board moved or bent").clicked() {
                    app.send(Cmd::CalibUndo);
                }
                if ui.button("Clear all").clicked() {
                    app.send(Cmd::CalibClear);
                }
            });
        });
    }
}

fn step3(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    {
        let n = sh.calib.captures;
        if sh.calib.result.is_none() {
            you(ui, &if n < MIN_POSES {
                format!("Capture at least {MIN_POSES} poses first (have {n}); about {GOAL_POSES} covering the checklist gives the best result.")
            } else {
                "Press Run calibration when the checklist is mostly green.".to_string()
            });
            the_app(ui, "Works out each lens's focal length, centre and distortion, and exactly where the right lens sits relative to the left. It then grades the result.");
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(n >= MIN_POSES && !sh.calib.running, |ui| {
                let label = if sh.calib.result.is_some() { "Run again" } else { "Run calibration" };
                if ui.button(RichText::new(label).strong()).clicked() {
                    app.send(Cmd::CalibRun);
                }
            });
            if sh.calib.result.is_some()
                && ui.button("Add more poses").on_hover_text("Go back to step 2, keeping the poses you have").clicked()
            {
                app.send(Cmd::CalibAddMore);
            }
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
        if let Some(a) = &o.assessment {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Grade:").size(18.0));
                ui.label(RichText::new(a.grade.name()).size(22.0).strong().color(grade_colour(a.grade)));
            });
            wrapped(ui, a.grade.meaning());
            ui.add_space(4.0);
            for (g, t) in &a.checks {
                grade_line(ui, *g, t);
            }
        }
        for w in &o.warnings {
            ui.add(egui::Label::new(RichText::new(format!("Warning: {w}")).color(ORANGE)).wrap());
        }
        ui.add_space(4.0);
        egui::CollapsingHeader::new("Details").id_salt("calib_details").show(ui, |ui| {
            form(ui, "calres", SIDE_LABEL_W, |ui| {
                row(ui, "Reprojection error", |ui| ui.label(format!("{:.3} px  (L {:.3} / R {:.3})", c.rms, c.rms_left, c.rms_right)));
                row(ui, "Lens spacing", |ui| ui.label(format!("{:.2} mm", c.baseline_mm())));
                row(ui, "Focal length L / R", |ui| ui.label(format!("{:.1} / {:.1} px", c.left.f(), c.right.f())));
                let hfov = 2.0 * (c.width as f64 / 2.0 / c.left.fx).atan().to_degrees();
                row(ui, "Field of view", |ui| ui.label(format!("{hfov:.1}°")));
                row(ui, "Principal point L", |ui| ui.label(format!("{:.1}, {:.1}", c.left.cx, c.left.cy)));
                row(ui, "Principal point R", |ui| ui.label(format!("{:.1}, {:.1}", c.right.cx, c.right.cy)));
                row(ui, "Distortion k1, k2 L", |ui| ui.label(format!("{:.4}, {:.4}", c.left.dist[0], c.left.dist[1])));
                row(ui, "Poses used", |ui| ui.label(format!("{} of {}", c.views, o.per_view_rms.len())));
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Error per pose").weak());
            let good = |v: f64| if v < 0.3 { GREEN } else if v < 0.6 { YELLOW } else { RED };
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
        });
    }
}

fn step4(app: &mut App, ui: &mut egui::Ui, sh: &Shared) {
    {
        you(ui, "Hold the board anywhere in view of both lenses (a new position is best) and watch the live check, then save.");
        the_app(ui, "Measures the board with the calibration: the left and right sight lines to each corner should meet, and the squares should come out at their printed size. This uses views the solver never saw, so it shows how well the calibration really describes the camera.");
        ui.add_space(6.0);
        match &sh.calib.live {
            Some(l) => {
                let g = l.grade();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Live check:").size(16.0));
                    ui.label(RichText::new(g.name()).size(18.0).strong().color(grade_colour(g)));
                    ui.label(RichText::new(format!("({})", sh.calib.live_of)).weak());
                });
                let sq = app.settings.board.square_mm;
                grade_line(
                    ui,
                    if l.ray_gap_mm < 0.5 { Grade::Excellent } else if l.ray_gap_mm < 1.0 { Grade::Good } else if l.ray_gap_mm < 2.5 { Grade::Usable } else { Grade::Poor },
                    &format!("Sight lines meet within {:.2} mm (under 0.5 is excellent).", l.ray_gap_mm),
                );
                let e = l.scale_err.abs();
                grade_line(
                    ui,
                    if e < 0.01 { Grade::Excellent } else if e < 0.02 { Grade::Good } else if e < 0.05 { Grade::Usable } else { Grade::Poor },
                    &format!("Squares measure {:.2} mm (printed {sq:.2}), {:+.1} %.", sq * (1.0 + l.scale_err), l.scale_err * 100.0),
                );
                let seen = sh.calib.detected.iter().all(|d| d.is_some());
                hint(
                    ui,
                    if seen {
                        format!("Board {:.0} cm from the camera.", l.distance_mm / 10.0)
                    } else {
                        format!("Last measurement, with the board {:.0} cm away: it is out of view now.", l.distance_mm / 10.0)
                    },
                );
            }
            None => {
                hint(ui, "Hold the board in view of both lenses to see the live check.");
            }
        }
        if sh.calib.result.is_some() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!sh.calib.saved, |ui| {
                    if ui.button(RichText::new("Save calibration").strong().size(16.0)).clicked() {
                        app.send(Cmd::CalibSave);
                    }
                });
                if sh.calib.saved {
                    ui.label(RichText::new("Saved and in use").color(GREEN));
                }
            });
            hint(ui, format!("Saved to {}", settings::calibration_path().display()));
        }
    }
}
