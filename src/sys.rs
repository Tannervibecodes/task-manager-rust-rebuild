#![allow(non_upper_case_globals)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME, HANDLE};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::{IsProcessorFeaturePresent, PF_VIRT_FIRMWARE_ENABLED};
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::win::{expand_env, file_info, from_wide, pwstr_to_string, split_command};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SvcState {
    Running,
    Stopped,
    Starting,
    Stopping,
    Paused,
    Other,
}

impl SvcState {
    pub fn label(self) -> &'static str {
        match self {
            SvcState::Running => "Running",
            SvcState::Stopped => "Stopped",
            SvcState::Starting => "Starting",
            SvcState::Stopping => "Stopping",
            SvcState::Paused => "Paused",
            SvcState::Other => "Unknown",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Service {
    pub name: String,
    pub display: String,
    pub pid: u32,
    pub state: SvcState,
    pub description: String,
    pub group: String,
}

struct Sc(SC_HANDLE);
impl Drop for Sc {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn scm(access: u32) -> Result<Sc, String> {
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), access) }
        .map(Sc)
        .map_err(|e| format!("Could not open the service manager: {}", e.message()))
}

fn load_indirect(s: &str) -> String {
    if !s.starts_with('@') {
        return s.to_string();
    }
    let mut out = [0u16; 1024];
    match unsafe { SHLoadIndirectString(&HSTRING::from(s), &mut out, None) } {
        Ok(()) => from_wide(&out),
        Err(_) => String::new(),
    }
}

pub fn list_services(details: &mut HashMap<String, (String, String)>) -> Result<Vec<Service>, String> {
    let m = scm(SC_MANAGER_ENUMERATE_SERVICE | SC_MANAGER_CONNECT)?;
    let mut needed = 0u32;
    let mut count = 0u32;
    let mut resume = 0u32;
    let mut buf: Vec<u64> = vec![0; 256 * 1024 / 8];
    let mut out = Vec::new();
    loop {
        let bytes = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 8) };
        let r = unsafe {
            EnumServicesStatusExW(
                m.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                Some(bytes),
                &mut needed,
                &mut count,
                Some(&mut resume),
                PCWSTR::null(),
            )
        };
        let items = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize) };
        for it in items {
            let st = it.ServiceStatusProcess;
            let state = match st.dwCurrentState {
                SERVICE_RUNNING => SvcState::Running,
                SERVICE_STOPPED => SvcState::Stopped,
                SERVICE_START_PENDING => SvcState::Starting,
                SERVICE_STOP_PENDING => SvcState::Stopping,
                SERVICE_PAUSED => SvcState::Paused,
                _ => SvcState::Other,
            };
            out.push(Service {
                name: unsafe { pwstr_to_string(it.lpServiceName) },
                display: unsafe { pwstr_to_string(it.lpDisplayName) },
                pid: st.dwProcessId,
                state,
                description: String::new(),
                group: String::new(),
            });
        }
        match r {
            Ok(()) => break,
            Err(e) if e.code().0 as u32 == 0x800700EA => {}
            Err(e) => return Err(format!("Could not list services: {}", e.message())),
        }
    }
    for s in &mut out {
        if let Some((d, g)) = details.get(&s.name) {
            s.description = d.clone();
            s.group = g.clone();
            continue;
        }
        let (d, g) = service_details(&m, &s.name);
        details.insert(s.name.clone(), (d.clone(), g.clone()));
        s.description = d;
        s.group = g;
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    Ok(out)
}

fn service_details(m: &Sc, name: &str) -> (String, String) {
    let Ok(h) = (unsafe { OpenServiceW(m.0, &HSTRING::from(name), SERVICE_QUERY_CONFIG) }) else {
        return (String::new(), String::new());
    };
    let h = Sc(h);
    let mut desc = String::new();
    let mut group = String::new();
    unsafe {
        let mut need = 0u32;
        let mut buf: Vec<u64> = vec![0; 1024];
        let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 8);
        if QueryServiceConfig2W(h.0, SERVICE_CONFIG_DESCRIPTION, Some(bytes), &mut need).is_ok() {
            let d = &*(buf.as_ptr() as *const SERVICE_DESCRIPTIONW);
            desc = load_indirect(&pwstr_to_string(d.lpDescription));
        }
        let mut cfg: Vec<u64> = vec![0; 1024];
        if QueryServiceConfigW(h.0, Some(cfg.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW), (cfg.len() * 8) as u32, &mut need).is_ok() {
            let c = &*(cfg.as_ptr() as *const QUERY_SERVICE_CONFIGW);
            let bin = pwstr_to_string(c.lpBinaryPathName);
            let lower = bin.to_ascii_lowercase();
            if let Some(i) = lower.find(" -k ") {
                group = bin[i + 4..].split_whitespace().next().unwrap_or("").to_string();
            }
        }
    }
    (desc, group)
}

