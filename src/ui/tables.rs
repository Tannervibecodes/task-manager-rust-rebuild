use std::cmp::Ordering;

use eframe::egui::{self, Align, Layout, RichText, Sense};
use egui_extras::{Column, TableBuilder};

use crate::model::{Group, ProcInfo};
use crate::sys::SvcState;
use crate::ui::app::{Action, App};
use crate::ui::{Sort, cell, fmt, header, heat_cell, matches, right};
use crate::win::Priority;

fn page_bar(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.heading(title);
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
    ui.separator();
}

fn table(ui: &mut egui::Ui) -> TableBuilder<'_> {
    TableBuilder::new(ui).striped(true).resizable(true).sense(Sense::click()).cell_layout(Layout::left_to_right(Align::Center))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DCol {
    Name,
    Pid,
    Status,
    User,
    Cpu,
    Mem,
    Threads,
    Handles,
    Priority,
    Arch,
    Desc,
}

fn priority_label(c: u32) -> &'static str {
    Priority::from_class(c).map(|p| p.label()).unwrap_or("")
}

impl App {
    pub fn details_page(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let q = self.search.trim().to_lowercase();
        let s = self.det_sort;
        let mut v: Vec<&ProcInfo> = snap
            .procs
            .iter()
            .filter(|p| matches(&q, &[&p.name, &p.description, &p.user, &p.pid.to_string()]))
            .collect();
        v.sort_by(|a, b| {
            let o = match s.col {
                DCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                DCol::Pid => a.pid.cmp(&b.pid),
                DCol::Status => a.status().cmp(b.status()),
                DCol::User => a.user.cmp(&b.user),
                DCol::Cpu => a.cpu.total_cmp(&b.cpu),
                DCol::Mem => a.mem.cmp(&b.mem),
                DCol::Threads => a.threads.cmp(&b.threads),
                DCol::Handles => a.handles.cmp(&b.handles),
                DCol::Priority => a.priority.cmp(&b.priority),
                DCol::Arch => a.arch.cmp(b.arch),
                DCol::Desc => a.description.cmp(&b.description),
            };
            s.apply(o).then(a.pid.cmp(&b.pid))
        });
        let sel = self.sel_pid.and_then(|pid| snap.procs.iter().find(|p| p.pid == pid));
        let mut acts = Vec::new();
        page_bar(ui, "Details", |ui| {
            if ui.add_enabled(sel.is_some(), egui::Button::new("⊘ End task")).clicked() {
                if let Some(p) = sel {
                    acts.push(Action::EndTask { pid: p.pid, name: p.name.clone(), critical: p.critical });
                }
            }
            if ui.button("➕ Run new task").clicked() {
                acts.push(Action::RunDialog);
            }
        });

        let mut sort = self.det_sort;
        let mut new_sel = None;
        let sel_row = self.sel_pid.and_then(|pid| v.iter().position(|p| p.pid == pid));
        let mut tb = table(ui)
            .column(Column::initial(190.0).clip(true))
            .column(Column::initial(64.0))
            .column(Column::initial(100.0).clip(true))
            .column(Column::initial(110.0).clip(true))
            .column(Column::initial(56.0))
            .column(Column::initial(90.0))
            .column(Column::initial(64.0))
            .column(Column::initial(64.0))
            .column(Column::initial(96.0))
            .column(Column::initial(60.0))
            .column(Column::remainder().at_least(120.0).clip(true));
        if self.scroll_to_sel {
            if let Some(r) = sel_row {
                tb = tb.scroll_to_row(r, Some(Align::Center));
            }
            self.scroll_to_sel = false;
        }
        tb.header(26.0, |mut h| {
            h.col(|ui| header(ui, "Name", None, DCol::Name, &mut sort, false));
            h.col(|ui| header(ui, "PID", None, DCol::Pid, &mut sort, true));
            h.col(|ui| header(ui, "Status", None, DCol::Status, &mut sort, false));
            h.col(|ui| header(ui, "User name", None, DCol::User, &mut sort, false));
            h.col(|ui| header(ui, "CPU", None, DCol::Cpu, &mut sort, true));
            h.col(|ui| header(ui, "Memory", None, DCol::Mem, &mut sort, true));
            h.col(|ui| header(ui, "Threads", None, DCol::Threads, &mut sort, true));
            h.col(|ui| header(ui, "Handles", None, DCol::Handles, &mut sort, true));
            h.col(|ui| header(ui, "Priority", None, DCol::Priority, &mut sort, false));
            h.col(|ui| header(ui, "Arch", None, DCol::Arch, &mut sort, false));
            h.col(|ui| header(ui, "Description", None, DCol::Desc, &mut sort, false));
        })
        .body(|body| {
            body.rows(22.0, v.len(), |mut row| {
                let p = v[row.index()];
                row.set_selected(self.sel_pid == Some(p.pid));
                row.col(|ui| cell(ui, p.name.as_str()));
                row.col(|ui| right(ui, p.pid.to_string()));
                row.col(|ui| cell(ui, if p.status().is_empty() { "Running" } else { p.status() }));
                row.col(|ui| cell(ui, p.user.as_str()));
                row.col(|ui| right(ui, format!("{:02.0}", p.cpu)));
                row.col(|ui| right(ui, fmt::bytes(p.mem)));
                row.col(|ui| right(ui, p.threads.to_string()));
                row.col(|ui| right(ui, p.handles.to_string()));
                row.col(|ui| cell(ui, priority_label(p.priority)));
                row.col(|ui| cell(ui, p.arch));
                row.col(|ui| cell(ui, p.description.as_str()));
                let resp = row.response();
                if resp.clicked() {
                    new_sel = Some(p.pid);
                }
                let has_services = self.services.iter().any(|s| s.pid == p.pid && p.pid != 0);
                resp.context_menu(|ui| {
                    new_sel = Some(p.pid);
                    details_menu(ui, p, has_services, &mut acts);
                });
            });
        });
        self.det_sort = sort;
        if new_sel.is_some() {
            self.sel_pid = new_sel;
        }
        for a in acts {
            self.request(a);
        }
    }
}

