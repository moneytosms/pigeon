//! Trusted shell for the same owner-bound API used by the CLI.
#[allow(dead_code)]
#[path = "../../../../crates/daemon/src/ipc/client.rs"]
mod client;
#[path = "../../../../crates/daemon/src/view.rs"]
mod view;
use serde_json::Value;
use std::{env, fs, os::unix::fs::MetadataExt, path::PathBuf};

fn sibling() -> Result<PathBuf, String> {
    let install = env::current_exe().map_err(|_| "unavailable")?;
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
