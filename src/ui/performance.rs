use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Vec2};

use crate::model::{Hist, Snapshot};
use crate::ui::app::{Action, App};
use crate::ui::fmt;
use crate::ui::theme::{Palette, graph, nice_max, stacked_bar};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PerfSel {
    Cpu,
    Mem,
    Disk(usize),
    Net(usize),
    Gpu(usize),
}

struct Entry {
    sel: PerfSel,
    title: String,
    sub: String,
    hist: Hist,
    max: f32,
    color: Color32,
}

fn entries(s: &Snapshot) -> Vec<Entry> {
    let mut v = vec![
        Entry {
            sel: PerfSel::Cpu,
            title: "CPU".into(),
            sub: format!("{}  {}", fmt::pct(s.cpu.total), fmt::ghz(s.cpu.speed_ghz)),
            hist: s.cpu.hist.clone(),
            max: 100.0,
            color: Palette::CPU,
        },
        Entry {
            sel: PerfSel::Mem,
            title: "Memory".into(),
            sub: format!("{}/{} ({})", fmt::bytes(s.mem.in_use), fmt::bytes(s.mem.raw.total), fmt::pct(s.mem_pct())),
            hist: s.mem.hist.clone(),
            max: 100.0,
            color: Palette::MEM,
        },
    ];
    for (i, d) in s.disks.iter().enumerate() {
        v.push(Entry {
            sel: PerfSel::Disk(i),
            title: d.title(),
            sub: format!("{}{}", if d.kind.is_empty() { String::new() } else { format!("{}  ", d.kind) }, fmt::pct(d.active)),
            hist: d.hist.clone(),
            max: 100.0,
            color: Palette::DISK,
        });
    }
    for (i, n) in s.nets.iter().enumerate() {
        let peak = n.shist.max().max(n.rhist.max());
        v.push(Entry {
            sel: PerfSel::Net(i),
            title: n.name.clone(),
            sub: format!("S: {}  R: {}", fmt::bits(n.send), fmt::bits(n.recv)),
            hist: n.rhist.clone(),
            max: nice_max(peak),
            color: Palette::NET,
        });
    }
    for (i, g) in s.gpus.iter().enumerate() {
        v.push(Entry {
            sel: PerfSel::Gpu(i),
            title: format!("GPU {}", g.index),
            sub: format!("{}  {}", g.name, fmt::pct(g.util)),
            hist: g.hist.clone(),
            max: 100.0,
            color: Palette::GPU,
        });
    }
    v
}

