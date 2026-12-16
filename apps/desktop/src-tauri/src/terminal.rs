use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    collections::HashMap,
    io::{Read, Write},
    sync::Mutex,
};
use tauri::{WebviewWindow, ipc::Channel};

struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.killer.kill();
    }
}
#[derive(Default)]
pub struct Terminals(Mutex<HashMap<String, Session>>);
impl Terminals {
    pub fn close_all(&self) {
        if let Ok(mut sessions) = self.0.lock() {
            sessions.clear();
        }
    }
}

#[tauri::command]
pub fn terminal_start(
    window: WebviewWindow,
    state: tauri::State<'_, Terminals>,
    output: Channel<String>,
    cols: u16,
    rows: u16,
) -> Result<String, String> {
    authorized(&window)?;
    let pty = native_pty_system();
    let pair = pty
        .openpty(PtySize {
            rows: rows.clamp(2, 200),
            cols: cols.clamp(2, 300),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|_| "pty unavailable")?;
    // The user's login shell ($SHELL, else the passwd entry), started in their home folder.
    let mut command = CommandBuilder::new_default_prog();
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|_| "pty unavailable")?;
    let writer = pair.master.take_writer().map_err(|_| "pty unavailable")?;
    let id = uuid();
    let child = pair
        .slave
        .spawn_command(command)
        .map_err(|_| "shell unavailable")?;
    let killer = child.clone_killer();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        let mut pending = Vec::new();
        loop {
            match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buffer[..n]);
                    let text = take_utf8(&mut pending);
                    if !text.is_empty() && output.send(text).is_err() {
                        break;
                    }
                }
            }
        }
        let mut child = child;
        let _ = child.wait();
    });
    state.0.lock().map_err(|_| "terminal unavailable")?.insert(
        id.clone(),
        Session {
            master: pair.master,
            writer,
            killer,
        },
    );
    Ok(id)
}

#[tauri::command]
pub fn terminal_write(
    window: WebviewWindow,
    state: tauri::State<'_, Terminals>,
    id: String,
    data: String,
) -> Result<(), String> {
    authorized(&window)?;
    if data.len() > 16_384 {
        return Err("input too large".into());
    }
    let mut sessions = state.0.lock().map_err(|_| "terminal unavailable")?;
    let session = sessions.get_mut(&id).ok_or("terminal missing")?;
    session
        .writer
        .write_all(data.as_bytes())
        .map_err(|_| "terminal closed".into())
}

#[tauri::command]
pub fn terminal_resize(
    window: WebviewWindow,
    state: tauri::State<'_, Terminals>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    authorized(&window)?;
    let sessions = state.0.lock().map_err(|_| "terminal unavailable")?;
    sessions
        .get(&id)
        .ok_or("terminal missing")?
        .master
        .resize(PtySize {
            rows: rows.clamp(2, 200),
            cols: cols.clamp(2, 300),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|_| "resize failed".into())
}

#[tauri::command]
pub fn terminal_close(
    window: WebviewWindow,
    state: tauri::State<'_, Terminals>,
    id: String,
) -> Result<(), String> {
    authorized(&window)?;
    if let Some(_session) = state
        .0
        .lock()
        .map_err(|_| "terminal unavailable")?
        .remove(&id)
    {}
    Ok(())
}

/// Takes the decodable prefix of `pending`, keeping a character split across
/// reads for the next one.
fn take_utf8(pending: &mut Vec<u8>) -> String {
    let end = match std::str::from_utf8(pending) {
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        _ => pending.len(),
    };
    let text = String::from_utf8_lossy(&pending[..end]).into_owned();
    pending.drain(..end);
    text
}

pub(super) fn authorized(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == "workspace" && window.url().is_ok_and(|url| super::preview_document(&url))
    {
        Ok(())
    } else {
        Err("terminal unavailable".into())
    }
}
fn uuid() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_characters_wait_for_their_last_byte() {
        let bytes = "é ✓".as_bytes();
        let mut pending = bytes[..1].to_vec();
        assert_eq!(take_utf8(&mut pending), "");
        pending.extend_from_slice(&bytes[1..bytes.len() - 1]);
        assert_eq!(take_utf8(&mut pending), "é ");
        pending.extend_from_slice(&bytes[bytes.len() - 1..]);
        assert_eq!(take_utf8(&mut pending), "✓");
        assert!(pending.is_empty());
    }
    #[test]
    fn isolated_fixture_pty_returns_output_without_a_user_shell() {
        let pty = native_pty_system();
        let pair = pty
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .unwrap();
        let mut command = CommandBuilder::new("/usr/bin/printf");
        command.arg("isolated-pty-fixture");
        let mut child = pair.slave.spawn_command(command).unwrap();
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().unwrap();
        let mut output = String::new();
        reader.read_to_string(&mut output).unwrap();
        child.wait().unwrap();
        assert!(output.contains("isolated-pty-fixture"));
    }
}
