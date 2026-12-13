//! The head position window: small, always on top, borderless, and kept out of the taskbar.
//! It shows a grid in cm around where the head was at Recenter, a dot for where it is now,
//! a bar for nearer / farther, and the camera image behind (mirrored, so moving right moves right).
//!
//! It is its own (deferred) viewport that repaints itself from the tracker's shared state, so it
//! keeps moving while the main window is minimised or behind a game.

use crate::App;
use eframe::egui::{self, pos2, vec2, Color32, Rect, RichText, Stroke, StrokeKind, TextureHandle, TextureOptions};
use stereo_headtracker::pipeline::{Mode, Phase, Shared};
use stereo_headtracker::posview::{corner_pos, describe, level, Corner, PosViewSettings, Smoother, RANGE_CM, STEP_CM};
use stereo_headtracker::settings::log;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Height of the text line under the picture.
const TEXT_H: f32 = 24.0;

pub fn id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("head_position_window")
}

/// What the window's own repaint reads and writes.
pub struct PosViewState {
    pub settings: PosViewSettings,
    shared: Arc<Mutex<Shared>>,
    tex: Option<TextureHandle>,
    seq: u64,
    smooth: Smoother,
    last: Option<Instant>,
    /// Where the user dragged the window (top-left, points); the main window saves it.
    pub dragged_to: Option<[f32; 2]>,
    /// The user started dragging it from a corner: switch to "Where I drag it".
    pub drag_started: bool,
    /// Save a picture of the window here at the next repaint (screenshot mode).
    pub shot: Option<PathBuf>,
    /// Repaints so far (to check it keeps going while the main window is minimised).
    pub frames: u64,
}

pub type Handle = Arc<Mutex<PosViewState>>;

pub fn new_state(shared: Arc<Mutex<Shared>>) -> Handle {
    Arc::new(Mutex::new(PosViewState {
        settings: PosViewSettings::default(),
        shared,
        tex: None,
        seq: 0,
        smooth: Smoother::default(),
        last: None,
        dragged_to: None,
        drag_started: false,
        shot: None,
        frames: 0,
    }))
}

/// The usable desktop of the main monitor (without the taskbar), in physical pixels.
fn work_area() -> [f32; 4] {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut r = RECT::default();
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    if ok.is_err() || r.right <= r.left {
        return [0.0, 0.0, 1920.0, 1040.0];
    }
    [r.left as f32, r.top as f32, r.right as f32, r.bottom as f32]
}

/// The window's place and style as Windows has them (screenshot mode check).
pub fn window_facts() -> String {
    use windows::core::w;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowLongW, GetWindowRect, IsWindowVisible, GWL_EXSTYLE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };
    unsafe {
        let Ok(h) = FindWindowW(None, w!("Head position")) else { return "not found".into() };
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let has = |f: u32| if ex & f != 0 { "yes" } else { "no" };
        format!(
            "at ({}, {}) size {}x{}, work area {:?}, visible {}, top-most {}, clicks go through {}, tool window {}, app window {}",
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            work_area(),
            IsWindowVisible(h).as_bool(),
            has(WS_EX_TOPMOST.0),
            has(WS_EX_TRANSPARENT.0),
            has(WS_EX_TOOLWINDOW.0),
            has(WS_EX_APPWINDOW.0)
        )
    }
}

/// Called every frame of the main window: opens, moves or closes the window to match the settings.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let mut s = app.settings.posview.clone();
    {
        let mut st = app.posview.lock().unwrap();
        if let Some(at) = st.dragged_to.take() {
            s.at = at;
        }
        if std::mem::take(&mut st.drag_started) {
            s.corner = Corner::Custom;
        }
        st.settings = s.clone();
    }
    app.settings.posview = s.clone();
    if !s.enabled {
        return;
    }
    let size = [s.size, s.size + TEXT_H];
    let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0).max(0.5);
    let w = work_area().map(|v| v / ppp);
    let pos = corner_pos(s.corner, w, size, s.at);
    let builder = egui::ViewportBuilder::default()
        .with_title("Head position")
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_active(false)
        .with_inner_size(size)
        .with_position(pos)
        .with_mouse_passthrough(!s.movable);
    let state = app.posview.clone();
    ctx.show_viewport_deferred(id(), builder, move |ui, _class| paint(ui, &state));
}

