use std::collections::HashMap;
use std::ffi::c_void;

use windows::Win32::Foundation::{
    CloseHandle, BOOL, FILETIME, HANDLE, HWND, LPARAM, MAX_PATH,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::{
    IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64, IMAGE_FILE_MACHINE_I386,
    IMAGE_FILE_MACHINE_UNKNOWN,
};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, ShellExecuteW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub unsafe fn pwstr_to_string(p: PWSTR) -> String {
    if p.is_null() { String::new() } else { unsafe { p.to_string().unwrap_or_default() } }
}

fn last_error(context: &str, e: windows::core::Error) -> String {
    let code = e.code().0 as u32;
    let hint = match code {
        0x8007_0005 => " (access denied: try Settings > Restart as administrator)",
        0x8007_0057 => " (the process has probably exited)",
        _ => "",
    };
    format!("{context}: {}{hint}", e.message().trim())
}

pub struct Proc(HANDLE);

impl Drop for Proc {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Proc {
    pub fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Result<Self, String> {
        unsafe { OpenProcess(access, false, pid) }
            .map(Proc)
            .map_err(|e| last_error(&format!("Could not open process {pid}"), e))
    }
    pub fn query(pid: u32) -> Option<Self> {
        Self::open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()
    }
    pub fn h(&self) -> HANDLE {
        self.0
    }
}

#[derive(Clone, Copy, Default)]
pub struct ProcFacts {
    pub private_ws: u64,
    pub handles: u32,
    pub priority: u32,
    pub efficiency: bool,
}

#[repr(C)]
#[allow(non_snake_case)]
struct MemCountersEx2 {
    cb: u32,
    PageFaultCount: u32,
    PeakWorkingSetSize: usize,
    WorkingSetSize: usize,
    QuotaPeakPagedPoolUsage: usize,
    QuotaPagedPoolUsage: usize,
    QuotaPeakNonPagedPoolUsage: usize,
    QuotaNonPagedPoolUsage: usize,
    PagefileUsage: usize,
    PeakPagefileUsage: usize,
    PrivateUsage: usize,
    PrivateWorkingSetSize: usize,
    SharedCommitUsage: u64,
}

pub fn proc_facts(p: &Proc) -> ProcFacts {
    let mut f = ProcFacts::default();
    unsafe {
        let mut m: MemCountersEx2 = std::mem::zeroed();
        m.cb = std::mem::size_of::<MemCountersEx2>() as u32;
        if K32GetProcessMemoryInfo(p.h(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb).as_bool() {
            f.private_ws = if m.PrivateWorkingSetSize > 0 { m.PrivateWorkingSetSize } else { m.WorkingSetSize } as u64;
        }
        let _ = GetProcessHandleCount(p.h(), &mut f.handles);
        f.priority = GetPriorityClass(p.h());
        f.efficiency = efficiency_state(p) && f.priority == IDLE_PRIORITY_CLASS.0;
    }
    f
}

fn efficiency_state(p: &Proc) -> bool {
    let mut s = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ..Default::default()
    };
    unsafe {
        GetProcessInformation(
            p.h(),
            ProcessPowerThrottling,
            &mut s as *mut _ as *mut c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
        .is_ok()
            && (s.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED) != 0
    }
}

pub fn is_critical(p: &Proc) -> bool {
    let mut b = BOOL(0);
    unsafe { IsProcessCritical(p.h(), &mut b).is_ok() && b.as_bool() }
}

pub fn arch(p: &Proc) -> &'static str {
    let mut pm = IMAGE_FILE_MACHINE_UNKNOWN;
    let mut nm = IMAGE_FILE_MACHINE_UNKNOWN;
    if unsafe { IsWow64Process2(p.h(), &mut pm, Some(&mut nm)) }.is_err() {
        return "";
    }
    let m: IMAGE_FILE_MACHINE = if pm == IMAGE_FILE_MACHINE_UNKNOWN { nm } else { pm };
    match m {
        IMAGE_FILE_MACHINE_AMD64 => "x64",
        IMAGE_FILE_MACHINE_I386 => "x86",
        IMAGE_FILE_MACHINE_ARM64 => "ARM64",
        _ => "",
    }
}

pub fn session_of(pid: u32) -> u32 {
    let mut s = 0u32;
    unsafe {
        let _ = ProcessIdToSessionId(pid, &mut s);
    }
    s
}

pub fn start_time(p: &Proc) -> u64 {
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    if unsafe { GetProcessTimes(p.h(), &mut c, &mut e, &mut k, &mut u) }.is_err() {
        return 0;
    }
    let t = ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64;
    (t / 10_000_000).saturating_sub(11_644_473_600)
}

pub fn terminate(pid: u32) -> Result<(), String> {
    let p = Proc::open(pid, PROCESS_TERMINATE)?;
    unsafe { TerminateProcess(p.h(), 1) }.map_err(|e| last_error(&format!("Could not end process {pid}"), e))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Priority {
    Realtime,
    High,
    AboveNormal,
    Normal,
    BelowNormal,
    Low,
}

impl Priority {
    pub const ALL: [Priority; 6] = [
        Priority::Realtime,
        Priority::High,
        Priority::AboveNormal,
        Priority::Normal,
        Priority::BelowNormal,
        Priority::Low,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Priority::Realtime => "Realtime",
            Priority::High => "High",
            Priority::AboveNormal => "Above normal",
            Priority::Normal => "Normal",
            Priority::BelowNormal => "Below normal",
            Priority::Low => "Low",
        }
    }
    fn class(self) -> PROCESS_CREATION_FLAGS {
        match self {
            Priority::Realtime => REALTIME_PRIORITY_CLASS,
            Priority::High => HIGH_PRIORITY_CLASS,
            Priority::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
            Priority::Normal => NORMAL_PRIORITY_CLASS,
            Priority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
            Priority::Low => IDLE_PRIORITY_CLASS,
        }
    }
    pub fn from_class(c: u32) -> Option<Priority> {
        Priority::ALL.into_iter().find(|p| p.class().0 == c)
    }
}

pub fn set_priority(pid: u32, pr: Priority) -> Result<(), String> {
    let p = Proc::open(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION)?;
    unsafe { SetPriorityClass(p.h(), pr.class()) }.map_err(|e| last_error("Could not set priority", e))
}

pub fn affinity(pid: u32) -> Result<(usize, usize), String> {
    let p = Proc::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let (mut a, mut s) = (0usize, 0usize);
    unsafe { GetProcessAffinityMask(p.h(), &mut a, &mut s) }.map_err(|e| last_error("Could not read affinity", e))?;
    Ok((a, s))
}

pub fn set_affinity(pid: u32, mask: usize) -> Result<(), String> {
    if mask == 0 {
        return Err("Pick at least one processor".into());
    }
    let p = Proc::open(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION)?;
    unsafe { SetProcessAffinityMask(p.h(), mask) }.map_err(|e| last_error("Could not set affinity", e))
}

pub fn set_efficiency(pid: u32, on: bool) -> Result<(), String> {
    let p = Proc::open(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION)?;
    let s = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
    };
    unsafe {
        SetProcessInformation(
            p.h(),
            ProcessPowerThrottling,
            &s as *const _ as *const c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
        .map_err(|e| last_error("Could not change efficiency mode", e))?;
        SetPriorityClass(p.h(), if on { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS })
            .map_err(|e| last_error("Could not change priority", e))
    }
}

#[derive(Clone, Debug)]
pub struct WinInfo {
    pub hwnd: isize,
    pub title: String,
    pub hung: bool,
}

pub fn app_windows() -> HashMap<u32, WinInfo> {
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(lp.0 as *mut Vec<(u32, WinInfo)>);
            if !IsWindowVisible(hwnd).as_bool() {
                return true.into();
            }
            if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
                if !owner.is_invalid() {
                    return true.into();
                }
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 {
                return true.into();
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut c_void, 4).is_ok()
                && cloaked != 0
            {
                return true.into();
            }
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut buf);
            if n <= 0 {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            out.push((
                pid,
                WinInfo {
                    hwnd: hwnd.0 as isize,
                    title: String::from_utf16_lossy(&buf[..n as usize]),
                    hung: IsHungAppWindow(hwnd).as_bool(),
                },
            ));
            true.into()
        }
    }
    let mut v: Vec<(u32, WinInfo)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    let mut map = HashMap::new();
    for (pid, w) in v {
        map.entry(pid).or_insert(w);
    }
    map
}

