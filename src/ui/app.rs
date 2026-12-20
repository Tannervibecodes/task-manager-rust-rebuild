use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, Key, Layout, RichText, Vec2};

use crate::collector::{self, Shared};
use crate::model::{Group, Snapshot};
use crate::settings::{History, Page, Settings, Speed, Theme};
use crate::sys::{self, Service, Session, StartupEntry};
use crate::ui::performance::PerfSel;
use crate::ui::processes::PCol;
use crate::ui::tables::{DCol, HCol, SCol, StCol};
use crate::ui::theme::{self, Palette};
use crate::ui::{Sort, fmt};
use crate::win::{self, Priority};

#[derive(Clone, Debug)]
pub enum Action {
    EndTask { pid: u32, name: String, critical: bool },
    EndTree { pid: u32, name: String },
    EndApp { pid: u32, name: String },
    SetPriority { pid: u32, name: String, pr: Priority },
    Efficiency { pids: Vec<u32>, name: String, on: bool },
    Affinity { pid: u32, name: String },
    SwitchTo(isize),
    OpenLocation(String),
    Properties(String),
    Search(String),
    GoToDetails(u32),
    GoToServices(u32),
    SvcStart(String),
    SvcStop(String),
    SvcRestart(String),
    OpenServices,
    StartupSet { index: usize, enabled: bool },
    Disconnect { id: u32, user: String },
    Logoff { id: u32, user: String },
    RunDialog,
    ResourceMonitor,
    ManageUsers,
    CopyText(String),
}

pub struct Confirm {
    pub title: String,
    pub body: String,
    pub ok: String,
    pub action: Action,
    pub dangerous: bool,
}

pub struct RunDialog {
    pub cmd: String,
    pub admin: bool,
    pub error: Option<String>,
    pub focus: bool,
}

pub struct AffinityDialog {
    pub pid: u32,
    pub name: String,
    pub checks: Vec<bool>,
}

