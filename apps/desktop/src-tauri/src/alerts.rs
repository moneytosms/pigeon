//! System notifications on macOS, where the web view has none of its own. The
//! workspace decides what to show and when; this only shows it and says which
//! one was clicked.
#![allow(unsafe_code)]
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSettings,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::{
    ptr::NonNull,
    sync::{Mutex, OnceLock, mpsc},
    time::Duration,
};
use tauri::ipc::Channel;

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
static CLICKED: Mutex<Option<Channel<String>>> = Mutex::new(None);

define_class!(
    // SAFETY: NSObject has no subclassing requirements and this has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "PigeonAlertDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let key = response.notification().request().identifier().to_string();
            if let Some(app) = APP.get() {
                super::menubar::show(app);
            }
            if let Ok(channel) = CLICKED.lock()
                && let Some(channel) = channel.as_ref()
            {
                let _ = channel.send(key);
            }
            done.call(());
        }
    }
);

/// The notification center aborts a program that isn't inside an app bundle.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

pub fn start(app: &tauri::AppHandle) {
    let _ = APP.set(app.clone());
    if let Some(center) = center() {
        // SAFETY: `init` of a plain NSObject subclass without fields.
        let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // The center keeps only a weak reference, and it lives as long as us.
        let _ = Retained::into_raw(delegate);
    }
}

fn status(ask: bool) -> &'static str {
    let Some(center) = center() else {
        return "unsupported";
    };
    if ask {
        let (tx, rx) = mpsc::channel();
        let answered = RcBlock::new(move |_granted: Bool, _error: *mut NSError| {
            let _ = tx.send(());
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert,
            &answered,
        );
        let _ = rx.recv_timeout(Duration::from_secs(120));
    }
    let (tx, rx) = mpsc::channel();
    let read = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the center passes a valid object for the length of the call.
        let _ = tx.send(unsafe { settings.as_ref() }.authorizationStatus());
    });
    center.getNotificationSettingsWithCompletionHandler(&read);
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(UNAuthorizationStatus::NotDetermined) => "default",
        Ok(UNAuthorizationStatus::Denied) => "denied",
        Ok(_) => "granted",
        Err(_) => "unsupported",
    }
}

/// Whether alerts can be shown, asking first with `ask`. Clicks on them go to
/// `clicked`.
#[tauri::command]
pub async fn alert_status(
    window: tauri::WebviewWindow,
    ask: bool,
    clicked: Channel<String>,
) -> Result<&'static str, String> {
    super::terminal::authorized(&window)?;
    if let Ok(mut slot) = CLICKED.lock() {
        *slot = Some(clicked);
    }
    tauri::async_runtime::spawn_blocking(move || status(ask))
        .await
        .map_err(|_| "unavailable".into())
}

#[tauri::command]
pub async fn alert_show(
    window: tauri::WebviewWindow,
    key: String,
    title: String,
    body: String,
) -> Result<(), String> {
    super::terminal::authorized(&window)?;
    if key.len() > 512 || title.len() > 1024 || body.len() > 4096 {
        return Err("invalid_request".into());
    }
    // In front, the window shows its own notice.
    if window.is_focused().unwrap_or(false) {
        return Err("in_front".into());
    }
    let center = center().ok_or("unavailable")?;
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&title));
    content.setBody(&NSString::from_str(&body));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&key),
        &content,
        None,
    );
    center.addNotificationRequest_withCompletionHandler(&request, None);
    Ok(())
}
