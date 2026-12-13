//! Game keys tab: head movements → key presses and mouse movement, with a profile per game.

use crate::ui_kit::{card, form, hint, page, row, GAP, LABEL_W};
use crate::App;
use eframe::egui::{self, Color32, RichText};
use stereo_headtracker::hotkey;
use stereo_headtracker::keymouse::device::unsupported_keys;
use stereo_headtracker::keymouse::runner::{State, Status, Via};
use stereo_headtracker::keymouse::{flash, GameProfile, KeyMode, KeyRule, SendVia, AXIS_DIRECTIONS, AXIS_NAMES, AXIS_UNITS};
use stereo_headtracker::settings::{binding_name, Binding, MouseButton};

/// What the next key pressed is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Learn {
    Toggle,
    RuleKey(usize, usize),
    LookKey(usize),
}

const TWO_COLUMNS_FROM: f32 = 1100.0;

/// Keys offered in the pickers (any other key can be set with "Press...").
const KEYS: &[u32] = &[
    0x51, 0x45, 0x43, 0x5A, 0x58, 0x56, 0x46, 0x52, 0x54, 0x47, 0x42, 0x48, 0x57, 0x41, 0x53, 0x44, 0x20, 0xA2, 0xA0, 0xA4, 0x09, 0x26, 0x28, 0x25,
    0x27, 0x31, 0x32, 0x33, 0x34, 0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
];

fn key_name(vk: u32) -> String {
    match vk {
        0x02 => "Right mouse button".into(),
        0x04 => "Middle mouse button".into(),
        0x05 => "Mouse button 4 (back)".into(),
        0x06 => "Mouse button 5 (forward)".into(),
        _ => binding_name(&Binding::Key(vk)),
    }
}

/// Carry out a finished "Press..." (called every frame).
pub fn take_learned(app: &mut App) {
    let Some(what) = app.learn else { return };
    if let Some(b) = hotkey::take_learned() {
        let km = &mut app.settings.keymouse;
        match what {
            Learn::Toggle => km.toggle_binding = Some(b),
            Learn::RuleKey(p, r) => {
                // keys only: a mouse button can't be sent as a key press
                if let (Binding::Key(vk), Some(rule)) = (b, km.profiles.get_mut(p).and_then(|p| p.rules.get_mut(r))) {
                    rule.key = vk;
                }
            }
            Learn::LookKey(p) => {
                let vk = match b {
                    Binding::Key(vk) => vk,
                    Binding::Mouse(MouseButton::Middle) => 0x04,
                    Binding::Mouse(MouseButton::X1) => 0x05,
                    Binding::Mouse(MouseButton::X2) => 0x06,
                };
                if let Some(p) = km.profiles.get_mut(p) {
                    p.mouse.while_key = Some(vk);
                }
            }
        }
        app.learn = None;
    } else if !hotkey::is_learning() {
        app.learn = None;
    }
}

fn start_learning(app_learn: &mut Option<Learn>, learning_key: &mut bool, what: Learn) {
    *learning_key = false;
    hotkey::begin_learning();
    *app_learn = Some(what);
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let (st, pose) = {
        let sh = app.handle.shared.lock().unwrap();
        (sh.keys.clone(), sh.out)
    };
    page(ui, "keys_page", 1300.0, |ui| {
        if ui.available_width() >= TWO_COLUMNS_FROM {
            ui.columns(2, |c| {
                status(app, &mut c[0], &st);
                device_card(app, &mut c[0], &st);
                profiles(app, &mut c[1], &st);
                anticheat_note(&mut c[1]);
            });
        } else {
            status(app, ui, &st);
            device_card(app, ui, &st);
            profiles(app, ui, &st);
            anticheat_note(ui);
        }
        // the rule table needs the full width
        profile_rules(app, ui, &st, &pose);
    });
}

