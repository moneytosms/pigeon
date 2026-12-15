//! Release awareness for installs made by `scripts/install.py`.
//!
//! The daemon asks GitHub for the newest published tag at most once a day,
//! and only when this binary was installed from a release (the install tree
//! holds `.pigeon-version`). Development builds, `--from-dir` installs and
//! CI never make the request. `PIGEON_UPDATE_CHECK=0` turns it off.
//!
//! The check and `pigeon update` both run the installer embedded in this
//! binary, so they share one implementation of tag lookup, download and
//! SHA-256 verification. Nothing here installs anything by itself.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The installer that shipped with this build.
pub const INSTALLER: &str = include_str!("../../../scripts/install.py");
const DAY: u64 = 24 * 60 * 60;
const CACHE: &str = "update.json";

/// Installed tag, newest published tag. Set by the background check.
static LATEST: Mutex<Option<(String, String)>> = Mutex::new(None);

/// A `vX.Y.Z` release tag as comparable numbers.
pub fn parse_tag(tag: &str) -> Option<(u64, u64, u64)> {
    let mut parts = tag.strip_prefix('v')?.split('.');
    let mut next = || -> Option<u64> {
        let p = parts.next()?;
        (!p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse().ok())
            .flatten()
    };
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

/// True when `latest` is a strictly newer release than `current`.
pub fn newer(current: &str, latest: &str) -> bool {
    matches!((parse_tag(current), parse_tag(latest)), (Some(c), Some(l)) if l > c)
}

/// The managed install that holds `exe`, and the tag it was installed from.
/// Only `~/.local/opt/pigeon/current` counts, matching install.py.
pub fn managed(exe: &Path, home: &Path) -> Option<(PathBuf, Option<String>)> {
    let root = home.join(".local/opt/pigeon/current").canonicalize().ok()?;
    let exe = exe.canonicalize().ok()?;
    if !exe.starts_with(&root) {
        return None;
    }
    let marker = root.join(".pigeon-install");
    let meta = marker.symlink_metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let tag = root.join(".pigeon-version");
    let tag = tag
        .symlink_metadata()
        .ok()
        .filter(|m| m.is_file() && m.len() < 64)
        .and_then(|_| fs::read_to_string(&tag).ok())
        .map(|t| t.trim().to_owned())
        .filter(|t| parse_tag(t).is_some());
    Some((root, tag))
}

/// Run the embedded installer with `args`. Output goes to the caller unless
/// `capture` is set, in which case stdout is returned and a failure carries
/// the installer's own last error line.
pub fn run_installer(args: &[&str], capture: bool, timeout: Duration) -> Result<String, String> {
    let mut cmd = Command::new("python3");
    cmd.arg("-I").arg("-").args(args).stdin(Stdio::piped());
    if capture {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    let mut child = cmd
        .spawn()
        .map_err(|_| "python3 is required to update Pigeon")?;
    child
        .stdin
        .take()
        .ok_or("installer unavailable")?
        .write_all(INSTALLER.as_bytes())
        .map_err(|_| "installer unavailable")?;
    let until = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().map_err(|_| "installer failed")? {
            let mut out = String::new();
            if let Some(mut stdout) = child.stdout.take() {
                std::io::Read::read_to_string(&mut stdout, &mut out)
                    .map_err(|_| "installer output unreadable")?;
            }
            if status.success() {
                return Ok(out);
            }
            let mut err = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                let _ = std::io::Read::read_to_string(&mut stderr, &mut err);
            }
            let line = err
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("");
            let line: String = line.chars().filter(|c| !c.is_control()).take(200).collect();
            return Err(if line.is_empty() {
                "installer failed".into()
            } else {
                line
            });
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err("installer timed out".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn read_cache(home: &Path) -> Option<(String, u64)> {
    let path = home.join(CACHE);
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 512 {
        return None;
    }
    let v: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    let tag = v["latest"].as_str().filter(|t| parse_tag(t).is_some())?;
    Some((tag.to_owned(), v["checked"].as_u64()?))
}

fn write_cache(home: &Path, tag: &str) {
    let body = json!({"latest": tag, "checked": now()}).to_string();
    if let Ok(file) = tempfile::NamedTempFile::new_in(home)
        && fs::write(file.path(), body).is_ok()
    {
        let _ = file.persist(home.join(CACHE));
    }
}

fn record(current: &str, latest: String) {
    if let Ok(mut slot) = LATEST.lock() {
        *slot = Some((current.to_owned(), latest));
    }
}

/// Start the once-a-day check for a release install. Returns at once.
pub fn start(home: PathBuf) {
    if std::env::var_os("PIGEON_UPDATE_CHECK").is_some_and(|v| v == "0") {
        return;
    }
    let (Ok(exe), Some(user)) = (std::env::current_exe(), std::env::home_dir()) else {
        return;
    };
    let Some((_, Some(current))) = managed(&exe, &user) else {
        return;
    };
    let _ = thread::Builder::new()
        .name("pigeon-update".into())
        .spawn(move || {
            loop {
                let wait = match read_cache(&home) {
                    Some((tag, at)) if now().saturating_sub(at) < DAY => {
                        record(&current, tag);
                        DAY - now().saturating_sub(at)
                    }
                    _ => {
                        let found = run_installer(&["check"], true, Duration::from_secs(90))
                            .ok()
                            .map(|out| out.trim().to_owned())
                            .filter(|t| parse_tag(t).is_some());
                        match found {
                            Some(tag) => {
                                write_cache(&home, &tag);
                                record(&current, tag);
                                DAY
                            }
                            // Offline or no release yet: try again in an hour.
                            None => 60 * 60,
                        }
                    }
                };
                thread::sleep(Duration::from_secs(wait.max(60)));
            }
        });
}

/// `{"current","latest"}` when a newer release is published, for `status`.
pub fn status() -> Option<Value> {
    let slot = LATEST.lock().ok()?;
    let (current, latest) = slot.as_ref()?;
    newer(current, latest).then(|| json!({"current": current, "latest": latest}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_compare_numerically() {
        assert_eq!(parse_tag("v0.9.0"), Some((0, 9, 0)));
        assert!(newer("v0.9.0", "v0.10.0"));
        assert!(newer("v0.9.9", "v1.0.0"));
        assert!(!newer("v0.9.0", "v0.9.0"));
        assert!(!newer("v1.0.0", "v0.9.0"));
        for bad in [
            "0.9.0",
            "v0.9",
            "v0.9.0.1",
            "v0.9.x",
            "v0..1",
            "v1.0.0-rc1",
            "",
        ] {
            assert_eq!(parse_tag(bad), None, "{bad}");
            assert!(!newer("v0.1.0", bad));
        }
    }

    #[test]
    fn only_the_managed_tree_counts() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let current = home.join(".local/opt/pigeon/current");
        fs::create_dir_all(&current).unwrap();
        let exe = current.join("pigeon");
        fs::write(&exe, "").unwrap();
        // No marker: not a managed install.
        assert!(managed(&exe, home).is_none());
        fs::write(current.join(".pigeon-install"), "lean").unwrap();
        let (_, tag) = managed(&exe, home).unwrap();
        assert_eq!(tag, None);
        fs::write(current.join(".pigeon-version"), "v0.9.0\n").unwrap();
        assert_eq!(managed(&exe, home).unwrap().1.as_deref(), Some("v0.9.0"));
        fs::write(current.join(".pigeon-version"), "nonsense").unwrap();
        assert_eq!(managed(&exe, home).unwrap().1, None);
        // A binary elsewhere, even with the same name, is not managed.
        let other = home.join("pigeon");
        fs::write(&other, "").unwrap();
        assert!(managed(&other, home).is_none());
    }

    #[test]
    fn cache_round_trips_and_rejects_bad_tags() {
        let dir = tempfile::tempdir().unwrap();
        write_cache(dir.path(), "v1.2.3");
        let (tag, at) = read_cache(dir.path()).unwrap();
        assert_eq!(tag, "v1.2.3");
        assert!(now() - at < 5);
        fs::write(dir.path().join(CACHE), r#"{"latest":"evil","checked":1}"#).unwrap();
        assert!(read_cache(dir.path()).is_none());
    }

    #[test]
    fn embedded_installer_is_the_repo_script() {
        assert!(INSTALLER.contains("def latest_tag()"));
        assert!(INSTALLER.contains("\"check\""));
    }
}
