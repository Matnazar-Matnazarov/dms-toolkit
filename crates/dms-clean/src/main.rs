//! dms-clean: finds reclaimable disk space and frees it.
//!
//! `dms-clean scan`             JSON report: mounts and cleanup targets with sizes
//! `dms-clean clean <id>...`    clean the named targets (`--safe` = every safe, no-root target)
//! `dms-clean clean --dry-run`  show what would run
//!
//! Targets marked "safe" hold caches that tools re-create on demand. Targets marked
//! "data" (trash, stopped containers) can hold things you want: they only run when named.

mod size;

use serde::Serialize;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum Risk {
    /// Re-created on demand: costs only a re-download or rebuild.
    Safe,
    /// May hold things the user wants back.
    Data,
}

#[derive(Clone, Debug)]
enum Action {
    /// Run a tool's own cleanup command.
    Run(Vec<String>),
    /// Delete what is inside these directories, keeping the directories.
    EmptyDirs(Vec<PathBuf>),
}

#[derive(Serialize, Debug)]
struct Target {
    id: &'static str,
    label: &'static str,
    detail: String,
    risk: Risk,
    needs_root: bool,
    available: bool,
    bytes: u64,
    /// `bytes` is the most this can free, not what it will free.
    upper_bound: bool,
    #[serde(skip)]
    action: Action,
}

#[derive(Serialize)]
struct Mount {
    mount: String,
    size: u64,
    used: u64,
    avail: u64,
    percent: f64,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn has(tool: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(tool).is_file()))
        .unwrap_or(false)
}

fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

/// A cache directory cleaned by its tool's own command when the tool is installed
/// (`tool` = None: no such command), else by emptying the directory.
fn cache(id: &'static str, label: &'static str, dirs: Vec<PathBuf>, tool: Option<&[&str]>) -> Target {
    let bytes = dirs.iter().map(|d| size::dir_bytes(d)).sum();
    let action = match tool {
        Some(cmd) if has(cmd[0]) => Action::Run(argv(cmd)),
        _ => Action::EmptyDirs(dirs.clone()),
    };
    Target {
        id,
        label,
        detail: dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", "),
        risk: Risk::Safe,
        needs_root: false,
        available: bytes > 0,
        bytes,
        upper_bound: false,
        action,
    }
}

fn docker_targets() -> Vec<Target> {
    if !has("docker") {
        return vec![];
    }
    let df = output("docker", &["system", "df", "--format", "{{json .}}"]).unwrap_or_default();
    let reclaimable = |kind: &str| -> u64 {
        df.lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find(|v| v["Type"] == kind)
            .and_then(|v| v["Reclaimable"].as_str().map(size::parse_docker_size))
            .unwrap_or(0)
    };
    let dangling: u64 = output("docker", &["images", "-f", "dangling=true", "--format", "{{.Size}}"])
        .unwrap_or_default()
        .lines()
        .map(size::parse_docker_size)
        .sum();
    let build = reclaimable("Build Cache");
    let containers = reclaimable("Containers");
    vec![
        Target {
            id: "docker-build",
            label: "Docker build cache",
            detail: "docker builder prune -af".into(),
            risk: Risk::Safe,
            needs_root: false,
            available: build > 0,
            bytes: build,
            upper_bound: false,
            action: Action::Run(argv(&["docker", "builder", "prune", "-af"])),
        },
        Target {
            id: "docker-dangling",
            label: "Docker untagged images",
            detail: "docker image prune -f".into(),
            risk: Risk::Safe,
            needs_root: false,
            available: dangling > 0,
            bytes: dangling,
            upper_bound: false,
            action: Action::Run(argv(&["docker", "image", "prune", "-f"])),
        },
        Target {
            id: "docker-containers",
            label: "Stopped Docker containers",
            detail: "docker container prune -f (their files are lost)".into(),
            risk: Risk::Data,
            needs_root: false,
            available: containers > 0,
            bytes: containers,
            upper_bound: false,
            action: Action::Run(argv(&["docker", "container", "prune", "-f"])),
        },
    ]
}