impl App {
    pub fn performance_page(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let list = entries(&snap);
        if !list.iter().any(|e| e.sel == self.perf_sel) {
            self.perf_sel = PerfSel::Cpu;
        }
        let mut acts = Vec::new();

        ui.horizontal(|ui| {
            ui.heading("Performance");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("⋯", |ui| {
                    if ui.button("Copy").clicked() {
                        acts.push(Action::CopyText(summary_text(&snap, self.perf_sel)));
                        ui.close_menu();
                    }
                    if ui.button(if self.summary_view { "Leave summary view" } else { "Summary view" }).clicked() {
                        self.summary_view = !self.summary_view;
                        ui.close_menu();
                    }
                    if ui.button("Open Resource Monitor").clicked() {
                        acts.push(Action::ResourceMonitor);
                        ui.close_menu();
                    }
                });
                if ui.button("➕ Run new task").clicked() {
                    acts.push(Action::RunDialog);
                }
            });
        });
        ui.separator();

        if self.summary_view {
            if let Some(e) = list.iter().find(|e| e.sel == self.perf_sel) {
                ui.label(RichText::new(format!("{}   {}", e.title, e.sub)).strong());
                let size = ui.available_size();
                if graph(ui, size, &[(&e.hist, e.color)], e.max, true).on_hover_text("Double-click to leave summary view").double_clicked()
                {
                    self.summary_view = false;
                }
            }
            for a in acts {
                self.request(a);
            }
            return;
        }

        egui::SidePanel::left("perf_list").resizable(false).exact_width(250.0).show_inside(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                for e in &list {
                    let selected = e.sel == self.perf_sel;
                    let fill = if selected { ui.visuals().selection.bg_fill } else { Color32::TRANSPARENT };
                    let r = egui::Frame::none().fill(fill).rounding(6.0).inner_margin(6.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            graph(ui, Vec2::new(64.0, 44.0), &[(&e.hist, e.color)], e.max, false);
                            ui.vertical(|ui| {
                                ui.add(egui::Label::new(RichText::new(&e.title).strong()).truncate());
                                ui.add(egui::Label::new(RichText::new(&e.sub).small()).truncate());
                            });
                        });
                    });
                    if ui.interact(r.response.rect, ui.id().with(e.title.as_str()), Sense::click()).clicked() {
                        self.perf_sel = e.sel;
                    }
                }
            });
        });

        egui::CentralPanel::default().show_inside(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.perf_sel {
                PerfSel::Cpu => self.cpu_detail(ui, &snap),
                PerfSel::Mem => mem_detail(ui, &snap),
                PerfSel::Disk(i) => disk_detail(ui, &snap, i),
                PerfSel::Net(i) => net_detail(ui, &snap, i),
                PerfSel::Gpu(i) => gpu_detail(ui, &snap, i),
            });
        });

        for a in acts {
            self.request(a);
        }
    }

    fn cpu_detail(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        title(ui, "CPU", &s.cpu_static.name);
        ui.horizontal(|ui| {
            caption(
                ui,
                if self.settings.per_core { "% Utilization per logical processor, 60 seconds" } else { "% Utilization over 60 seconds" },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.settings.per_core { "Overall view" } else { "Logical processors view" };
                if ui.small_button(label).clicked() {
                    self.settings.per_core = !self.settings.per_core;
                }
            });
        });
        let w = ui.available_width();
        let h = (ui.available_height() * 0.55).clamp(160.0, 420.0);
        if self.settings.per_core && !s.cpu.core_hist.is_empty() {
            let n = s.cpu.core_hist.len();
            let cols = (n as f32).sqrt().ceil() as usize;
            let rows = n.div_ceil(cols);
            let gap = 4.0;
            let cw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
            let ch = ((h - gap * (rows as f32 - 1.0)) / rows as f32).max(28.0);
            egui::Grid::new("cores").spacing([gap, gap]).show(ui, |ui| {
                for (i, hist) in s.cpu.core_hist.iter().enumerate() {
                    graph(ui, Vec2::new(cw, ch), &[(hist, Palette::CPU)], 100.0, false)
                        .on_hover_text(format!("CPU {i}: {}", fmt::pct(s.cpu.per_core.get(i).copied().unwrap_or(0.0))));
                    if i % cols == cols - 1 {
                        ui.end_row();
                    }
                }
            });
        } else {
            graph(ui, Vec2::new(w, h), &[(&s.cpu.hist, Palette::CPU)], 100.0, true);
        }
        ui.add_space(10.0);
        let st = &s.cpu_static;
        stats(
            ui,
            &[
                ("Utilization", fmt::pct(s.cpu.total)),
                ("Speed", fmt::ghz(s.cpu.speed_ghz)),
                ("Processes", s.mem.raw.processes.to_string()),
                ("Threads", s.mem.raw.threads.to_string()),
                ("Handles", s.mem.raw.handles.to_string()),
                ("Up time", fmt::uptime(s.cpu.uptime_s)),
            ],
            &[
                ("Base speed", fmt::ghz(st.base_mhz as f32 / 1000.0)),
                ("Sockets", st.sockets.to_string()),
                ("Cores", st.cores.to_string()),
                ("Logical processors", st.logical.to_string()),
                ("Virtualization", if st.virtualization { "Enabled".into() } else { "Disabled".into() }),
                ("L1 cache", fmt::bytes(st.l1)),
                ("L2 cache", fmt::bytes(st.l2)),
                ("L3 cache", fmt::bytes(st.l3)),
            ],
        );
    }
}

fn title(ui: &mut egui::Ui, t: &str, device: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t).size(26.0).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(device).size(15.0)).truncate());
        });
    });
}

fn caption(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).small().weak());
}

fn stats(ui: &mut egui::Ui, big: &[(&str, String)], facts: &[(&str, String)]) {
    ui.horizontal_top(|ui| {
        let half = ui.available_width() * 0.55;
        ui.allocate_ui(Vec2::new(half, 0.0), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 28.0;
                for (k, v) in big {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(*k).small().weak());
                        ui.label(RichText::new(v).size(20.0));
                    });
                }
            });
        });
        egui::Grid::new(ui.id().with("facts")).num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
            for (k, v) in facts {
                ui.label(RichText::new(*k).weak());
                ui.label(v);
                ui.end_row();
            }
        });
    });
}

