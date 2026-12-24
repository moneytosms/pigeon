#![deny(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
mod alerts;
#[cfg(unix)]
mod external;
#[cfg(target_os = "macos")]
mod icon;
#[cfg(target_os = "macos")]
mod menubar;
#[cfg(all(any(unix, windows), feature = "paired"))]
mod paired;
#[cfg(all(any(unix, windows), feature = "paired"))]
mod paired_grant;
#[cfg(unix)]
mod snapshot;
#[cfg(unix)]
mod terminal;
#[cfg(unix)]
mod workspace;

use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{Url, WebviewUrl, WebviewWindowBuilder};

// Tauri 2.13 maps the custom protocol to an intercepted virtual HTTPS
// origin on WebView2 only. No server, fallback HTTP or loopback wildcard.
// Only the entry document may navigate. Asset requests are governed by CSP.
fn preview_document(url: &Url) -> bool {
    embedded_entry(url, cfg!(windows))
}

fn embedded_entry(url: &Url, webview2: bool) -> bool {
    if webview2 {
        matches!(
            url.as_str(),
            "https://tauri.localhost/" | "https://tauri.localhost/index.html"
        )
    } else {
        matches!(
            url.as_str(),
            "tauri://localhost/" | "tauri://localhost/index.html"
        )
    }
}

fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    #[cfg(all(any(unix, windows), feature = "paired"))]
    let paired = match paired::launch(&args) {
        Ok(mode) => mode,
        Err(_) => {
            eprintln!("Usage: pigeon-desktop-preview --paired [--relay https://relay.example]");
            std::process::exit(2);
        }
    };
    #[cfg(all(any(unix, windows), feature = "paired"))]
    let pair_mode = paired.is_some();
    #[cfg(not(all(any(unix, windows), feature = "paired")))]
    let pair_mode = false;
    #[cfg(not(unix))]
    if !pair_mode && !args.is_empty() {
        eprintln!("Unsupported launch mode. Start without arguments for the local sample.");
        std::process::exit(2);
    }
    #[cfg(unix)]
    let display = match args.as_slice() {
        _ if pair_mode => None,
        [] => None,
        [flag] if flag == "--snapshot" || flag == "--check-snapshot" => {
            match snapshot::Display::receive() {
                Some(_) if flag == "--check-snapshot" => return,
                Some(display) => Some(display),
                None => {
                    eprintln!("Expected one valid, unexpired local snapshot on a pipe.");
                    std::process::exit(2);
                }
            }
        }
        _ => {
            eprintln!("Usage: pigeon-desktop-preview [--snapshot | --check-snapshot]");
            std::process::exit(2);
        }
    };
    let app = tauri::Builder::default();
    #[cfg(unix)]
    let use_workspace = !pair_mode && display.is_none();
    #[cfg(not(unix))]
    let use_workspace = false;
    #[cfg(target_os = "macos")]
    if use_workspace && workspace::reopened_as_app() {
        return;
    }
    #[cfg(unix)]
    let app = if use_workspace {
        app.manage(terminal::Terminals::default())
            .invoke_handler(tauri::generate_handler![
                workspace::workspace,
                #[cfg(target_os = "macos")]
                alerts::alert_status,
                #[cfg(target_os = "macos")]
                alerts::alert_show,
                terminal::terminal_start,
                external::terminal_external,
                terminal::terminal_write,
                terminal::terminal_resize,
                terminal::terminal_close
            ])
    } else {
        app
    };
    #[cfg(all(any(unix, windows), feature = "paired"))]
    let relayed = paired.as_ref().is_some_and(paired::Bridge::relayed);
    #[cfg(all(any(unix, windows), feature = "paired"))]
    let app = if let Some(bridge) = paired {
        app.manage(bridge)
            .invoke_handler(tauri::generate_handler![paired::paired])
    } else {
        app
    };
    let app = app
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            icon::set_dock_icon();
            let label = if pair_mode { "paired" } else if use_workspace { "workspace" } else { "main" };
            #[cfg(unix)]
            if use_workspace {
                use tauri::Manager;
                app.add_capability(tauri::ipc::CapabilityBuilder::new("workspace-local")
                    .webview("workspace").permission("allow-workspace"))?;
            }
            let builder =
                WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
                    .title("Pigeon")
                    // The board uses HTML5 drag and drop; no file drops are taken.
                    .disable_drag_drop_handler()
                    .inner_size(1300.0, 820.0)
                    .min_inner_size(680.0, 480.0)
                    .use_https_scheme(cfg!(windows))
                    .general_autofill_enabled(false)
                    .browser_accelerator_keys(false)
                    .devtools(false)
                    .incognito(true)
                    .on_navigation(preview_document)
                    .on_new_window(|_, _| NewWindowResponse::Deny)
                    .on_permission_request(|_, _| PermissionResponse::Deny)
                    .on_download(|_, _| false);
            #[cfg(all(any(unix, windows), feature = "paired"))]
            let builder = if pair_mode {
                use tauri::Manager;
                app.add_capability(paired_grant::grant())?;
                // Pass the display mode only. Never expose relay configuration
                // to the renderer or accept an endpoint through IPC.
                let marker = if relayed {
                    "if (window === window.top) Object.defineProperty(window,'__PIGEON_PAIRED__',{value:'relay'});"
                } else {
                    "if (window === window.top) Object.defineProperty(window,'__PIGEON_PAIRED__',{value:true});"
                };
                builder
                    .title("Pigeon · Paired chat")
                    .initialization_script(marker)
            } else {
                builder
            };
            #[cfg(unix)]
            let builder = if let Some(display) = display {
                let ready = builder
                    .title("Pigeon · Read-only snapshot")
                    .initialization_script(display.script.clone());
                display.expire(app.handle().clone());
                ready
            } else {
                builder
            };
            // A closed window stays loaded, and keeps checking for alerts.
            #[cfg(target_os = "macos")]
            let builder = builder
                .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
            builder.build()?;
            #[cfg(target_os = "macos")]
            if use_workspace {
                alerts::start(app.handle());
                menubar::start(app.handle())?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build local Pigeon preview");
    app.run(move |app, event| {
        // Closing the window leaves Pigeon in the menu bar; Quit ends it.
        #[cfg(target_os = "macos")]
        if use_workspace {
            use tauri::Manager;
            match &event {
                tauri::RunEvent::WindowEvent {
                    label,
                    event: tauri::WindowEvent::CloseRequested { api, .. },
                    ..
                } => {
                    api.prevent_close();
                    if let Some(window) = app.get_webview_window(label) {
                        let _ = window.hide();
                    }
                }
                tauri::RunEvent::Reopen { .. } => menubar::show(app),
                _ => {}
            }
        }
        #[cfg(unix)]
        if use_workspace && matches!(event, tauri::RunEvent::Exit) {
            use tauri::Manager;
            app.state::<terminal::Terminals>().close_all();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_embeds_the_frontend_without_native_grants() {
        use tauri::utils::config::CapabilityEntry;

        let context: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let config = context.config();
        assert!(config.build.dev_url.is_none());
        assert!(config.app.windows.is_empty());
        assert!(!config.app.with_global_tauri);
        assert!(context.assets().get(&"index.html".into()).is_some());

        let icon = context.default_window_icon().expect("native carrier icon");
        // Windows selects its title bar icon according to display DPI.
        #[cfg(not(windows))]
        assert_eq!((icon.width(), icon.height()), (256, 256));
        assert!(icon.width() > 0 && icon.width() == icon.height());
        assert_eq!(icon.rgba()[3], 0, "tile corners must be transparent");
        let mid = icon.width() as usize / 2;
        assert_eq!(
            icon.rgba()[(mid * icon.width() as usize + mid) * 4 + 3],
            255
        );
        let security = &config.app.security;
        let [CapabilityEntry::Inlined(grant)] = security.capabilities.as_slice() else {
            panic!("expected one inline preview capability");
        };
        assert!(grant.remote.is_none());
        assert!(grant.permissions.is_empty());
        assert!(!security.asset_protocol.enable);
        assert!(security.freeze_prototype);
        let csp = security.csp.as_ref().unwrap().to_string();
        for required in [
            "default-src 'none'",
            "script-src 'self' 'wasm-unsafe-eval'",
            "connect-src data:",
            "form-action 'none'",
            "base-uri 'none'",
        ] {
            assert!(csp.split(';').any(|rule| rule.trim() == required));
        }
    }

    #[test]
    fn only_embedded_entry_can_navigate() {
        for suffix in ["/", "/index.html"] {
            let unix = Url::parse(&format!("tauri://localhost{suffix}")).unwrap();
            let windows = Url::parse(&format!("https://tauri.localhost{suffix}")).unwrap();
            assert!(embedded_entry(&windows, true) && !embedded_entry(&windows, false));
            assert!(embedded_entry(&unix, false) && !embedded_entry(&unix, true));
            assert_eq!(preview_document(&windows), cfg!(windows));
            assert_eq!(preview_document(&unix), !cfg!(windows));
        }
        for url in [
            "tauri://localhost:123/index.html",
            "tauri://localhost.example/index.html",
            "tauri://user@localhost/",
            "tauri://localhost/assets/",
            "tauri://localhost/index.html?room=other",
            "file:///index.html",
            "data:text/plain,hello",
            "https://localhost/",
            "http://tauri.localhost/",
            "https://tauri.localhost:444/",
            "https://tauri.localhost.example/",
            "https://guest@tauri.localhost/",
            "https://tauri.localhost/assets/",
            "https://tauri.localhost/index.html#other",
            "https://tauri.localhost/?room=other",
            "http://127.0.0.1/",
            "about:blank",
        ] {
            for webview2 in [true, false] {
                assert!(!embedded_entry(&url.parse().unwrap(), webview2), "{url}");
            }
        }
    }
}
