// Do not grant a window: that would include all its child webviews.
pub fn grant() -> tauri::ipc::CapabilityBuilder {
    tauri::ipc::CapabilityBuilder::new("paired-local")
        .webview("paired")
        .permission("allow-paired")
}
