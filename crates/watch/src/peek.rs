//! Peek: the agent's latest reply, read on demand from its own transcript
//! when the owner asks. Nothing read here is kept in the registry or sent to
//! a room. Only Claude Code transcripts (`…/projects/…/<session>.jsonl`) are
//! read, and only their tail.
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

/// Bytes read from the end of the transcript.
const TAIL: u64 = 512 * 1024;
/// Characters of the reply returned.
pub const MAX_PEEK: usize = 4000;

/// Whether `path` looks like the transcript of `session`: absolute, inside a
/// `projects` folder, named `<session>.jsonl` and a regular file.
pub fn transcript_ok(path: &Path, session: &str) -> bool {
    path.is_absolute()
        && path.file_name().and_then(|n| n.to_str()) == Some(&format!("{session}.jsonl"))
        && path
            .components()
            .any(|c| c.as_os_str() == std::ffi::OsStr::new("projects"))
        && fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

fn text_of(message: &Value) -> Option<String> {
    match &message["content"] {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => {
            let text: Vec<&str> = parts
                .iter()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .collect();
            (!text.is_empty()).then(|| text.join("\n\n"))
        }
        _ => None,
    }
}

/// The last assistant text in the tail of a transcript, with its time.
pub fn last_reply(path: &Path, session: &str) -> Result<Value, String> {
    if !transcript_ok(path, session) {
        return Err("no_transcript".into());
    }
    let mut file = fs::File::open(path).map_err(|_| "no_transcript")?;
    let len = file.metadata().map_err(|_| "no_transcript")?.len();
    let start = len.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(start))
        .map_err(|_| "no_transcript")?;
    let mut bytes = Vec::new();
    file.take(TAIL)
        .read_to_end(&mut bytes)
        .map_err(|_| "no_transcript")?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.lines().collect();
    if start > 0 && !lines.is_empty() {
        // The first line was cut by the seek.
        lines.remove(0);
    }
    for line in lines.iter().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v["type"] != "assistant" || v["isSidechain"] == true {
            continue;
        }
        if let Some(reply) = text_of(&v["message"]).filter(|t| !t.trim().is_empty()) {
            let chars = reply.chars().count();
            let reply: String = reply.chars().take(MAX_PEEK).collect();
            return Ok(json!({
                "text": reply.trim(),
                "cut": chars > MAX_PEEK,
                "at": v["timestamp"].as_str().and_then(time),
            }));
        }
    }
    Ok(json!({"text": null}))
}

/// RFC 3339 to unix seconds, without a time library: `YYYY-MM-DDTHH:MM:SS`.
fn time(s: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (hh, mm, ss) = (n(11..13)?, n(14..16)?, n(17..19)?);
    // Days from civil (Howard Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + hh * 3600 + mm * 60 + ss).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_last_main_thread_reply_of_a_real_transcript() {
        let dir = std::env::temp_dir().join(format!("pigeon-peek-{}", std::process::id()));
        let projects = dir.join("projects").join("-w-sva");
        fs::create_dir_all(&projects).unwrap();
        let path = projects.join("s1.jsonl");
        let lines = [
            json!({"type":"user","message":{"role":"user","content":"secret prompt"}}),
            json!({"type":"assistant","timestamp":"2026-12-20T10:00:00.000Z","message":{"content":[{"type":"text","text":"First answer"}]}}),
            json!({"type":"assistant","timestamp":"2026-12-20T10:01:00.000Z","message":{"content":[{"type":"text","text":"Done: tests pass."},{"type":"tool_use","name":"Bash","input":{"command":"rm"}}]}}),
            json!({"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"helper"}]}}),
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read"}]}}),
        ];
        let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
        fs::write(&path, body).unwrap();
        let v = last_reply(&path, "s1").unwrap();
        assert_eq!(v["text"], "Done: tests pass.");
        assert_eq!(v["at"], 1_797_760_860);
        assert_eq!(v["cut"], false);
        // Another session's name, a relative path or a file outside a
        // projects folder is refused.
        assert!(last_reply(&path, "s2").is_err());
        assert!(last_reply(Path::new("projects/s1.jsonl"), "s1").is_err());
        let other = dir.join("s1.jsonl");
        fs::write(&other, "{}").unwrap();
        assert!(last_reply(&other, "s1").is_err());
        // A symlink named like a transcript is refused.
        #[cfg(unix)]
        {
            let link = projects.join("s3.jsonl");
            std::os::unix::fs::symlink(&other, &link).unwrap();
            assert!(last_reply(&link, "s3").is_err());
        }
        // No reply yet.
        let empty = projects.join("s4.jsonl");
        fs::write(&empty, format!("{}\n", lines[0])).unwrap();
        assert_eq!(last_reply(&empty, "s4").unwrap()["text"], Value::Null);
        let _ = fs::remove_dir_all(&dir);
    }
}
