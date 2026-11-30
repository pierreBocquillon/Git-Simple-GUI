//! The loading screen shown the moment the window opens, while the app reads its saved state
//! and the current repository.

use crate::ui::paint;
use crate::ui::theme::{self, *};
use eframe::egui::{self, pos2, vec2, Align2, Context, Frame, Rect, Stroke, TextureHandle};

pub fn show(ctx: &Context, logo: &TextureHandle) {
    egui::CentralPanel::default()
        .frame(Frame::new().fill(BG0))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let p = ui.painter();
            let c = full.center() - vec2(0.0, 40.0);
            paint::glow(p, c, 70.0, VIOLET, 1.2);
            p.image(
                logo.id(),
                Rect::from_center_size(c, vec2(140.0, 140.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            p.text(
                c + vec2(0.0, 100.0),
                Align2::CENTER_CENTER,
                "Git Simple GUI",
                theme::semibold(26.0),
                TEXT,
            );
            // A turning arc, then the text.
            let t = ui.input(|i| i.time) as f32;
            let sc = c + vec2(0.0, 150.0);
            let points: Vec<_> = (0..=24)
                .map(|k| {
                    let a = t * 5.0 + k as f32 / 24.0 * std::f32::consts::PI * 1.4;
                    sc + vec2(a.cos(), a.sin()) * 11.0
                })
                .collect();
            p.circle_stroke(sc, 11.0, Stroke::new(2.5, alpha(VIOLET, 0.18)));
            p.add(egui::Shape::line(points, Stroke::new(2.5, VIOLET)));
            p.text(
                sc + vec2(0.0, 30.0),
                Align2::CENTER_CENTER,
                tr!("splash.loading"),
                theme::regular(13.5),
                TEXT_DIM,
            );
            p.text(
                full.center_bottom() - vec2(0.0, 24.0),
                Align2::CENTER_CENTER,
                format!("v{}", env!("CARGO_PKG_VERSION")),
                theme::regular(11.5),
                TEXT_FAINT,
            );
            paint::gradient_h(
                p,
                Rect::from_min_size(full.left_top(), vec2(full.width(), 3.0)),
                &[PINK, VIOLET, CYAN],
            );
        });
}
