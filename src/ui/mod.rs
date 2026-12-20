pub mod app;
pub mod fmt;
pub mod performance;
pub mod processes;
pub mod tables;
pub mod theme;

use eframe::egui::{self, Align, Label, Layout, RichText, Sense};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sort<C> {
    pub col: C,
    pub desc: bool,
}

impl<C: PartialEq + Copy> Sort<C> {
    pub fn new(col: C, desc: bool) -> Self {
        Sort { col, desc }
    }
    pub fn click(&mut self, col: C, numeric: bool) {
        if self.col == col {
            self.desc = !self.desc;
        } else {
            self.col = col;
            self.desc = numeric;
        }
    }
    pub fn apply(&self, o: std::cmp::Ordering) -> std::cmp::Ordering {
        if self.desc { o.reverse() } else { o }
    }
}

pub fn header<C: PartialEq + Copy>(ui: &mut egui::Ui, title: &str, total: Option<&str>, col: C, sort: &mut Sort<C>, numeric: bool) {
    let arrow = if sort.col == col { if sort.desc { " ⏷" } else { " ⏶" } } else { "" };
    let layout = if numeric { Layout::top_down(Align::Max) } else { Layout::top_down(Align::Min) };
    let r = ui
        .with_layout(layout, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if let Some(t) = total {
                ui.add(Label::new(RichText::new(t).strong().size(15.0)).selectable(false));
            }
            ui.add(Label::new(RichText::new(format!("{title}{arrow}")).small()).selectable(false).sense(Sense::click()))
        })
        .inner;
    let whole = ui.interact(ui.max_rect(), r.id.with("hdr"), Sense::click());
    if r.clicked() || whole.clicked() {
        sort.click(col, numeric);
    }
}

pub fn heat_cell(ui: &mut egui::Ui, v: f32, text: impl Into<egui::WidgetText>) {
    let dark = ui.visuals().dark_mode;
    ui.painter().rect_filled(ui.max_rect(), 0.0, theme::heat(v, dark));
    right(ui, text);
}

pub fn right(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add(Label::new(text).selectable(false));
    });
}

pub fn cell(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    ui.add(Label::new(text).selectable(false).truncate());
}

pub fn matches(q: &str, fields: &[&str]) -> bool {
    q.is_empty() || fields.iter().any(|f| f.to_lowercase().contains(q))
}
