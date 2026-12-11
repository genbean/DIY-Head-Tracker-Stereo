//! Shows the two lens images with overlays.

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Stroke, TextureHandle, TextureOptions, Vec2};
use stereo_headtracker::capture::GrayImage;
use stereo_headtracker::pipeline::Shared;
use std::sync::Arc;

#[derive(Default)]
pub struct StereoView {
    tex: [Option<TextureHandle>; 2],
    seq: u64,
}

/// Maps full-resolution lens pixels to screen.
#[derive(Clone, Copy)]
pub struct Mapping {
    pub rect: Rect,
    pub scale: f32,
}

impl Mapping {
    pub fn to_screen(&self, p: [f32; 2]) -> Pos2 {
        self.rect.min + Vec2::new(p[0], p[1]) * self.scale
    }
}

impl StereoView {
    /// Upload new frames if any arrived.
    pub fn update(&mut self, ctx: &egui::Context, sh: &Shared) {
        if sh.frame_seq == self.seq {
            return;
        }
        let Some(imgs) = &sh.display else { return };
        self.seq = sh.frame_seq;
        for (v, img) in imgs.iter().enumerate() {
            let ci = to_color(img);
            match &mut self.tex[v] {
                Some(t) => t.set(ci, TextureOptions::LINEAR),
                None => self.tex[v] = Some(ctx.load_texture(if v == 0 { "left" } else { "right" }, ci, TextureOptions::LINEAR)),
            }
        }
    }

    /// Draw both views side by side into the available width; returns screen mappings.
    pub fn show(&self, ui: &mut egui::Ui, image_size: (u32, u32), max_height: f32) -> Option<[Mapping; 2]> {
        let (t0, t1) = (self.tex[0].as_ref()?, self.tex[1].as_ref()?);
        if image_size.0 == 0 {
            return None;
        }
        let gap = 8.0;
        let aspect = image_size.1 as f32 / image_size.0 as f32;
        let mut w = (ui.available_width() - gap) / 2.0;
        if w * aspect > max_height {
            w = max_height / aspect;
        }
        let size = Vec2::new(w, w * aspect);
        let mut maps = [Mapping { rect: Rect::NOTHING, scale: 1.0 }; 2];
        ui.horizontal(|ui| {
            for (v, t) in [t0, t1].iter().enumerate() {
                ui.vertical(|ui| {
                    ui.label(if v == 0 { "Left lens" } else { "Right lens" });
                    let r = ui.add(egui::Image::new((t.id(), size)));
                    maps[v] = Mapping { rect: r.rect, scale: size.x / image_size.0 as f32 };
                });
                if v == 0 {
                    ui.add_space(gap);
                }
            }
        });
        Some(maps)
    }
}

fn to_color(img: &Arc<GrayImage>) -> ColorImage {
    ColorImage::from_gray([img.width as usize, img.height as usize], &img.data)
}

pub fn dot(p: &egui::Painter, at: Pos2, r: f32, c: Color32) {
    p.circle_filled(at, r, c);
}

pub fn line(p: &egui::Painter, a: Pos2, b: Pos2, c: Color32, w: f32) {
    p.line_segment([a, b], Stroke::new(w, c));
}
