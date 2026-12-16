//! Codex rollouts: `$CODEX_HOME/sessions/**/rollout-*.jsonl`. Tokens come from
//! `token_count` events (cumulative totals, so deltas are taken), the model
//! from the latest `turn_context`, and limits from `rate_limits`. Compressed
//! rollouts and copied history in forked rollouts are not handled, so Codex
//! token totals are approximate. `input_tokens` includes the cached part, so
//! cached tokens are split out once and never counted twice; reasoning is
//! already inside `output_tokens`. A Fast (formerly Priority) service tier
//! from `thread_settings_applied` marks calls for Fast rates.
use crate::{Limit, Provider, Record, Tokens, contains, parse_time};
use serde::Deserialize;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    model: String,
    session: String,
    total: Option<Raw>,
    fast: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
struct Raw {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cached_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    reasoning_output_tokens: u64,
}

impl Raw {
    fn sum(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
    fn minus(&self, o: &Raw) -> Option<Raw> {
        Some(Raw {
            input_tokens: self.input_tokens.checked_sub(o.input_tokens)?,
            cached_input_tokens: self
                .cached_input_tokens
                .checked_sub(o.cached_input_tokens)?,
            output_tokens: self.output_tokens.checked_sub(o.output_tokens)?,
            reasoning_output_tokens: self
                .reasoning_output_tokens
                .checked_sub(o.reasoning_output_tokens)?,
        })
    }
    fn tokens(&self) -> Tokens {
        let cached = self.cached_input_tokens.min(self.input_tokens);
        Tokens {
            input: self.input_tokens - cached,
            output: self.output_tokens,
            cache_read: cached,
            reasoning: self.reasoning_output_tokens,
            ..Tokens::default()
        }
    }
}

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    timestamp: String,
    payload: Option<Payload>,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
    model: Option<String>,
    info: Option<Info>,
    rate_limits: Option<Limits>,
    thread_settings: Option<Settings>,
}

#[derive(Deserialize)]
struct Settings {
    service_tier: Option<String>,
}

#[derive(Deserialize)]
struct Info {
    total_token_usage: Option<Raw>,
    last_token_usage: Option<Raw>,
    model_context_window: Option<u64>,
}

#[derive(Deserialize)]
struct Limits {
    primary: Option<RawLimit>,
    secondary: Option<RawLimit>,
}

#[derive(Deserialize)]
struct RawLimit {
    used_percent: Option<f64>,
    window_minutes: Option<u64>,
    resets_at: Option<u64>,
    resets_in_seconds: Option<u64>,
}

/// Feeds one rollout line. Records and limits are appended to the outputs.
pub fn parse_line(
    state: &mut State,
    line: &[u8],
    records: &mut Vec<Record>,
    limits: &mut Vec<Limit>,
) {
    if !(contains(line, b"token_count")
        || contains(line, b"turn_context")
        || contains(line, b"session_meta")
        || contains(line, b"thread_settings_applied"))
    {
        return;
    }
    let Ok(l) = serde_json::from_slice::<Line>(line) else {
        return;
    };
    let Some(p) = l.payload else { return };
    match l.kind.as_str() {
        "session_meta" => {
            if let Some(id) = p.id {
                state.session = id.chars().take(64).collect();
            }
        }
        "turn_context" => {
            if let Some(model) = p.model.filter(|m| !m.is_empty()) {
                state.model = model.chars().take(80).collect();
            }
        }
        "event_msg" if p.kind.as_deref() == Some("thread_settings_applied") => {
            if let Some(tier) = p.thread_settings.and_then(|t| t.service_tier) {
                state.fast = matches!(tier.as_str(), "fast" | "priority");
            }
        }
        "event_msg" if p.kind.as_deref() == Some("token_count") => {
            let Some(at) = parse_time(&l.timestamp) else {
                return;
            };
            if let Some(rl) = p.rate_limits {
                for (raw, default) in [(rl.primary, 300), (rl.secondary, 10_080)] {
                    let Some(raw) = raw else { continue };
                    let Some(used) = raw.used_percent.filter(|u| u.is_finite()) else {
                        continue;
                    };
                    let resets_at = raw
                        .resets_at
                        .or(raw.resets_in_seconds.map(|s| at + s))
                        .unwrap_or(0);
                    limits.push(Limit {
                        provider: Provider::Codex,
                        window_minutes: raw.window_minutes.unwrap_or(default),
                        used_percent: used.clamp(0.0, 100.0),
                        resets_at,
                        seen_at: at,
                    });
                }
            }
            let Some(info) = p.info else { return };
            let delta = match (info.total_token_usage, state.total) {
                (Some(total), Some(prev)) if total == prev => return,
                (Some(total), Some(prev)) => total.minus(&prev).or(info.last_token_usage),
                (Some(total), None) => info.last_token_usage.or(Some(total)),
                (None, _) => info.last_token_usage,
            };
            if let Some(total) = info.total_token_usage {
                state.total = Some(total);
            }
            let Some(delta) = delta.filter(|d| d.sum() > 0) else {
                return;
            };
            let context = info.last_token_usage.map_or(0, |l| l.input_tokens);
            records.push(Record {
                provider: Provider::Codex,
                at,
                model: if state.model.is_empty() {
                    "codex".into()
                } else {
                    state.model.clone()
                },
                session: state.session.clone(),
                tokens: delta.tokens(),
                fast: state.fast,
                key: None,
                context,
                window: info.model_context_window.filter(|w| *w > 0),
            });
        }
        _ => {}
    }
}