fn open_service(name: &str, access: u32) -> Result<Sc, String> {
    let m = scm(SC_MANAGER_CONNECT)?;
    unsafe { OpenServiceW(m.0, &HSTRING::from(name), access) }
        .map(Sc)
        .map_err(|e| format!("Could not open service {name}: {}{}", e.message().trim(), admin_hint(&e)))
}

fn admin_hint(e: &windows::core::Error) -> &'static str {
    if e.code().0 as u32 == 0x8007_0005 { " (needs administrator: Settings > Restart as administrator)" } else { "" }
}

pub fn start_service(name: &str) -> Result<(), String> {
    let s = open_service(name, SERVICE_START)?;
    unsafe { StartServiceW(s.0, None) }.map_err(|e| format!("Could not start {name}: {}{}", e.message().trim(), admin_hint(&e)))
}

pub fn stop_service(name: &str) -> Result<(), String> {
    let s = open_service(name, SERVICE_STOP | SERVICE_QUERY_STATUS)?;
    let mut st = SERVICE_STATUS::default();
    unsafe { ControlService(s.0, SERVICE_CONTROL_STOP, &mut st) }
        .map_err(|e| format!("Could not stop {name}: {}{}", e.message().trim(), admin_hint(&e)))
}

pub fn restart_service(name: &str) -> Result<(), String> {
    let s = open_service(name, SERVICE_STOP | SERVICE_START | SERVICE_QUERY_STATUS)?;
    let mut st = SERVICE_STATUS::default();
    unsafe {
        let _ = QueryServiceStatus(s.0, &mut st);
        if st.dwCurrentState != SERVICE_STOPPED {
            ControlService(s.0, SERVICE_CONTROL_STOP, &mut st)
                .map_err(|e| format!("Could not stop {name}: {}{}", e.message().trim(), admin_hint(&e)))?;
            let t0 = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(250));
                let _ = QueryServiceStatus(s.0, &mut st);
                if st.dwCurrentState == SERVICE_STOPPED {
                    break;
                }
                if t0.elapsed() > Duration::from_secs(30) {
                    return Err(format!("{name} did not stop within 30 seconds"));
                }
            }
        }
        StartServiceW(s.0, None).map_err(|e| format!("Could not start {name}: {}", e.message().trim()))
    }
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open_key(root: HKEY, path: &str, access: REG_SAM_FLAGS) -> Option<Key> {
    let mut k = HKEY::default();
    let r = unsafe { RegOpenKeyExW(root, &HSTRING::from(path), 0, access, &mut k) };
    (r == ERROR_SUCCESS).then_some(Key(k))
}

fn values(k: &Key) -> Vec<(String, u32, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        let mut name = vec![0u16; 16384];
        let mut nlen = name.len() as u32;
        let mut data = vec![0u8; 65536];
        let mut dlen = data.len() as u32;
        let mut ty = 0u32;
        let r = unsafe {
            RegEnumValueW(k.0, i, PWSTR(name.as_mut_ptr()), &mut nlen, None, Some(&mut ty), Some(data.as_mut_ptr()), Some(&mut dlen))
        };
        if r != ERROR_SUCCESS {
            break;
        }
        data.truncate(dlen as usize);
        out.push((String::from_utf16_lossy(&name[..nlen as usize]), ty, data));
        i += 1;
    }
    out
}

fn reg_string(data: &[u8]) -> String {
    let w: Vec<u16> = data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    from_wide(&w)
}

pub fn reg_dword(root: HKEY, path: &str, value: &str) -> Option<u32> {
    let mut v = 0u32;
    let mut len = 4u32;
    let r = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(path),
            &HSTRING::from(value),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut _ as *mut c_void),
            Some(&mut len),
        )
    };
    (r == ERROR_SUCCESS).then_some(v)
}

