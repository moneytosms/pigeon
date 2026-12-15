//! Opt-in start of the daemon at login. Nothing here runs unless the owner
//! asks with `pigeon daemon autostart on`. It writes one per-user file (a
//! systemd user unit on Linux, a LaunchAgent on macOS) and never calls
//! systemctl or launchctl: the change takes effect at the next login.
use serde_json::{Value, json};
use std::{
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

/// Every file Pigeon writes starts with this line, so `off` never removes a
/// file someone else wrote.
const MARK: &str =
    "Managed by Pigeon (pigeon daemon autostart). Remove with: pigeon daemon autostart off";
pub const LABEL: &str = "dev.moneytosms.pigeon.daemon";
const UNIT: &str = "pigeon.service";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Systemd,
    Launchd,
}

/// What the file should say and where it goes. Paths come from the caller so
/// tests never touch the real home.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub platform: Platform,
    pub file: PathBuf,
    /// systemd only: the `default.target.wants` link that enables the unit.
    pub link: Option<PathBuf>,
    pub contents: String,
}

pub struct Env {
    /// The user's home directory.
    pub home: PathBuf,
    /// `XDG_CONFIG_HOME`, when set.
    pub config: Option<PathBuf>,
    /// `PIGEON_HOME`, when set.
    pub pigeon_home: Option<PathBuf>,
    /// The canonical path of the pigeon binary to run.
    pub exe: PathBuf,
}

impl Env {
    /// Read this process's environment.
    pub fn current() -> Result<Self, String> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("home_unknown")?;
        let exe = std::env::current_exe()
            .and_then(|p| p.canonicalize())
            .map_err(|_| "cannot_locate_pigeon")?;
        Ok(Self {
            home,
            config: std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
            pigeon_home: std::env::var_os("PIGEON_HOME").map(PathBuf::from),
            exe,
        })
    }
}

pub fn platform() -> Result<Platform, String> {
    if cfg!(target_os = "macos") {
        Ok(Platform::Launchd)
    } else if cfg!(target_os = "linux") {
        Ok(Platform::Systemd)
    } else {
        Err("autostart_unsupported".into())
    }
}