fn details_menu(ui: &mut egui::Ui, p: &ProcInfo, has_services: bool, acts: &mut Vec<Action>) {
    let mut item = |ui: &mut egui::Ui, enabled: bool, label: &str, a: Action| {
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            acts.push(a);
            ui.close_menu();
        }
    };
    item(ui, true, "End task", Action::EndTask { pid: p.pid, name: p.name.clone(), critical: p.critical });
    item(ui, true, "End process tree", Action::EndTree { pid: p.pid, name: p.name.clone() });
    item(
        ui,
        p.group != Group::Windows && !p.critical,
        if p.efficiency { "Turn off efficiency mode" } else { "Efficiency mode" },
        Action::Efficiency { pids: vec![p.pid], name: p.name.clone(), on: !p.efficiency },
    );
    ui.separator();
    ui.menu_button("Set priority", |ui| {
        let cur = Priority::from_class(p.priority);
        for pr in Priority::ALL {
            if ui.radio(cur == Some(pr), pr.label()).clicked() {
                acts.push(Action::SetPriority { pid: p.pid, name: p.name.clone(), pr });
                ui.close_menu();
            }
        }
    });
    let mut item = |ui: &mut egui::Ui, enabled: bool, label: &str, a: Action| {
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            acts.push(a);
            ui.close_menu();
        }
    };
    item(ui, true, "Set affinity", Action::Affinity { pid: p.pid, name: p.name.clone() });
    ui.separator();
    item(ui, !p.exe.is_empty(), "Open file location", Action::OpenLocation(p.exe.clone()));
    item(ui, true, "Search online", Action::Search(p.name.clone()));
    item(ui, !p.exe.is_empty(), "Properties", Action::Properties(p.exe.clone()));
    item(ui, has_services, "Go to service(s)", Action::GoToServices(p.pid));
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SCol {
    Name,
    Pid,
    Desc,
    Status,
    Group,
}