pub fn switch_to(hwnd: isize) {
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

fn shell(verb: &str, file: &str, params: &str) -> Result<(), String> {
    let r = unsafe {
        ShellExecuteW(
            HWND::default(),
            &HSTRING::from(verb),
            &HSTRING::from(file),
            &HSTRING::from(params),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(match r.0 as isize {
            2 | 3 => format!("Windows cannot find '{file}'"),
            5 => "Access denied".to_string(),
            1223 => "Cancelled".to_string(),
            n => format!("Could not start '{file}' (error {n})"),
        })
    }
}

pub fn open_location(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("The file location is not available for this process".into());
    }
    shell("open", "explorer.exe", &format!("/select,\"{path}\""))
}

pub fn properties(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("Properties are not available for this process".into());
    }
    let verb = wide("properties");
    let file = wide(path);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOW.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| last_error("Could not open properties", e))
}

pub fn search_online(term: &str) -> Result<(), String> {
    let q: String = term
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    shell("open", &format!("https://duckduckgo.com/?q={q}"), "")
}

pub fn open_url_or_file(target: &str) -> Result<(), String> {
    shell("open", target, "")
}

pub fn split_command(cmd: &str) -> (String, String) {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
        }
        return (rest.to_string(), String::new());
    }
    let lower = cmd.to_ascii_lowercase();
    if let Some(i) = lower.find(".exe") {
        let end = i + 4;
        if end == cmd.len() || cmd.as_bytes()[end] == b' ' {
            return (cmd[..end].to_string(), cmd[end..].trim().to_string());
        }
    }
    match cmd.split_once(' ') {
        Some((a, b)) => (a.to_string(), b.trim().to_string()),
        None => (cmd.to_string(), String::new()),
    }
}

