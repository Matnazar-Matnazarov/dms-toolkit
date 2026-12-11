//! dms-doctor: health checks for a DMS desktop.
//!
//! `dms-doctor`           run every check and print a report (exit 1 if any failed)
//! `dms-doctor --json`    same, as JSON (for a bar widget)
//! `dms-doctor --record`  append one shell-memory sample (run by a timer every 10 min)
//!
//! Memory samples: ~/.local/state/dms-toolkit/shell-mem.csv  (unix_seconds,pid,rss_kb)

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(PartialEq, Clone, Copy, Debug)]
enum Level {
    Ok,
    Warn,
    Fail,
}

struct Check {
    name: &'static str,
    level: Level,
    detail: String,
    fix: Option<String>,
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}

fn state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"))
        .join("dms-toolkit")
}

/// The DMS shell process: `qs -p <dir>/dms-shell/...`.
fn shell_pid() -> Option<u32> {
    let rd = fs::read_dir("/proc").ok()?;
    for e in rd.flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
        let Ok(cmd) = fs::read(format!("/proc/{pid}/cmdline")) else { continue };
        let args: Vec<&[u8]> = cmd.split(|&b| b == 0).collect();
        let is_qs = args.first().is_some_and(|a| a.ends_with(b"qs") || a.ends_with(b"quickshell"));
        if is_qs && args.iter().any(|a| a.windows(9).any(|w| w == b"dms-shell")) {
            return Some(pid);
        }
    }
    None
}

fn rss_kb(pid: u32) -> Option<u64> {
    let s = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    s.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|v| v.split_whitespace().next()?.parse().ok())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Growth in MB per hour over the samples of the current process (least squares), if
/// there are at least 3 samples spanning an hour.
pub fn growth_mb_per_hour(samples: &[(u64, u64)]) -> Option<f64> {
    if samples.len() < 3 || samples.last()?.0 - samples.first()?.0 < 3600 {
        return None;
    }
    let n = samples.len() as f64;
    let t0 = samples[0].0 as f64;
    let (mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0);
    for &(t, kb) in samples {
        let x = (t as f64 - t0) / 3600.0;
        let y = kb as f64 / 1024.0;
        sx += x;
        sy += y;
        sxx += x * x;
        sxy += x * y;
    }
    let d = n * sxx - sx * sx;
    (d.abs() > f64::EPSILON).then(|| (n * sxy - sx * sy) / d)
}

fn memory_samples(pid: u32) -> Vec<(u64, u64)> {
    fs::read_to_string(state_dir().join("shell-mem.csv"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let c: Vec<&str> = l.split(',').collect();
            (c.len() == 3 && c[1].parse::<u32>().ok()? == pid).then(|| Some((c[0].parse().ok()?, c[2].parse().ok()?)))?
        })
        .collect()
}

fn record() -> Result<(), String> {
    let pid = shell_pid().ok_or("DMS shell is not running")?;
    let kb = rss_kb(pid).ok_or("cannot read shell memory")?;
    fs::create_dir_all(state_dir()).map_err(|e| e.to_string())?;
    let path = state_dir().join("shell-mem.csv");
    // Keep the file small: at most ~2 weeks of 10-minute samples.
    let old = fs::read_to_string(&path).unwrap_or_default();
    let lines: Vec<&str> = old.lines().collect();
    let keep = lines.len().saturating_sub(2000);
    let mut f = fs::File::create(&path).map_err(|e| e.to_string())?;
    for l in &lines[keep..] {
        writeln!(f, "{l}").map_err(|e| e.to_string())?;
    }
    writeln!(f, "{},{pid},{kb}", now()).map_err(|e| e.to_string())
}

fn check_shell() -> Vec<Check> {
    let Some(pid) = shell_pid() else {
        return vec![Check { name: "DMS shell", level: Level::Fail, detail: "not running".into(), fix: Some("dms run (or log out and in)".into()) }];
    };
    let mb = rss_kb(pid).unwrap_or(0) / 1024;
    let samples = memory_samples(pid);
    let (level, detail) = match growth_mb_per_hour(&samples) {
        Some(g) if g > 15.0 => (Level::Warn, format!("{mb} MB, growing {g:.0} MB/h since start: a leak; `dms restart` frees it")),
        Some(g) => (if mb > 900 { Level::Warn } else { Level::Ok }, format!("{mb} MB, {g:+.1} MB/h")),
        None => (if mb > 900 { Level::Warn } else { Level::Ok }, format!("{mb} MB (growth known after an hour of samples)")),
    };
    let mut out = vec![Check { name: "Shell memory", level, detail, fix: None }];

    // Quickshell warns in its own log when Qt was updated under it.
    let log = run("qs", &["log", "--pid", &pid.to_string()]).or_else(|| run("qs", &["log"])).unwrap_or_default();
    if log.contains("without rebuilding the package") {
        out.push(Check {
            name: "Quickshell build",
            level: Level::Warn,
            detail: "built against an older Qt than installed: may crash".into(),
            fix: Some("rebuild quickshell for the current Qt (see dms-toolkit README)".into()),
        });
    } else {
        out.push(Check { name: "Quickshell build", level: Level::Ok, detail: "matches installed Qt".into(), fix: None });
    }
    let deprecated = log.matches("[Deprecation").count();
    if deprecated > 0 {
        out.push(Check {
            name: "Plugin deprecations",
            level: Level::Warn,
            detail: format!("{deprecated} warning(s): some plugins use widgets DMS will remove"),
            fix: Some("dms plugins update".into()),
        });
    }
    out
}

