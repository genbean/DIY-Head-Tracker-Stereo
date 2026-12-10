//! Shared layout pieces, so every tab is laid out the same way: each section is a framed
//! card, and inside a card a two-column form whose control column starts at the same x in
//! every card.

use eframe::egui::{self, Color32, RichText};

/// Width of the label column in settings forms.
pub const LABEL_W: f32 = 180.0;
/// Width of the label column in the narrower side panels.
pub const SIDE_LABEL_W: f32 = 150.0;
/// Space between cards.
pub const GAP: f32 = 12.0;
/// Width of combo boxes and text fields in forms.
pub const FIELD_W: f32 = 280.0;

/// Spacing used across the whole app.
pub fn apply_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.slider_width = 200.0;
        s.spacing.combo_width = FIELD_W;
    });
}

/// The raised background shared by cards and value tiles.
pub fn frame(ui: &egui::Ui) -> egui::Frame {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(if dark { Color32::from_gray(32) } else { Color32::from_gray(248) })
        .stroke(egui::Stroke::new(1.0, if dark { Color32::from_gray(52) } else { Color32::from_gray(215) }))
        .corner_radius(8)
}

/// A framed section with a title. Fills the available width and leaves a gap below.
pub fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let r = frame(ui)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(RichText::new(title).size(16.0).strong().color(ui.visuals().strong_text_color()));
                ui.add_space(6.0);
            }
            // plain left-aligned layout (columns default to justified, which stretches wrapped text)
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), add).inner
        })
        .inner;
    ui.add_space(GAP);
    r
}

/// A two-column form: labels on the left (fixed minimum width), controls on the right.
pub fn form(ui: &mut egui::Ui, id: &str, label_w: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).min_col_width(label_w).spacing([16.0, 8.0]).show(ui, add);
}

/// One form row: a label, then any number of controls side by side.
pub fn row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.label(label);
    let r = ui.horizontal(add).inner;
    ui.end_row();
    r
}

/// Small, dimmed explanatory text that wraps to the card width.
pub fn hint(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text.into()).weak().size(12.5)).wrap());
}

/// A scrolling page whose content is at most `max_w` wide and centred in the window.
pub fn page(ui: &mut egui::Ui, id: &str, max_w: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        let avail = ui.available_width();
        let w = avail.min(max_w);
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.add_space(((avail - w) / 2.0 - 8.0).max(0.0));
            ui.vertical(|ui| {
                ui.set_width(w);
                add(ui);
            });
        });
    });
}