pub fn run(cmd: &str, admin: bool) -> Result<(), String> {
    if cmd.trim().is_empty() {
        return Err("Type the name of a program, folder, document or internet resource".into());
    }
    let (prog, args) = split_command(cmd);
    shell(if admin { "runas" } else { "open" }, &prog, &args)
}

pub fn browse_for_program() -> Option<String> {
    let filter: Vec<u16> = "Programs\0*.exe;*.com;*.bat;*.cmd;*.lnk;*.msc\0All files\0*.*\0\0".encode_utf16().collect();
    let mut file = vec![0u16; 1024];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        Some(from_wide(&file))
    } else {
        None
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return false;
        }
        let mut el = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            tok,
            TokenElevation,
            Some(&mut el as *mut _ as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(tok);
        ok && el.TokenIsElevated != 0
    }
}

pub fn restart_as_admin() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    shell("runas", &exe.to_string_lossy(), "")?;
    std::process::exit(0);
}

#[derive(Clone, Default, Debug)]
pub struct FileInfo {
    pub description: String,
    pub company: String,
}

pub fn file_info(path: &str) -> FileInfo {
    let mut out = FileInfo::default();
    if path.is_empty() {
        return out;
    }
    let p = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&p, None);
        if size == 0 {
            return out;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(&p, 0, size, buf.as_mut_ptr() as *mut c_void).is_err() {
            return out;
        }
        let mut langs: Vec<String> = Vec::new();
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if VerQueryValueW(buf.as_ptr() as *const c_void, &HSTRING::from("\\VarFileInfo\\Translation"), &mut ptr, &mut len)
            .as_bool()
            && len >= 4
        {
            let pairs = std::slice::from_raw_parts(ptr as *const u16, (len / 2) as usize);
            for c in pairs.chunks(2) {
                if c.len() == 2 {
                    langs.push(format!("{:04x}{:04x}", c[0], c[1]));
                }
            }
        }
        langs.extend(["040904b0".to_string(), "040904e4".to_string(), "000004b0".to_string()]);
        let query = |lang: &str, key: &str| -> Option<String> {
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let mut len = 0u32;
            let q = HSTRING::from(format!("\\StringFileInfo\\{lang}\\{key}"));
            if VerQueryValueW(buf.as_ptr() as *const c_void, &q, &mut ptr, &mut len).as_bool() && len > 0 {
                let s = std::slice::from_raw_parts(ptr as *const u16, len as usize);
                let v = from_wide(s).trim().to_string();
                if !v.is_empty() {
                    return Some(v);
                }
            }
            None
        };
        for l in &langs {
            if out.description.is_empty() {
                if let Some(v) = query(l, "FileDescription") {
                    out.description = v;
                }
            }
            if out.company.is_empty() {
                if let Some(v) = query(l, "CompanyName") {
                    out.company = v;
                }
            }
        }
    }
    out
}

pub fn exe_path_of(pid: u32) -> String {
    let Some(p) = Proc::query(pid) else { return String::new() };
    let mut buf = [0u16; MAX_PATH as usize * 2];
    let mut len = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(p.h(), PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.is_ok() {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(j) = after.find('%') {
            let name = &after[..j];
            match std::env::var(name) {
                Ok(v) if !name.is_empty() => out.push_str(&v),
                _ => {
                    out.push('%');
                    out.push_str(name);
                    out.push('%');
                }
            }
            rest = &after[j + 1..];
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_commands() {
        assert_eq!(split_command("\"C:\\a b\\x.exe\" -y"), ("C:\\a b\\x.exe".into(), "-y".into()));
        assert_eq!(split_command("C:\\a b\\x.exe --min"), ("C:\\a b\\x.exe".into(), "--min".into()));
        assert_eq!(split_command("notepad file.txt"), ("notepad".into(), "file.txt".into()));
        assert_eq!(split_command("cmd"), ("cmd".into(), "".into()));
    }

    #[test]
    fn expands_env() {
        unsafe { std::env::set_var("TS_TEST_VAR", "X") };
        assert_eq!(expand_env("a%TS_TEST_VAR%b"), "aXb");
        assert_eq!(expand_env("%NOPE_NOT_SET%\\x"), "%NOPE_NOT_SET%\\x");
        assert_eq!(expand_env("100%"), "100%");
    }
}
