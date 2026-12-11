//! dms-webapp: installs websites as desktop apps (a frameless browser window per site).
//!
//! `dms-webapp add <Name> <url> [--icon <file-or-url>] [--browser <cmd>]`
//! `dms-webapp list`
//! `dms-webapp remove <id>`
//!
//! Icons come from the site itself (apple-touch-icon, then <link rel=icon>, then
//! /favicon.ico): no third-party icon service sees which sites you add.

mod html;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PREFIX: &str = "webapp-";
const BROWSERS: &[&str] = &["google-chrome-stable", "chromium", "brave", "microsoft-edge-stable", "vivaldi-stable"];

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
}

fn apps_dir() -> PathBuf {
    data_home().join("applications")
}

fn icons_dir() -> PathBuf {
    data_home().join("icons/webapps")
}

fn on_path(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

/// Lowercase ASCII letters and digits joined by single dashes: "Google Gemini" -> "google-gemini".
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Accepts "example.com" or a full URL; only http(s) is allowed.
pub fn normalize_url(raw: &str) -> Result<String, String> {
    let u = raw.trim();
    // "mailto:x", "javascript:..." are schemes, "host:8080" is a port.
    if let Some((head, tail)) = u.split_once(':') {
        let port = tail.split('/').next().unwrap_or("");
        if !u.contains("://") && !head.contains('.') && !(head == "localhost" || port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty()) {
            return Err(format!("only http(s) URLs are supported: {raw}"));
        }
    }
    let u = if u.contains("://") { u.to_string() } else { format!("https://{u}") };
    if !(u.starts_with("https://") || u.starts_with("http://")) {
        return Err(format!("only http(s) URLs are supported: {raw}"));
    }
    if u.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '`') {
        return Err(format!("URL contains characters that are not allowed: {raw}"));
    }
    Ok(u)
}

/// "https://mail.google.com/mail/u/0" -> "https://mail.google.com"
pub fn origin(url: &str) -> &str {
    let after = url.find("://").map(|i| i + 3).unwrap_or(0);
    match url[after..].find('/') {
        Some(i) => &url[..after + i],
        None => url,
    }
}

/// Quotes one argument for a desktop-entry Exec line (spec: double quotes, escape `"` `` ` `` `$` `\`).
fn exec_quote(arg: &str) -> String {
    if arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_=./:?&%+,@".contains(c)) {
        return arg.replace('%', "%%");
    }
    let mut s = String::from("\"");
    for c in arg.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                s.push('\\');
                s.push(c);
            }
            '%' => s.push_str("%%"),
            _ => s.push(c),
        }
    }
    s.push('"');
    s
}

pub fn desktop_entry(name: &str, id: &str, url: &str, browser: &str, icon: &str) -> String {
    let exec = [browser.to_string(), format!("--app={url}"), format!("--class={PREFIX}{id}")]
        .iter()
        .map(|a| exec_quote(a))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName={name}\nComment=Web app: {url}\nExec={exec}\nIcon={icon}\nTerminal=false\nStartupNotify=true\nStartupWMClass={PREFIX}{id}\nCategories=Network;WebBrowser;\nX-DMS-WebApp-URL={url}\n"
    )
}

fn curl(url: &str, out: Option<&Path>) -> Option<Vec<u8>> {
    let mut cmd = Command::new("curl");
    cmd.args(["-fsSL", "--max-time", "10", "--max-filesize", "5000000", "-A", "Mozilla/5.0 (X11; Linux x86_64) dms-webapp", "--proto", "=https,http"]);
    if let Some(p) = out {
        cmd.arg("-o").arg(p);
    }
    let o = cmd.arg("--").arg(url).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then_some(o.stdout)
}

fn looks_like_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG") {
        Some("png")
    } else if bytes.starts_with(&[0, 0, 1, 0]) {
        Some("ico")
    } else if bytes.starts_with(b"\xff\xd8") {
        Some("jpg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else if String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).contains("<svg") {
        Some("svg")
    } else {
        None
    }
}

/// Downloads an icon for `url` into the icon dir. Returns the saved path.
fn fetch_icon(url: &str, id: &str, explicit: Option<&str>) -> Option<PathBuf> {
    let mut candidates: Vec<String> = vec![];
    if let Some(e) = explicit {
        candidates.push(e.to_string());
    } else {
        let links = curl(url, None).map(|p| html::icon_links(&String::from_utf8_lossy(&p), url)).unwrap_or_default();
        // Large icons first: declared touch icons, the conventional touch icon, then the rest.
        let (touch, small): (Vec<_>, Vec<_>) = links.into_iter().partition(|(touch, _)| *touch);
        candidates.extend(touch.into_iter().map(|(_, u)| u));
        candidates.push(format!("{}/apple-touch-icon.png", origin(url)));
        candidates.extend(small.into_iter().map(|(_, u)| u));
        candidates.push(format!("{}/favicon.ico", origin(url)));
    }
    fs::create_dir_all(icons_dir()).ok()?;
    for c in candidates {
        let bytes = if c.starts_with("http") { curl(&c, None) } else { fs::read(&c).ok() };
        let Some(bytes) = bytes else { continue };
        let Some(ext) = looks_like_image(&bytes) else { continue };
        let path = icons_dir().join(format!("{id}.{ext}"));
        if fs::write(&path, &bytes).is_ok() {
            return Some(path);
        }
    }
    None
}