fn system_targets() -> Vec<Target> {
    let mut out = vec![];
    if has("paccache") {
        // Dry run reports what keeping one version per package would free.
        let dry = output("paccache", &["-dk1"]).unwrap_or_default();
        let bytes = size::parse_paccache_saved(&dry);
        out.push(Target {
            id: "pacman",
            label: "Old package versions",
            detail: "paccache -rk1 (keeps the newest version of each package)".into(),
            risk: Risk::Safe,
            needs_root: true,
            available: bytes > 0,
            bytes,
            upper_bound: false,
            action: Action::Run(argv(&["pkexec", "paccache", "-rk1"])),
        });
    }
    let journal = output("journalctl", &["--disk-usage"]).map(|s| size::parse_journal_usage(&s)).unwrap_or(0);
    let keep = 200 * 1024 * 1024;
    out.push(Target {
        id: "journal",
        label: "System journal",
        detail: "journalctl --vacuum-size=200M".into(),
        risk: Risk::Safe,
        needs_root: true,
        available: journal > keep,
        bytes: journal.saturating_sub(keep),
        upper_bound: false,
        action: Action::Run(argv(&["pkexec", "journalctl", "--vacuum-size=200M"])),
    });
    out
}

fn targets() -> Vec<Target> {
    let h = home();
    let c = h.join(".cache");
    let mut t = vec![
        cache("go", "Go build cache", vec![c.join("go-build")], Some(&["go", "clean", "-cache"])),
        cache("uv", "uv (Python) cache", vec![c.join("uv")], Some(&["uv", "cache", "clean"])),
        cache("pip", "pip cache", vec![c.join("pip")], Some(&["pip", "cache", "purge"])),
        cache("npm", "npm cache", vec![h.join(".npm/_cacache")], Some(&["npm", "cache", "clean", "--force"])),
        Target {
            upper_bound: true,
            ..cache("pnpm", "pnpm store (prunes packages no project uses)", vec![c.join("pnpm"), h.join(".local/share/pnpm/store")], Some(&["pnpm", "store", "prune"]))
        },
        cache("cargo", "Cargo download cache", vec![h.join(".cargo/registry/cache")], None),
        cache("thumbnails", "Thumbnails", vec![c.join("thumbnails")], None),
    ];
    t.extend(docker_targets());
    t.extend(system_targets());
    let trash = vec![h.join(".local/share/Trash/files"), h.join(".local/share/Trash/info")];
    let trash_bytes = trash.iter().map(|d| size::dir_bytes(d)).sum();
    t.push(Target {
        id: "trash",
        label: "Trash",
        detail: "Files you deleted: gone for good after this".into(),
        risk: Risk::Data,
        needs_root: false,
        available: trash_bytes > 0,
        bytes: trash_bytes,
        upper_bound: false,
        action: Action::EmptyDirs(trash),
    });
    t
}

fn mounts() -> Vec<Mount> {
    let text = output("df", &["-B1", "--output=target,size,used,avail", "-x", "tmpfs", "-x", "devtmpfs", "-x", "efivarfs", "-x", "overlay", "-x", "squashfs"])
        .unwrap_or_default();
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.len() < 4 {
                return None;
            }
            let (size, used, avail) = (c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse::<u64>().ok()?);
            // Skip small boot/EFI partitions and pseudo mounts.
            if size < 4 * 1024 * 1024 * 1024u64 || c[0].starts_with("/boot") || c[0].starts_with("/run") {
                return None;
            }
            Some(Mount { mount: c[0].to_string(), size, used, avail, percent: size::percent_used(used, avail) })
        })
        .collect()
}

#[derive(Serialize)]
struct Report {
    version: u32,
    mounts: Vec<Mount>,
    targets: Vec<Target>,
    safe_bytes: u64,
}

