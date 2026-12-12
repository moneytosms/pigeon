#![forbid(unsafe_code)]

#[cfg(feature = "paired")]
mod paired;
#[cfg(feature = "paired")]
mod paired_grant;
mod snapshot;

use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{Url, WebviewUrl, WebviewWindowBuilder};

// macOS and Linux use Tauri's custom protocol, never a localhost server.
// Only the entry document may navigate. Asset requests are governed by CSP.
fn preview_document(url: &Url) -> bool {
    matches!(
        url.as_str(),
        "tauri://localhost/" | "tauri://localhost/index.html"
    )
}

fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let pair_mode =
        cfg!(feature = "paired") && matches!(args.as_slice(), [flag] if flag == "--paired");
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
    #[cfg(feature = "paired")]
    let app = if pair_mode {
        app.manage(paired::Bridge::default())
            .invoke_handler(tauri::generate_handler![paired::paired])
    } else {
        app
    };
    app
        .setup(move |app| {
            let label = if pair_mode { "paired" } else { "main" };
            let mut builder =
                WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
                    .title("Pigeon · Local preview")
                    .inner_size(1300.0, 820.0)
                    .min_inner_size(680.0, 480.0)
                    .devtools(false)
                    .incognito(true)
                    .on_navigation(preview_document)
                    .on_new_window(|_, _| NewWindowResponse::Deny)
                    .on_permission_request(|_, _| PermissionResponse::Deny)
                    .on_download(|_, _| false);
            #[cfg(feature = "paired")]
            if pair_mode {
                use tauri::Manager;
                app.add_capability(paired_grant::grant())?;
                builder = builder
                    .title("Pigeon · Paired chat")
                    .initialization_script("if (window === window.top) Object.defineProperty(window,'__PIGEON_PAIRED__',{value:true});");
            }
            if let Some(display) = display {
                builder = builder
                    .title("Pigeon · Read-only snapshot")
                    .initialization_script(display.script.clone());
                display.expire(app.handle().clone());
            }
            builder.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start the local Pigeon preview");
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
        assert_eq!((icon.width(), icon.height()), (256, 256));
        assert_eq!(icon.rgba()[3], 0, "tile corners must be transparent");
        assert_eq!(icon.rgba()[(128 * 256 + 128) * 4 + 3], 255);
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
            "script-src 'self'",
            "connect-src 'none'",
            "form-action 'none'",
            "base-uri 'none'",
        ] {
            assert!(csp.split(';').any(|rule| rule.trim() == required));
        }
    }

    #[test]
    fn only_embedded_entry_can_navigate() {
        for url in ["tauri://localhost/", "tauri://localhost/index.html"] {
            assert!(preview_document(&url.parse().unwrap()));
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
            "http://127.0.0.1/",
            "about:blank",
        ] {
            assert!(!preview_document(&url.parse().unwrap()), "{url}");
        }
    }
}