pub fn system_prefers_light() -> bool {
    reg_dword(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme")
        .map(|v| v != 0)
        .unwrap_or(false)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StartupLoc {
    UserRun,
    MachineRun,
    MachineRun32,
    UserFolder,
    CommonFolder,
}

impl StartupLoc {
    pub fn label(self) -> &'static str {
        match self {
            StartupLoc::UserRun => "Registry (current user)",
            StartupLoc::MachineRun => "Registry (all users)",
            StartupLoc::MachineRun32 => "Registry (all users, 32-bit)",
            StartupLoc::UserFolder => "Startup folder (current user)",
            StartupLoc::CommonFolder => "Startup folder (all users)",
        }
    }
    fn approved(self) -> (HKEY, String) {
        const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\";
        let (root, leaf) = match self {
            StartupLoc::UserRun => (HKEY_CURRENT_USER, "Run"),
            StartupLoc::MachineRun => (HKEY_LOCAL_MACHINE, "Run"),
            StartupLoc::MachineRun32 => (HKEY_LOCAL_MACHINE, "Run32"),
            StartupLoc::UserFolder => (HKEY_CURRENT_USER, "StartupFolder"),
            StartupLoc::CommonFolder => (HKEY_LOCAL_MACHINE, "StartupFolder"),
        };
        (root, format!("{BASE}{leaf}"))
    }
}

#[derive(Clone, Debug)]
pub struct StartupEntry {
    pub value_name: String,
    pub name: String,
    pub command: String,
    pub path: String,
    pub publisher: String,
    pub location: StartupLoc,
    pub enabled: bool,
}

fn approved_map(loc: StartupLoc) -> HashMap<String, bool> {
    let (root, path) = loc.approved();
    let mut m = HashMap::new();
    if let Some(k) = open_key(root, &path, KEY_READ) {
        for (name, _, data) in values(&k) {
            let enabled = data.first().map(|b| b % 2 == 0).unwrap_or(true);
            m.insert(name.to_lowercase(), enabled);
        }
    }
    m
}

pub fn list_startup() -> Vec<StartupEntry> {
    let mut out = Vec::new();
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let sources = [
        (StartupLoc::UserRun, HKEY_CURRENT_USER, run, KEY_READ),
        (StartupLoc::MachineRun, HKEY_LOCAL_MACHINE, run, KEY_READ | KEY_WOW64_64KEY),
        (StartupLoc::MachineRun32, HKEY_LOCAL_MACHINE, run, KEY_READ | KEY_WOW64_32KEY),
    ];
    for (loc, root, path, access) in sources {
        let approved = approved_map(loc);
        let Some(k) = open_key(root, path, access) else { continue };
        for (name, ty, data) in values(&k) {
            if ty != REG_SZ.0 && ty != REG_EXPAND_SZ.0 {
                continue;
            }
            let command = reg_string(&data);
            let (prog, _) = split_command(&expand_env(&command));
            let fi = file_info(&prog);
            out.push(StartupEntry {
                enabled: *approved.get(&name.to_lowercase()).unwrap_or(&true),
                name: if fi.description.is_empty() { name.clone() } else { fi.description.clone() },
                value_name: name,
                command,
                path: prog,
                publisher: fi.company,
                location: loc,
            });
        }
    }
    let folders = [
        (StartupLoc::UserFolder, std::env::var("APPDATA").map(|a| format!(r"{a}\Microsoft\Windows\Start Menu\Programs\Startup"))),
        (StartupLoc::CommonFolder, std::env::var("ProgramData").map(|a| format!(r"{a}\Microsoft\Windows\Start Menu\Programs\StartUp"))),
    ];
    for (loc, dir) in folders {
        let Ok(dir) = dir else { continue };
        let approved = approved_map(loc);
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            if file.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let path = e.path().to_string_lossy().to_string();
            let fi = file_info(&path);
            let stem = file.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(file.clone());
            out.push(StartupEntry {
                enabled: *approved.get(&file.to_lowercase()).unwrap_or(&true),
                name: if fi.description.is_empty() { stem } else { fi.description },
                value_name: file,
                command: path.clone(),
                path,
                publisher: fi.company,
                location: loc,
            });
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

pub fn set_startup_enabled(e: &StartupEntry, enabled: bool) -> Result<(), String> {
    let (root, path) = e.location.approved();
    let mut k = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(root, &HSTRING::from(path.as_str()), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut k, None)
    };
    if r != ERROR_SUCCESS {
        let hint = if root == HKEY_LOCAL_MACHINE { " (entries for all users need administrator)" } else { "" };
        return Err(format!("Could not change '{}': error {}{hint}", e.name, r.0));
    }
    let k = Key(k);
    let mut data = [0u8; 12];
    if enabled {
        data[0] = 0x02;
    } else {
        data[0] = 0x03;
        let ft = now_filetime();
        data[4..8].copy_from_slice(&ft.dwLowDateTime.to_le_bytes());
        data[8..12].copy_from_slice(&ft.dwHighDateTime.to_le_bytes());
    }
    let r = unsafe { RegSetValueExW(k.0, &HSTRING::from(e.value_name.as_str()), 0, REG_BINARY, Some(&data)) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(format!("Could not change '{}': error {}", e.name, r.0)) }
}

fn now_filetime() -> FILETIME {
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let t = (unix.as_secs() + 11_644_473_600) * 10_000_000 + (unix.subsec_nanos() / 100) as u64;
    FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }
}

pub fn last_bios_time() -> Option<f32> {
    reg_dword(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Power", "FwPOSTTime")
        .filter(|&ms| ms > 0)
        .map(|ms| ms as f32 / 1000.0)
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: u32,
    pub user: String,
    pub domain: String,
    pub state: &'static str,
}

pub fn list_sessions() -> Vec<Session> {
    let mut out = Vec::new();
    unsafe {
        let mut p: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
        let mut n = 0u32;
        if WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut p, &mut n).is_err() {
            return out;
        }
        for s in std::slice::from_raw_parts(p, n as usize) {
            let q = |class: WTS_INFO_CLASS| -> String {
                let mut buf = PWSTR::null();
                let mut len = 0u32;
                if WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, s.SessionId, class, &mut buf, &mut len).is_ok() {
                    let v = pwstr_to_string(buf);
                    WTSFreeMemory(buf.0 as *mut c_void);
                    v
                } else {
                    String::new()
                }
            };
            let user = q(WTSUserName);
            if user.is_empty() {
                continue;
            }
            let state = match s.State {
                WTSActive => "Active",
                WTSConnected => "Connected",
                WTSDisconnected => "Disconnected",
                WTSIdle => "Idle",
                _ => "",
            };
            out.push(Session { id: s.SessionId, domain: q(WTSDomainName), user, state });
        }
        WTSFreeMemory(p as *mut c_void);
    }
    out
}

