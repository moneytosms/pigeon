use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::NSData;

pub fn set_dock_icon() {
    let mtm = MainThreadMarker::new().expect("Tauri setup runs on the main thread");
    let data = NSData::with_bytes(include_bytes!("../icons/carrier.png"));
    let image = NSImage::initWithData(NSImage::alloc(), &data).expect("valid carrier icon");
    // SAFETY: AppKit requires a non-nil image, and setup runs on the main thread.
    #[allow(unsafe_code)]
    unsafe {
        NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image))
    };
}
