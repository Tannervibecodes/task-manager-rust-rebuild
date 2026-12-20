use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};

use crate::model::Hist;

pub struct Palette;

impl Palette {
    pub const CPU: Color32 = Color32::from_rgb(0x14, 0xb8, 0xa6);
    pub const MEM: Color32 = Color32::from_rgb(0xd9, 0x46, 0xef);
    pub const DISK: Color32 = Color32::from_rgb(0x84, 0xcc, 0x16);
    pub const NET: Color32 = Color32::from_rgb(0xf5, 0x9e, 0x0b);
    pub const GPU: Color32 = Color32::from_rgb(0x38, 0xbd, 0xf8);
    pub const ACCENT: Color32 = Color32::from_rgb(0x0d, 0x94, 0x88);
    pub const DANGER: Color32 = Color32::from_rgb(0xdc, 0x26, 0x26);
}

pub fn heat(v: f32, dark: bool) -> Color32 {
    let t = (v / 100.0).clamp(0.0, 1.0);
    let t = if v > 0.0 { 0.12 + t.sqrt() * 0.6 } else { 0.06 };
    let base = if v >= 90.0 { Palette::DANGER } else { Palette::CPU };
    let a = (t * if dark { 150.0 } else { 120.0 }) as u8;
    Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), a)
}

pub fn apply_visuals(ctx: &egui::Context, dark: bool) {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = Palette::ACCENT.gamma_multiply(if dark { 0.55 } else { 0.35 });
    v.selection.stroke = Stroke::new(1.0_f32, Palette::ACCENT);
    v.hyperlink_color = Palette::ACCENT;
    v.widgets.hovered.weak_bg_fill = Palette::ACCENT.gamma_multiply(0.18);
    v.window_rounding = egui::Rounding::same(8.0);
    ctx.set_visuals(v);
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 4.0);
    ctx.set_style(style);
}

pub fn graph(ui: &mut egui::Ui, size: Vec2, series: &[(&Hist, Color32)], max: f32, grid: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter_at(rect);
    let dark = ui.visuals().dark_mode;
    let main = series.first().map(|s| s.1).unwrap_or(Palette::CPU);
    p.rect_filled(rect, 2.0, if dark { Color32::from_gray(24) } else { Color32::WHITE });
    if grid {
        let gc = main.gamma_multiply(if dark { 0.18 } else { 0.22 });
        for i in 1..10 {
            let y = rect.top() + rect.height() * i as f32 / 10.0;
            p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0_f32, gc));
        }
        for i in 1..20 {
            let x = rect.left() + rect.width() * i as f32 / 20.0;
            p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.0_f32, gc));
        }
    }
    let max = if max <= 0.0 { 1.0 } else { max };
    for (si, (h, color)) in series.iter().enumerate() {
        let n = h.0.len();
        if n < 2 {
            continue;
        }
        let pts: Vec<Pos2> =
            h.0.iter()
                .enumerate()
                .map(|(i, v)| {
                    let x = rect.left() + rect.width() * i as f32 / (n - 1) as f32;
                    let y = rect.bottom() - rect.height() * (v / max).clamp(0.0, 1.0);
                    Pos2::new(x, y)
                })
                .collect();
        if si == 0 {
            let fill = color.gamma_multiply(if dark { 0.30 } else { 0.22 });
            let mut mesh = egui::Mesh::default();
            for (i, pt) in pts.iter().enumerate() {
                mesh.colored_vertex(*pt, fill);
                mesh.colored_vertex(Pos2::new(pt.x, rect.bottom()), fill);
                if i > 0 {
                    let b = (i as u32 - 1) * 2;
                    mesh.add_triangle(b, b + 1, b + 2);
                    mesh.add_triangle(b + 1, b + 3, b + 2);
                }
            }
            p.add(Shape::mesh(mesh));
        }
        let stroke = if si == 0 { Stroke::new(1.5_f32, *color) } else { Stroke::new(1.2_f32, color.gamma_multiply(0.9)) };
        p.add(Shape::line(pts, stroke));
    }
    p.rect_stroke(rect, 2.0, Stroke::new(1.0_f32, main.gamma_multiply(0.7)));
    resp
}

pub fn nice_max(v: f32) -> f32 {
    if v <= 0.0 {
        return 1.0;
    }
    let e = 10f32.powf(v.log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if v <= m * e {
            return m * e;
        }
    }
    10.0 * e
}

pub fn stacked_bar(ui: &mut egui::Ui, width: f32, parts: &[(f32, Color32, String)]) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
    let p = ui.painter_at(rect);
    let total: f32 = parts.iter().map(|x| x.0).sum::<f32>().max(1.0);
    let mut x = rect.left();
    for (v, c, tip) in parts {
        let w = rect.width() * v / total;
        let r = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, rect.height()));
        p.rect_filled(r, 0.0, *c);
        p.rect_stroke(r, 0.0, Stroke::new(1.0_f32, Palette::MEM));
        if ui.rect_contains_pointer(r) {
            egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), egui::Id::new("membar"), |ui| {
                ui.label(tip);
            });
        }
        x += w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_ceilings() {
        assert_eq!(nice_max(0.0), 1.0);
        assert_eq!(nice_max(3.0), 5.0);
        assert_eq!(nice_max(1200.0), 2000.0);
        assert_eq!(nice_max(100.0), 100.0);
    }
}
