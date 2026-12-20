use std::cmp::Ordering;
use std::collections::BTreeMap;

use eframe::egui::{self, Align, Layout, RichText, Sense};
use egui_extras::{Column, TableBuilder};

use crate::model::{Group, ProcInfo, Snapshot};
use crate::ui::app::{Action, App};
use crate::ui::{Sort, cell, fmt, header, heat_cell, matches};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PCol {
    Name,
    Status,
    Cpu,
    Mem,
    Disk,
    Gpu,
    GpuEngine,
}

#[derive(Clone, Copy, Default)]
struct Agg {
    cpu: f32,
    mem: u64,
    disk: f64,
    gpu: f32,
}

enum Row {
    Group(Group, usize),
    App { root: u32, name: String, members: Vec<usize>, agg: Agg },
    Proc { idx: usize, depth: u8 },
}

fn cmp_proc(a: &ProcInfo, b: &ProcInfo, s: &Sort<PCol>) -> Ordering {
    let o = match s.col {
        PCol::Name => a.display().to_lowercase().cmp(&b.display().to_lowercase()),
        PCol::Status => a.status().cmp(b.status()),
        PCol::Cpu => a.cpu.total_cmp(&b.cpu),
        PCol::Mem => a.mem.cmp(&b.mem),
        PCol::Disk => a.disk.total_cmp(&b.disk),
        PCol::Gpu => a.gpu.total_cmp(&b.gpu),
        PCol::GpuEngine => a.gpu_engine.cmp(&b.gpu_engine),
    };
    s.apply(o).then(a.pid.cmp(&b.pid))
}

fn cmp_agg(a: (&str, &Agg), b: (&str, &Agg), s: &Sort<PCol>) -> Ordering {
    let o = match s.col {
        PCol::Cpu => a.1.cpu.total_cmp(&b.1.cpu),
        PCol::Mem => a.1.mem.cmp(&b.1.mem),
        PCol::Disk => a.1.disk.total_cmp(&b.1.disk),
        PCol::Gpu => a.1.gpu.total_cmp(&b.1.gpu),
        _ => a.0.to_lowercase().cmp(&b.0.to_lowercase()),
    };
    s.apply(o)
}

fn build_rows(app: &App, snap: &Snapshot) -> Vec<Row> {
    let q = app.search.trim().to_lowercase();
    let hit = |p: &ProcInfo| matches(&q, &[&p.name, &p.description, &p.publisher, &p.pid.to_string()]);
    let s = &app.proc_sort;
    let mut rows = Vec::new();

    let mut apps: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, p) in snap.procs.iter().enumerate() {
        if p.group == Group::App {
            apps.entry(p.app_root).or_default().push(i);
        }
    }
    let mut app_rows: Vec<(u32, String, Vec<usize>, Agg)> = apps
        .into_iter()
        .filter(|(_, m)| m.iter().any(|&i| hit(&snap.procs[i])))
        .map(|(root, mut m)| {
            let mut agg = Agg::default();
            for &i in &m {
                let p = &snap.procs[i];
                agg.cpu += p.cpu;
                agg.mem += p.mem;
                agg.disk += p.disk;
                agg.gpu = agg.gpu.max(p.gpu);
            }
            m.sort_by(|&a, &b| cmp_proc(&snap.procs[a], &snap.procs[b], s));
            let name = snap.procs.iter().find(|p| p.pid == root).map(|p| p.display().to_string()).unwrap_or_default();
            (root, name, m, agg)
        })
        .collect();
    app_rows.sort_by(|a, b| cmp_agg((&a.1, &a.3), (&b.1, &b.3), s));
    if !app_rows.is_empty() {
        rows.push(Row::Group(Group::App, app_rows.len()));
        if !app.collapsed_groups.contains(&Group::App) {
            for (root, name, members, agg) in app_rows {
                let expanded = app.expanded.contains(&root) || (!q.is_empty() && members.len() > 1);
                let member_rows: Vec<usize> = if expanded { members.clone() } else { Vec::new() };
                rows.push(Row::App { root, name, members, agg });
                for idx in member_rows {
                    rows.push(Row::Proc { idx, depth: 1 });
                }
            }
        }
    }

    for g in [Group::Background, Group::Windows] {
        let mut v: Vec<usize> =
            (0..snap.procs.len()).filter(|&i| snap.procs[i].group == g && snap.procs[i].pid != 0 && hit(&snap.procs[i])).collect();
        if v.is_empty() {
            continue;
        }
        v.sort_by(|&a, &b| cmp_proc(&snap.procs[a], &snap.procs[b], s));
        rows.push(Row::Group(g, v.len()));
        if !app.collapsed_groups.contains(&g) {
            rows.extend(v.into_iter().map(|idx| Row::Proc { idx, depth: 0 }));
        }
    }
    rows
}