/// A path that is absolute, UTF-8 and needs no quoting beyond plain double
/// quotes in a unit file or escaping in XML.
fn safe(path: &Path) -> Result<&str, String> {
    let s = path.to_str().ok_or("unsafe_path")?;
    if !path.is_absolute()
        || s.len() > 1024
        || s.chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\\' | '%' | '$' | '`'))
    {
        return Err("unsafe_path".into());
    }
    Ok(s)
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn plan(platform: Platform, env: &Env) -> Result<Plan, String> {
    safe(&env.home)?;
    let exe = safe(&env.exe)?;
    let pigeon_home = env.pigeon_home.as_deref().map(safe).transpose()?;
    match platform {
        Platform::Systemd => {
            let config = match &env.config {
                Some(c) if c.is_absolute() => c.clone(),
                _ => env.home.join(".config"),
            };
            safe(&config)?;
            let dir = config.join("systemd/user");
            let env_line = pigeon_home
                .map(|h| format!("Environment=\"PIGEON_HOME={h}\"\n"))
                .unwrap_or_default();
            let contents = format!(
                "# {MARK}\n[Unit]\nDescription=Pigeon daemon\n\n[Service]\nType=simple\n\
                 ExecStart=\"{exe}\" daemon run\n{env_line}Restart=on-failure\nRestartSec=10\n\n\
                 [Install]\nWantedBy=default.target\n"
            );
            Ok(Plan {
                platform,
                file: dir.join(UNIT),
                link: Some(dir.join("default.target.wants").join(UNIT)),
                contents,
            })
        }
        Platform::Launchd => {
            let env_dict = pigeon_home
                .map(|h| {
                    format!(
                        "  <key>EnvironmentVariables</key>\n  <dict>\n    \
                         <key>PIGEON_HOME</key>\n    <string>{}</string>\n  </dict>\n",
                        xml(h)
                    )
                })
                .unwrap_or_default();
            let contents = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- {MARK} -->\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{LABEL}</string>\n  \
                 <key>ProgramArguments</key>\n  <array>\n    <string>{}</string>\n    \
                 <string>daemon</string>\n    <string>run</string>\n  </array>\n{env_dict}  \
                 <key>RunAtLoad</key>\n  <true/>\n  <key>KeepAlive</key>\n  <dict>\n    \
                 <key>SuccessfulExit</key>\n    <false/>\n  </dict>\n  \
                 <key>ProcessType</key>\n  <string>Background</string>\n</dict>\n</plist>\n",
                xml(exe)
            );
            Ok(Plan {
                platform,
                file: env
                    .home
                    .join("Library/LaunchAgents")
                    .join(format!("{LABEL}.plist")),
                link: None,
                contents,
            })
        }
    }
}

/// Contents of a regular file Pigeon wrote, `None` if there is no file, and
/// an error for a link, a directory or a file someone else wrote.
fn ours(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err("autostart_unreadable".into()),
        Ok(meta) if !meta.is_file() => Err("autostart_not_ours".into()),
        Ok(meta) if meta.len() > 64 * 1024 => Err("autostart_not_ours".into()),
        Ok(_) => {
            let text = fs::read_to_string(path).map_err(|_| "autostart_unreadable")?;
            if text.lines().take(2).any(|l| l.contains(MARK)) {
                Ok(Some(text))
            } else {
                Err("autostart_not_ours".into())
            }
        }
    }
}

fn describe(plan: &Plan, enabled: bool, current: bool) -> Value {
    json!({
        "enabled": enabled,
        "current": current,
        "platform": match plan.platform {
            Platform::Systemd => "systemd",
            Platform::Launchd => "launchd",
        },
        "file": plan.file.to_string_lossy(),
    })
}

/// Whether the login entry exists and points at this binary and home.
pub fn status(plan: &Plan) -> Result<Value, String> {
    let text = ours(&plan.file)?;
    let linked = match &plan.link {
        None => true,
        Some(link) => fs::read_link(link).is_ok_and(|t| t == plan.file),
    };
    let enabled = text.is_some() && linked;
    Ok(describe(
        plan,
        enabled,
        enabled && text.as_deref() == Some(&plan.contents),
    ))
}

pub fn enable(plan: &Plan) -> Result<Value, String> {
    ours(&plan.file)?;
    let dir = plan.file.parent().ok_or("unsafe_path")?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(dir)
        .map_err(|_| "autostart_write_failed")?;
    if let Some(link) = &plan.link {
        match fs::symlink_metadata(link) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Ok(m)
                if m.file_type().is_symlink()
                    && fs::read_link(link).is_ok_and(|t| t == plan.file) => {}
            _ => return Err("autostart_not_ours".into()),
        }
    }
    // Write beside the target, then rename, so a crash never leaves half a file.
    let tmp = dir.join(format!(
        ".{}.pigeon-{}",
        plan.file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("entry"),
        std::process::id()
    ));
    let written = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp)?;
        f.write_all(plan.contents.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, &plan.file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
        return Err("autostart_write_failed".into());
    }
    if let Some(link) = &plan.link
        && fs::symlink_metadata(link).is_err()
    {
        let wants = link.parent().ok_or("unsafe_path")?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(wants)
            .map_err(|_| "autostart_write_failed")?;
        std::os::unix::fs::symlink(&plan.file, link).map_err(|_| "autostart_write_failed")?;
    }
    status(plan)
}

pub fn disable(plan: &Plan) -> Result<Value, String> {
    let text = ours(&plan.file)?;
    if let Some(link) = &plan.link
        && let Ok(m) = fs::symlink_metadata(link)
    {
        if !(m.file_type().is_symlink() && fs::read_link(link).is_ok_and(|t| t == plan.file)) {
            return Err("autostart_not_ours".into());
        }
        fs::remove_file(link).map_err(|_| "autostart_write_failed")?;
    }
    if text.is_some() {
        fs::remove_file(&plan.file).map_err(|_| "autostart_write_failed")?;
    }
    status(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn env(root: &Path) -> Env {
        Env {
            home: root.join("home"),
            config: None,
            pigeon_home: Some(root.join("state")),
            exe: root.join("bin/pigeon"),
        }
    }

    #[test]
    fn systemd_unit_is_written_linked_reported_and_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let p = plan(Platform::Systemd, &env(&root)).unwrap();
        assert_eq!(
            p.file,
            root.join("home/.config/systemd/user/pigeon.service")
        );
        assert!(p.contents.starts_with(&format!("# {MARK}\n")));
        assert!(p.contents.contains(&format!(
            "ExecStart=\"{}\" daemon run\n",
            root.join("bin/pigeon").display()
        )));
        assert!(p.contents.contains(&format!(
            "Environment=\"PIGEON_HOME={}\"\n",
            root.join("state").display()
        )));
        assert_eq!(status(&p).unwrap()["enabled"], false);
        let on = enable(&p).unwrap();
        assert_eq!(
            (on["enabled"].clone(), on["current"].clone()),
            (json!(true), json!(true))
        );
        assert_eq!(fs::read_to_string(&p.file).unwrap(), p.contents);
        assert_eq!(fs::read_link(p.link.as_ref().unwrap()).unwrap(), p.file);
        // Running it again is harmless.
        assert_eq!(enable(&p).unwrap()["enabled"], true);
        // A different binary makes the installed entry stale, not broken.
        let mut moved = env(&root);
        moved.exe = root.join("other/pigeon");
        let q = plan(Platform::Systemd, &moved).unwrap();
        assert_eq!(status(&q).unwrap()["current"], false);
        assert_eq!(status(&q).unwrap()["enabled"], true);
        // An unrelated unit beside ours stays.
        let neighbour = p.file.with_file_name("other.service");
        fs::write(&neighbour, "[Service]\n").unwrap();
        let off = disable(&p).unwrap();
        assert_eq!(off["enabled"], false);
        assert!(!p.file.exists());
        assert!(fs::symlink_metadata(p.link.as_ref().unwrap()).is_err());
        assert!(neighbour.exists());
        // Turning it off twice is fine too.
        assert_eq!(disable(&p).unwrap()["enabled"], false);
    }

    #[test]
    fn xdg_config_home_is_respected() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let mut e = env(&root);
        e.config = Some(root.join("cfg"));
        assert_eq!(
            plan(Platform::Systemd, &e).unwrap().file,
            root.join("cfg/systemd/user/pigeon.service")
        );
        e.config = Some("relative".into());
        assert_eq!(
            plan(Platform::Systemd, &e).unwrap().file,
            root.join("home/.config/systemd/user/pigeon.service")
        );
    }

    #[test]
    fn launch_agent_escapes_xml_and_runs_at_load() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let mut e = env(&root);
        e.exe = root.join("Pigeon & <Co>/pigeon");
        e.pigeon_home = None;
        let p = plan(Platform::Launchd, &e).unwrap();
        assert_eq!(
            p.file,
            root.join("home/Library/LaunchAgents/dev.moneytosms.pigeon.daemon.plist")
        );
        assert!(p.contents.contains("Pigeon &amp; &lt;Co&gt;/pigeon"));
        assert!(!p.contents.contains("<Co>"));
        assert!(p.contents.contains("<key>RunAtLoad</key>\n  <true/>"));
        assert!(!p.contents.contains("PIGEON_HOME"));
        assert!(p.contents.lines().nth(1).unwrap().contains(MARK));
        enable(&p).unwrap();
        assert_eq!(status(&p).unwrap()["current"], true);
        disable(&p).unwrap();
        assert!(!p.file.exists());
    }

    #[test]
    fn refuses_unsafe_paths_and_files_it_did_not_write() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for bad in [
            "bin/pi\"geon",
            "bin/pi\\geon",
            "bin/50%",
            "bin/$HOME",
            "bin/a\nb",
        ] {
            let mut e = env(&root);
            e.exe = root.join(bad);
            assert!(plan(Platform::Systemd, &e).is_err(), "{bad}");
        }
        let mut e = env(&root);
        e.exe = "relative/pigeon".into();
        assert!(plan(Platform::Launchd, &e).is_err());

        let p = plan(Platform::Systemd, &env(&root)).unwrap();
        fs::create_dir_all(p.file.parent().unwrap()).unwrap();
        // Someone else's pigeon.service is left alone.
        fs::write(&p.file, "[Service]\nExecStart=/usr/bin/true\n").unwrap();
        assert_eq!(enable(&p).unwrap_err(), "autostart_not_ours");
        assert_eq!(disable(&p).unwrap_err(), "autostart_not_ours");
        assert_eq!(status(&p).unwrap_err(), "autostart_not_ours");
        assert_eq!(
            fs::read_to_string(&p.file).unwrap(),
            "[Service]\nExecStart=/usr/bin/true\n"
        );
        // A symlink in place of the unit is refused, not followed.
        fs::remove_file(&p.file).unwrap();
        let elsewhere = root.join("elsewhere");
        fs::write(&elsewhere, p.contents.as_bytes()).unwrap();
        symlink(&elsewhere, &p.file).unwrap();
        assert!(enable(&p).is_err());
        assert!(disable(&p).is_err());
        assert!(elsewhere.exists());
        fs::remove_file(&p.file).unwrap();
        // A wants entry that points somewhere else is not ours either.
        let link = p.link.clone().unwrap();
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(&elsewhere, &link).unwrap();
        assert_eq!(enable(&p).unwrap_err(), "autostart_not_ours");
        assert!(!p.file.exists());
    }
}
