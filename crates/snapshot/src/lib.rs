//! Disposable text for the local preview. This is neither peer traffic nor
//! authenticated IPC. Treat even a correctly formatted pipe as untrusted.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::io::{self, Read};

const MAX_WIRE: usize = 2 * 1024 * 1024;
const MAX_TEXT: usize = 32 * 1024;
const MAX_TOTAL: usize = 256 * 1024;
const MAX_COUNT: usize = 50;

#[cfg(unix)]
pub fn is_pipe(fd: &impl std::os::fd::AsFd) -> bool {
    use std::os::unix::fs::FileTypeExt;
    fd.as_fd()
        .try_clone_to_owned()
        .and_then(|f| std::fs::File::from(f).metadata())
        .is_ok_and(|m| m.file_type().is_fifo())
}

#[cfg(not(unix))]
pub fn is_pipe<T>(_: &T) -> bool {
    false
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    version: u8,
    channel: String,
    expires: u64,
    messages: Vec<String>,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or expired local snapshot",
    )
}

impl Snapshot {
    /// Retain a contiguous suffix. Never split UTF-8 or omit a row in the middle.
    pub fn recent(
        channel: &str,
        expires: u64,
        rows: impl DoubleEndedIterator<Item = String>,
        now: u64,
    ) -> io::Result<Self> {
        let mut messages = Vec::new();
        let mut available = MAX_TOTAL;
        for body in rows.rev().take(MAX_COUNT) {
            if body.len() > MAX_TEXT {
                return Err(invalid());
            }
            if body.len() > available {
                break;
            }
            available -= body.len();
            messages.push(body);
        }
        messages.reverse();
        let value = Self {
            version: 1,
            channel: channel.into(),
            expires,
            messages,
        };
        value.validate(now)?;
        Ok(value)
    }

    fn validate(&self, now: u64) -> io::Result<()> {
        if self.version != 1
            || !matches!(
                self.channel.as_str(),
                "general" | "backend" | "frontend" | "integration"
            )
            || self.expires <= now
            || self.expires - now > 3600
            || self.messages.len() > MAX_COUNT
            || self
                .messages
                .iter()
                .any(|s| s.len() > MAX_TEXT || s.trim().is_empty() || s.contains('\0'))
            || self.messages.iter().map(String::len).sum::<usize>() > MAX_TOTAL
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn read(input: impl Read, now: u64) -> io::Result<Self> {
        let mut bytes = Vec::new();
        input.take((MAX_WIRE + 1) as u64).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_WIRE {
            return Err(invalid());
        }
        let value: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        value.validate(now)?;
        Ok(value)
    }

    pub fn expires(&self) -> u64 {
        self.expires
    }
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        serde_json::to_vec(self).map_err(|_| invalid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_latest_ordered_whole_rows_only() {
        let value = Snapshot::recent("backend", 101, (0..100).map(|i| i.to_string()), 100).unwrap();
        assert_eq!(value.messages[0], "50");
        assert_eq!(value.messages[49], "99");
        let row = "🕊".repeat(MAX_TEXT / 4);
        let value = Snapshot::recent("general", 101, std::iter::repeat_n(row, 10), 100).unwrap();
        assert_eq!(value.messages.len(), 8);
        let wire = value.encode().unwrap();
        assert!(Snapshot::read(wire.as_slice(), 101).is_err());
        assert_eq!(
            Snapshot::read(wire.as_slice(), 100).unwrap().messages,
            value.messages
        );
    }

    #[test]
    fn strict_shape_time_and_bounds() {
        let valid = r#"{"version":1,"channel":"frontend","expires":101,"messages":["hello"]}"#;
        for text in [
            valid.replace("frontend", "secret"),
            valid.replace("101", "3701"),
            valid.replace("101", "100"),
            valid.replace("hello", " "),
            valid.replace("hello", &"x".repeat(MAX_TEXT + 1)),
            valid.replace("hello", r#"\u0000"#),
            valid.replace("1,", "2,"),
            valid.replace("1,", r#"1,"extra":true,"#),
            valid.replace("1,", r#"1,"version":1,"#),
            format!("{valid}{valid}"),
            format!("{valid}{}", " ".repeat(MAX_WIRE)),
        ] {
            assert!(Snapshot::read(text.as_bytes(), 100).is_err());
        }
    }
}
