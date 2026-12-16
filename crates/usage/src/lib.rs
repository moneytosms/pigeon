//! Local usage, limits and cost estimates for the owner's coding agents (#75).
//! Parsers read only token counts, model ids, session ids and times from
//! Claude Code transcripts, Codex rollouts, Antigravity conversation files and
//! the OpenCode database. Message text is skipped while parsing and is never
//! stored or returned.
use serde::{Deserialize, Serialize};

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod opencode;
pub mod otel;
pub mod price;
mod report;
#[cfg(test)]
mod tests;

pub use report::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    /// Uncached input.
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_5m: u64,
    pub cache_1h: u64,
    /// Reasoning tokens where the provider reports them; already in `output`.
    #[serde(default)]
    pub reasoning: u64,
}

impl Tokens {
    pub fn add(&mut self, o: &Tokens) {
        self.input += o.input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_5m += o.cache_5m;
        self.cache_1h += o.cache_1h;
        self.reasoning += o.reasoning;
    }
    /// Everything the model read for the request.
    pub fn prompt(&self) -> u64 {
        self.input + self.cache_read + self.cache_5m + self.cache_1h
    }
    pub fn total(&self) -> u64 {
        self.prompt() + self.output
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    Codex,
    Antigravity,
    OpenCode,
}

/// One model call.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub provider: Provider,
    pub at: u64,
    pub model: String,
    pub session: String,
    pub tokens: Tokens,
    pub fast: bool,
    /// Same message seen in more than one transcript (resumed sessions).
    pub key: Option<u64>,
    /// Prompt size of this call, for context fill.
    pub context: u64,
    /// Context window the provider reported, if any.
    pub window: Option<u64>,
}

/// A provider's own rate-limit window as last reported on this machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limit {
    pub provider: Provider,
    pub window_minutes: u64,
    pub used_percent: f64,
    pub resets_at: u64,
    pub seen_at: u64,
}

pub(crate) fn fnv(parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for b in part.bytes().chain([0xff]) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

pub(crate) fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// RFC 3339 time to unix seconds.
pub fn parse_time(s: &str) -> Option<u64> {
    let t = time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok()?;
    u64::try_from(t.unix_timestamp()).ok()
}

pub(crate) mod db {
    use rusqlite::{Connection, OpenFlags};
    use std::path::Path;
    use std::time::Duration;

    /// Another app's database, read-only. A live WAL database opens normally;
    /// if that fails (no write access for the shared-memory file), it opens
    /// as immutable, which may miss the newest unsaved rows until next scan.
    pub fn open(path: &Path) -> Option<Connection> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = match Connection::open_with_flags(path, flags)
            .and_then(|c| c.query_row("SELECT 1", [], |_| Ok(())).map(|_| c))
        {
            Ok(c) => c,
            Err(_) => {
                let mut uri = String::from("file:");
                for ch in path.to_str()?.chars() {
                    match ch {
                        ' ' => uri.push_str("%20"),
                        '?' => uri.push_str("%3F"),
                        '#' => uri.push_str("%23"),
                        '%' => uri.push_str("%25"),
                        c => uri.push(c),
                    }
                }
                uri.push_str("?immutable=1");
                Connection::open_with_flags(uri, flags | OpenFlags::SQLITE_OPEN_URI).ok()?
            }
        };
        conn.busy_timeout(Duration::from_millis(200)).ok()?;
        Some(conn)
    }
}
