//! Single-use display data, never a general command channel.
use base64::prelude::*;
use pigeon_snapshot::Snapshot;
use std::io;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn now() -> Option<u64> {
    Some(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs())
}

pub struct Display {
    pub script: String,
    expires: u64,
    deadline: Instant,
}

impl Display {
    fn from_snapshot(value: Snapshot, now: u64) -> Option<Self> {
        let remaining = value.expires().checked_sub(now)?;
        if remaining == 0 || remaining > 3600 {
            return None;
        }
        let deadline = Instant::now().checked_add(Duration::from_secs(remaining))?;
        // Base64 alphabet has no script delimiters. Raw messages are never code.
        let data = BASE64_STANDARD.encode(value.encode().ok()?);
        let script = format!(
            r#"if (window.top === window && ['tauri://localhost/', 'tauri://localhost/index.html'].includes(location.href)) {{
                Object.defineProperty(window, '__PIGEON_SNAPSHOT__', {{ value: '{data}', configurable: true }});
            }}"#
        );
        Some(Self {
            script,
            expires: value.expires(),
            deadline,
        })
    }

    pub fn receive() -> Option<Self> {
        if !pigeon_snapshot::is_pipe(&io::stdin()) {
            return None;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let result = now().and_then(|at| Snapshot::read(io::stdin().lock(), at).ok());
            let _ = tx.send(result);
        });
        Self::from_snapshot(rx.recv_timeout(Duration::from_secs(10)).ok()??, now()?)
    }

    pub fn expire(self, app: tauri::AppHandle) {
        let Self {
            expires, deadline, ..
        } = self;
        std::thread::spawn(move || {
            while now().is_some_and(|at| at < expires) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(250));
            }
            app.exit(0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_bytes_never_become_script_source() {
        let marker = "'</script>\n\u{2028}🕊";
        let value = Snapshot::recent("backend", 108, [marker.to_owned()].into_iter(), 100).unwrap();
        let display = Display::from_snapshot(value, 103).unwrap();
        assert!(!display.script.contains("</script>"));
        assert!(display.script.contains("window.top === window"));
        assert!(display.script.contains("tauri://localhost/index.html"));
        let data = display
            .script
            .split("value: '")
            .nth(1)
            .unwrap()
            .split('\'')
            .next()
            .unwrap();
        let bytes = BASE64_STANDARD.decode(data).unwrap();
        assert!(Snapshot::read(bytes.as_slice(), 104).is_ok());
        let value = Snapshot::read(bytes.as_slice(), 107).unwrap();
        assert!(Display::from_snapshot(value, 108).is_none());
    }
}
