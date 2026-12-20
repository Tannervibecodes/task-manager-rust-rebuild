use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Processes,
    Performance,
    AppHistory,
    Startup,
    Users,
    Details,
    Services,
    Settings,
}

impl Page {
    pub const NAV: [Page; 7] =
        [Page::Processes, Page::Performance, Page::AppHistory, Page::Startup, Page::Users, Page::Details, Page::Services];
    pub fn label(self) -> &'static str {
        match self {
            Page::Processes => "Processes",
            Page::Performance => "Performance",
            Page::AppHistory => "App history",
            Page::Startup => "Startup apps",
            Page::Users => "Users",
            Page::Details => "Details",
            Page::Services => "Services",
            Page::Settings => "Settings",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Page::Processes => "☰",
            Page::Performance => "📈",
            Page::AppHistory => "🕘",
            Page::Startup => "🚀",
            Page::Users => "👥",
            Page::Details => "📋",
            Page::Services => "⚙",
            Page::Settings => "🔧",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Page::Processes => "processes",
            Page::Performance => "performance",
            Page::AppHistory => "apphistory",
            Page::Startup => "startup",
            Page::Users => "users",
            Page::Details => "details",
            Page::Services => "services",
            Page::Settings => "settings",
        }
    }
    fn from_key(s: &str) -> Option<Page> {
        Page::NAV.into_iter().chain([Page::Settings]).find(|p| p.key() == s)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speed {
    High,
    Normal,
    Low,
    Paused,
}

impl Speed {
    pub const ALL: [Speed; 4] = [Speed::High, Speed::Normal, Speed::Low, Speed::Paused];
    pub fn ms(self) -> u64 {
        match self {
            Speed::High => 500,
            Speed::Normal => 1000,
            Speed::Low => 4000,
            Speed::Paused => 0,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Speed::High => "High (every 0.5 s)",
            Speed::Normal => "Normal (every second)",
            Speed::Low => "Low (every 4 s)",
            Speed::Paused => "Paused",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    pub start_page: Page,
    pub speed: Speed,
    pub always_on_top: bool,
    pub minimize_on_use: bool,
    pub confirm_efficiency: bool,
    pub history_all: bool,
    pub nav_collapsed: bool,
    pub per_core: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Theme::System,
            start_page: Page::Processes,
            speed: Speed::Normal,
            always_on_top: false,
            minimize_on_use: false,
            confirm_efficiency: true,
            history_all: false,
            nav_collapsed: false,
            per_core: false,
        }
    }
}

pub fn data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    let dir = PathBuf::from(base).join("Taskscope");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings::default();
        if let Some(text) = data_dir().and_then(|d| std::fs::read_to_string(d.join("settings.ini")).ok()) {
            s.apply(&text);
        }
        s
    }

    fn apply(&mut self, text: &str) {
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let b = v == "true";
            match k {
                "theme" => {
                    self.theme = match v {
                        "light" => Theme::Light,
                        "dark" => Theme::Dark,
                        _ => Theme::System,
                    }
                }
                "start_page" => self.start_page = Page::from_key(v).unwrap_or(Page::Processes),
                "speed" => {
                    self.speed = match v {
                        "high" => Speed::High,
                        "low" => Speed::Low,
                        "paused" => Speed::Paused,
                        _ => Speed::Normal,
                    }
                }
                "always_on_top" => self.always_on_top = b,
                "minimize_on_use" => self.minimize_on_use = b,
                "confirm_efficiency" => self.confirm_efficiency = b,
                "history_all" => self.history_all = b,
                "nav_collapsed" => self.nav_collapsed = b,
                "per_core" => self.per_core = b,
                _ => {}
            }
        }
    }

    pub fn serialize(&self) -> String {
        let theme = match self.theme {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        };
        let speed = match self.speed {
            Speed::High => "high",
            Speed::Normal => "normal",
            Speed::Low => "low",
            Speed::Paused => "paused",
        };
        format!(
            "theme={theme}\nstart_page={}\nspeed={speed}\nalways_on_top={}\nminimize_on_use={}\nconfirm_efficiency={}\nhistory_all={}\nnav_collapsed={}\nper_core={}\n",
            self.start_page.key(),
            self.always_on_top,
            self.minimize_on_use,
            self.confirm_efficiency,
            self.history_all,
            self.nav_collapsed,
            self.per_core
        )
    }

    pub fn save(&self) {
        if let Some(d) = data_dir() {
            let _ = std::fs::write(d.join("settings.ini"), self.serialize());
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Usage {
    pub cpu_secs: f64,
    pub is_app: bool,
    pub exe: String,
}

#[derive(Clone, Debug)]
pub struct History {
    pub since: u64,
    pub apps: HashMap<String, Usage>,
    dirty: bool,
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl History {
    pub fn empty() -> History {
        History { since: now_unix(), apps: HashMap::new(), dirty: true }
    }

    pub fn load() -> History {
        let Some(text) = data_dir().and_then(|d| std::fs::read_to_string(d.join("history.tsv")).ok()) else {
            return History::empty();
        };
        History::parse(&text)
    }

    pub fn parse(text: &str) -> History {
        let mut h = History::empty();
        h.dirty = false;
        for line in text.lines() {
            if let Some(s) = line.strip_prefix("#since\t") {
                h.since = s.trim().parse().unwrap_or(h.since);
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() >= 4 {
                h.apps.insert(
                    f[0].to_string(),
                    Usage { cpu_secs: f[1].parse().unwrap_or(0.0), is_app: f[2] == "1", exe: f[3].to_string() },
                );
            }
        }
        h
    }

    pub fn serialize(&self) -> String {
        let mut s = format!("#since\t{}\n", self.since);
        let mut keys: Vec<&String> = self.apps.keys().collect();
        keys.sort();
        for k in keys {
            let u = &self.apps[k];
            let name = k.replace(['\t', '\n'], " ");
            s.push_str(&format!("{name}\t{:.3}\t{}\t{}\n", u.cpu_secs, u.is_app as u8, u.exe));
        }
        s
    }

    pub fn add(&mut self, name: &str, exe: &str, cpu_secs: f64, is_app: bool) {
        if cpu_secs <= 0.0 && !is_app {
            return;
        }
        let e = self.apps.entry(name.to_string()).or_default();
        e.cpu_secs += cpu_secs.max(0.0);
        e.is_app |= is_app;
        if e.exe.is_empty() {
            e.exe = exe.to_string();
        }
        self.dirty = true;
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        if let Some(d) = data_dir() {
            if std::fs::write(d.join("history.tsv"), self.serialize()).is_ok() {
                self.dirty = false;
            }
        }
    }

    pub fn clear(&mut self) {
        *self = History::empty();
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            theme: Theme::Dark,
            start_page: Page::Services,
            speed: Speed::Low,
            always_on_top: true,
            minimize_on_use: true,
            confirm_efficiency: false,
            history_all: true,
            nav_collapsed: true,
            per_core: true,
        };
        let mut t = Settings::default();
        t.apply(&s.serialize());
        assert_eq!(s, t);
    }

    #[test]
    fn history_round_trip() {
        let mut h = History::empty();
        h.add("Code Editor", r"C:\x\code.exe", 12.5, true);
        h.add("Code Editor", r"C:\x\code.exe", 0.5, false);
        h.add("svc", "", 1.0, false);
        let p = History::parse(&h.serialize());
        assert_eq!(p.since, h.since);
        assert!((p.apps["Code Editor"].cpu_secs - 13.0).abs() < 1e-6);
        assert!(p.apps["Code Editor"].is_app && !p.apps["svc"].is_app);
    }
}
