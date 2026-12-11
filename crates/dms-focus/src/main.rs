//! dms-focus: focus sessions for DMS on niri.
//!
//! `dms-focus on [minutes]`  do-not-disturb on, distracting apps parked on an empty
//!                           workspace, and an automatic end after `minutes` (default 50,
//!                           0 = until `off`)
//! `dms-focus off`           end now: notifications back, parked windows returned
//! `dms-focus toggle [minutes]`
//! `dms-focus status`        JSON: { active, until_ms, parked }
//!
//! Config (optional): ~/.config/dms-toolkit/focus.json
//!   { "minutes": 50, "park": ["org.telegram.desktop", "discord"] }

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const END_UNIT: &str = "dms-focus-end";

#[derive(Deserialize)]
#[serde(default)]
struct Config {
    minutes: u64,
    park: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            minutes: 50,
            park: ["org.telegram.desktop", "discord", "vesktop", "Slack", "whatsapp"].map(String::from).to_vec(),
        }
    }
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
struct Parked {
    window_id: u64,
    /// niri workspace id the window came from (ids are stable, indexes are not).
    from_workspace_id: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    active: bool,
    until_ms: u64,
    parked: Vec<Parked>,
}

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback))
}

fn state_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("dms-focus.json")
}

fn load_config() -> Config {
    fs::read_to_string(env_dir("XDG_CONFIG_HOME", ".config").join("dms-toolkit/focus.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn load_state() -> State {
    fs::read_to_string(state_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_state(s: &State) {
    if let Ok(b) = serde_json::to_vec(s) {
        let _ = fs::write(state_path(), b);
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn niri_json(what: &str) -> Vec<Value> {
    run("niri", &["msg", "-j", what]).and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok()).unwrap_or_default()
}

fn notify(title: &str, body: &str) {
    let _ = Command::new("notify-send").args(["-a", "Focus", "-i", "preferences-desktop-notification-bell", title, body]).status();
}

/// Window ids to park: app_id matches a configured name (case-insensitive, substring).
pub fn windows_to_park(windows: &[Value], park: &[String]) -> Vec<(u64, u64)> {
    windows
        .iter()
        .filter_map(|w| {
            let app = w["app_id"].as_str()?.to_ascii_lowercase();
            let hit = park.iter().any(|p| !p.is_empty() && app.contains(&p.to_ascii_lowercase()));
            hit.then(|| Some((w["id"].as_u64()?, w["workspace_id"].as_u64()?)))?
        })
        .collect()
}

/// Index of the trailing empty workspace on the output that holds `workspace_id`.
pub fn parking_index(workspaces: &[Value], workspace_id: u64) -> Option<u64> {
    let output = workspaces.iter().find(|w| w["id"].as_u64() == Some(workspace_id))?["output"].as_str()?.to_string();
    workspaces.iter().filter(|w| w["output"].as_str() == Some(output.as_str())).filter_map(|w| w["idx"].as_u64()).max()
}

fn move_window(window_id: u64, idx: u64) -> bool {
    run("niri", &["msg", "action", "move-window-to-workspace", "--window-id", &window_id.to_string(), "--focus", "false", &idx.to_string()]).is_some()
}

fn on(minutes: u64) -> Result<(), String> {
    let cfg = load_config();
    let mut st = load_state();
    // DND first: the part that matters most should not wait on anything else.
    let dnd = if minutes > 0 {
        run("dms", &["ipc", "call", "notifications", "enableDoNotDisturbFor", &minutes.to_string()])
    } else {
        run("dms", &["ipc", "call", "notifications", "enableDoNotDisturbIndefinitely"])
    };
    if dnd.is_none() {
        return Err("could not reach DMS (dms ipc call notifications …)".into());
    }

    if !st.active {
        let workspaces = niri_json("workspaces");
        for (window_id, ws) in windows_to_park(&niri_json("windows"), &cfg.park) {
            if let Some(idx) = parking_index(&workspaces, ws) {
                if move_window(window_id, idx) {
                    st.parked.push(Parked { window_id, from_workspace_id: ws });
                }
            }
        }
    }

    let _ = run("systemctl", &["--user", "stop", &format!("{END_UNIT}.timer")]);
    if minutes > 0 {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let spec = format!("{minutes}m");
        let _ = run(
            "systemd-run",
            &["--user", "--collect", &format!("--unit={END_UNIT}"), &format!("--on-active={spec}"), "--timer-property=AccuracySec=1s", &exe.to_string_lossy(), "off", "--ended"],
        );
    }
    st.active = true;
    st.until_ms = if minutes > 0 { now_ms() + minutes * 60_000 } else { 0 };
    save_state(&st);
    let parked = st.parked.len();
    notify(
        "Focus on",
        &format!(
            "{}{}",
            if minutes > 0 { format!("Notifications paused for {minutes} min.") } else { "Notifications paused until you end focus.".into() },
            if parked > 0 { format!(" {parked} distracting window(s) moved aside.") } else { String::new() }
        ),
    );
    Ok(())
}

fn off(ended_by_timer: bool) -> Result<(), String> {
    let mut st = load_state();
    let _ = run("dms", &["ipc", "call", "notifications", "disableDoNotDisturb"]);
    if !ended_by_timer {
        let _ = run("systemctl", &["--user", "stop", &format!("{END_UNIT}.timer")]);
    }
    let workspaces = niri_json("workspaces");
    let windows = niri_json("windows");
    let mut restored = 0;
    for p in &st.parked {
        let alive = windows.iter().any(|w| w["id"].as_u64() == Some(p.window_id));
        let idx = workspaces.iter().find(|w| w["id"].as_u64() == Some(p.from_workspace_id)).and_then(|w| w["idx"].as_u64());
        if let (true, Some(idx)) = (alive, idx) {
            if move_window(p.window_id, idx) {
                restored += 1;
            }
        }
    }
    let was_active = st.active;
    st = State::default();
    save_state(&st);
    if was_active {
        notify(
            if ended_by_timer { "Focus session done" } else { "Focus off" },
            &if restored > 0 { format!("Notifications are back. {restored} window(s) returned.") } else { "Notifications are back.".into() },
        );
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let minutes_arg = |i: usize| args.get(i).and_then(|m| m.parse::<u64>().ok());
    let res = match args.first().map(String::as_str) {
        Some("on") => on(minutes_arg(1).unwrap_or_else(|| load_config().minutes)),
        Some("off") => off(args.iter().any(|a| a == "--ended")),
        Some("toggle") => {
            if load_state().active {
                off(false)
            } else {
                on(minutes_arg(1).unwrap_or_else(|| load_config().minutes))
            }
        }
        Some("status") => {
            let st = load_state();
            println!("{}", serde_json::to_string(&st).unwrap_or_default());
            Ok(())
        }
        _ => Err("usage: dms-focus on [minutes] | off | toggle [minutes] | status".into()),
    };
    if let Err(e) = res {
        eprintln!("dms-focus: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_windows_by_app_id() {
        let windows = vec![
            json!({"id": 1, "app_id": "org.telegram.desktop", "workspace_id": 2}),
            json!({"id": 2, "app_id": "com.mitchellh.ghostty", "workspace_id": 2}),
            json!({"id": 3, "app_id": null, "workspace_id": 2}),
            json!({"id": 4, "app_id": "Discord", "workspace_id": 6}),
        ];
        let park = vec!["org.telegram.desktop".to_string(), "discord".to_string(), String::new()];
        assert_eq!(windows_to_park(&windows, &park), vec![(1, 2), (4, 6)]);
    }

    #[test]
    fn parks_on_last_workspace_of_same_output() {
        let ws = vec![
            json!({"id": 2, "idx": 1, "output": "eDP-1"}),
            json!({"id": 6, "idx": 2, "output": "eDP-1"}),
            json!({"id": 9, "idx": 1, "output": "HDMI-A-1"}),
            json!({"id": 10, "idx": 2, "output": "HDMI-A-1"}),
            json!({"id": 11, "idx": 3, "output": "HDMI-A-1"}),
        ];
        assert_eq!(parking_index(&ws, 2), Some(2));
        assert_eq!(parking_index(&ws, 9), Some(3));
        assert_eq!(parking_index(&ws, 99), None);
    }

    #[test]
    fn config_defaults_and_partial_json() {
        let c: Config = serde_json::from_str(r#"{"minutes": 25}"#).unwrap();
        assert_eq!(c.minutes, 25);
        assert!(c.park.iter().any(|p| p == "org.telegram.desktop"));
    }
}
