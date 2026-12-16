//! Antigravity: one SQLite file per conversation under
//! `~/.gemini/antigravity/conversations/`. Each `gen_metadata` row is one
//! model call, stored as protobuf with no published schema. The layout below
//! was read from local data and checked on every row: field 1 holds the
//! call, 1.19 the model id, and 1.4 the usage (2 input without cache, 3
//! output, 5 cache read, 9 thinking and 10 response, with 3 = 9 + 10). The
//! time comes from the step named by the `last_step_index` entry in 1.20,
//! whose metadata field 1 is a timestamp. Cache writes are not recorded.
//! Only these numbers and the model id are decoded; message text is skipped.
use crate::{Provider, Record, Tokens, db};
use std::collections::HashMap;
use std::path::Path;

/// One protobuf field: number, and either a varint or a byte slice.
enum Value<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let c = *b.get(*i)?;
        *i += 1;
        v |= u64::from(c & 0x7f) << shift;
        if c < 0x80 {
            return Some(v);
        }
    }
    None
}

/// Top-level fields of a message, or None if it does not parse.
fn fields(b: &[u8]) -> Option<Vec<(u64, Value<'_>)>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let key = varint(b, &mut i)?;
        let value = match key & 7 {
            0 => Value::Int(varint(b, &mut i)?),
            1 => {
                i = i.checked_add(8)?;
                continue;
            }
            5 => {
                i = i.checked_add(4)?;
                continue;
            }
            2 => {
                let n = usize::try_from(varint(b, &mut i)?).ok()?;
                let s = b.get(i..i.checked_add(n)?)?;
                i += n;
                Value::Bytes(s)
            }
            _ => return None,
        };
        out.push((key >> 3, value));
    }
    (i == b.len()).then_some(out)
}

fn bytes<'a>(f: &[(u64, Value<'a>)], n: u64) -> Option<&'a [u8]> {
    f.iter().find_map(|(k, v)| match v {
        Value::Bytes(b) if *k == n => Some(*b),
        _ => None,
    })
}

fn int(f: &[(u64, Value<'_>)], n: u64) -> u64 {
    f.iter()
        .find_map(|(k, v)| match v {
            Value::Int(x) if *k == n => Some(*x),
            _ => None,
        })
        .unwrap_or(0)
}

/// Model id, tokens and the step index of one `gen_metadata` row.
pub fn call(data: &[u8]) -> Option<(String, Tokens, Option<i64>)> {
    let call = fields(bytes(&fields(data)?, 1)?)?;
    let usage = fields(bytes(&call, 4)?)?;
    let model = std::str::from_utf8(bytes(&call, 19)?).ok()?;
    let reasoning = int(&usage, 9);
    let tokens = Tokens {
        input: int(&usage, 2),
        output: int(&usage, 3).max(reasoning + int(&usage, 10)),
        cache_read: int(&usage, 5),
        reasoning,
        ..Tokens::default()
    };
    let step = call
        .iter()
        .filter_map(|(k, v)| match v {
            Value::Bytes(b) if *k == 20 => fields(b),
            _ => None,
        })
        .find(|e| bytes(e, 1) == Some(b"last_step_index"))
        .and_then(|e| std::str::from_utf8(bytes(&e, 2)?).ok()?.parse().ok());
    Some((model.chars().take(80).collect(), tokens, step))
}

/// Seconds from a step's metadata (field 1 is a timestamp, its field 1 the
/// seconds).
fn step_time(meta: &[u8]) -> Option<u64> {
    Some(int(&fields(bytes(&fields(meta)?, 1)?)?, 1)).filter(|s| *s > 0)
}

/// Calls in one conversation file at or after `since`.
pub fn read(path: &Path, since: u64) -> Vec<Record> {
    let Some(conn) = db::open(path) else {
        return Vec::new();
    };
    let session: String = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .chars()
        .take(64)
        .collect();
    let mut times: HashMap<i64, u64> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT idx, metadata FROM steps WHERE metadata IS NOT NULL")
        && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))
    {
        for (idx, meta) in rows.flatten() {
            if let Some(t) = step_time(&meta) {
                times.insert(idx, t);
            }
        }
    }
    let Ok(mut stmt) = conn.prepare("SELECT data FROM gen_metadata ORDER BY idx") else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut last = None;
    for data in rows.flatten() {
        let Some((model, tokens, step)) = call(&data) else {
            continue;
        };
        // A call without its own step time takes the previous call's.
        let Some(at) = step.and_then(|s| times.get(&s).copied()).or(last) else {
            continue;
        };
        last = Some(at);
        if at < since || tokens.total() == 0 {
            continue;
        }
        out.push(Record {
            provider: Provider::Antigravity,
            at,
            window: crate::price::context_window(&model),
            model,
            session: session.clone(),
            context: tokens.prompt(),
            tokens,
            fast: false,
            key: None,
        });
    }
    out
}