impl App {
    pub fn processes_page(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let rows = build_rows(self, &snap);
        let sel = self.sel_pid.and_then(|pid| snap.procs.iter().find(|p| p.pid == pid));

        let mut acts: Vec<Action> = Vec::new();
        ui.horizontal(|ui| {
            ui.heading("Processes");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("View ▾", |ui| {
                    if ui.button("Expand all apps").clicked() {
                        for p in snap.procs.iter().filter(|p| p.group == Group::App) {
                            self.expanded.insert(p.app_root);
                        }
                        ui.close_menu();
                    }
                    if ui.button("Collapse all apps").clicked() {
                        self.expanded.clear();
                        ui.close_menu();
                    }
                    if ui.button("Refresh now (F5)").clicked() {
                        self.shared.refresh_now.store(true, std::sync::atomic::Ordering::Relaxed);
                        ui.close_menu();
                    }
                });
                let eff_ok = sel.is_some_and(|p| p.group != Group::Windows && !p.critical);
                let eff_on = sel.is_some_and(|p| p.efficiency);
                if ui
                    .add_enabled(eff_ok, egui::SelectableLabel::new(eff_on, "🍃 Efficiency mode"))
                    .on_disabled_hover_text("Select an app or background process")
                    .clicked()
                {
                    if let Some(p) = sel {
                        let pids = if p.group == Group::App && p.app_root == p.pid {
                            snap.procs.iter().filter(|x| x.app_root == p.pid).map(|x| x.pid).collect()
                        } else {
                            vec![p.pid]
                        };
                        acts.push(Action::Efficiency { pids, name: p.display().to_string(), on: !eff_on });
                    }
                }
                if ui.add_enabled(sel.is_some(), egui::Button::new("⊘ End task")).clicked() {
                    if let Some(p) = sel {
                        acts.push(end_action(p));
                    }
                }
                if ui.button("➕ Run new task").clicked() {
                    acts.push(Action::RunDialog);
                }
            });
        });
        ui.separator();

        let totals = [
            fmt::pct(snap.cpu.total),
            fmt::pct(snap.mem_pct()),
            fmt::pct(snap.disk_pct()),
            fmt::pct(snap.gpu_pct()),
        ];
        let sel_row = self.sel_pid.and_then(|pid| {
            rows.iter().position(|r| match r {
                Row::Proc { idx, .. } => snap.procs[*idx].pid == pid,
                Row::App { root, .. } => *root == pid,
                _ => false,
            })
        });
        let mut sort = self.proc_sort;
        let mut new_sel: Option<u32> = None;
        let mut toggle_app: Option<u32> = None;
        let mut toggle_group: Option<Group> = None;

        let mut tb = TableBuilder::new(ui)
            .striped(false)
            .resizable(true)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::remainder().at_least(220.0).clip(true))
            .column(Column::initial(110.0).clip(true))
            .column(Column::initial(72.0))
            .column(Column::initial(92.0))
            .column(Column::initial(92.0))
            .column(Column::initial(72.0))
            .column(Column::initial(120.0).clip(true));
        if self.scroll_to_sel {
            if let Some(r) = sel_row {
                tb = tb.scroll_to_row(r, Some(Align::Center));
            }
            self.scroll_to_sel = false;
        }
        tb.header(40.0, |mut h| {
            h.col(|ui| header(ui, "Name", None, PCol::Name, &mut sort, false));
            h.col(|ui| header(ui, "Status", None, PCol::Status, &mut sort, false));
            h.col(|ui| header(ui, "CPU", Some(&totals[0]), PCol::Cpu, &mut sort, true));
            h.col(|ui| header(ui, "Memory", Some(&totals[1]), PCol::Mem, &mut sort, true));
            h.col(|ui| header(ui, "Disk", Some(&totals[2]), PCol::Disk, &mut sort, true));
            h.col(|ui| header(ui, "GPU", Some(&totals[3]), PCol::Gpu, &mut sort, true));
            h.col(|ui| header(ui, "GPU engine", None, PCol::GpuEngine, &mut sort, false));
        })
        .body(|body| {
            body.rows(26.0, rows.len(), |mut row| {
                let r = &rows[row.index()];
                match r {
                    Row::Group(g, n) => {
                        let collapsed = self.collapsed_groups.contains(g);
                        row.col(|ui| {
                            let arrow = if collapsed { "⏵" } else { "⏷" };
                            ui.label(RichText::new(format!("{arrow} {} ({n})", g.label())).strong());
                        });
                        for _ in 0..6 {
                            row.col(|_| {});
                        }
                        if row.response().clicked() {
                            toggle_group = Some(*g);
                        }
                    }
                    Row::App { root, name, members, agg } => {
                        row.set_selected(self.sel_pid == Some(*root));
                        let rp = snap.procs.iter().find(|p| p.pid == *root);
                        let expanded = self.expanded.contains(root);
                        row.col(|ui| {
                            ui.add_space(6.0);
                            if members.len() > 1 {
                                if ui.small_button(if expanded { "⏷" } else { "⏵" }).clicked() {
                                    toggle_app = Some(*root);
                                }
                                cell(ui, format!("{name} ({})", members.len()));
                            } else {
                                ui.add_space(22.0);
                                cell(ui, name.as_str());
                            }
                        });
                        row.col(|ui| cell(ui, rp.map(|p| p.status()).unwrap_or("")));
                        row.col(|ui| heat_cell(ui, agg.cpu, fmt::pct1(agg.cpu)));
                        row.col(|ui| heat_cell(ui, mem_heat(agg.mem, &snap), fmt::bytes(agg.mem)));
                        row.col(|ui| heat_cell(ui, disk_heat(agg.disk), fmt::rate(agg.disk)));
                        row.col(|ui| heat_cell(ui, agg.gpu, fmt::pct(agg.gpu)));
                        row.col(|ui| cell(ui, rp.map(|p| p.gpu_engine.as_str()).unwrap_or("")));
                        let resp = row.response();
                        if resp.clicked() {
                            new_sel = Some(*root);
                        }
                        if resp.double_clicked() && members.len() > 1 {
                            toggle_app = Some(*root);
                        }
                        if let Some(p) = rp {
                            let all: Vec<u32> = members.iter().map(|&i| snap.procs[i].pid).collect();
                            resp.context_menu(|ui| {
                                new_sel = Some(*root);
                                if members.len() > 1 && ui.button(if expanded { "Collapse" } else { "Expand" }).clicked() {
                                    toggle_app = Some(*root);
                                    ui.close_menu();
                                }
                                proc_menu(ui, p, all, &mut acts);
                            });
                        }
                    }
                    Row::Proc { idx, depth } => {
                        let p = &snap.procs[*idx];
                        row.set_selected(self.sel_pid == Some(p.pid));
                        row.col(|ui| {
                            ui.add_space(6.0 + 28.0 * *depth as f32);
                            if *depth == 0 {
                                ui.add_space(22.0);
                            }
                            let label = if *depth > 0 {
                                p.window.as_ref().map(|w| w.title.clone()).unwrap_or_else(|| p.display().to_string())
                            } else {
                                p.display().to_string()
                            };
                            cell(ui, label);
                        });
                        row.col(|ui| cell(ui, p.status()));
                        row.col(|ui| heat_cell(ui, p.cpu, fmt::pct1(p.cpu)));
                        row.col(|ui| heat_cell(ui, mem_heat(p.mem, &snap), fmt::bytes(p.mem)));
                        row.col(|ui| heat_cell(ui, disk_heat(p.disk), fmt::rate(p.disk)));
                        row.col(|ui| heat_cell(ui, p.gpu, fmt::pct(p.gpu)));
                        row.col(|ui| cell(ui, p.gpu_engine.as_str()));
                        let resp = row.response();
                        if resp.clicked() {
                            new_sel = Some(p.pid);
                        }
                        if resp.double_clicked() {
                            if let Some(w) = &p.window {
                                acts.push(Action::SwitchTo(w.hwnd));
                            }
                        }
                        resp.context_menu(|ui| {
                            new_sel = Some(p.pid);
                            proc_menu(ui, p, vec![p.pid], &mut acts);
                        });
                    }
                }
            });
        });

        if rows.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(format!("No processes match \"{}\"", self.search));
            });
        }
        self.proc_sort = sort;
        if let Some(s) = new_sel {
            self.sel_pid = Some(s);
        }
        if let Some(r) = toggle_app {
            if !self.expanded.remove(&r) {
                self.expanded.insert(r);
            }
        }
        if let Some(g) = toggle_group {
            if !self.collapsed_groups.remove(&g) {
                self.collapsed_groups.insert(g);
            }
        }
        for a in acts {
            self.request(a);
        }
    }
}