fn check_units() -> Vec<Check> {
    let mut out = vec![];
    for (scope, args) in [("system", vec!["--failed", "--no-legend", "--plain"]), ("user", vec!["--user", "--failed", "--no-legend", "--plain"])] {
        let text = run("systemctl", &args).unwrap_or_default();
        let units: Vec<&str> = text.lines().filter_map(|l| l.split_whitespace().next()).collect();
        out.push(if units.is_empty() {
            Check { name: if scope == "system" { "System services" } else { "User services" }, level: Level::Ok, detail: "none failed".into(), fix: None }
        } else {
            Check {
                name: if scope == "system" { "System services" } else { "User services" },
                level: Level::Fail,
                detail: format!("failed: {}", units.join(", ")),
                fix: Some(format!("journalctl {}-u {} -b", if scope == "user" { "--user " } else { "" }, units[0])),
            }
        });
    }
    out
}

fn check_disks() -> Vec<Check> {
    let text = run("df", &["-B1", "--output=target,used,avail", "-x", "tmpfs", "-x", "devtmpfs", "-x", "efivarfs", "-x", "overlay", "-x", "squashfs"]).unwrap_or_default();
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            let (used, avail): (u64, u64) = (c.get(1)?.parse().ok()?, c.get(2)?.parse().ok()?);
            let total = used + avail;
            if total < 4 << 30 || c[0].starts_with("/boot") || c[0].starts_with("/run") {
                return None;
            }
            let pct = used as f64 * 100.0 / total as f64;
            let level = if pct >= 95.0 { Level::Fail } else if pct >= 90.0 { Level::Warn } else { Level::Ok };
            Some(Check {
                name: "Disk",
                level,
                detail: format!("{} {:.0}% used, {:.1} GB free", c[0], pct, avail as f64 / (1u64 << 30) as f64),
                fix: (level != Level::Ok).then(|| "dms-clean scan --human".into()),
            })
        })
        .collect()
}

fn check_services() -> Vec<Check> {
    ["dms-netd.service"]
        .iter()
        .map(|u| {
            let active = run("systemctl", &["--user", "is-active", u]).is_some_and(|s| s.trim() == "active");
            Check {
                name: "Network daemon",
                level: if active { Level::Ok } else { Level::Warn },
                detail: format!("{u} {}", if active { "running" } else { "not running" }),
                fix: (!active).then(|| format!("systemctl --user enable --now {u}")),
            }
        })
        .collect()
}

fn check_updates() -> Vec<Check> {
    // checkupdates uses a private copy of the sync db: safe, no root.
    let Some(text) = run("checkupdates", &[]) else { return vec![] };
    let n = text.lines().filter(|l| !l.trim().is_empty()).count();
    let qt = text.lines().any(|l| l.starts_with("qt6-base ") || l.starts_with("quickshell "));
    vec![Check {
        name: "Updates",
        level: if n > 50 { Level::Warn } else { Level::Ok },
        detail: format!("{n} package update(s) pending{}", if qt { " (includes Qt/Quickshell: restart DMS after)" } else { "" }),
        fix: (n > 0).then(|| "sudo pacman -Syu".into()),
    }]
}

fn check_face() -> Vec<Check> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let ok = home.join(".face").exists();
    vec![Check {
        name: "Avatar",
        level: if ok { Level::Ok } else { Level::Warn },
        detail: if ok { "~/.face present".into() } else { "~/.face missing: lock screen shows a placeholder".into() },
        fix: (!ok).then(|| "copy a square picture to ~/.face".into()),
    }]
}

fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--record") {
        if let Err(e) = record() {
            eprintln!("dms-doctor: {e}");
            std::process::exit(1);
        }
        return;
    }
    let mut checks = check_shell();
    checks.extend(check_units());
    checks.extend(check_disks());
    checks.extend(check_services());
    checks.extend(check_face());
    if !args.iter().any(|a| a == "--quick") {
        checks.extend(check_updates());
    }
    let failed = checks.iter().any(|c| c.level == Level::Fail);

    if args.iter().any(|a| a == "--json") {
        let items: Vec<String> = checks
            .iter()
            .map(|c| {
                format!(
                    "{{\"name\":\"{}\",\"level\":\"{}\",\"detail\":\"{}\",\"fix\":{}}}",
                    json_escape(c.name),
                    match c.level { Level::Ok => "ok", Level::Warn => "warn", Level::Fail => "fail" },
                    json_escape(&c.detail),
                    c.fix.as_deref().map(|f| format!("\"{}\"", json_escape(f))).unwrap_or_else(|| "null".into())
                )
            })
            .collect();
        println!("[{}]", items.join(","));
    } else {
        for c in &checks {
            let mark = match c.level { Level::Ok => "✓", Level::Warn => "!", Level::Fail => "✗" };
            println!("{mark} {:<20} {}", c.name, c.detail);
            if let Some(f) = &c.fix {
                println!("  {:<20} fix: {f}", "");
            }
        }
    }
    std::process::exit(i32::from(failed));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_needs_an_hour_and_three_samples() {
        assert_eq!(growth_mb_per_hour(&[(0, 1024), (600, 2048)]), None);
        assert_eq!(growth_mb_per_hour(&[(0, 1024), (600, 2048), (1200, 3072)]), None);
    }

    #[test]
    fn growth_slope_in_mb_per_hour() {
        // +20 MB every hour
        let s: Vec<(u64, u64)> = (0..5).map(|h| (h * 3600, 400 * 1024 + h * 20 * 1024)).collect();
        let g = growth_mb_per_hour(&s).unwrap();
        assert!((g - 20.0).abs() < 1e-6, "{g}");
    }

    #[test]
    fn escapes_json() {
        assert_eq!(json_escape("a\"b\\c\n"), "a\\\"b\\\\c\\n");
    }
}