pub struct App {
    pub shared: Arc<Shared>,
    pub snap: Arc<Snapshot>,
    pub last_tick: u64,
    pub settings: Settings,
    saved: Settings,
    pub history: History,
    history_saved: Instant,
    pub page: Page,
    pub search: String,
    pub elevated: bool,
    status: Option<(String, bool, Instant)>,
    pub dark: bool,
    pub proc_sort: Sort<PCol>,
    pub expanded: HashSet<u32>,
    pub collapsed_groups: HashSet<Group>,
    pub sel_pid: Option<u32>,
    pub scroll_to_sel: bool,
    pub det_sort: Sort<DCol>,
    pub perf_sel: PerfSel,
    pub summary_view: bool,
    pub services: Vec<Service>,
    svc_cache: Arc<Mutex<HashMap<String, (String, String)>>>,
    svc_rx: Option<Receiver<Result<Vec<Service>, String>>>,
    svc_loaded: Option<Instant>,
    pub svc_sel: Option<String>,
    pub svc_sort: Sort<SCol>,
    pub svc_pid_filter: Option<u32>,
    pub startup: Vec<StartupEntry>,
    pub startup_loaded: bool,
    pub startup_sel: Option<usize>,
    pub startup_sort: Sort<StCol>,
    pub bios_time: Option<f32>,
    pub sessions: Vec<Session>,
    sessions_loaded: Option<Instant>,
    pub user_sel: Option<u32>,
    pub user_expanded: HashSet<u32>,
    pub hist_sort: Sort<HCol>,
    pub run: Option<RunDialog>,
    pub confirm: Option<Confirm>,
    pub affinity: Option<AffinityDialog>,
    pub pending: Vec<Action>,
    bg_tx: Sender<(String, bool)>,
    bg_rx: Receiver<(String, bool)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> App {
        let settings = Settings::load();
        let shared = collector::spawn(cc.egui_ctx.clone(), settings.speed.ms());
        let (bg_tx, bg_rx) = channel();
        let dark = match settings.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => !sys::system_prefers_light(),
        };
        theme::apply_visuals(&cc.egui_ctx, dark);
        if settings.always_on_top {
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        }
        App {
            shared,
            snap: Arc::new(Snapshot::default()),
            last_tick: 0,
            page: settings.start_page,
            saved: settings.clone(),
            settings,
            history: History::load(),
            history_saved: Instant::now(),
            search: String::new(),
            elevated: win::is_elevated(),
            status: None,
            dark,
            proc_sort: Sort::new(PCol::Name, false),
            expanded: HashSet::new(),
            collapsed_groups: HashSet::new(),
            sel_pid: None,
            scroll_to_sel: false,
            det_sort: Sort::new(DCol::Name, false),
            perf_sel: PerfSel::Cpu,
            summary_view: false,
            services: Vec::new(),
            svc_cache: Arc::new(Mutex::new(HashMap::new())),
            svc_rx: None,
            svc_loaded: None,
            svc_sel: None,
            svc_sort: Sort::new(SCol::Name, false),
            svc_pid_filter: None,
            startup: Vec::new(),
            startup_loaded: false,
            startup_sel: None,
            startup_sort: Sort::new(StCol::Name, false),
            bios_time: sys::last_bios_time(),
            sessions: Vec::new(),
            sessions_loaded: None,
            user_sel: None,
            user_expanded: HashSet::new(),
            hist_sort: Sort::new(HCol::Cpu, true),
            run: None,
            confirm: None,
            affinity: None,
            pending: Vec::new(),
            bg_tx,
            bg_rx,
        }
    }

    pub fn info(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), false, Instant::now()));
    }
    pub fn error(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), true, Instant::now()));
    }
    fn report(&mut self, r: Result<(), String>, ok: impl Into<String>) {
        match r {
            Ok(()) => self.info(ok),
            Err(e) => self.error(e),
        }
    }

    pub fn go(&mut self, page: Page) {
        self.page = page;
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        while let Ok((msg, err)) = self.bg_rx.try_recv() {
            self.status = Some((msg, err, Instant::now()));
            self.svc_loaded = None;
        }
        if let Some(rx) = &self.svc_rx
            && let Ok(r) = rx.try_recv()
        {
            self.svc_rx = None;
            match r {
                Ok(v) => self.services = v,
                Err(e) => self.error(e),
            }
        }
        let services_needed = matches!(self.page, Page::Services | Page::Details | Page::Processes);
        let stale = self.svc_loaded.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
        if services_needed && stale && self.svc_rx.is_none() {
            let (tx, rx) = channel();
            let cache = self.svc_cache.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let r = match cache.lock() {
                    Ok(mut c) => sys::list_services(&mut c),
                    Err(_) => Err("service cache poisoned".into()),
                };
                let _ = tx.send(r);
                ctx.request_repaint();
            });
            self.svc_rx = Some(rx);
            self.svc_loaded = Some(Instant::now());
        }
        if self.page == Page::Users && self.sessions_loaded.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            self.sessions = sys::list_sessions();
            self.sessions_loaded = Some(Instant::now());
        }
        if self.page == Page::Startup && !self.startup_loaded {
            self.startup = sys::list_startup();
            self.startup_loaded = true;
        }
    }

    fn on_new_snapshot(&mut self) {
        let snap = self.shared.latest();
        if snap.tick == self.last_tick {
            return;
        }
        self.last_tick = snap.tick;
        let ncpu = snap.cpu.per_core.len().max(1) as f64;
        for p in &snap.procs {
            let secs = p.cpu as f64 / 100.0 * ncpu * snap.dt as f64;
            self.history.add(p.display(), &p.exe, secs, p.group == crate::model::Group::App);
        }
        if self.history_saved.elapsed() > Duration::from_secs(60) {
            self.history.save();
            self.history_saved = Instant::now();
        }
        self.snap = snap;
    }

    pub fn request(&mut self, a: Action) {
        let confirm = match &a {
            Action::EndTask { name, critical: true, .. } => Some(Confirm {
                title: format!("End {name}?"),
                body: "This is a critical Windows process. Ending it can make Windows unusable or shut it down, and unsaved work will be lost.".into(),
                ok: "End process".into(),
                action: a.clone(),
                dangerous: true,
            }),
            Action::EndTree { name, .. } => Some(Confirm {
                title: format!("End the process tree of {name}?"),
                body: "This ends the process and every process it started. Unsaved work in any of them will be lost.".into(),
                ok: "End process tree".into(),
                action: a.clone(),
                dangerous: true,
            }),
            Action::SetPriority { name, pr, .. } => Some(Confirm {
                title: format!("Change the priority of {name}?"),
                body: format!(
                    "Set it to {}? Changing the priority of some processes can make the system unstable.",
                    pr.label().to_lowercase()
                ),
                ok: "Change priority".into(),
                action: a.clone(),
                dangerous: *pr == Priority::Realtime,
            }),
            Action::Efficiency { name, on: true, .. } if self.settings.confirm_efficiency => Some(Confirm {
                title: format!("Turn on efficiency mode for {name}?"),
                body: "Windows will give this process lower priority and run it more power-efficiently. It may become slower or less responsive.".into(),
                ok: "Turn on".into(),
                action: a.clone(),
                dangerous: false,
            }),
            Action::Logoff { user, .. } => Some(Confirm {
                title: format!("Sign off {user}?"),
                body: "Unsaved work in this user's apps will be lost.".into(),
                ok: "Sign off".into(),
                action: a.clone(),
                dangerous: true,
            }),
            Action::Disconnect { user, .. } => Some(Confirm {
                title: format!("Disconnect {user}?"),
                body: "Their session keeps running and they can sign back in to it.".into(),
                ok: "Disconnect".into(),
                action: a.clone(),
                dangerous: false,
            }),
            _ => None,
        };
        match confirm {
            Some(c) => self.confirm = Some(c),
            None => self.pending.push(a),
        }
    }

    fn perform(&mut self, ctx: &egui::Context, a: Action) {
        match a {
            Action::EndTask { pid, name, .. } => {
                if !self.pid_still(pid, &name) {
                    return;
                }
                let r = win::terminate(pid);
                self.report(r, format!("Ended {name}"));
                self.shared.refresh_now.store(true, Ordering::Relaxed);
            }
            Action::EndTree { pid, name } | Action::EndApp { pid, name } => {
                let mut order = self.descendants(pid);
                order.reverse();
                let mut failed = 0;
                for p in order {
                    if win::terminate(p).is_err() {
                        failed += 1;
                    }
                }
                let r = win::terminate(pid);
                match r {
                    Ok(()) if failed == 0 => self.info(format!("Ended {name} and its child processes")),
                    Ok(()) => self.error(format!("Ended {name}; {failed} child process(es) could not be ended")),
                    Err(e) => self.error(e),
                }
                self.shared.refresh_now.store(true, Ordering::Relaxed);
            }
            Action::SetPriority { pid, name, pr } => {
                let r = win::set_priority(pid, pr);
                self.report(r, format!("{name} priority set to {}", pr.label().to_lowercase()));
            }
            Action::Efficiency { pids, name, on } => {
                let r = pids.iter().map(|p| win::set_efficiency(*p, on)).find(|r| r.is_err()).unwrap_or(Ok(()));
                self.report(r, format!("Efficiency mode {} for {name}", if on { "on" } else { "off" }));
                self.shared.refresh_now.store(true, Ordering::Relaxed);
            }
            Action::Affinity { pid, name } => match win::affinity(pid) {
                Ok((mask, sysmask)) => {
                    let n = self.snap.cpu.per_core.len().clamp(1, 64);
                    let checks = (0..n).map(|i| mask & (1 << i) != 0 && sysmask & (1 << i) != 0).collect();
                    self.affinity = Some(AffinityDialog { pid, name, checks });
                }
                Err(e) => self.error(e),
            },
            Action::SwitchTo(hwnd) => {
                win::switch_to(hwnd);
                if self.settings.minimize_on_use {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
            Action::OpenLocation(p) => {
                let r = win::open_location(&p);
                self.report(r, "Opened file location");
            }
            Action::Properties(p) => {
                let r = win::properties(&p);
                if let Err(e) = r {
                    self.error(e);
                }
            }
            Action::Search(t) => {
                let r = win::search_online(&t);
                if let Err(e) = r {
                    self.error(e);
                }
            }
            Action::GoToDetails(pid) => {
                self.sel_pid = Some(pid);
                self.scroll_to_sel = true;
                self.search.clear();
                self.go(Page::Details);
            }
            Action::GoToServices(pid) => {
                self.svc_pid_filter = Some(pid);
                self.search.clear();
                self.go(Page::Services);
            }
            Action::SvcStart(n) => self.bg(format!("Started {n}"), move || sys::start_service(&n)),
            Action::SvcStop(n) => self.bg(format!("Stopped {n}"), move || sys::stop_service(&n)),
            Action::SvcRestart(n) => {
                self.info(format!("Restarting {n}…"));
                self.bg(format!("Restarted {n}"), move || sys::restart_service(&n))
            }
            Action::OpenServices => {
                let r = win::open_url_or_file("services.msc");
                if let Err(e) = r {
                    self.error(e);
                }
            }
            Action::StartupSet { index, enabled } => {
                if let Some(e) = self.startup.get(index).cloned() {
                    let r = sys::set_startup_enabled(&e, enabled);
                    self.report(r, format!("{} {}", e.name, if enabled { "enabled" } else { "disabled" }));
                    self.startup = sys::list_startup();
                }
            }
            Action::Disconnect { id, user } => {
                let r = sys::disconnect_session(id);
                self.report(r, format!("Disconnected {user}"));
                self.sessions_loaded = None;
            }
            Action::Logoff { id, user } => {
                let r = sys::logoff_session(id);
                self.report(r, format!("Signed off {user}"));
                self.sessions_loaded = None;
            }
            Action::RunDialog => self.run = Some(RunDialog { cmd: String::new(), admin: false, error: None, focus: true }),
            Action::ResourceMonitor => {
                let r = win::run("resmon.exe", false);
                if let Err(e) = r {
                    self.error(e);
                }
            }
            Action::ManageUsers => {
                let r = win::open_url_or_file("ms-settings:otherusers");
                if let Err(e) = r {
                    self.error(e);
                }
            }
            Action::CopyText(t) => {
                ctx.copy_text(t);
                self.info("Copied to the clipboard");
            }
        }
    }

    fn bg(&mut self, ok: String, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let _ = match f() {
                Ok(()) => tx.send((ok, false)),
                Err(e) => tx.send((e, true)),
            };
        });
    }

    fn pid_still(&mut self, pid: u32, name: &str) -> bool {
        let ok = self.snap.procs.iter().any(|p| p.pid == pid && (p.display() == name || p.name == name));
        if !ok {
            self.error(format!("{name} has already exited"));
        }
        ok
    }

    pub fn descendants(&self, pid: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut stack = vec![pid];
        let mut seen = HashSet::from([pid]);
        while let Some(p) = stack.pop() {
            for c in self.snap.procs.iter().filter(|x| x.ppid == p && x.pid != 0) {
                if seen.insert(c.pid) {
                    out.push(c.pid);
                    stack.push(c.pid);
                }
            }
        }
        out
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top").exact_height(44.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                if ui.button(RichText::new("☰").size(16.0)).on_hover_text("Expand or collapse the navigation").clicked() {
                    self.settings.nav_collapsed = !self.settings.nav_collapsed;
                }
                ui.label(RichText::new("Taskscope").strong().size(16.0).color(Palette::ACCENT));
                if self.elevated {
                    ui.label(RichText::new("Administrator").small().color(Palette::NET));
                }
                let w = (ui.available_width() * 0.45).clamp(200.0, 460.0);
                ui.add_space((ui.available_width() - w) / 2.0 - 60.0);
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.search).hint_text("🔍 Type a name, publisher or PID to search").desired_width(w),
                );
                if ui.input(|i| i.modifiers.ctrl && i.key_pressed(Key::F)) {
                    r.request_focus();
                }
                if !self.search.is_empty() && ui.small_button("✖").on_hover_text("Clear search").clicked() {
                    self.search.clear();
                }
            });
        });
    }

    fn nav(&mut self, ctx: &egui::Context) {
        let collapsed = self.settings.nav_collapsed;
        egui::SidePanel::left("nav").resizable(false).exact_width(if collapsed { 52.0 } else { 190.0 }).show(ctx, |ui| {
            ui.add_space(6.0);
            let item = |ui: &mut egui::Ui, page: Page, current: Page| -> bool {
                let text = if collapsed { page.icon().to_string() } else { format!("{}   {}", page.icon(), page.label()) };
                let r =
                    ui.add_sized([ui.available_width(), 34.0], egui::SelectableLabel::new(page == current, RichText::new(text).size(14.0)));
                let r = if collapsed { r.on_hover_text(page.label()) } else { r };
                r.clicked()
            };
            for p in Page::NAV {
                if item(ui, p, self.page) {
                    self.go(p);
                }
            }
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.add_space(6.0);
                if item(ui, Page::Settings, self.page) {
                    self.go(Page::Settings);
                }
            });
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").exact_height(26.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                let s = &self.snap;
                ui.label(
                    RichText::new(format!(
                        "Processes: {}   CPU: {}   Memory: {}   {}",
                        s.procs.len(),
                        fmt::pct(s.cpu.total),
                        fmt::pct(s.mem_pct()),
                        if self.settings.speed == Speed::Paused { "Updates paused (F5 to refresh)" } else { "" }
                    ))
                    .small(),
                );
                if let Some((msg, err, t)) = &self.status
                    && t.elapsed() < Duration::from_secs(10)
                {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let c = if *err { Palette::DANGER } else { ui.visuals().text_color() };
                        ui.add(egui::Label::new(RichText::new(msg).small().color(c)).truncate());
                    });
                }
            });
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(c) = &self.confirm {
            let mut close = false;
            let mut go = false;
            egui::Window::new(c.title.as_str())
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(380.0)
                .show(ctx, |ui| {
                    ui.label(&c.body);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let ok = egui::Button::new(RichText::new(&c.ok).color(egui::Color32::WHITE)).fill(if c.dangerous {
                            Palette::DANGER
                        } else {
                            Palette::ACCENT
                        });
                        if ui.add(ok).clicked() {
                            go = true;
                        }
                        if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                            close = true;
                        }
                    });
                });
            if go {
                if let Some(c) = self.confirm.take() {
                    self.pending.push(c.action);
                }
            } else if close {
                self.confirm = None;
            }
        }

        if let Some(d) = &mut self.run {
            let mut close = false;
            let mut submit = false;
            egui::Window::new("Create new task")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(420.0)
                .show(ctx, |ui| {
                    ui.label("Type the name of a program, folder, document or internet resource, and Windows will open it for you.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Open:");
                        let r = ui.add(egui::TextEdit::singleline(&mut d.cmd).desired_width(260.0));
                        if d.focus {
                            r.request_focus();
                            d.focus = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            submit = true;
                        }
                        if ui.button("Browse…").clicked()
                            && let Some(f) = win::browse_for_program()
                        {
                            d.cmd = if f.contains(' ') { format!("\"{f}\"") } else { f };
                        }
                    });
                    ui.checkbox(&mut d.admin, "Create this task with administrative privileges");
                    if let Some(e) = &d.error {
                        ui.colored_label(Palette::DANGER, e);
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            submit = true;
                        }
                        if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                            close = true;
                        }
                    });
                });
            if submit {
                match win::run(&d.cmd, d.admin) {
                    Ok(()) => {
                        let c = d.cmd.clone();
                        self.run = None;
                        self.info(format!("Started {c}"));
                    }
                    Err(e) => d.error = Some(e),
                }
            } else if close {
                self.run = None;
            }
        }

        if let Some(d) = &mut self.affinity {
            let mut close = false;
            let mut apply = false;
            egui::Window::new(format!("Processor affinity: {}", d.name))
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label("Which processors are allowed to run this process?");
                    let mut all = d.checks.iter().all(|c| *c);
                    if ui.checkbox(&mut all, "<All processors>").changed() {
                        d.checks.iter_mut().for_each(|c| *c = all);
                    }
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        egui::Grid::new("aff").num_columns(4).show(ui, |ui| {
                            for (i, c) in d.checks.iter_mut().enumerate() {
                                ui.checkbox(c, format!("CPU {i}"));
                                if i % 4 == 3 {
                                    ui.end_row();
                                }
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            apply = true;
                        }
                        if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                            close = true;
                        }
                    });
                });
            if apply {
                let mask = d.checks.iter().enumerate().fold(0usize, |m, (i, c)| if *c { m | (1 << i) } else { m });
                let (pid, name) = (d.pid, d.name.clone());
                match win::set_affinity(pid, mask) {
                    Ok(()) => {
                        self.affinity = None;
                        self.info(format!("Affinity set for {name}"));
                    }
                    Err(e) => self.error(e),
                }
            } else if close {
                self.affinity = None;
            }
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        ui.heading("Settings");
        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            let section = |ui: &mut egui::Ui, t: &str| {
                ui.add_space(10.0);
                ui.label(RichText::new(t).strong().size(15.0));
                ui.add_space(2.0);
            };
            section(ui, "Appearance");
            ui.horizontal(|ui| {
                ui.label("App theme");
                ui.selectable_value(&mut self.settings.theme, Theme::System, "Use system setting");
                ui.selectable_value(&mut self.settings.theme, Theme::Light, "Light");
                ui.selectable_value(&mut self.settings.theme, Theme::Dark, "Dark");
            });
            ui.horizontal(|ui| {
                ui.label("Default start page");
                egui::ComboBox::from_id_salt("startpage").selected_text(self.settings.start_page.label()).show_ui(ui, |ui| {
                    for p in Page::NAV {
                        ui.selectable_value(&mut self.settings.start_page, p, p.label());
                    }
                });
            });

            section(ui, "Real-time update speed");
            for s in Speed::ALL {
                ui.radio_value(&mut self.settings.speed, s, s.label());
            }

            section(ui, "Window management");
            ui.checkbox(&mut self.settings.always_on_top, "Always on top");
            ui.checkbox(&mut self.settings.minimize_on_use, "Minimize when I use \"Switch to\"");

            section(ui, "Other options");
            ui.checkbox(&mut self.settings.confirm_efficiency, "Ask me before turning on efficiency mode");
            ui.checkbox(&mut self.settings.history_all, "Show history for all processes in App history");

            section(ui, "Permissions");
            if self.elevated {
                ui.label("Taskscope is running as administrator.");
            } else {
                ui.label("Some actions (other users' processes, services, machine-wide startup entries) need administrator rights.");
                if ui.button("Restart as administrator").clicked()
                    && let Err(e) = win::restart_as_admin()
                {
                    self.error(e);
                }
            }

            section(ui, "About");
            ui.label(format!("Taskscope {}: a process and performance monitor for Windows, written in Rust.", env!("CARGO_PKG_VERSION")));
            ui.hyperlink_to("Source code and releases", "https://github.com/Tannervibecodes/task-manager-rust-rebuild");
            ui.label(format!(
                "Settings are stored in {}",
                crate::settings::data_dir().map(|d| d.display().to_string()).unwrap_or_default()
            ));
        });
    }

    fn apply_settings(&mut self, ctx: &egui::Context) {
        if self.settings == self.saved {
            return;
        }
        if self.settings.theme != self.saved.theme {
            self.dark = match self.settings.theme {
                Theme::Dark => true,
                Theme::Light => false,
                Theme::System => !sys::system_prefers_light(),
            };
            theme::apply_visuals(ctx, self.dark);
        }
        if self.settings.speed != self.saved.speed {
            self.shared.interval_ms.store(self.settings.speed.ms(), Ordering::Relaxed);
        }
        if self.settings.always_on_top != self.saved.always_on_top {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.settings.always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
        }
        self.settings.save();
        self.saved = self.settings.clone();
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let (f5, del) = ctx.input(|i| (i.key_pressed(Key::F5), i.key_pressed(Key::Delete)));
        if f5 {
            self.shared.refresh_now.store(true, Ordering::Relaxed);
            self.svc_loaded = None;
            self.sessions_loaded = None;
            self.startup_loaded = false;
        }
        let typing = ctx.wants_keyboard_input();
        if del
            && !typing
            && matches!(self.page, Page::Processes | Page::Details)
            && let Some(p) = self.sel_pid.and_then(|pid| self.snap.procs.iter().find(|p| p.pid == pid))
        {
            let a = Action::EndTask { pid: p.pid, name: p.display().to_string(), critical: p.critical };
            self.request(a);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.on_new_snapshot();
        self.poll_background(ctx);
        self.shortcuts(ctx);

        self.top_bar(ctx);
        self.nav(ctx);
        self.status_bar(ctx);
        egui::CentralPanel::default().show(ctx, |ui| match self.page {
            Page::Processes => self.processes_page(ui),
            Page::Performance => self.performance_page(ui),
            Page::AppHistory => self.app_history_page(ui),
            Page::Startup => self.startup_page(ui),
            Page::Users => self.users_page(ui),
            Page::Details => self.details_page(ui),
            Page::Services => self.services_page(ui),
            Page::Settings => self.settings_page(ui),
        });
        self.dialogs(ctx);

        for a in std::mem::take(&mut self.pending) {
            self.perform(ctx, a);
        }
        self.apply_settings(ctx);
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.history.save();
        self.settings.save();
    }
}
