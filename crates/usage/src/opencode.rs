//! OpenCode: `$XDG_DATA_HOME/opencode/opencode.db` (SQLite). Each assistant
//! row in `session_message` carries `model.id` and `tokens` (input without
//! the cached part, output without reasoning, reasoning, cache read and
//! write). Only those fields are selected; message text is never read out.
use crate::{Provider, Record, Tokens, db};
use std::path::Path;

const QUERY: &str = "SELECT session_id, time_created,
    json_extract(data, '$.model.id'),
    json_extract(data, '$.tokens.input'),
    json_extract(data, '$.tokens.output'),
    json_extract(data, '$.tokens.reasoning'),
    json_extract(data, '$.tokens.cache.read'),
    json_extract(data, '$.tokens.cache.write')
  FROM session_message
  WHERE type = 'assistant' AND time_created >= ?1";

/// Calls at or after `since` (unix seconds).
pub fn read(path: &Path, since: u64) -> Vec<Record> {
    let Some(conn) = db::open(path) else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(QUERY) else {
        return Vec::new();
    };
    let n = |v: Option<i64>| v.and_then(|v| u64::try_from(v).ok()).unwrap_or(0);
    let rows = stmt.query_map([since.saturating_mul(1000) as i64], |r| {
        let reasoning = n(r.get(5)?);
        let tokens = Tokens {
            input: n(r.get(3)?),
            // OpenCode keeps reasoning out of output; both bill as output.
            output: n(r.get(4)?) + reasoning,
            reasoning,
            cache_read: n(r.get(6)?),
            cache_5m: n(r.get(7)?),
            cache_1h: 0,
        };
        Ok(Record {
            provider: Provider::OpenCode,
            at: n(r.get(1)?) / 1000,
            model: r
                .get::<_, Option<String>>(2)?
                .unwrap_or_else(|| "opencode".into())
                .chars()
                .take(80)
                .collect(),
            session: r.get::<_, String>(0)?.chars().take(64).collect(),
            context: tokens.prompt(),
            tokens,
            fast: false,
            key: None,
            window: None,
        })
    });
    let Ok(rows) = rows else { return Vec::new() };
    rows.flatten().filter(|r| r.tokens.total() > 0).collect()
}