fn mem_detail(ui: &mut egui::Ui, s: &Snapshot) {
    let m = &s.mem;
    title(ui, "Memory", &format!("{} total", fmt::bytes(m.raw.total)));
    caption(ui, "Memory usage over 60 seconds");
    let w = ui.available_width();
    let h = (ui.available_height() * 0.45).clamp(140.0, 360.0);
    graph(ui, Vec2::new(w, h), &[(&m.hist, Palette::MEM)], 100.0, true);
    ui.add_space(8.0);
    caption(ui, "Memory composition");
    let in_use = m.in_use.saturating_sub(m.modified.unwrap_or(0));
    let mut parts = vec![(in_use as f32, Palette::MEM.gamma_multiply(0.75), format!("In use: {}", fmt::bytes(in_use)))];
    if let Some(md) = m.modified {
        parts.push((
            md as f32,
            Palette::MEM.gamma_multiply(0.45),
            format!("Modified: {} (must be written to disk before reuse)", fmt::bytes(md)),
        ));
    }
    if let Some(sb) = m.standby {
        parts.push((sb as f32, Palette::MEM.gamma_multiply(0.22), format!("Standby: {} (cached data, freed on demand)", fmt::bytes(sb))));
    }
    if let Some(f) = m.free {
        parts.push((f as f32, Color32::TRANSPARENT, format!("Free: {}", fmt::bytes(f))));
    }
    stacked_bar(ui, w, &parts);
    ui.add_space(10.0);
    stats(
        ui,
        &[
            ("In use", fmt::bytes(m.in_use)),
            ("Available", fmt::bytes(m.raw.avail)),
            ("Committed", format!("{}/{}", fmt::bytes(m.raw.commit), fmt::bytes(m.raw.commit_limit))),
            ("Cached", fmt::bytes(m.standby.unwrap_or(m.raw.cached))),
            ("Paged pool", fmt::bytes(m.raw.paged)),
            ("Non-paged pool", fmt::bytes(m.raw.nonpaged)),
        ],
        &[
            ("Total", fmt::bytes(m.raw.total)),
            ("Modified", m.modified.map(fmt::bytes).unwrap_or_else(|| "—".into())),
            ("Free", m.free.map(fmt::bytes).unwrap_or_else(|| "—".into())),
        ],
    );
}

fn disk_detail(ui: &mut egui::Ui, s: &Snapshot, i: usize) {
    let Some(d) = s.disks.get(i) else { return };
    title(ui, &d.title(), &d.kind);
    let w = ui.available_width();
    let h = (ui.available_height() * 0.3).clamp(110.0, 260.0);
    caption(ui, "Active time, 60 seconds");
    graph(ui, Vec2::new(w, h), &[(&d.hist, Palette::DISK)], 100.0, true);
    ui.add_space(6.0);
    let peak = nice_max(d.rhist.max().max(d.whist.max()));
    ui.horizontal(|ui| {
        caption(ui, "Disk transfer rate (filled: read, line: write)");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| caption(ui, &fmt::rate(peak as f64)));
    });
    graph(ui, Vec2::new(w, h), &[(&d.rhist, Palette::DISK), (&d.whist, Palette::NET)], peak, true);
    ui.add_space(10.0);
    stats(
        ui,
        &[
            ("Active time", fmt::pct(d.active)),
            ("Average response time", format!("{:.1} ms", d.resp_ms)),
            ("Read speed", fmt::rate(d.read)),
            ("Write speed", fmt::rate(d.write)),
        ],
        &[
            ("Capacity", if d.capacity > 0 { fmt::bytes(d.capacity) } else { "—".into() }),
            ("System disk", yes_no(d.system)),
            ("Page file", yes_no(d.pagefile)),
            ("Type", if d.kind.is_empty() { "—".into() } else { d.kind.clone() }),
        ],
    );
}

fn net_detail(ui: &mut egui::Ui, s: &Snapshot, i: usize) {
    let Some(n) = s.nets.get(i) else { return };
    title(ui, &n.name, "");
    let peak = nice_max(n.shist.max().max(n.rhist.max()));
    ui.horizontal(|ui| {
        caption(ui, "Throughput, 60 seconds (filled: receive, line: send)");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| caption(ui, &fmt::bits(peak as f64)));
    });
    let w = ui.available_width();
    let h = (ui.available_height() * 0.5).clamp(140.0, 380.0);
    graph(ui, Vec2::new(w, h), &[(&n.rhist, Palette::NET), (&n.shist, Palette::CPU)], peak, true);
    ui.add_space(10.0);
    stats(
        ui,
        &[("Send", fmt::bits(n.send)), ("Receive", fmt::bits(n.recv))],
        &[("Adapter", n.name.clone()), ("Sent since boot", fmt::bytes(n.total_sent)), ("Received since boot", fmt::bytes(n.total_recv))],
    );
}