fn add(args: &[String]) -> Result<(), String> {
    let mut pos = vec![];
    let mut icon = None;
    let mut browser = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--icon" => icon = Some(it.next().ok_or("--icon needs a value")?.clone()),
            "--browser" => browser = Some(it.next().ok_or("--browser needs a value")?.clone()),
            _ => pos.push(a.clone()),
        }
    }
    let [name, raw_url] = pos.as_slice() else {
        return Err("usage: dms-webapp add <Name> <url> [--icon <file-or-url>] [--browser <cmd>]".into());
    };
    let url = normalize_url(raw_url)?;
    let id = slug(name);
    if id.is_empty() {
        return Err("name needs at least one letter or digit".into());
    }
    let browser = match browser {
        Some(b) => b,
        None => BROWSERS.iter().find(|b| on_path(b)).map(|b| b.to_string()).ok_or("no Chromium-based browser found; pass --browser")?,
    };
    let icon_path = fetch_icon(&url, &id, icon.as_deref());
    let icon_value = icon_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "web-browser".into());
    let file = apps_dir().join(format!("{PREFIX}{id}.desktop"));
    fs::create_dir_all(apps_dir()).map_err(|e| e.to_string())?;
    fs::write(&file, desktop_entry(name, &id, &url, &browser, &icon_value)).map_err(|e| format!("{}: {e}", file.display()))?;
    println!("added {name} ({id}) -> {}", file.display());
    if icon_path.is_none() {
        println!("no icon found on the site; using the generic browser icon (pass --icon to set one)");
    }
    Ok(())
}

fn installed() -> Vec<(String, String, String)> {
    let mut out = vec![];
    let Ok(rd) = fs::read_dir(apps_dir()) else { return out };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(id) = n.strip_prefix(PREFIX).and_then(|s| s.strip_suffix(".desktop")) else { continue };
        let text = fs::read_to_string(e.path()).unwrap_or_default();
        let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
        out.push((id.to_string(), get("Name="), get("X-DMS-WebApp-URL=")));
    }
    out.sort();
    out
}

fn remove(id: &str) -> Result<(), String> {
    let id = slug(id);
    let file = apps_dir().join(format!("{PREFIX}{id}.desktop"));
    if !file.exists() {
        return Err(format!("no web app with id {id} (see `dms-webapp list`)"));
    }
    fs::remove_file(&file).map_err(|e| e.to_string())?;
    if let Ok(rd) = fs::read_dir(icons_dir()) {
        for e in rd.flatten() {
            if e.path().file_stem().is_some_and(|s| s == id.as_str()) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    println!("removed {id}");
    Ok(())
}

const USAGE: &str = "\
dms-webapp: install websites as desktop apps

USAGE:
    dms-webapp add <Name> <url> [--icon <file-or-url>] [--browser <cmd>]
    dms-webapp list
    dms-webapp remove <id>
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        Some("add") => add(&args[1..]),
        Some("list") => {
            for (id, name, url) in installed() {
                println!("{id:<20} {name:<24} {url}");
            }
            Ok(())
        }
        Some("remove") => args.get(1).ok_or_else(|| "usage: dms-webapp remove <id>".to_string()).and_then(|id| remove(id)),
        Some("-h") | Some("--help") => {
            print!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.trim_end().to_string()),
    };
    if let Err(e) = res {
        eprintln!("dms-webapp: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Google Gemini"), "google-gemini");
        assert_eq!(slug("  WhatsApp!! Web "), "whatsapp-web");
        assert_eq!(slug("ЧатGPT"), "gpt");
        assert_eq!(slug("!!!"), "");
    }

    #[test]
    fn urls() {
        assert_eq!(normalize_url("chatgpt.com").unwrap(), "https://chatgpt.com");
        assert!(normalize_url("file:///etc/passwd").is_err());
        assert!(normalize_url("javascript:alert(1)").is_err());
        assert!(normalize_url("https://x.com/a b").is_err());
        assert!(normalize_url("https://x.com/\"; rm -rf ~").is_err());
        assert_eq!(normalize_url("localhost:3000").unwrap(), "https://localhost:3000");
        assert_eq!(normalize_url("example.com:8080/x").unwrap(), "https://example.com:8080/x");
    }

    #[test]
    fn origins() {
        assert_eq!(origin("https://mail.google.com/mail/u/0"), "https://mail.google.com");
        assert_eq!(origin("https://x.com"), "https://x.com");
    }

    #[test]
    fn exec_line_is_quoted() {
        let d = desktop_entry("Mail", "mail", "https://mail.google.com/?a=1&b=%20", "google-chrome-stable", "/i.png");
        assert!(d.contains("Exec=google-chrome-stable --app=https://mail.google.com/?a=1&b=%%20 --class=webapp-mail\n"));
        assert!(d.contains("StartupWMClass=webapp-mail\n"));
        assert_eq!(exec_quote("a b$"), "\"a b\\$\"");
    }

    #[test]
    fn sniffs_images() {
        assert_eq!(looks_like_image(b"\x89PNG\r\n"), Some("png"));
        assert_eq!(looks_like_image(&[0, 0, 1, 0, 1]), Some("ico"));
        assert_eq!(looks_like_image(b"<?xml?><svg xmlns="), Some("svg"));
        assert_eq!(looks_like_image(b"<html>not found</html>"), None);
    }
}