impl App {
    pub fn services_page(&mut self, ui: &mut egui::Ui) {
        let q = self.search.trim().to_lowercase();
        let s = self.svc_sort;
        let filter = self.svc_pid_filter;
        let mut v: Vec<&crate::sys::Service> = self
            .services
            .iter()
            .filter(|x| filter.is_none_or(|pid| x.pid == pid))
            .filter(|x| matches(&q, &[&x.name, &x.display, &x.description, &x.group, &x.pid.to_string()]))
            .collect();
        v.sort_by(|a, b| {
            let o = match s.col {
                SCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SCol::Pid => a.pid.cmp(&b.pid),
                SCol::Desc => a.display.to_lowercase().cmp(&b.display.to_lowercase()),
                SCol::Status => a.state.label().cmp(b.state.label()),
                SCol::Group => a.group.cmp(&b.group),
            };
            s.apply(o).then_with(|| a.name.cmp(&b.name))
        });
        let sel = self.svc_sel.as_ref().and_then(|n| self.services.iter().find(|x| &x.name == n)).cloned();
        let mut acts = Vec::new();
        let mut clear_filter = false;
        page_bar(ui, "Services", |ui| {
            if ui.button("Open Services").clicked() {
                acts.push(Action::OpenServices);
            }
            let st = sel.as_ref().map(|x| x.state);
            if ui.add_enabled(st == Some(SvcState::Running), egui::Button::new("⟳ Restart")).clicked() {
                if let Some(x) = &sel {
                    acts.push(Action::SvcRestart(x.name.clone()));
                }
            }
            if ui.add_enabled(st == Some(SvcState::Running), egui::Button::new("⏹ Stop")).clicked() {
                if let Some(x) = &sel {
                    acts.push(Action::SvcStop(x.name.clone()));
                }
            }
            if ui.add_enabled(st == Some(SvcState::Stopped), egui::Button::new("⏵ Start")).clicked() {
                if let Some(x) = &sel {
                    acts.push(Action::SvcStart(x.name.clone()));
                }
            }
        });
        if let Some(pid) = filter {
            ui.horizontal(|ui| {
                ui.label(format!("Showing the services running in process {pid}."));
                if ui.link("Show all services").clicked() {
                    clear_filter = true;
                }
            });
        }
        if self.services.is_empty() {
            ui.spinner();
        }
        let mut sort = self.svc_sort;
        let mut new_sel = None;
        table(ui)
            .column(Column::initial(170.0).clip(true))
            .column(Column::initial(64.0))
            .column(Column::remainder().at_least(220.0).clip(true))
            .column(Column::initial(90.0))
            .column(Column::initial(150.0).clip(true))
            .header(26.0, |mut h| {
                h.col(|ui| header(ui, "Name", None, SCol::Name, &mut sort, false));
                h.col(|ui| header(ui, "PID", None, SCol::Pid, &mut sort, true));
                h.col(|ui| header(ui, "Description", None, SCol::Desc, &mut sort, false));
                h.col(|ui| header(ui, "Status", None, SCol::Status, &mut sort, false));
                h.col(|ui| header(ui, "Group", None, SCol::Group, &mut sort, false));
            })
            .body(|body| {
                body.rows(22.0, v.len(), |mut row| {
                    let x = v[row.index()];
                    row.set_selected(self.svc_sel.as_deref() == Some(x.name.as_str()));
                    row.col(|ui| cell(ui, x.name.as_str()));
                    row.col(|ui| right(ui, if x.pid == 0 { String::new() } else { x.pid.to_string() }));
                    row.col(|ui| {
                        let r = ui.add(egui::Label::new(x.display.as_str()).selectable(false).truncate());
                        if !x.description.is_empty() {
                            r.on_hover_text(&x.description);
                        }
                    });
                    row.col(|ui| cell(ui, x.state.label()));
                    row.col(|ui| cell(ui, x.group.as_str()));
                    let resp = row.response();
                    if resp.clicked() {
                        new_sel = Some(x.name.clone());
                    }
                    resp.context_menu(|ui| {
                        new_sel = Some(x.name.clone());
                        let mut item = |ui: &mut egui::Ui, en: bool, label: &str, a: Action| {
                            if ui.add_enabled(en, egui::Button::new(label)).clicked() {
                                acts.push(a);
                                ui.close_menu();
                            }
                        };
                        item(ui, x.state == SvcState::Stopped, "Start", Action::SvcStart(x.name.clone()));
                        item(ui, x.state == SvcState::Running, "Stop", Action::SvcStop(x.name.clone()));
                        item(ui, x.state == SvcState::Running, "Restart", Action::SvcRestart(x.name.clone()));
                        ui.separator();
                        item(ui, true, "Open Services", Action::OpenServices);
                        item(ui, true, "Search online", Action::Search(format!("{} service", x.name)));
                        item(ui, x.pid != 0, "Go to details", Action::GoToDetails(x.pid));
                    });
                });
            });
        self.svc_sort = sort;
        if new_sel.is_some() {
            self.svc_sel = new_sel;
        }
        if clear_filter {
            self.svc_pid_filter = None;
        }
        for a in acts {
            self.request(a);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StCol {
    Name,
    Publisher,
    Status,
    Location,
}

impl App {
    pub fn startup_page(&mut self, ui: &mut egui::Ui) {
        let q = self.search.trim().to_lowercase();
        let s = self.startup_sort;
        let mut idx: Vec<usize> = (0..self.startup.len())
            .filter(|&i| {
                let e = &self.startup[i];
                matches(&q, &[&e.name, &e.publisher, &e.command])
            })
            .collect();
        idx.sort_by(|&a, &b| {
            let (a, b) = (&self.startup[a], &self.startup[b]);
            let o = match s.col {
                StCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                StCol::Publisher => a.publisher.to_lowercase().cmp(&b.publisher.to_lowercase()),
                StCol::Status => a.enabled.cmp(&b.enabled),
                StCol::Location => a.location.label().cmp(b.location.label()),
            };
            s.apply(o)
        });
        let sel = self.startup_sel.filter(|&i| i < self.startup.len());
        let mut acts = Vec::new();
        let bios = self.bios_time;
        page_bar(ui, "Startup apps", |ui| {
            let en = sel.map(|i| self.startup[i].enabled);
            if ui.add_enabled(en == Some(true), egui::Button::new("Disable")).clicked() {
                acts.push(Action::StartupSet { index: sel.unwrap_or(0), enabled: false });
            }
            if ui.add_enabled(en == Some(false), egui::Button::new("Enable")).clicked() {
                acts.push(Action::StartupSet { index: sel.unwrap_or(0), enabled: true });
            }
            if let Some(b) = bios {
                ui.label(RichText::new(format!("Last BIOS time: {b:.1} seconds")).weak());
            }
        });
        if self.startup.is_empty() {
            ui.label("No startup apps found.");
        }
        let mut sort = self.startup_sort;
        let mut new_sel = None;
        table(ui)
            .column(Column::initial(220.0).clip(true))
            .column(Column::initial(170.0).clip(true))
            .column(Column::initial(80.0))
            .column(Column::initial(110.0))
            .column(Column::initial(190.0).clip(true))
            .column(Column::remainder().at_least(150.0).clip(true))
            .header(26.0, |mut h| {
                h.col(|ui| header(ui, "Name", None, StCol::Name, &mut sort, false));
                h.col(|ui| header(ui, "Publisher", None, StCol::Publisher, &mut sort, false));
                h.col(|ui| header(ui, "Status", None, StCol::Status, &mut sort, false));
                h.col(|ui| {
                    ui.label(RichText::new("Startup impact").small());
                });
                h.col(|ui| header(ui, "Location", None, StCol::Location, &mut sort, false));
                h.col(|ui| {
                    ui.label(RichText::new("Command").small());
                });
            })
            .body(|body| {
                body.rows(22.0, idx.len(), |mut row| {
                    let i = idx[row.index()];
                    let e = &self.startup[i];
                    row.set_selected(sel == Some(i));
                    row.col(|ui| cell(ui, e.name.as_str()));
                    row.col(|ui| cell(ui, e.publisher.as_str()));
                    row.col(|ui| cell(ui, if e.enabled { "Enabled" } else { "Disabled" }));
                    row.col(|ui| {
                        ui.label(RichText::new("Not measured").weak())
                            .on_hover_text("Windows measures startup impact during boot. Taskscope doesn't estimate it.");
                    });
                    row.col(|ui| cell(ui, e.location.label()));
                    row.col(|ui| cell(ui, e.command.as_str()));
                    let resp = row.response();
                    if resp.clicked() {
                        new_sel = Some(i);
                    }
                    resp.context_menu(|ui| {
                        new_sel = Some(i);
                        let mut item = |ui: &mut egui::Ui, en: bool, label: &str, a: Action| {
                            if ui.add_enabled(en, egui::Button::new(label)).clicked() {
                                acts.push(a);
                                ui.close_menu();
                            }
                        };
                        item(ui, true, if e.enabled { "Disable" } else { "Enable" }, Action::StartupSet { index: i, enabled: !e.enabled });
                        item(ui, !e.path.is_empty(), "Open file location", Action::OpenLocation(e.path.clone()));
                        item(ui, true, "Search online", Action::Search(e.name.clone()));
                        item(ui, !e.path.is_empty(), "Properties", Action::Properties(e.path.clone()));
                    });
                });
            });
        self.startup_sort = sort;
        if new_sel.is_some() {
            self.startup_sel = new_sel;
        }
        for a in acts {
            self.request(a);
        }
    }
}

impl App {
    pub fn users_page(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let sessions = self.sessions.clone();
        let me = std::env::var("USERNAME").unwrap_or_default();
        let sel = self.user_sel.and_then(|id| sessions.iter().find(|s| s.id == id)).cloned();
        let mut acts = Vec::new();
        page_bar(ui, "Users", |ui| {
            if ui.button("Manage user accounts").clicked() {
                acts.push(Action::ManageUsers);
            }
            if ui.add_enabled(sel.is_some(), egui::Button::new("Sign off")).clicked() {
                if let Some(s) = &sel {
                    acts.push(Action::Logoff { id: s.id, user: s.user.clone() });
                }
            }
            if ui.add_enabled(sel.as_ref().is_some_and(|s| s.state == "Active"), egui::Button::new("Disconnect")).clicked() {
                if let Some(s) = &sel {
                    acts.push(Action::Disconnect { id: s.id, user: s.user.clone() });
                }
            }
        });

        enum URow<'a> {
            User(&'a crate::sys::Session, [f64; 4], usize),
            Proc(&'a ProcInfo),
        }
        let mut rows = Vec::new();
        for s in &sessions {
            let mut procs: Vec<&ProcInfo> = snap.procs.iter().filter(|p| p.session == s.id && p.pid != 0).collect();
            procs.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)));
            let tot = procs.iter().fold([0.0f64; 4], |t, p| [t[0] + p.cpu as f64, t[1] + p.mem as f64, t[2] + p.disk, t[3].max(p.gpu as f64)]);
            rows.push(URow::User(s, tot, procs.len()));
            if self.user_expanded.contains(&s.id) {
                rows.extend(procs.into_iter().map(URow::Proc));
            }
        }
        let mut new_sel = None;
        let mut toggle = None;
        let mut dummy = Sort::new(0u8, false);
        table(ui)
            .striped(false)
            .column(Column::remainder().at_least(220.0).clip(true))
            .column(Column::initial(100.0))
            .column(Column::initial(72.0))
            .column(Column::initial(92.0))
            .column(Column::initial(92.0))
            .column(Column::initial(72.0))
            .header(40.0, |mut h| {
                h.col(|ui| header(ui, "User", None, 0, &mut dummy, false));
                h.col(|ui| header(ui, "Status", None, 1, &mut dummy, false));
                h.col(|ui| header(ui, "CPU", Some(&fmt::pct(snap.cpu.total)), 2, &mut dummy, true));
                h.col(|ui| header(ui, "Memory", Some(&fmt::pct(snap.mem_pct())), 3, &mut dummy, true));
                h.col(|ui| header(ui, "Disk", Some(&fmt::pct(snap.disk_pct())), 4, &mut dummy, true));
                h.col(|ui| header(ui, "GPU", Some(&fmt::pct(snap.gpu_pct())), 5, &mut dummy, true));
            })
            .body(|body| {
                body.rows(26.0, rows.len(), |mut row| match &rows[row.index()] {
                    URow::User(s, t, n) => {
                        row.set_selected(self.user_sel == Some(s.id));
                        let open = self.user_expanded.contains(&s.id);
                        row.col(|ui| {
                            if ui.small_button(if open { "⏷" } else { "⏵" }).clicked() {
                                toggle = Some(s.id);
                            }
                            let you = if s.user.eq_ignore_ascii_case(&me) { "  (you)" } else { "" };
                            cell(ui, RichText::new(format!("{}{you}  ({n})", s.user)).strong());
                            ui.label(RichText::new(&s.domain).weak().small());
                        });
                        row.col(|ui| cell(ui, s.state));
                        row.col(|ui| heat_cell(ui, t[0] as f32, fmt::pct1(t[0] as f32)));
                        row.col(|ui| heat_cell(ui, 0.0, fmt::bytes(t[1] as u64)));
                        row.col(|ui| heat_cell(ui, 0.0, fmt::rate(t[2])));
                        row.col(|ui| heat_cell(ui, t[3] as f32, fmt::pct(t[3] as f32)));
                        let r = row.response();
                        if r.clicked() {
                            new_sel = Some(s.id);
                        }
                        if r.double_clicked() {
                            toggle = Some(s.id);
                        }
                    }
                    URow::Proc(p) => {
                        row.col(|ui| {
                            ui.add_space(34.0);
                            cell(ui, p.display());
                        });
                        row.col(|ui| cell(ui, p.status()));
                        row.col(|ui| heat_cell(ui, p.cpu, fmt::pct1(p.cpu)));
                        row.col(|ui| heat_cell(ui, 0.0, fmt::bytes(p.mem)));
                        row.col(|ui| heat_cell(ui, 0.0, fmt::rate(p.disk)));
                        row.col(|ui| heat_cell(ui, p.gpu, fmt::pct(p.gpu)));
                    }
                });
            });
        if new_sel.is_some() {
            self.user_sel = new_sel;
        }
        if let Some(id) = toggle {
            if !self.user_expanded.remove(&id) {
                self.user_expanded.insert(id);
            }
        }
        for a in acts {
            self.request(a);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HCol {
    Name,
    Cpu,
}

impl App {
    pub fn app_history_page(&mut self, ui: &mut egui::Ui) {
        let mut clear = false;
        let since = fmt::date(self.history.since);
        page_bar(ui, "App history", |ui| {
            if ui.button("🗑 Delete usage history").clicked() {
                clear = true;
            }
        });
        ui.label(
            RichText::new(format!(
                "CPU time used since {since}, recorded by Taskscope while it was running. {}",
                if self.settings.history_all { "Showing all processes." } else { "Showing apps (change in Settings)." }
            ))
            .weak(),
        );
        let q = self.search.trim().to_lowercase();
        let s = self.hist_sort;
        let mut v: Vec<(&String, &crate::settings::Usage)> = self
            .history
            .apps
            .iter()
            .filter(|(k, u)| (self.settings.history_all || u.is_app) && matches(&q, &[k.as_str(), &u.exe]))
            .collect();
        v.sort_by(|a, b| {
            let o = match s.col {
                HCol::Name => a.0.to_lowercase().cmp(&b.0.to_lowercase()),
                HCol::Cpu => a.1.cpu_secs.partial_cmp(&b.1.cpu_secs).unwrap_or(Ordering::Equal),
            };
            s.apply(o)
        });
        let mut sort = self.hist_sort;
        table(ui)
            .sense(Sense::hover())
            .column(Column::initial(300.0).clip(true))
            .column(Column::initial(110.0))
            .column(Column::remainder().clip(true))
            .header(26.0, |mut h| {
                h.col(|ui| header(ui, "Name", None, HCol::Name, &mut sort, false));
                h.col(|ui| header(ui, "CPU time", None, HCol::Cpu, &mut sort, true));
                h.col(|ui| {
                    ui.label(RichText::new("Location").small());
                });
            })
            .body(|body| {
                body.rows(22.0, v.len(), |mut row| {
                    let (k, u) = v[row.index()];
                    row.col(|ui| cell(ui, k.as_str()));
                    row.col(|ui| right(ui, fmt::cpu_time(u.cpu_secs)));
                    row.col(|ui| cell(ui, RichText::new(&u.exe).weak()));
                });
            });
        self.hist_sort = sort;
        if clear {
            self.history.clear();
            self.info("Usage history deleted");
        }
    }
}