pub fn disconnect_session(id: u32) -> Result<(), String> {
    unsafe { WTSDisconnectSession(WTS_CURRENT_SERVER_HANDLE, id, false) }
        .map_err(|e| format!("Could not disconnect: {}", e.message().trim()))
}

pub fn logoff_session(id: u32) -> Result<(), String> {
    unsafe { WTSLogoffSession(WTS_CURRENT_SERVER_HANDLE, id, false) }.map_err(|e| format!("Could not sign off: {}", e.message().trim()))
}

const NOCAP100: u32 = 0x0000_8000;

pub struct Pdh {
    query: isize,
    counters: HashMap<&'static str, isize>,
}

unsafe impl Send for Pdh {}

impl Pdh {
    pub fn new(paths: &[(&'static str, &str)]) -> Option<Pdh> {
        let mut q = 0isize;
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut q) } != 0 {
            return None;
        }
        let mut counters = HashMap::new();
        for (key, path) in paths {
            let mut c = 0isize;
            if unsafe { PdhAddEnglishCounterW(q, &HSTRING::from(*path), 0, &mut c) } == 0 {
                counters.insert(*key, c);
            }
        }
        unsafe { PdhCollectQueryData(q) };
        Some(Pdh { query: q, counters })
    }

    pub fn collect(&mut self) {
        unsafe { PdhCollectQueryData(self.query) };
    }

    pub fn value(&self, key: &str) -> Option<f64> {
        let c = *self.counters.get(key)?;
        let mut v = PDH_FMT_COUNTERVALUE::default();
        let r = unsafe { PdhGetFormattedCounterValue(c, PDH_FMT(PDH_FMT_DOUBLE.0 | NOCAP100), None, &mut v) };
        (r == 0 && v.CStatus == 0).then_some(unsafe { v.Anonymous.doubleValue })
    }