fn paint(ui: &mut egui::Ui, state: &Handle) {
    let ctx = ui.ctx().clone();
    let mut st = state.lock().unwrap();
    st.frames += 1;
    let s = st.settings.clone();
    ctx.request_repaint_after(Duration::from_millis(33));

    // what the tracker says
    let (phase, mode, lost, centre, raw, image_size, new_img) = {
        let sh = st.shared.lock().unwrap();
        let img = (s.camera && sh.frame_seq != st.seq).then(|| sh.display.as_ref().map(|d| (d[0].clone(), sh.frame_seq))).flatten();
        (sh.phase.clone(), sh.mode, sh.track.lost, sh.centre, sh.raw, sh.image_size, img)
    };
    if let Some((img, seq)) = new_img {
        st.seq = seq;
        let ci = egui::ColorImage::from_gray([img.width as usize, img.height as usize], &img.data);
        match &mut st.tex {
            Some(t) => t.set(ci, TextureOptions::LINEAR),
            None => st.tex = Some(ctx.load_texture("posview_camera", ci, TextureOptions::LINEAR)),
        }
    }
    let now = Instant::now();
    let dt = st.last.map_or(0.0, |t| now.duration_since(t).as_secs_f64());
    st.last = Some(now);
    let running = matches!(phase, Phase::Running) && mode == Mode::Tracking;
    let tracked = running && !lost && centre.is_some();
    let off = if tracked {
        st.smooth.update([raw[0], raw[1], raw[2]], dt)
    } else {
        st.smooth.reset();
        [0.0; 3]
    };

    // remember where the user drags it
    let outer = ctx.input(|i| i.viewport().outer_rect);
    if s.corner == Corner::Custom {
        if let Some(r) = outer {
            if (r.min.x - s.at[0]).abs() > 0.5 || (r.min.y - s.at[1]).abs() > 0.5 {
                st.dragged_to = Some([r.min.x, r.min.y]);
            }
        }
    }

    let alpha = (s.opacity.clamp(0.3, 1.0) * 255.0) as u8;
    let full = ui.max_rect();
    let p = ui.painter().clone();
    let w = full.width().min(full.height() - TEXT_H).max(40.0);
    let pic = Rect::from_min_size(full.min, vec2(w, w));
    let text_rect = Rect::from_min_max(pos2(full.min.x, pic.max.y), full.max);
    p.rect_filled(full, 8.0, Color32::from_rgba_unmultiplied(16, 18, 22, alpha));

    let k = w / (2.0 * RANGE_CM); // points per cm
    let c = pic.center();

    // camera image, cropped to the grid around the centre and mirrored
    if let (true, Some(t), Some((cpx, px_per_cm))) = (s.camera, &st.tex, centre) {
        if image_size.0 > 0 {
            let span = RANGE_CM * px_per_cm;
            let (iw, ih) = (image_size.0 as f32, image_size.1 as f32);
            let (u0, u1) = ((cpx[0] - span) / iw, (cpx[0] + span) / iw);
            let (v0, v1) = ((cpx[1] - span) / ih, (cpx[1] + span) / ih);
            let tint = Color32::from_rgba_unmultiplied(150, 150, 150, (alpha as f32 * 0.9) as u8);
            let mut mesh = egui::Mesh::with_texture(t.id());
            // mirrored: the image's right edge on the left
            mesh.add_rect_with_uv(pic.shrink(1.0), Rect::from_min_max(pos2(u1, v0), pos2(u0, v1)), tint);
            p.add(mesh);
        }
    }

    // grid
    let thin = Stroke::new(1.0, Color32::from_rgba_unmultiplied(160, 170, 185, 60));
    let axis = Stroke::new(1.0, Color32::from_rgba_unmultiplied(200, 210, 225, 150));
    let n = (RANGE_CM / STEP_CM) as i32;
    for i in -n..=n {
        let d = i as f32 * STEP_CM * k;
        let st_ = if i == 0 { axis } else { thin };
        p.line_segment([pos2(c.x + d, pic.min.y), pos2(c.x + d, pic.max.y)], st_);
        p.line_segment([pos2(pic.min.x, c.y + d), pos2(pic.max.x, c.y + d)], st_);
    }
    let good = Color32::from_rgb(90, 220, 110);
    let warn = Color32::from_rgb(240, 200, 60);
    let bad = Color32::from_rgb(255, 90, 80);
    let lv = level(off, s.tolerance_cm);
    let col = [good, warn, bad][lv as usize];
    // the centred zone
    p.circle_stroke(c, s.tolerance_cm * k, Stroke::new(1.5, good.gamma_multiply(0.8)));

    // depth bar on the right: nearer at the top
    let bar_x = pic.max.x - 9.0;
    let (by0, by1) = (pic.min.y + 14.0, pic.max.y - 14.0);
    let bar_y = |z: f32| (by0 + by1) / 2.0 + (z / RANGE_CM).clamp(-1.0, 1.0) * (by1 - by0) / 2.0;
    p.rect_filled(Rect::from_min_max(pos2(bar_x - 3.0, by0), pos2(bar_x + 3.0, by1)), 3.0, Color32::from_rgba_unmultiplied(0, 0, 0, 140));
    let tol = s.tolerance_cm;
    p.rect_filled(Rect::from_min_max(pos2(bar_x - 3.0, bar_y(-tol)), pos2(bar_x + 3.0, bar_y(tol))), 2.0, good.gamma_multiply(0.5));
    let small = egui::FontId::proportional(10.0);
    let label_col = Color32::from_rgba_unmultiplied(220, 225, 235, 200);
    p.text(pos2(pic.max.x - 3.0, by0 - 1.0), egui::Align2::RIGHT_BOTTOM, "near", small.clone(), label_col);
    p.text(pos2(pic.max.x - 3.0, by1 + 1.0), egui::Align2::RIGHT_TOP, "far", small.clone(), label_col);

    if tracked {
        let raw_at = pos2(c.x + off[0] as f32 * k, c.y - off[1] as f32 * k);
        let inside = pic.shrink(6.0);
        let at = pos2(raw_at.x.clamp(inside.min.x, inside.max.x), raw_at.y.clamp(inside.min.y, inside.max.y));
        p.line_segment([c, at], Stroke::new(1.5, col.gamma_multiply(0.7)));
        // nearer looks bigger
        let r = (7.0 * (1.0 - off[2] as f32 / 25.0)).clamp(3.5, 13.0);
        if at == raw_at {
            p.circle_filled(at, r, col);
        } else {
            p.circle_stroke(at, r, Stroke::new(2.0, col)); // off the grid
        }
        p.circle_stroke(at, r, Stroke::new(1.0, Color32::BLACK));
        let zy = bar_y(off[2] as f32);
        p.rect_filled(Rect::from_center_size(pos2(bar_x, zy), vec2(12.0, 4.0)), 1.0, col);
    }
    // centre cross
    p.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], Stroke::new(1.5, Color32::WHITE));
    p.line_segment([c - vec2(0.0, 5.0), c + vec2(0.0, 5.0)], Stroke::new(1.5, Color32::WHITE));

    let (msg, mcol) = if !matches!(phase, Phase::Running) {
        ("Camera off".to_string(), Color32::GRAY)
    } else if mode != Mode::Tracking {
        ("Calibrating".to_string(), Color32::GRAY)
    } else if centre.is_none() {
        ("Recenter to set the centre".to_string(), warn)
    } else if lost {
        ("No face".to_string(), Color32::GRAY)
    } else {
        (describe(off, s.tolerance_cm), col)
    };
    p.text(text_rect.center(), egui::Align2::CENTER_CENTER, msg, egui::FontId::proportional(13.0), mcol);

    // dragging: a border shows it can be moved
    let resp = ui.interact(full, egui::Id::unique("posview_drag"), egui::Sense::drag());
    if s.movable {
        p.rect_stroke(full.shrink(0.5), 8.0, Stroke::new(1.0, Color32::from_rgb(70, 120, 180)), StrokeKind::Inside);
        if resp.drag_started() {
            if s.corner != Corner::Custom {
                st.drag_started = true;
                if let Some(r) = outer {
                    st.dragged_to = Some([r.min.x, r.min.y]);
                }
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        resp.on_hover_text("Drag to move. Turn off \"Let me move it\" so clicks go through to the game.");
    }

    if let Some(path) = st.shot.take() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
            let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            let r = image::save_buffer(&path, &rgba, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ExtendedColorType::Rgba8);
            log(format!("screenshot {}: {r:?}", path.display()));
        })));
    }
}

