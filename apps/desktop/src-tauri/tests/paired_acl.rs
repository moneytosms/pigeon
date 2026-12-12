//! Resolve the actual compiled permissions without opening a window or a socket.
#![cfg(all(unix, feature = "paired"))]
#![forbid(unsafe_code)]

#[path = "../src/paired_grant.rs"]
mod paired_grant;

use tauri::ipc::{Origin, RuntimeCapability};
use tauri::utils::acl::capability::{CapabilityFile, PermissionEntry};

#[test]
fn grant_has_no_window_wildcard_remote_or_plugin_authority() {
    let CapabilityFile::Capability(grant) = paired_grant::grant().build() else {
        panic!("expected one paired grant");
    };
    assert!(grant.local);
    assert!(grant.remote.is_none());
    // Tauri checks window OR webview. A window grant covers sibling webviews.
    assert!(grant.windows.is_empty());
    assert_eq!(grant.webviews, ["paired"]);
    let [PermissionEntry::PermissionRef(permission)] = grant.permissions.as_slice() else {
        panic!("expected one unscoped command permission");
    };
    assert_eq!(permission.get(), "allow-paired");
}

#[test]
fn only_the_opted_in_local_view_gets_the_paired_command() {
    let mut context: tauri::Context<tauri::Wry> = tauri::generate_context!();
    let acl = context.runtime_authority_mut();
    for label in ["main", "paired"] {
        assert!(
            acl.resolve_access("paired", label, label, &Origin::Local)
                .is_none()
        );
    }

    acl.add_capability(paired_grant::grant()).unwrap();
    assert!(
        acl.resolve_access("paired", "paired", "paired", &Origin::Local)
            .is_some()
    );
    for label in ["main", "snapshot", "paired-child", "other"] {
        assert!(
            acl.resolve_access("paired", "paired", label, &Origin::Local)
                .is_none()
        );
    }
    let remote = Origin::Remote {
        url: "https://example.invalid/".parse().unwrap(),
    };
    assert!(
        acl.resolve_access("paired", "paired", "paired", &remote)
            .is_none()
    );
    for command in [
        "plugin:fs|read_file",
        "plugin:shell|execute",
        "plugin:event|emit",
        "plugin:webview|create_webview",
        "plugin:window|create",
        "provider",
        "unknown",
    ] {
        assert!(
            acl.resolve_access(command, "paired", "paired", &Origin::Local)
                .is_none(),
            "{command}"
        );
    }
}