fn scan() -> Report {
    let targets = targets();
    let safe_bytes = targets.iter().filter(|t| t.risk == Risk::Safe && t.available && !t.upper_bound).map(|t| t.bytes).sum();
    Report { version: 1, mounts: mounts(), targets, safe_bytes }
}

fn run_action(t: &Target, dry: bool) -> Result<(), String> {
    match &t.action {
        Action::Run(cmd) if cmd.is_empty() => Err("no cleanup command".into()),
        Action::Run(cmd) => {
            if dry {
                println!("would run: {}", cmd.join(" "));
                return Ok(());
            }
            let st = Command::new(&cmd[0]).args(&cmd[1..]).stdin(Stdio::null()).status().map_err(|e| e.to_string())?;
            st.success().then_some(()).ok_or(format!("{} exited with {st}", cmd[0]))
        }
        Action::EmptyDirs(dirs) => {
            for d in dirs {
                if dry {
                    println!("would empty: {}", d.display());
                } else {
                    size::empty_dir(d).map_err(|e| format!("{}: {e}", d.display()))?;
                }
            }
            Ok(())
        }
    }
}

fn clean(args: &[String]) -> i32 {
    let dry = args.iter().any(|a| a == "--dry-run");
    let safe = args.iter().any(|a| a == "--safe");
    let ids: Vec<&str> = args.iter().filter(|a| !a.starts_with("--")).map(|s| s.as_str()).collect();
    if ids.is_empty() && !safe {
        eprintln!("dms-clean clean: name targets (see `dms-clean scan`) or pass --safe");
        return 2;
    }
    let all = targets();
    for id in &ids {
        if !all.iter().any(|t| t.id == *id) {
            eprintln!("dms-clean: unknown target {id}");
            return 2;
        }
    }
    let mut failed = 0;
    for t in all.iter().filter(|t| t.available) {
        // --safe never touches data targets or anything that needs a password.
        let chosen = ids.contains(&t.id) || (safe && t.risk == Risk::Safe && !t.needs_root);
        if !chosen {
            continue;
        }
        match run_action(t, dry) {
            Ok(()) => println!("{}\t{}\tok\t{}", t.id, t.label, size::human(t.bytes)),
            Err(e) => {
                failed += 1;
                println!("{}\t{}\tfailed\t{e}", t.id, t.label);
            }
        }
    }
    i32::from(failed > 0)
}

const USAGE: &str = "\
dms-clean: find and reclaim disk space

USAGE:
    dms-clean scan [--human]          report mounts and cleanup targets (JSON)
    dms-clean clean <id>... [--dry-run]
    dms-clean clean --safe [--dry-run] every safe target that needs no password
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(|s| s.as_str()) {
        Some("scan") => {
            let r = scan();
            if args.iter().any(|a| a == "--human") {
                for m in &r.mounts {
                    println!("{:<10} {:>5.1}% used, {} free", m.mount, m.percent, size::human(m.avail));
                }
                println!();
                for t in r.targets.iter().filter(|t| t.available) {
                    let flags = format!("{}{}", if t.risk == Risk::Data { " [data]" } else { "" }, if t.needs_root { " [root]" } else { "" });
                    let up = if t.upper_bound { "≤" } else { " " };
                    println!("{:<18} {up}{:>10}  {}{}", t.id, size::human(t.bytes), t.label, flags);
                }
                println!("\nsafe to free: {}", size::human(r.safe_bytes));
            } else {
                println!("{}", serde_json::to_string(&r).unwrap_or_default());
            }
            0
        }
        Some("clean") => clean(&args[1..]),
        Some("-V") | Some("--version") => {
            println!("dms-clean {}", env!("CARGO_PKG_VERSION"));
            0
        }
        _ => {
            print!("{USAGE}");
            i32::from(!matches!(args.first().map(|s| s.as_str()), Some("-h") | Some("--help")))
        }
    };
    std::process::exit(code);
}
