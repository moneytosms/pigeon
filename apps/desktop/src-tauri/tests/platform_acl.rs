//! Compiled default permissions must be empty even when optional features
//! are present. No webview, display, IPC call or network is needed here.
#![forbid(unsafe_code)]

use tauri::{ipc::Origin, utils::config::FrontendDist};

#[test]
fn preview_only_loads_bundled_assets() {
    let context: tauri::Context<tauri::Wry> = tauri::generate_context!();
    let config = context.config();
    assert!(matches!(
        config.build.frontend_dist,
        Some(FrontendDist::Directory(_))
    ));
    assert!(config.build.dev_url.is_none());
    assert!(config.app.security.dev_csp.is_none());
    // Compare the entire policy so that adding a less restrictive directive
    // (e.g. an explicit frame-src overriding default-src) cannot go unnoticed.
    let csp = config.app.security.csp.as_ref().unwrap().to_string();
    let mut actual = csp.split(';').map(str::trim).collect::<Vec<_>>();
    actual.sort_unstable();
    assert_eq!(
        actual,
        [
            "base-uri 'none'",
            "connect-src data:",
            "default-src 'none'",
            "form-action 'none'",
            "frame-ancestors 'none'",
            "img-src 'self'",
            "object-src 'none'",
            "script-src 'self' 'wasm-unsafe-eval'",
            "style-src 'self'",
            "style-src-attr 'unsafe-inline'",
            "worker-src 'none'",
        ]
    );
}

#[test]
fn no_automatic_grant_for_any_platform_or_label() {
    let mut context: tauri::Context<tauri::Wry> = tauri::generate_context!();
    let acl = context.runtime_authority_mut();
    for origin in [
        Origin::Local,
        Origin::Remote {
            url: "https://tauri.localhost/".parse().unwrap(),
        },
        Origin::Remote {
            url: "https://example.invalid/".parse().unwrap(),
        },
    ] {
        for label in ["main", "paired", "snapshot"] {
            for command in [
                "paired",
                "snapshot",
                "plugin:event|emit",
                "plugin:fs|read_file",
                "plugin:shell|execute",
                "plugin:webview|create_webview",
                "plugin:window|create",
            ] {
                assert!(
                    acl.resolve_access(command, label, label, &origin).is_none(),
                    "{label}: {command}"
                );
            }
        }
    }
}