    pub fn array(&self, key: &str) -> Vec<(String, f64)> {
        let Some(&c) = self.counters.get(key) else { return Vec::new() };
        let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | NOCAP100);
        let mut size = 0u32;
        let mut count = 0u32;
        unsafe {
            let r = PdhGetFormattedCounterArrayW(c, fmt, &mut size, &mut count, None);
            if r != 0x800007D2 || size == 0 {
                return Vec::new();
            }
            let mut buf: Vec<u64> = vec![0; size as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c, fmt, &mut size, &mut count, Some(items)) != 0 {
                return Vec::new();
            }
            std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter(|i| i.FmtValue.CStatus == 0)
                .map(|i| (pwstr_to_string(i.szName), i.FmtValue.Anonymous.doubleValue))
                .collect()
        }
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[derive(Clone, Default, Debug)]
pub struct CpuStatic {
    pub name: String,
    pub base_mhz: u64,
    pub sockets: u32,
    pub cores: u32,
    pub logical: u32,
    pub l1: u64,
    pub l2: u64,
    pub l3: u64,
    pub virtualization: bool,
}

pub fn cpu_topology(out: &mut CpuStatic) {
    unsafe {
        let mut len = 0u32;
        let _ = GetLogicalProcessorInformationEx(RelationAll, None, &mut len);
        if len == 0 {
            return;
        }
        let mut buf: Vec<u64> = vec![0; len as usize / 8 + 1];
        let base = buf.as_mut_ptr() as *mut u8;
        if GetLogicalProcessorInformationEx(RelationAll, Some(base as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX), &mut len).is_err() {
            return;
        }
        let mut off = 0usize;
        while off < len as usize {
            let item = &*(base.add(off) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX);
            match item.Relationship {
                RelationProcessorPackage => out.sockets += 1,
                RelationProcessorCore => out.cores += 1,
                RelationCache => {
                    let c = item.Anonymous.Cache;
                    let size = c.CacheSize as u64;
                    match c.Level {
                        1 => out.l1 += size,
                        2 => out.l2 += size,
                        3 => out.l3 += size,
                        _ => {}
                    }
                }
                _ => {}
            }
            if item.Size == 0 {
                break;
            }
            off += item.Size as usize;
        }
        out.virtualization = IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED).as_bool();
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct MemRaw {
    pub total: u64,
    pub avail: u64,
    pub commit: u64,
    pub commit_limit: u64,
    pub cached: u64,
    pub paged: u64,
    pub nonpaged: u64,
    pub processes: u32,
    pub threads: u32,
    pub handles: u32,
}

pub fn memory() -> MemRaw {
    let mut m = MemRaw::default();
    unsafe {
        let mut st = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut st).is_ok() {
            m.total = st.ullTotalPhys;
            m.avail = st.ullAvailPhys;
        }
        let mut pi = PERFORMANCE_INFORMATION { cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
        if GetPerformanceInfo(&mut pi, pi.cb).is_ok() {
            let pg = pi.PageSize as u64;
            m.commit = pi.CommitTotal as u64 * pg;
            m.commit_limit = pi.CommitLimit as u64 * pg;
            m.cached = pi.SystemCache as u64 * pg;
            m.paged = pi.KernelPaged as u64 * pg;
            m.nonpaged = pi.KernelNonpaged as u64 * pg;
            m.processes = pi.ProcessCount;
            m.threads = pi.ThreadCount;
            m.handles = pi.HandleCount;
        }
    }
    m
}

#[derive(Clone, Debug)]
pub struct GpuAdapter {
    pub name: String,
    pub luid: String,
    pub dedicated: u64,
    pub shared: u64,
}

pub fn gpu_adapters() -> Vec<GpuAdapter> {
    let mut out = Vec::new();
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        let mut i = 0;
        while let Ok(a) = f.EnumAdapters1(i) {
            i += 1;
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let luid = format!("luid_0x{:08x}_0x{:08x}", d.AdapterLuid.HighPart as u32, d.AdapterLuid.LowPart);
            if out.iter().any(|g: &GpuAdapter| g.luid == luid) {
                continue;
            }
            out.push(GpuAdapter {
                name: from_wide(&d.Description),
                luid,
                dedicated: d.DedicatedVideoMemory as u64,
                shared: d.SharedSystemMemory as u64,
            });
        }
    }
    out
}

#[allow(dead_code)]
fn _unused(_: HANDLE) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_registry_strings() {
        let data: Vec<u8> = crate::win::wide("abc").iter().flat_map(|c| c.to_le_bytes()).collect();
        assert_eq!(reg_string(&data), "abc");
    }

    #[test]
    fn lists_services_and_sessions() {
        let mut cache = HashMap::new();
        let s = list_services(&mut cache).expect("services");
        assert!(s.len() > 20, "expected many services, got {}", s.len());
        assert!(s.iter().any(|x| x.state == SvcState::Running));
        assert!(!list_sessions().is_empty());
    }

    #[test]
    fn reads_cpu_and_memory() {
        let mut c = CpuStatic::default();
        cpu_topology(&mut c);
        assert!(c.cores >= 1 && c.sockets >= 1);
        let m = memory();
        assert!(m.total > m.avail && m.processes > 10);
    }
}
