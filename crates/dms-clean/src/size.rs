//! Sizes on disk, parsers for tool output, and safe directory emptying.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Bytes a directory tree occupies on disk (allocated blocks), without following symlinks
/// and without crossing into other filesystems.
pub fn dir_bytes(root: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(root) else {
        return 0;
    };
    let dev = meta.dev();
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.dev() != dev {
                continue;
            }
            total += m.blocks() * 512;
            if m.is_dir() {
                stack.push(e.path());
            }
        }
    }
    total
}

/// Removes everything inside `dir` and keeps `dir` itself. Symlinks are removed, never followed.
pub fn empty_dir(dir: &Path) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for e in entries {
        let e = e?;
        let ft = e.file_type()?;
        if ft.is_dir() {
            fs::remove_dir_all(e.path())?;
        } else {
            fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

/// Parses Docker's human sizes: "5.292GB", "180.2kB", "0B", "2.9GB (45%)". Docker uses SI units.
pub fn parse_docker_size(s: &str) -> u64 {
    let s = s.split_whitespace().next().unwrap_or("");
    let split = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let n: f64 = num.parse().unwrap_or(0.0);
    let mult = match unit.to_ascii_uppercase().as_str() {
        "B" | "" => 1.0,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => 0.0,
    };
    (n * mult) as u64
}

fn parse_iec(num: &str, unit: &str) -> u64 {
    let n: f64 = num.parse().unwrap_or(0.0);
    let mult = match unit.trim_end_matches([')', '.']) {
        "B" => 1.0,
        "K" | "KiB" => 1024.0,
        "M" | "MiB" => 1024.0 * 1024.0,
        "G" | "GiB" => 1024.0 * 1024.0 * 1024.0,
        "T" | "TiB" => 1024f64.powi(4),
        _ => 0.0,
    };
    (n * mult) as u64
}

/// "==> finished dry run: 138 candidates (disk space saved: 693.50 MiB)"
pub fn parse_paccache_saved(text: &str) -> u64 {
    text.lines()
        .find_map(|l| l.split_once("disk space saved: "))
        .and_then(|(_, rest)| {
            let mut it = rest.split_whitespace();
            Some(parse_iec(it.next()?, it.next()?))
        })
        .unwrap_or(0)
}

/// "Archived and active journals take up 290.3M in the file system."
pub fn parse_journal_usage(text: &str) -> u64 {
    text.split_once("take up ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .map(|v| {
            let split = v.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(v.len());
            parse_iec(&v[..split], &v[split..])
        })
        .unwrap_or(0)
}

/// Used share as `df` reports it: used / (used + avail), so reserved blocks count as full.
pub fn percent_used(used: u64, avail: u64) -> f64 {
    let denom = used + avail;
    if denom == 0 {
        0.0
    } else {
        (used as f64 * 1000.0 / denom as f64).round() / 10.0
    }
}

pub fn human(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_sizes() {
        assert_eq!(parse_docker_size("5.292GB (47%)"), 5_292_000_000);
        assert_eq!(parse_docker_size("180.2kB"), 180_200);
        assert_eq!(parse_docker_size("0B"), 0);
        assert_eq!(parse_docker_size("12MB"), 12_000_000);
    }

    #[test]
    fn paccache_dry_run() {
        let t = "==> finished dry run: 138 candidates (disk space saved: 693.50 MiB)\n";
        assert_eq!(parse_paccache_saved(t), (693.5 * 1024.0 * 1024.0) as u64);
        assert_eq!(parse_paccache_saved("==> no candidate packages found for pruning\n"), 0);
    }

    #[test]
    fn journal_usage() {
        let t = "Archived and active journals take up 290.3M in the file system.\n";
        assert_eq!(parse_journal_usage(t), (290.3 * 1024.0 * 1024.0) as u64);
        assert_eq!(parse_journal_usage("Archived and active journals take up 1.2G in the file system."), (1.2 * 1024f64.powi(3)) as u64);
    }

    #[test]
    fn percent_matches_df() {
        // df: 89G size, 81G used, 3.2G avail -> 97%
        assert_eq!(percent_used(81, 3), 96.4);
        assert_eq!(percent_used(0, 0), 0.0);
    }

    #[test]
    fn empty_dir_keeps_dir_and_not_follow_links() {
        let base = std::env::temp_dir().join(format!("dms-clean-test-{}", std::process::id()));
        let target = base.join("target");
        let outside = base.join("outside");
        fs::create_dir_all(target.join("sub")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(target.join("a"), b"x").unwrap();
        fs::write(target.join("sub/b"), b"y").unwrap();
        fs::write(outside.join("keep"), b"z").unwrap();
        std::os::unix::fs::symlink(&outside, target.join("link")).unwrap();

        empty_dir(&target).unwrap();
        assert!(target.is_dir());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        assert!(outside.join("keep").exists(), "symlink target must survive");
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn human_units() {
        assert_eq!(human(512), "512 B");
        assert_eq!(human(1536), "1.5 KB");
        assert_eq!(human(5 * 1024 * 1024 * 1024), "5.0 GB");
    }
}