fn state_colour(s: State) -> Color32 {
    match s {
        State::Active => Color32::from_rgb(90, 220, 110),
        State::Blocked => Color32::from_rgb(255, 120, 80),
        State::NotTracking | State::Paused | State::NoDevice => Color32::YELLOW,
        State::Off | State::NoGame => Color32::GRAY,
    }
}

fn status(app: &mut App, ui: &mut egui::Ui, st: &Status) {
    let App { settings, learn, learning_key, .. } = app;
    let km = &mut settings.keymouse;
    card(ui, "Game keys", |ui| {
        hint(
            ui,
            "For games with no head-tracking support: leaning, crouching or looking around by moving your head. \
             The tracker presses keys (and can move the mouse) for you while one of your games is in front. \
             Nothing is ever sent to other programs.",
        );
        ui.add_space(6.0);
        ui.checkbox(&mut km.enabled, RichText::new("Send keys and mouse to games").strong());
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(&st.text).color(state_colour(st.state)).strong()).wrap());
        if st.needs_admin {
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "This game runs as administrator, so Windows ignores key presses from programs that don't. \
                         Start Stereo Head Tracker as administrator too (right-click > Run as administrator).",
                    )
                    .color(Color32::from_rgb(255, 170, 90)),
                )
                .wrap(),
            );
        }
        if let Some(e) = &st.error {
            ui.add(egui::Label::new(RichText::new(format!("Windows refused the input: {e}")).color(Color32::from_rgb(255, 120, 80))).wrap());
        }
        ui.add_space(6.0);
        form(ui, "keys_status", LABEL_W, |ui| {
            row(ui, "Send through", |ui| {
                ui.radio_value(&mut km.send_via, SendVia::Auto, "Automatic")
                    .on_hover_text("The USB key device when it is plugged in, otherwise Windows");
                ui.radio_value(&mut km.send_via, SendVia::UsbDevice, "USB key device only");
                ui.radio_value(&mut km.send_via, SendVia::Windows, "Windows only");
            });
            row(ui, "Keys go out by", |ui| {
                let (t, c) = match st.via {
                    _ if !km.enabled => (
                        match (km.send_via, st.device.connected) {
                            (SendVia::Windows, _) => "nothing: sending is off",
                            (_, true) => "nothing: sending is off (the USB key device is plugged in and ready)",
                            (_, false) if !st.device.searched => "nothing: sending is off",
                            (_, false) => "nothing: sending is off (USB key device not found)",
                        },
                        Color32::GRAY,
                    ),
                    Some(Via::Device) => ("USB key device: a real keyboard and mouse to the game", Color32::from_rgb(90, 220, 110)),
                    Some(Via::Windows) => ("Windows: marked as coming from a program", Color32::from_rgb(230, 200, 90)),
                    None if !st.device.searched => ("looking for the USB key device...", Color32::GRAY),
                    None => ("nothing (USB key device not plugged in)", Color32::GRAY),
                };
                ui.label(RichText::new(t).color(c));
            });
            row(ui, "Program in front", |ui| {
                ui.label(if st.foreground.is_empty() { "none".to_string() } else { st.foreground.clone() });
            });
            row(ui, "Keys held now", |ui| {
                let k: Vec<String> = st.keys_down.iter().map(|&vk| key_name(vk)).collect();
                ui.label(RichText::new(if k.is_empty() { "none".to_string() } else { k.join(", ") }).strong());
            });
            row(ui, "On / off key", |ui| {
                let cur = km.toggle_binding.as_ref().map_or("none".to_string(), binding_name);
                ui.label(RichText::new(cur).strong());
                if *learn == Some(Learn::Toggle) {
                    if ui.button("Cancel").clicked() {
                        hotkey::cancel_learning();
                        *learn = None;
                    }
                } else if ui.button("Set...").clicked() {
                    start_learning(learn, learning_key, Learn::Toggle);
                }
                if km.toggle_binding.is_some() && *learn != Some(Learn::Toggle) && ui.button("Clear").clicked() {
                    km.toggle_binding = None;
                }
            });
            if *learn == Some(Learn::Toggle) {
                row(ui, "", |ui| {
                    ui.label(RichText::new("Press a key, or the middle / back / forward mouse button...").color(Color32::YELLOW));
                });
            }
        });
        hint(ui, "The on / off key pauses and resumes sending, from inside the game. Pick a key the game doesn't use.");
    });
}