fn gpu_detail(ui: &mut egui::Ui, s: &Snapshot, i: usize) {
    let Some(g) = s.gpus.get(i) else { return };
    title(ui, &format!("GPU {}", g.index), &g.name);
    let w = ui.available_width();
    let gap = 8.0;
    let cw = (w - gap) / 2.0;
    let ch = (ui.available_height() * 0.2).clamp(80.0, 180.0);
    if g.engines.is_empty() {
        caption(ui, "No engine data from Windows for this GPU");
    }
    egui::Grid::new("engines").spacing([gap, gap]).show(ui, |ui| {
        for (k, e) in g.engines.iter().enumerate() {
            ui.vertical(|ui| {
                caption(ui, &format!("{}  {}", e.name, fmt::pct(e.util)));
                graph(ui, Vec2::new(cw, ch), &[(&e.hist, Palette::GPU)], 100.0, true);
            });
            if k % 2 == 1 {
                ui.end_row();
            }
        }
    });
    ui.add_space(6.0);
    caption(ui, &format!("Dedicated GPU memory usage ({})", fmt::bytes(g.ded_total)));
    graph(ui, Vec2::new(w, 60.0), &[(&g.ded_hist, Palette::GPU)], 100.0, false);
    caption(ui, &format!("Shared GPU memory usage ({})", fmt::bytes(g.shr_total)));
    graph(ui, Vec2::new(w, 60.0), &[(&g.shr_hist, Palette::GPU)], 100.0, false);
    ui.add_space(10.0);
    stats(
        ui,
        &[
            ("Utilization", fmt::pct(g.util)),
            ("Dedicated GPU memory", format!("{}/{}", fmt::bytes(g.ded_used), fmt::bytes(g.ded_total))),
            ("Shared GPU memory", format!("{}/{}", fmt::bytes(g.shr_used), fmt::bytes(g.shr_total))),
        ],
        &[("Adapter", g.name.clone())],
    );
}

fn yes_no(b: bool) -> String {
    if b { "Yes".into() } else { "No".into() }
}

pub fn summary_text(s: &Snapshot, sel: PerfSel) -> String {
    match sel {
        PerfSel::Cpu => {
            let c = &s.cpu_static;
            format!(
                "CPU\n\t{}\n\nUtilization\t{}\nSpeed\t{}\nProcesses\t{}\nThreads\t{}\nHandles\t{}\nUp time\t{}\n\nBase speed\t{}\nSockets\t{}\nCores\t{}\nLogical processors\t{}\nVirtualization\t{}\nL1 cache\t{}\nL2 cache\t{}\nL3 cache\t{}\n",
                c.name,
                fmt::pct(s.cpu.total),
                fmt::ghz(s.cpu.speed_ghz),
                s.mem.raw.processes,
                s.mem.raw.threads,
                s.mem.raw.handles,
                fmt::uptime(s.cpu.uptime_s),
                fmt::ghz(c.base_mhz as f32 / 1000.0),
                c.sockets,
                c.cores,
                c.logical,
                yes_no(c.virtualization),
                fmt::bytes(c.l1),
                fmt::bytes(c.l2),
                fmt::bytes(c.l3)
            )
        }
        PerfSel::Mem => {
            let m = &s.mem;
            format!(
                "Memory\n\t{} total\n\nIn use\t{}\nAvailable\t{}\nCommitted\t{}/{}\nCached\t{}\nPaged pool\t{}\nNon-paged pool\t{}\n",
                fmt::bytes(m.raw.total),
                fmt::bytes(m.in_use),
                fmt::bytes(m.raw.avail),
                fmt::bytes(m.raw.commit),
                fmt::bytes(m.raw.commit_limit),
                fmt::bytes(m.standby.unwrap_or(m.raw.cached)),
                fmt::bytes(m.raw.paged),
                fmt::bytes(m.raw.nonpaged)
            )
        }
        PerfSel::Disk(i) => s
            .disks
            .get(i)
            .map(|d| {
                format!(
                    "{}\n\nActive time\t{}\nAverage response time\t{:.1} ms\nRead speed\t{}\nWrite speed\t{}\nCapacity\t{}\nSystem disk\t{}\nPage file\t{}\nType\t{}\n",
                    d.title(),
                    fmt::pct(d.active),
                    d.resp_ms,
                    fmt::rate(d.read),
                    fmt::rate(d.write),
                    fmt::bytes(d.capacity),
                    yes_no(d.system),
                    yes_no(d.pagefile),
                    d.kind
                )
            })
            .unwrap_or_default(),
        PerfSel::Net(i) => s
            .nets
            .get(i)
            .map(|n| format!("{}\n\nSend\t{}\nReceive\t{}\n", n.name, fmt::bits(n.send), fmt::bits(n.recv)))
            .unwrap_or_default(),
        PerfSel::Gpu(i) => s
            .gpus
            .get(i)
            .map(|g| {
                format!(
                    "GPU {}\n\t{}\n\nUtilization\t{}\nDedicated GPU memory\t{}/{}\nShared GPU memory\t{}/{}\n",
                    g.index,
                    g.name,
                    fmt::pct(g.util),
                    fmt::bytes(g.ded_used),
                    fmt::bytes(g.ded_total),
                    fmt::bytes(g.shr_used),
                    fmt::bytes(g.shr_total)
                )
            })
            .unwrap_or_default(),
    }
}
