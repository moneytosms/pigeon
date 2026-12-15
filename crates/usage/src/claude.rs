//! Claude Code transcripts: `<config>/projects/**/<session>.jsonl`. Only
//! assistant lines with a `usage` object count; their content is skipped.
use crate::{Provider, Record, Tokens, contains, fnv, parse_time, price};
use serde::Deserialize;

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    timestamp: String,
    #[serde(rename = "sessionId", default)]
    session: String,
    #[serde(rename = "requestId")]
    request: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    cache_creation: Option<Creation>,
    speed: Option<String>,
}

#[derive(Deserialize)]
struct Creation {
    #[serde(default)]
    ephemeral_5m_input_tokens: u64,
    #[serde(default)]
    ephemeral_1h_input_tokens: u64,
}

pub fn parse_line(line: &[u8]) -> Option<Record> {
    if !contains(line, b"\"usage\"") || !contains(line, b"\"assistant\"") {
        return None;
    }
    let l: Line = serde_json::from_slice(line).ok()?;
    if l.kind != "assistant" {
        return None;
    }
    let m = l.message?;
    let u = m.usage?;
    let model = m.model.filter(|m| !m.is_empty() && !m.starts_with('<'))?;
    let (cache_5m, cache_1h) = match u.cache_creation {
        Some(c) if c.ephemeral_5m_input_tokens + c.ephemeral_1h_input_tokens > 0 => {
            (c.ephemeral_5m_input_tokens, c.ephemeral_1h_input_tokens)
        }
        _ => (u.cache_creation_input_tokens, 0),
    };
    let tokens = Tokens {
        input: u.input_tokens,
        output: u.output_tokens,
        cache_read: u.cache_read_input_tokens,
        cache_5m,
        cache_1h,
        reasoning: 0,
    };
    if tokens.total() == 0 {
        return None;
    }
    let key = match (&m.id, &l.request) {
        (Some(id), Some(req)) => Some(fnv(&[id, req])),
        _ => None,
    };
    Some(Record {
        provider: Provider::Claude,
        at: parse_time(&l.timestamp)?,
        window: price::context_window(&model),
        model,
        session: l.session.chars().take(64).collect(),
        context: tokens.prompt(),
        tokens,
        fast: u.speed.as_deref() == Some("fast"),
        key,
    })
}