fn device_card(app: &mut App, ui: &mut egui::Ui, st: &Status) {
    card(ui, "USB key device", |ui| {
        hint(
            ui,
            "A small RP2040 board (a Raspberry Pi Pico or Waveshare RP2040-Zero, a few dollars) plugged into any USB port. \
             Windows sees it as an ordinary USB keyboard and mouse, so its key presses reach the game exactly as a \
             keyboard's do. Without it, the app sends key presses through Windows, which marks them as coming from a program.",
        );
        ui.add_space(4.0);
        let (t, c) = if st.device.connected {
            ("Connected", Color32::from_rgb(90, 220, 110))
        } else {
            ("Not found", Color32::GRAY)
        };
        ui.horizontal(|ui| {
            ui.label("Device:");
            ui.label(RichText::new(t).color(c).strong());
            if let Some(e) = &st.device.error {
                ui.label(RichText::new(format!("(last problem: {e})")).weak());
            }
        });
        if !st.device.connected {
            ui.add_space(4.0);
            ui.label(RichText::new("Setting up a new board (once):").strong());
            hint(ui, "1. Hold the board's BOOT button while plugging it in, then let go. A drive called RPI-RP2 appears.");
            hint(ui, "2. Click Install. The app copies its firmware onto the board, which restarts as the key device.");
            ui.horizontal(|ui| {
                if ui.button("Install").clicked() {
                    app.flash_msg = Some(flash::install());
                }
                if let Some(r) = &app.flash_msg {
                    let (t, c) = match r {
                        Ok(t) => (t, Color32::from_rgb(90, 220, 110)),
                        Err(t) => (t, Color32::from_rgb(255, 150, 110)),
                    };
                    ui.add(egui::Label::new(RichText::new(t).color(c)).wrap());
                }
            });
        }
    });
}

fn anticheat_note(ui: &mut egui::Ui) {
    card(ui, "Anti-cheat and bans", |ui| {
        hint(
            ui,
            "Through Windows, key presses reach the game the same way as from any macro or remapping tool, and \
             Windows marks them as coming from a program rather than a keyboard. Anti-cheat software can see that. \
             The USB key device's presses carry no such mark: to the game it is a keyboard and mouse.",
        );
        ui.add_space(4.0);
        hint(
            ui,
            "Either way, some games forbid input from anything but you in their rules, even when it gives no advantage. \
             So the app looks for anti-cheat (Easy Anti-Cheat, BattlEye, Vanguard, FACEIT, EA, PunkBuster and others) \
             in the game's folder and among running programs, and sends nothing to a game where it finds any unless \
             you allow it for that game. Finding nothing is not a promise: some anti-cheat runs on the game's servers \
             (Valve's VAC, for one). Single-player and offline games are safe; for online games, check the rules.",
        );
    });
}

