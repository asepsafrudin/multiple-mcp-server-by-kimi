//! System information and environment utilities.
//! Mirrors `servers/core/system.py`. The implementation is Linux/WSL2-specific
//! (reads `/proc`), matching the current deployment target.

use serde_json::json;

pub fn get_system_info() -> serde_json::Value {
    let mem = memory_info();
    let (total_kb, avail_kb) = mem.unwrap_or((0, 0));
    let total_bytes = total_kb.saturating_mul(1024);
    let used_bytes = total_kb.saturating_sub(avail_kb).saturating_mul(1024);
    let memory_percent = if total_bytes > 0 {
        round2(used_bytes as f64 / total_bytes as f64 * 100.0)
    } else {
        0.0
    };

    json!({
        "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false),
        "os": os_name(),
        "os_version": os_release(),
        "architecture": std::env::consts::ARCH,
        "hostname": hostname(),
        "cpu_cores": cpu_count(),
        "cpu_percent": cpu_percent(),
        "memory_total_gb": round2(total_bytes as f64 / (1024.0_f64.powi(3))),
        "memory_used_gb": round2(used_bytes as f64 / (1024.0_f64.powi(3))),
        "memory_percent": memory_percent,
        "cwd": std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        // Python used to report its own runtime; kept for key-compatibility.
        "python_version": null,
    })
}

pub fn get_env_variable(name: &str) -> serde_json::Value {
    match std::env::var(name) {
        Err(_) => json!({ "found": false, "value": null }),
        Ok(value) => {
            let lowered = name.to_lowercase();
            const SENSITIVE: &[&str] = &[
                "password",
                "secret",
                "token",
                "api_key",
                "apikey",
                "private_key",
                "credential",
            ];
            if SENSITIVE.iter().any(|k| lowered.contains(k)) {
                json!({
                    "found": true,
                    "value": "<redacted>",
                    "note": "Sensitive key redacted"
                })
            } else {
                json!({ "found": true, "value": value })
            }
        }
    }
}

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "linux" => "Linux",
        "macos" => "Darwin",
        "windows" => "Windows",
        other => other,
    }
}

fn os_release() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string())
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown".to_string())
}

fn cpu_count() -> u64 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .unwrap_or(1)
}

fn memory_info() -> Option<(u64, u64)> {
    let s = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total = 0u64;
    let mut available = 0u64;
    for line in s.lines() {
        if let Some(v) = line.strip_prefix("MemTotal:") {
            total = parse_kb(v);
        } else if let Some(v) = line.strip_prefix("MemAvailable:") {
            available = parse_kb(v);
        }
    }
    Some((total, available))
}

fn parse_kb(v: &str) -> u64 {
    v.trim().trim_end_matches("kB").trim().parse().unwrap_or(0)
}

fn cpu_percent() -> f64 {
    let first = read_cpu_times();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let second = read_cpu_times();

    match (first, second) {
        (Some((t1, i1)), Some((t2, i2))) => {
            let total_delta = t2.saturating_sub(t1);
            let idle_delta = i2.saturating_sub(i1);
            if total_delta == 0 {
                0.0
            } else {
                round2(total_delta.saturating_sub(idle_delta) as f64 / total_delta as f64 * 100.0)
            }
        }
        _ => 0.0,
    }
}

/// Returns (total_ticks, idle_ticks) from the aggregate `cpu` line of `/proc/stat`.
fn read_cpu_times() -> Option<(u64, u64)> {
    let s = std::fs::read_to_string("/proc/stat").ok()?;
    let line = s.lines().find(|l| l.starts_with("cpu "))?;
    let mut fields = line.split_whitespace().skip(1);

    let user: u64 = fields.next()?.parse().ok()?;
    let nice: u64 = fields.next()?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    let idle: u64 = fields.next()?.parse().ok()?;
    let iowait: u64 = fields.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let irq: u64 = fields.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let softirq: u64 = fields.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let steal: u64 = fields.next().and_then(|x| x.parse().ok()).unwrap_or(0);

    let total = user + nice + system + idle + iowait + irq + softirq + steal;
    let idle_total = idle + iowait;
    Some((total, idle_total))
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::parse_kb;

    #[test]
    fn parses_kb_suffix() {
        assert_eq!(parse_kb(" 1024 kB "), 1024);
        assert_eq!(parse_kb("0 kB"), 0);
        assert_eq!(parse_kb("not-a-number"), 0);
    }
}
