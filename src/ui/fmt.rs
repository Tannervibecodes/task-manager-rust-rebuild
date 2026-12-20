pub fn bytes(b: u64) -> String {
    let b = b as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} TB", b / 1024f64.powi(4))
    } else if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} GB", b / 1024f64.powi(3))
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024f64.powi(2))
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{b:.0} B")
    }
}

pub fn rate(bps: f64) -> String {
    if bps >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} GB/s", bps / 1024f64.powi(3))
    } else if bps >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", bps / 1024f64.powi(2))
    } else if bps >= 1024.0 {
        format!("{:.0} KB/s", bps / 1024.0)
    } else {
        format!("{:.0} B/s", bps)
    }
}

pub fn bits(bytes_per_s: f64) -> String {
    let b = bytes_per_s * 8.0;
    if b >= 1e9 {
        format!("{:.1} Gbps", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} Mbps", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} Kbps", b / 1e3)
    } else {
        format!("{b:.0} bps")
    }
}

pub fn pct(v: f32) -> String {
    if v > 0.0 && v < 0.1 { "0.1%".into() } else { format!("{v:.0}%") }
}

pub fn pct1(v: f32) -> String {
    format!("{v:.1}%")
}

pub fn uptime(s: u64) -> String {
    format!("{}:{:02}:{:02}:{:02}", s / 86400, (s / 3600) % 24, (s / 60) % 60, s % 60)
}

pub fn cpu_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

pub fn ghz(v: f32) -> String {
    format!("{v:.2} GHz")
}

pub fn date(unix: u64) -> String {
    let days = (unix / 86400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(bytes(1536), "2 KB");
        assert_eq!(bytes(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
        assert_eq!(bits(1000.0), "8 Kbps");
        assert_eq!(rate(2.0 * 1024.0 * 1024.0), "2.0 MB/s");
        assert_eq!(uptime(90061), "1:01:01:01");
        assert_eq!(cpu_time(3725.0), "1:02:05");
        assert_eq!(pct(0.05), "0.1%");
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400), "2000-02-29");
    }
}
