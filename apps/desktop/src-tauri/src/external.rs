// The webview selects a known application, never a command or arguments.
#[cfg(target_os = "macos")]
fn launch(app: &str) -> Option<std::process::Command> {
    let bundle = match app {
        "ghostty" => "com.mitchellh.ghostty",
        "terminal" => "com.apple.Terminal",
        "iterm" => "com.googlecode.iterm2",
        _ => return None,
    };
    let mut command = std::process::Command::new("/usr/bin/open");
    command.args(["-b", bundle]);
    Some(command)
}

#[cfg(not(target_os = "macos"))]
fn launch(app: &str) -> Option<std::process::Command> {
    (app == "system").then(|| std::process::Command::new("xdg-terminal-exec"))
}

#[tauri::command]
pub async fn terminal_external(window: tauri::WebviewWindow, app: String) -> Result<(), String> {
    super::terminal::authorized(&window)?;
    let mut command = launch(&app).ok_or("Unsupported terminal")?;
    tauri::async_runtime::spawn_blocking(move || {
        if command.status().is_ok_and(|s| s.success()) {
            Ok(())
        } else {
            Err("Could not open that app. Choose another terminal in Settings.".to_string())
        }
    })
    .await
    .map_err(|_| "Could not launch terminal")?
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_known_apps() {
        assert!(super::launch("/bin/sh").is_none());
        assert!(super::launch("ghostty --command").is_none());
        #[cfg(target_os = "macos")]
        assert!(super::launch("ghostty").is_some());
        #[cfg(target_os = "linux")]
        assert!(super::launch("system").is_some());
    }
}
