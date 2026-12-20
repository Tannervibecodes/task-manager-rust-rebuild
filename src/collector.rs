use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sysinfo::{Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind, Users};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

use crate::model::*;
use crate::sys::{self, CpuStatic, GpuAdapter, Pdh};
use crate::win::{self, Proc};

pub struct Shared {
    pub snap: Mutex<Arc<Snapshot>>,
    pub interval_ms: AtomicU64,
    pub refresh_now: AtomicBool,
}

impl Shared {
    pub fn latest(&self) -> Arc<Snapshot> {
        self.snap.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

pub fn spawn(ctx: eframe::egui::Context, interval_ms: u64) -> Arc<Shared> {
    let shared = Arc::new(Shared {
        snap: Mutex::new(Arc::new(Snapshot::default())),
        interval_ms: AtomicU64::new(interval_ms),
        refresh_now: AtomicBool::new(false),
    });
    let s2 = shared.clone();
    std::thread::Builder::new()
        .name("collector".into())
        .spawn(move || {
            let mut c = Collector::new();
            loop {
                let snap = c.tick();
                if let Ok(mut g) = s2.snap.lock() {
                    *g = Arc::new(snap);
                }
                ctx.request_repaint();
                wait(&s2);
            }
        })
        .expect("spawn collector");
    shared
}

fn wait(s: &Shared) {
    let start = Instant::now();
    loop {
        if s.refresh_now.swap(false, Ordering::Relaxed) {
            return;
        }
        let iv = s.interval_ms.load(Ordering::Relaxed);
        if iv != 0 && start.elapsed() >= Duration::from_millis(iv) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[derive(Clone)]
struct Fixed {
    name: String,
    exe: String,
    description: String,
    publisher: String,
    arch: &'static str,
    critical: bool,
    session: u32,
    start_time: u64,
}

const SYSTEM_NAMES: &[&str] = &[
    "system", "registry", "secure system", "memory compression", "system idle process", "idle", "smss.exe",
    "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe",
    "fontdrvhost.exe", "dwm.exe", "spoolsv.exe", "lsm.exe",
];

struct Collector {
    sys: System,
    users: Users,
    nets: Networks,
    disks: Disks,
    pdh: Option<Pdh>,
    cpu_static: CpuStatic,
    gpus: Vec<GpuAdapter>,
    fixed: HashMap<u32, Fixed>,
    files: HashMap<String, win::FileInfo>,
    hist: HashMap<String, Hist>,
    core_hist: Vec<Hist>,
    pagefile: HashMap<char, bool>,
    tick: u64,
    last: Instant,
    sysroot: String,
}

impl Collector {
    fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_all();
        let mut cpu_static = CpuStatic::default();
        if let Some(c) = sys.cpus().first() {
            cpu_static.name = c.brand().trim().to_string();
            cpu_static.base_mhz = c.frequency();
        }
        cpu_static.logical = sys.cpus().len() as u32;
        sys::cpu_topology(&mut cpu_static);
        let pdh = Pdh::new(&[
            ("gpu", r"\GPU Engine(*)\Utilization Percentage"),
            ("gpu_ded", r"\GPU Adapter Memory(*)\Dedicated Usage"),
            ("gpu_shr", r"\GPU Adapter Memory(*)\Shared Usage"),
            ("disk_idle", r"\PhysicalDisk(*)\% Idle Time"),
            ("disk_read", r"\PhysicalDisk(*)\Disk Read Bytes/sec"),
            ("disk_write", r"\PhysicalDisk(*)\Disk Write Bytes/sec"),
            ("disk_resp", r"\PhysicalDisk(*)\Avg. Disk sec/Transfer"),
            ("cpu_perf", r"\Processor Information(_Total)\% Processor Performance"),
            ("mem_mod", r"\Memory\Modified Page List Bytes"),
            ("sb_res", r"\Memory\Standby Cache Reserve Bytes"),
            ("sb_norm", r"\Memory\Standby Cache Normal Priority Bytes"),
            ("sb_core", r"\Memory\Standby Cache Core Bytes"),
            ("mem_free", r"\Memory\Free & Zero Page List Bytes"),
        ]);
        let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase() + "\\";
        Collector {
            sys,
            users: Users::new_with_refreshed_list(),
            nets: Networks::new_with_refreshed_list(),
            disks: Disks::new_with_refreshed_list(),
            pdh,
            core_hist: vec![Hist::default(); cpu_static.logical as usize],
            cpu_static,
            gpus: sys::gpu_adapters(),
            fixed: HashMap::new(),
            files: HashMap::new(),
            hist: HashMap::new(),
            pagefile: HashMap::new(),
            tick: 0,
            last: Instant::now(),
            sysroot,
        }
    }

    fn h(&mut self, key: &str, v: f32) -> Hist {
        let e = self.hist.entry(key.to_string()).or_default();
        e.push(v);
        e.clone()
    }

    fn tick(&mut self) -> Snapshot {
        let dt = self.last.elapsed().as_secs_f32().max(0.05);
        self.last = Instant::now();
        self.tick += 1;

        self.sys.refresh_cpu_usage();
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::new()
                .with_cpu()
                .with_disk_usage()
                .with_exe(UpdateKind::OnlyIfNotSet)
                .with_user(UpdateKind::OnlyIfNotSet),
        );
        self.nets.refresh();
        if self.tick % 15 == 1 {
            self.disks.refresh_list();
        }
        if self.tick % 30 == 0 {
            self.users.refresh_list();
        }
        if let Some(p) = self.pdh.as_mut() {
            p.collect();
        }

        let ncpu = self.sys.cpus().len().max(1) as f32;
        let windows = win::app_windows();
        let threads = thread_counts();
        let gpu_by_pid = self.gpu_per_process();

        let alive: HashSet<u32> = self.sys.processes().keys().map(|p| p.as_u32()).collect();
        self.fixed.retain(|pid, _| alive.contains(pid));

        let mut procs = Vec::with_capacity(alive.len());
        let pids: Vec<u32> = alive.iter().copied().collect();
        for pid in pids {
            let Some(p) = self.sys.process(sysinfo::Pid::from_u32(pid)) else { continue };
            let name = p.name().to_string_lossy().to_string();
            let handle = Proc::query(pid);
            let fixed = match self.fixed.get(&pid) {
                Some(f) if f.name == name => f.clone(),
                _ => {
                    let mut exe = p.exe().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
                    if exe.is_empty() {
                        exe = win::exe_path_of(pid);
                    }
                    let fi = self.files.entry(exe.to_lowercase()).or_insert_with(|| win::file_info(&exe)).clone();
                    let f = Fixed {
                        name: name.clone(),
                        exe,
                        description: fi.description,
                        publisher: fi.company,
                        arch: handle.as_ref().map(win::arch).unwrap_or(""),
                        critical: handle.as_ref().map(win::is_critical).unwrap_or(false),
                        session: win::session_of(pid),
                        start_time: handle.as_ref().map(win::start_time).unwrap_or(p.start_time()),
                    };
                    self.fixed.insert(pid, f.clone());
                    f
                }
            };
            let facts = handle.as_ref().map(win::proc_facts).unwrap_or_default();
            let du = p.disk_usage();
            let user = p
                .user_id()
                .and_then(|u| self.users.get_user_by_id(u))
                .map(|u| u.name().to_string())
                .unwrap_or_else(|| if fixed.session == 0 { "SYSTEM".into() } else { String::new() });
            let (gpu, gpu_engine) = gpu_by_pid.get(&pid).cloned().unwrap_or_default();
            procs.push(ProcInfo {
                pid,
                ppid: p.parent().map(|x| x.as_u32()).unwrap_or(0),
                name,
                exe: fixed.exe,
                description: fixed.description,
                publisher: fixed.publisher,
                user,
                session: fixed.session,
                cpu: (p.cpu_usage() / ncpu).clamp(0.0, 100.0),
                mem: if facts.private_ws > 0 { facts.private_ws } else { p.memory() },
                disk: (du.read_bytes + du.written_bytes) as f64 / dt as f64,
                gpu,
                gpu_engine,
                threads: threads.get(&pid).copied().unwrap_or(0),
                handles: facts.handles,
                priority: facts.priority,
                arch: fixed.arch,
                critical: fixed.critical,
                efficiency: facts.efficiency,
                window: windows.get(&pid).cloned(),
                group: Group::Background,
                app_root: 0,
                start_time: fixed.start_time,
            });
        }
        group_procs(&mut procs, &self.sysroot);

        let total = self.sys.global_cpu_usage();
        let per_core: Vec<f32> = self.sys.cpus().iter().map(|c| c.cpu_usage()).collect();
        if self.core_hist.len() != per_core.len() {
            self.core_hist = vec![Hist::default(); per_core.len()];
        }
        for (h, v) in self.core_hist.iter_mut().zip(&per_core) {
            h.push(*v);
        }
        let perf = self.pdh.as_ref().and_then(|p| p.value("cpu_perf"));
        let speed_ghz = match perf {
            Some(pc) if self.cpu_static.base_mhz > 0 => (self.cpu_static.base_mhz as f64 * pc / 100.0 / 1000.0) as f32,
            _ => self.sys.cpus().first().map(|c| c.frequency() as f32 / 1000.0).unwrap_or(0.0),
        };
        let cpu = CpuSnap {
            total,
            per_core,
            speed_ghz,
            hist: self.h("cpu", total),
            core_hist: self.core_hist.clone(),
            uptime_s: System::uptime(),
        };

        let raw = sys::memory();
        let in_use = raw.total.saturating_sub(raw.avail);
        let pv = |k: &str| self.pdh.as_ref().and_then(|p| p.value(k)).map(|v| v as u64);
        let standby = match (pv("sb_res"), pv("sb_norm"), pv("sb_core")) {
            (Some(a), Some(b), Some(c)) => Some(a + b + c),
            _ => None,
        };
        let (modified, free) = (pv("mem_mod"), pv("mem_free"));
        let mem_pct = if raw.total > 0 { in_use as f32 * 100.0 / raw.total as f32 } else { 0.0 };
        let mem = MemSnap { raw, in_use, modified, standby, free, hist: self.h("mem", mem_pct) };

        let disks = self.disk_snaps();
        let nets = self.net_snaps(dt);
        let gpus = self.gpu_snaps();

        Snapshot { tick: self.tick, dt, procs, cpu, cpu_static: self.cpu_static.clone(), mem, disks, nets, gpus }
    }

    fn gpu_per_process(&self) -> HashMap<u32, (f32, String)> {
        let mut per: HashMap<(u32, String, String), f64> = HashMap::new();
        if let Some(p) = &self.pdh {
            for (inst, v) in p.array("gpu") {
                if let Some((pid, luid, eng)) = parse_gpu_instance(&inst) {
                    *per.entry((pid, luid, eng)).or_default() += v;
                }
            }
        }
        let mut out: HashMap<u32, (f32, String)> = HashMap::new();
        for ((pid, luid, eng), v) in per {
            let idx = self.gpus.iter().position(|g| g.luid == luid).unwrap_or(0);
            let e = out.entry(pid).or_insert((0.0, String::new()));
            if v as f32 > e.0 {
                *e = ((v as f32).min(100.0), format!("GPU {idx} - {eng}"));
            }
        }
        out
    }

    fn gpu_snaps(&mut self) -> Vec<GpuSnap> {
        let mut eng: HashMap<(String, String), f64> = HashMap::new();
        let mut ded: HashMap<String, f64> = HashMap::new();
        let mut shr: HashMap<String, f64> = HashMap::new();
        if let Some(p) = &self.pdh {
            for (inst, v) in p.array("gpu") {
                if let Some((_, luid, e)) = parse_gpu_instance(&inst) {
                    *eng.entry((luid, e)).or_default() += v;
                }
            }
            for (inst, v) in p.array("gpu_ded") {
                *ded.entry(luid_of(&inst)).or_default() += v;
            }
            for (inst, v) in p.array("gpu_shr") {
                *shr.entry(luid_of(&inst)).or_default() += v;
            }
        }
        let adapters = self.gpus.clone();
        let mut out = Vec::new();
        for (i, a) in adapters.iter().enumerate() {
            let mut engines: Vec<(String, f32)> = eng
                .iter()
                .filter(|((l, _), _)| *l == a.luid)
                .map(|((_, e), v)| (e.clone(), (*v as f32).min(100.0)))
                .collect();
            let order = ["3D", "Copy", "VideoDecode", "VideoProcessing"];
            engines.sort_by(|x, y| {
                let ix = order.iter().position(|o| *o == x.0).unwrap_or(9);
                let iy = order.iter().position(|o| *o == y.0).unwrap_or(9);
                ix.cmp(&iy).then(y.1.total_cmp(&x.1))
            });
            engines.truncate(4);
            let util = eng.iter().filter(|((l, _), _)| *l == a.luid).map(|(_, v)| *v as f32).fold(0.0, f32::max).min(100.0);
            let engines = engines
                .into_iter()
                .map(|(name, u)| GpuEngine { hist: self.h(&format!("gpu{i}:{name}"), u), name, util: u })
                .collect();
            let du = ded.get(&a.luid).copied().unwrap_or(0.0) as u64;
            let su = shr.get(&a.luid).copied().unwrap_or(0.0) as u64;
            out.push(GpuSnap {
                index: i,
                name: a.name.clone(),
                util,
                engines,
                ded_used: du,
                ded_total: a.dedicated,
                shr_used: su,
                shr_total: a.shared,
                hist: self.h(&format!("gpu{i}"), util),
                ded_hist: self.h(&format!("gpu{i}:ded"), if a.dedicated > 0 { du as f32 * 100.0 / a.dedicated as f32 } else { 0.0 }),
                shr_hist: self.h(&format!("gpu{i}:shr"), if a.shared > 0 { su as f32 * 100.0 / a.shared as f32 } else { 0.0 }),
            });
        }
        out
    }

    fn disk_snaps(&mut self) -> Vec<DiskSnap> {
        let Some(p) = &self.pdh else { return Vec::new() };
        let to_map = |k: &str| -> HashMap<String, f64> { p.array(k).into_iter().filter(|(n, _)| n != "_Total").collect() };
        let idle = to_map("disk_idle");
        let read = to_map("disk_read");
        let write = to_map("disk_write");
        let resp = to_map("disk_resp");
        let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
        let mut names: Vec<&String> = idle.keys().collect();
        names.sort_by_key(|n| n.split_whitespace().next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(99));
        let mut out = Vec::new();
        for inst in names {
            let mut parts = inst.split_whitespace();
            let index: u32 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            let letters: Vec<String> = parts.map(|s| s.to_uppercase()).collect();
            let mut capacity = 0u64;
            let mut kind = String::new();
            for d in self.disks.list() {
                let mp = d.mount_point().to_string_lossy().trim_end_matches('\\').to_uppercase();
                if letters.iter().any(|l| *l == mp) {
                    capacity += d.total_space();
                    if kind.is_empty() {
                        kind = match d.kind() {
                            sysinfo::DiskKind::SSD => "SSD".into(),
                            sysinfo::DiskKind::HDD => "HDD".into(),
                            _ => String::new(),
                        };
                    }
                }
            }
            let pagefile = letters.iter().any(|l| {
                let c = l.chars().next().unwrap_or('C');
                *self.pagefile.entry(c).or_insert_with(|| std::path::Path::new(&format!("{c}:\\pagefile.sys")).exists())
            });
            let active = (100.0 - idle.get(inst).copied().unwrap_or(100.0)).clamp(0.0, 100.0) as f32;
            let r = read.get(inst).copied().unwrap_or(0.0);
            let w = write.get(inst).copied().unwrap_or(0.0);
            out.push(DiskSnap {
                index,
                system: letters.iter().any(|l| *l == sys_drive),
                letters: letters.join(" "),
                active,
                read: r,
                write: w,
                resp_ms: resp.get(inst).copied().unwrap_or(0.0) * 1000.0,
                capacity,
                kind,
                pagefile,
                hist: Hist::default(),
                rhist: Hist::default(),
                whist: Hist::default(),
            });
        }
        for d in &mut out {
            let k = format!("disk{}", d.index);
            d.hist = self.h(&k, d.active);
            d.rhist = self.h(&format!("{k}:r"), d.read as f32);
            d.whist = self.h(&format!("{k}:w"), d.write as f32);
        }
        out
    }

    fn net_snaps(&mut self, dt: f32) -> Vec<NetSnap> {
        let skip = ["loopback", "filter", "qos", "isatap", "teredo", "pseudo", "-0000", "kernel debug", "6to4", "ip-https"];
        let mut rows: Vec<(String, f64, f64, u64, u64)> = self
            .nets
            .iter()
            .filter(|(name, d)| {
                let n = name.to_lowercase();
                !skip.iter().any(|s| n.contains(s)) && d.total_received() + d.total_transmitted() > 0
            })
            .map(|(name, d)| {
                (name.clone(), d.transmitted() as f64 / dt as f64, d.received() as f64 / dt as f64, d.total_transmitted(), d.total_received())
            })
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows.into_iter()
            .map(|(name, s, r, ts, tr)| NetSnap {
                shist: self.h(&format!("net:{name}:s"), s as f32),
                rhist: self.h(&format!("net:{name}:r"), r as f32),
                name,
                send: s,
                recv: r,
                total_sent: ts,
                total_recv: tr,
            })
            .collect()
    }
}

pub fn parse_gpu_instance(s: &str) -> Option<(u32, String, String)> {
    let rest = s.strip_prefix("pid_")?;
    let (pid, rest) = rest.split_once('_')?;
    let pid = pid.parse().ok()?;
    let eng = rest.rsplit_once("engtype_")?.1.to_string();
    Some((pid, luid_of(rest), eng))
}

pub fn luid_of(s: &str) -> String {
    let lower = s.to_lowercase();
    let Some(i) = lower.find("luid_") else { return String::new() };
    lower[i..].split('_').take(3).collect::<Vec<_>>().join("_")
}

fn thread_counts() -> HashMap<u32, u32> {
    let mut m = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return m };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                m.insert(e.th32ProcessID, e.cntThreads);
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    m
}

pub fn group_procs(procs: &mut [ProcInfo], sysroot: &str) {
    let idx: HashMap<u32, usize> = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    let parent_of = |procs: &[ProcInfo], i: usize| -> Option<usize> {
        let p = &procs[i];
        let j = *idx.get(&p.ppid)?;
        (j != i && procs[j].start_time <= p.start_time).then_some(j)
    };
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..procs.len() {
        if let Some(j) = parent_of(procs, i) {
            children.entry(j).or_default().push(i);
        }
    }
    let mut roots: Vec<usize> = Vec::new();
    for i in 0..procs.len() {
        if procs[i].window.is_none() || procs[i].pid == 0 {
            continue;
        }
        let mut r = i;
        let mut guard = 0;
        while let Some(j) = parent_of(procs, r) {
            if !procs[j].name.eq_ignore_ascii_case(&procs[r].name) || guard > 64 {
                break;
            }
            r = j;
            guard += 1;
        }
        if !roots.contains(&r) {
            roots.push(r);
        }
    }
    let mut assigned = vec![false; procs.len()];
    for &r in &roots {
        let root_pid = procs[r].pid;
        let mut q = VecDeque::from([r]);
        while let Some(i) = q.pop_front() {
            if assigned[i] {
                continue;
            }
            assigned[i] = true;
            procs[i].group = Group::App;
            procs[i].app_root = root_pid;
            if let Some(ch) = children.get(&i) {
                q.extend(ch.iter().copied().filter(|c| !roots.contains(c) || *c == r));
            }
        }
    }
    for (i, p) in procs.iter_mut().enumerate() {
        if assigned[i] {
            continue;
        }
        let lname = p.name.to_lowercase();
        let lexe = p.exe.to_lowercase();
        p.group = if SYSTEM_NAMES.contains(&lname.as_str())
            || lexe.starts_with(sysroot)
            || (lexe.is_empty() && p.session == 0)
        {
            Group::Windows
        } else {
            Group::Background
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, ppid: u32, name: &str, exe: &str, window: bool) -> ProcInfo {
        ProcInfo {
            pid,
            ppid,
            name: name.into(),
            exe: exe.into(),
            description: String::new(),
            publisher: String::new(),
            user: String::new(),
            session: 1,
            cpu: 0.0,
            mem: 0,
            disk: 0.0,
            gpu: 0.0,
            gpu_engine: String::new(),
            threads: 0,
            handles: 0,
            priority: 0,
            arch: "",
            critical: false,
            efficiency: false,
            window: window.then(|| win::WinInfo { hwnd: 1, title: "t".into(), hung: false }),
            group: Group::Background,
            app_root: 0,
            start_time: pid as u64,
        }
    }

    #[test]
    fn groups_apps_with_descendants() {
        let mut v = vec![
            proc(10, 1, "chrome.exe", r"C:\Apps\chrome.exe", false),
            proc(11, 10, "chrome.exe", r"C:\Apps\chrome.exe", true),
            proc(12, 10, "chrome.exe", r"C:\Apps\chrome.exe", false),
            proc(20, 1, "svchost.exe", r"C:\Windows\System32\svchost.exe", false),
            proc(30, 1, "helper.exe", r"C:\Apps\helper.exe", false),
        ];
        group_procs(&mut v, r"c:\windows\");
        assert!(v[..3].iter().all(|p| p.group == Group::App && p.app_root == 10));
        assert_eq!(v[3].group, Group::Windows);
        assert_eq!(v[4].group, Group::Background);
    }

    #[test]
    fn ignores_reused_parent_pids() {
        let mut v = vec![proc(40, 50, "a.exe", r"C:\x\a.exe", false), proc(50, 1, "b.exe", r"C:\x\b.exe", true)];
        v[1].start_time = 100;
        v[0].start_time = 10;
        group_procs(&mut v, r"c:\windows\");
        assert_eq!(v[0].group, Group::Background);
        assert_eq!(v[1].group, Group::App);
    }

    #[test]
    fn parses_gpu_instances() {
        let (pid, luid, eng) = parse_gpu_instance("pid_1234_luid_0x00000000_0x0000D1F4_phys_0_eng_0_engtype_3D").unwrap();
        assert_eq!((pid, luid.as_str(), eng.as_str()), (1234, "luid_0x00000000_0x0000d1f4", "3D"));
        assert_eq!(luid_of("luid_0x00000000_0x0000D1F4_phys_0"), "luid_0x00000000_0x0000d1f4");
    }

    #[test]
    fn collector_produces_a_full_snapshot() {
        let mut c = Collector::new();
        let _ = c.tick();
        std::thread::sleep(Duration::from_millis(500));
        let s = c.tick();
        assert!(s.procs.len() > 20, "processes: {}", s.procs.len());
        assert!(s.procs.iter().any(|p| p.group == Group::Windows));
        assert!(s.mem.raw.total > 0 && s.mem_pct() > 0.0);
        assert!(!s.cpu.per_core.is_empty());
        assert!(!s.disks.is_empty(), "no disks from PDH");
        assert!(s.procs.iter().any(|p| p.threads > 0), "no thread counts");
    }
}
