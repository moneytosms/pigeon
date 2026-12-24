//! Trusted shell for the same owner-bound API used by the CLI.
#[allow(dead_code)]
#[path = "../../../../crates/daemon/src/ipc/client.rs"]
mod client;
#[path = "../../../../crates/daemon/src/view.rs"]
mod view;
use serde_json::Value;
use std::{
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

fn sibling() -> Result<PathBuf, String> {
    let install = env::current_exe().map_err(|_| "unavailable")?;
    sibling_from(&install)
}

fn sibling_from(launch_path: &Path) -> Result<PathBuf, String> {
    // The managed macOS launcher is a symlink. Darwin may report that alias,
    // unlike Linux's /proc/self/exe. Locate the real bundle first, but never
    // resolve a symlink in place of the bundled daemon itself.
    let install = launch_path.canonicalize().map_err(|_| "unavailable")?;
    let exe = install.with_file_name("pigeon");
    #[cfg(debug_assertions)]
    let exe = if exe.exists() {
        exe
    } else {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/debug/pigeon")
    };
    let dir = exe.parent().ok_or("unavailable")?;
    for (path, file) in [(dir, false), (exe.as_path(), true)] {
        let meta = fs::symlink_metadata(path).map_err(|_| "unavailable")?;
        if (file && !meta.is_file())
            || (!file && !meta.is_dir())
            || (meta.uid() != 0 && meta.uid() != rustix::process::geteuid().as_raw())
            || meta.mode() & 0o022 != 0
        {
            return Err("untrusted_install".into());
        }
    }
    Ok(exe)
}

/// A request from the menu bar, held to the same list as the web view's.
#[cfg(target_os = "macos")]
pub fn owner(request: &Value) -> Result<Value, String> {
    if !view::allowed(request) {
        return Err("invalid_request".into());
    }
    client::request(request)
}

#[tauri::command]
pub async fn workspace(webview: tauri::WebviewWindow, request: Value) -> Result<Value, String> {
    if webview.label() != "workspace"
        || !webview.url().is_ok_and(|url| super::preview_document(&url))
        || !view::allowed(&request)
    {
        return Err("invalid_request".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        if request["op"] == "status" {
            match client::request(&request) {
                Err(e) if e == "unavailable" || e == "disconnected" => client::ensure(&sibling()?)?,
                result => return result,
            }
        }
        client::request(&request)
    })
    .await
    .map_err(|_| "unavailable".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::{DirBuilderExt, PermissionsExt, symlink},
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn installed_alias_uses_the_bundled_daemon_without_accepting_a_daemon_link() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!("pigeon-launch-{}-{unique}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let bin = root.join("bin");
        let bundle = root.join("Pigeon.app/Contents/MacOS");
        fs::create_dir(&bin).unwrap();
        fs::create_dir_all(&bundle).unwrap();
        fs::set_permissions(&bundle, fs::Permissions::from_mode(0o700)).unwrap();
        let bundle_app = bundle.join("pigeon-desktop");
        let bundle_cli = bundle.join("pigeon");
        let launcher = bin.join("pigeon-desktop");
        fs::write(&bundle_app, b"desktop fixture").unwrap();
        fs::write(&bundle_cli, b"daemon fixture").unwrap();
        fs::set_permissions(&bundle_cli, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(&bundle_app, &launcher).unwrap();
        symlink(&bundle_cli, bin.join("pigeon")).unwrap();

        assert_eq!(
            sibling_from(&launcher).unwrap(),
            bundle_cli.canonicalize().unwrap()
        );
        assert_eq!(
            sibling_from(&bundle_app).unwrap(),
            bundle_cli.canonicalize().unwrap()
        );
        fs::set_permissions(&bundle_cli, fs::Permissions::from_mode(0o722)).unwrap();
        assert_eq!(sibling_from(&launcher).unwrap_err(), "untrusted_install");
        fs::remove_file(&bundle_cli).unwrap();
        symlink(&bundle_app, &bundle_cli).unwrap();
        assert_eq!(sibling_from(&launcher).unwrap_err(), "untrusted_install");
    }
}