/// The settings card (Tracking tab).
pub fn settings_card(app: &mut App, ui: &mut egui::Ui, label_w: f32) {
    use crate::ui_kit::{card, form, hint, row};
    let s = &mut app.settings.posview;
    card(ui, "Head position window", |ui| {
        hint(
            ui,
            "A small window on top of other programs: the ring is where your head was at Recenter, the dot is where it \
             is now, the bar on the right is nearer / farther. Move your chair or sit back until the dot is in the \
             ring, instead of recentering. It shows over games in windowed or borderless mode, not exclusive full screen.",
        );
        ui.add_space(4.0);
        ui.checkbox(&mut s.enabled, RichText::new("Show the head position window").strong());
        ui.add_space(2.0);
        ui.add_enabled_ui(s.enabled, |ui| {
            // the side panel is narrow
            ui.spacing_mut().slider_width = 110.0;
            form(ui, "posview", label_w, |ui| {
                row(ui, "Where", |ui| {
                    egui::ComboBox::from_id_salt("posview_corner")
                        .width(150.0)
                        .selected_text(Corner::ALL.iter().find(|c| c.0 == s.corner).map_or("", |c| c.1))
                        .show_ui(ui, |ui| {
                            for (c, name) in Corner::ALL {
                                ui.selectable_value(&mut s.corner, c, name);
                            }
                        })
                });
                row(ui, "Move it", |ui| {
                    ui.checkbox(&mut s.movable, "Drag the window").on_hover_text(
                        "While this is on, the window takes the mouse and can be dragged anywhere (on any screen). \
                         Turn it off and clicks go through it to the game below.",
                    )
                });
                row(ui, "Size", |ui| ui.add(egui::Slider::new(&mut s.size, 140.0..=360.0).suffix(" px").step_by(10.0)));
                row(ui, "Solid", |ui| {
                    ui.add(egui::Slider::new(&mut s.opacity, 0.3..=1.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)))
                });
                row(ui, "Centred within", |ui| {
                    ui.add(egui::Slider::new(&mut s.tolerance_cm, 0.5..=5.0).suffix(" cm").step_by(0.5))
                        .on_hover_text("Inside this the dot is green; up to twice it, yellow; farther, red.")
                });
                row(ui, "Camera image", |ui| ui.checkbox(&mut s.camera, "Behind the grid"));
            });
        });
    });
}