fn end_action(p: &ProcInfo) -> Action {
    if p.group == Group::App && p.app_root == p.pid {
        Action::EndApp { pid: p.pid, name: p.display().to_string() }
    } else {
        Action::EndTask { pid: p.pid, name: p.display().to_string(), critical: p.critical }
    }
}

fn proc_menu(ui: &mut egui::Ui, p: &ProcInfo, pids: Vec<u32>, acts: &mut Vec<Action>) {
    let mut item = |ui: &mut egui::Ui, enabled: bool, label: &str, a: Action| {
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            acts.push(a);
            ui.close_menu();
        }
    };
    if let Some(w) = &p.window {
        item(ui, true, "Switch to", Action::SwitchTo(w.hwnd));
    }
    item(ui, true, "End task", end_action(p));
    let eff_ok = p.group != Group::Windows && !p.critical;
    item(
        ui,
        eff_ok,
        if p.efficiency { "Turn off efficiency mode" } else { "Efficiency mode" },
        Action::Efficiency { pids, name: p.display().to_string(), on: !p.efficiency },
    );
    ui.separator();
    item(ui, true, "Go to details", Action::GoToDetails(p.pid));
    item(ui, !p.exe.is_empty(), "Open file location", Action::OpenLocation(p.exe.clone()));
    item(ui, true, "Search online", Action::Search(format!("{} {}", p.name, p.description).trim().to_string()));
    item(ui, !p.exe.is_empty(), "Properties", Action::Properties(p.exe.clone()));
}

fn mem_heat(b: u64, snap: &Snapshot) -> f32 {
    if snap.mem.raw.total == 0 { 0.0 } else { (b as f32 * 1000.0 / snap.mem.raw.total as f32).min(100.0) }
}

fn disk_heat(bps: f64) -> f32 {
    ((bps / (1024.0 * 1024.0)) as f32).min(100.0)
}
