use std::collections::VecDeque;

use crate::sys::{CpuStatic, MemRaw};
use crate::win::WinInfo;

pub const HIST: usize = 60;

#[derive(Clone, Debug)]
pub struct Hist(pub VecDeque<f32>);

impl Default for Hist {
    fn default() -> Self {
        Hist(std::iter::repeat_n(0.0, HIST).collect())
    }
}

impl Hist {
    pub fn push(&mut self, v: f32) {
        self.0.push_back(if v.is_finite() { v } else { 0.0 });
        while self.0.len() > HIST {
            self.0.pop_front();
        }
    }
    pub fn max(&self) -> f32 {
        self.0.iter().copied().fold(0.0, f32::max)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Group {
    App,
    Background,
    Windows,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::App => "Apps",
            Group::Background => "Background processes",
            Group::Windows => "Windows processes",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub exe: String,
    pub description: String,
    pub publisher: String,
    pub user: String,
    pub session: u32,
    pub cpu: f32,
    pub mem: u64,
    pub disk: f64,
    pub gpu: f32,
    pub gpu_engine: String,
    pub threads: u32,
    pub handles: u32,
    pub priority: u32,
    pub arch: &'static str,
    pub critical: bool,
    pub efficiency: bool,
    pub window: Option<WinInfo>,
    pub group: Group,
    pub app_root: u32,
    pub start_time: u64,
}

impl ProcInfo {
    pub fn display(&self) -> &str {
        if self.description.is_empty() { &self.name } else { &self.description }
    }
    pub fn status(&self) -> &'static str {
        if self.window.as_ref().is_some_and(|w| w.hung) {
            "Not responding"
        } else if self.efficiency {
            "Efficiency mode"
        } else {
            ""
        }
    }
}

#[derive(Clone, Default, Debug)]
pub struct CpuSnap {
    pub total: f32,
    pub per_core: Vec<f32>,
    pub speed_ghz: f32,
    pub hist: Hist,
    pub core_hist: Vec<Hist>,
    pub uptime_s: u64,
}

#[derive(Clone, Default, Debug)]
pub struct MemSnap {
    pub raw: MemRaw,
    pub in_use: u64,
    pub modified: Option<u64>,
    pub standby: Option<u64>,
    pub free: Option<u64>,
    pub hist: Hist,
}

#[derive(Clone, Default, Debug)]
pub struct DiskSnap {
    pub index: u32,
    pub letters: String,
    pub active: f32,
    pub read: f64,
    pub write: f64,
    pub resp_ms: f64,
    pub capacity: u64,
    pub kind: String,
    pub system: bool,
    pub pagefile: bool,
    pub hist: Hist,
    pub rhist: Hist,
    pub whist: Hist,
}

impl DiskSnap {
    pub fn title(&self) -> String {
        if self.letters.is_empty() { format!("Disk {}", self.index) } else { format!("Disk {} ({})", self.index, self.letters) }
    }
}

#[derive(Clone, Default, Debug)]
pub struct NetSnap {
    pub name: String,
    pub send: f64,
    pub recv: f64,
    pub total_sent: u64,
    pub total_recv: u64,
    pub shist: Hist,
    pub rhist: Hist,
}

#[derive(Clone, Default, Debug)]
pub struct GpuEngine {
    pub name: String,
    pub util: f32,
    pub hist: Hist,
}

#[derive(Clone, Default, Debug)]
pub struct GpuSnap {
    pub index: usize,
    pub name: String,
    pub util: f32,
    pub engines: Vec<GpuEngine>,
    pub ded_used: u64,
    pub ded_total: u64,
    pub shr_used: u64,
    pub shr_total: u64,
    pub hist: Hist,
    pub ded_hist: Hist,
    pub shr_hist: Hist,
}

#[derive(Clone, Default, Debug)]
pub struct Snapshot {
    pub tick: u64,
    pub dt: f32,
    pub procs: Vec<ProcInfo>,
    pub cpu: CpuSnap,
    pub cpu_static: CpuStatic,
    pub mem: MemSnap,
    pub disks: Vec<DiskSnap>,
    pub nets: Vec<NetSnap>,
    pub gpus: Vec<GpuSnap>,
}

impl Snapshot {
    pub fn mem_pct(&self) -> f32 {
        if self.mem.raw.total == 0 { 0.0 } else { self.mem.in_use as f32 * 100.0 / self.mem.raw.total as f32 }
    }
    pub fn disk_pct(&self) -> f32 {
        self.disks.iter().map(|d| d.active).fold(0.0, f32::max)
    }
    pub fn gpu_pct(&self) -> f32 {
        self.gpus.iter().map(|g| g.util).fold(0.0, f32::max)
    }
}