fn profiles(app: &mut App, ui: &mut egui::Ui, st: &Status) {
    let App { settings, new_exe, .. } = app;
    let km = &mut settings.keymouse;
    card(ui, "Games", |ui| {
        ui.horizontal(|ui| {
            if km.profiles.is_empty() {
                ui.label("No games yet.");
            } else {
                km.selected = km.selected.min(km.profiles.len() - 1);
                let cur = profile_title(&km.profiles[km.selected], st.profile == Some(km.selected));
                egui::ComboBox::from_id_salt("profile").selected_text(cur).show_ui(ui, |ui| {
                    for i in 0..km.profiles.len() {
                        let t = profile_title(&km.profiles[i], st.profile == Some(i));
                        ui.selectable_value(&mut km.selected, i, t);
                    }
                });
            }
            ui.menu_button("Add game", |ui| {
                ui.label(RichText::new("Programs recently in front:").weak());
                if st.recent.is_empty() {
                    ui.label("(none yet: switch to the game, then come back)");
                }
                for exe in &st.recent {
                    if ui.button(exe).clicked() {
                        let name = exe.trim_end_matches(".exe").to_string();
                        let mut p = GameProfile::fps_preset(&name);
                        p.exes = vec![exe.clone()];
                        km.profiles.push(p);
                        km.selected = km.profiles.len() - 1;
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Empty game (type its program name)").clicked() {
                    km.profiles.push(GameProfile::fps_preset("New game"));
                    km.selected = km.profiles.len() - 1;
                    ui.close();
                }
            });
            if !km.profiles.is_empty() {
                if ui.button("Duplicate").clicked() {
                    let mut p = km.profiles[km.selected].clone();
                    p.name.push_str(" (copy)");
                    p.exes.clear();
                    km.profiles.push(p);
                    km.selected = km.profiles.len() - 1;
                }
                if ui.button("Delete").clicked() {
                    km.profiles.remove(km.selected);
                    km.selected = km.selected.saturating_sub(1);
                }
            }
        });
        hint(ui, "A game's settings are used automatically whenever its program is the window in front.");
    });
    if km.profiles.is_empty() {
        return;
    }
    let pi = km.selected.min(km.profiles.len() - 1);
    let p = &mut km.profiles[pi];

    card(ui, "Game", |ui| {
        form(ui, "profile_form", LABEL_W, |ui| {
            row(ui, "Name", |ui| {
                ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(260.0));
                ui.checkbox(&mut p.enabled, "Use");
            });
            row(ui, "Programs", |ui| {
                ui.vertical(|ui| {
                    let mut remove = None;
                    for (i, e) in p.exes.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(e).monospace());
                            if ui.small_button("Remove").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        p.exes.remove(i);
                    }
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(new_exe).hint_text("game.exe").desired_width(180.0));
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (ui.button("Add").clicked() || enter) && !new_exe.trim().is_empty() {
                            p.exes.push(new_exe.trim().to_string());
                            new_exe.clear();
                        }
                        if !st.recent.is_empty() {
                            ui.menu_button("Recent", |ui| {
                                for exe in &st.recent {
                                    if ui.button(exe).clicked() {
                                        if !p.exes.iter().any(|e| e.eq_ignore_ascii_case(exe)) {
                                            p.exes.push(exe.clone());
                                        }
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                });
            });
        });
        if p.exes.is_empty() {
            hint(ui, "Add the game's program file (shown under \"Program in front\" while the game is open) or it is never used.");
        }
        ui.add_space(4.0);
        ui.checkbox(&mut p.allow_with_anticheat, "Send even if anti-cheat is found");
        if p.allow_with_anticheat {
            ui.add(
                egui::Label::new(
                    RichText::new("Only if you are sure this game allows input from other programs: a ban is your risk.")
                        .color(Color32::from_rgb(255, 170, 90)),
                )
                .wrap(),
            );
        }
    });
}

/// Rules and mouse look of the selected game.
fn profile_rules(app: &mut App, ui: &mut egui::Ui, st: &Status, pose: &[f64; 6]) {
    let App { settings, learn, learning_key, .. } = app;
    let recenter = settings.recenter_binding;
    let km = &mut settings.keymouse;
    if km.profiles.is_empty() {
        return;
    }
    let (toggle, maybe_device) = (km.toggle_binding, km.send_via != SendVia::Windows);
    let pi = km.selected.min(km.profiles.len() - 1);
    let active: Vec<bool> = if st.shown == Some(pi) { st.rule_active.clone() } else { Vec::new() };
    let p = &mut km.profiles[pi];
    let game = if p.name.is_empty() { "(no name)".to_string() } else { p.name.clone() };

    card(ui, &format!("Head movement to key: {game}"), |ui| {
        rules(ui, p, pi, &active, pose, learn, learning_key);
        let keys: Vec<u32> = p.rules.iter().filter(|r| r.enabled).map(|r| r.key).collect();
        let warn = |ui: &mut egui::Ui, t: String| {
            ui.add(egui::Label::new(RichText::new(t).color(Color32::from_rgb(255, 170, 90))).wrap());
        };
        if maybe_device {
            // the device's presses are real key presses: the app's own key bindings see them
            for (b, what) in [(recenter, "Recenter"), (toggle, "On / off")] {
                if let Some(Binding::Key(vk)) = b {
                    if keys.contains(&vk) {
                        warn(ui, format!("{} is also your {what} key: with the USB key device, a rule pressing it would set that off too. Pick another key.", key_name(vk)));
                    }
                }
            }
            let bad = unsupported_keys(&keys);
            if !bad.is_empty() {
                let names: Vec<String> = bad.iter().map(|&k| key_name(k)).collect();
                warn(ui, format!("The USB key device can't press {}: those rules only work through Windows.", names.join(", ")));
            }
        }
        ui.horizontal(|ui| {
            if ui.button("Add rule").clicked() {
                p.rules.push(KeyRule::default());
            }
            if ui.button("Reset to lean + crouch").clicked() {
                p.rules = GameProfile::fps_preset("").rules;
            }
        });
        hint(
            ui,
            "A rule fires once your head is that far from where you recentered, in its direction. \
             Hold: the key stays down while your head is past it (leaning, hold-to-crouch). \
             Tap: one press going past and another coming back (for keys the game toggles). \
             A key is let go once your head is back by the margin, and always when tracking is lost. \
             Lit rules are past it now (shown even while sending is off, so you can try them).",
        );
    });

    card(ui, &format!("Head turn to mouse (free look): {game}"), |ui| {
        let m = &mut p.mouse;
        ui.checkbox(&mut m.enabled, "Move the mouse with head turns");
        ui.add_enabled_ui(m.enabled, |ui| {
            form(ui, "look_form", LABEL_W, |ui| {
                row(ui, "Speed", |ui| {
                    ui.add(egui::DragValue::new(&mut m.yaw_gain).range(0.0..=500.0).speed(0.5).suffix(" sideways"));
                    ui.add(egui::DragValue::new(&mut m.pitch_gain).range(0.0..=500.0).speed(0.5).suffix(" up / down"));
                    ui.label(RichText::new("counts per degree").weak());
                });
                row(ui, "Dead zone", |ui| {
                    ui.add(egui::DragValue::new(&mut m.deadzone_deg).range(0.0..=30.0).speed(0.1).suffix("°"));
                });
                row(ui, "Reverse", |ui| {
                    ui.checkbox(&mut m.invert_x, "sideways");
                    ui.checkbox(&mut m.invert_y, "up / down");
                });
                row(ui, "Only while held", |ui| {
                    let cur = m.while_key.map_or("always (no key)".to_string(), key_name);
                    ui.label(RichText::new(cur).strong());
                    if *learn == Some(Learn::LookKey(pi)) {
                        if ui.button("Cancel").clicked() {
                            hotkey::cancel_learning();
                            *learn = None;
                        }
                    } else if ui.button("Press...").clicked() {
                        start_learning(learn, learning_key, Learn::LookKey(pi));
                    }
                    if ui.button("Right mouse").clicked() {
                        m.while_key = Some(0x02);
                    }
                    if m.while_key.is_some() && ui.button("Clear").clicked() {
                        m.while_key = None;
                    }
                });
            });
        });
        hint(
            ui,
            "The camera moves the same as the mouse would. With a key, your head position when you press it is the start, \
             so you can look around while holding it and let go to stop. Without a key, the mouse follows your head all the \
             time, which suits games that don't use the mouse for anything else.",
        );
    });
    ui.add_space(GAP);
}

fn profile_title(p: &GameProfile, in_front: bool) -> String {
    let name = if p.name.is_empty() { "(no name)" } else { p.name.as_str() };
    match (p.enabled, in_front) {
        (_, true) => format!("{name}  (in front now)"),
        (false, _) => format!("{name}  (off)"),
        _ => name.to_string(),
    }
}

fn rules(ui: &mut egui::Ui, p: &mut GameProfile, pi: usize, active: &[bool], pose: &[f64; 6], learn: &mut Option<Learn>, learning_key: &mut bool) {
    let mut remove = None;
    egui::Grid::new(("rules", pi)).num_columns(7).spacing([10.0, 8.0]).striped(true).show(ui, |ui| {
        for h in ["", "What it does", "When", "How far", "Margin", "Key", ""] {
            ui.label(RichText::new(h).weak());
        }
        ui.end_row();
        for (ri, r) in p.rules.iter_mut().enumerate() {
            let on = active.get(ri).copied().unwrap_or(false);
            ui.horizontal(|ui| {
                ui.checkbox(&mut r.enabled, "");
                let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                let c = if on { Color32::from_rgb(90, 220, 110) } else { ui.visuals().weak_text_color().gamma_multiply(0.5) };
                ui.painter().circle_filled(rect.center(), 5.0, c);
            });
            ui.add_sized([130.0, 22.0], egui::TextEdit::singleline(&mut r.label).hint_text("Lean left"));
            ui.horizontal(|ui| {
                let a = r.axis.min(5);
                egui::ComboBox::from_id_salt(("axis", pi, ri)).width(170.0).selected_text(AXIS_NAMES[a]).show_ui(ui, |ui| {
                    for (i, n) in AXIS_NAMES.iter().enumerate() {
                        ui.selectable_value(&mut r.axis, i, *n);
                    }
                });
                let (lo, hi) = AXIS_DIRECTIONS[r.axis.min(5)];
                egui::ComboBox::from_id_salt(("dir", pi, ri)).width(80.0).selected_text(if r.above { hi } else { lo }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut r.above, false, lo);
                    ui.selectable_value(&mut r.above, true, hi);
                });
            });
            let unit = AXIS_UNITS[r.axis.min(5)];
            ui.vertical(|ui| {
                // a distance from the centre: the direction says which side
                let mut dist = r.threshold.abs();
                if ui.add(egui::DragValue::new(&mut dist).range(0.0..=90.0).speed(0.1).max_decimals(1).suffix(unit)).changed() {
                    r.threshold = dist;
                }
                let now = pose[r.axis.min(5)];
                let (lo, hi) = AXIS_DIRECTIONS[r.axis.min(5)];
                let side = if now.abs() < 0.05 { String::new() } else { format!(" {}", if now > 0.0 { hi } else { lo }) };
                ui.label(RichText::new(format!("now {:.1}{unit}{side}", now.abs())).weak().size(11.5));
            });
            ui.add(egui::DragValue::new(&mut r.margin).range(0.0..=30.0).speed(0.1).max_decimals(1).suffix(unit));
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("key", pi, ri)).width(110.0).selected_text(key_name(r.key)).show_ui(ui, |ui| {
                    for &k in KEYS {
                        ui.selectable_value(&mut r.key, k, key_name(k));
                    }
                });
                if *learn == Some(Learn::RuleKey(pi, ri)) {
                    if ui.button("Cancel").clicked() {
                        hotkey::cancel_learning();
                        *learn = None;
                    }
                } else if ui.button("Press...").on_hover_text("Set the key by pressing it").clicked() {
                    start_learning(learn, learning_key, Learn::RuleKey(pi, ri));
                }
                ui.selectable_value(&mut r.mode, KeyMode::Hold, "Hold");
                ui.selectable_value(&mut r.mode, KeyMode::Tap, "Tap");
            });
            if ui.small_button("Remove").clicked() {
                remove = Some(ri);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        p.rules.remove(i);
    }
    if learn.is_some_and(|l| matches!(l, Learn::RuleKey(..))) {
        ui.label(RichText::new("Press the key the game uses...").color(Color32::YELLOW));
    }
}
