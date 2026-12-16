//! API list prices per million tokens, as an API-equivalent estimate: a
//! subscription plan does not bill per token, and partner clouds, regional
//! processing, batch, flex and discounts are not modelled. Sources, all read
//! 2026-12-16:
//! - Claude: https://platform.claude.com/docs/en/about-claude/pricing
//! - OpenAI (Codex models): https://developers.openai.com/api/docs/pricing
//!   (Standard; "Long" rates above 272,000 input tokens; Fast is 2x Standard)
//! - Gemini (Antigravity): https://aistudio.google.com/docs/pricing
//!   (redirect target of ai.google.dev/gemini-api/docs/pricing; Standard)
//! - OpenCode Zen: https://opencode.ai/docs/zen/ (listed as Free)
//!
//! A model missing here stays unpriced; prices are never guessed.
use crate::Tokens;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: f64,
    pub write_5m: f64,
    pub write_1h: f64,
    pub read: f64,
    pub output: f64,
    /// Fast mode bills twice the standard rates on the models that have it.
    pub fast: bool,
    pub context: u64,
}

const M: u64 = 1_000_000;
const K200: u64 = 200_000;
/// OpenAI bills "Long" rates when a request's input is above this.
const OPENAI_LONG: u64 = 272_000;

const fn p(input: f64, read: f64, output: f64, fast: bool, context: u64) -> Price {
    Price {
        input,
        write_5m: input * 1.25,
        write_1h: input * 2.0,
        read,
        output,
        fast,
        context,
    }
}

/// OpenAI rates: Standard input, cached input, output, and the 30-minute and
/// 12-hour cache writes from the page. Codex logs report no cache writes, so
/// the write rates only matter if a future log does.
const fn o(input: f64, read: f64, output: f64, write_30m: f64, write_12h: f64) -> Price {
    Price {
        input,
        write_5m: write_30m,
        write_1h: write_12h,
        read,
        output,
        fast: true,
        context: 0,
    }
}

/// Gemini and other providers that list no cache-write price: a write is
/// billed as plain input.
const fn g(input: f64, read: f64, output: f64, context: u64) -> Price {
    Price {
        input,
        write_5m: input,
        write_1h: input,
        read,
        output,
        fast: false,
        context,
    }
}

/// Bare model id: lower case, no provider prefix, `[1m]` tag or date suffix.
pub fn normalize(model: &str) -> String {
    let mut m = model.trim().to_ascii_lowercase();
    if let Some(i) = m.find('[') {
        m.truncate(i);
    }
    if let Some(i) = m.find('@') {
        m.truncate(i);
    }
    if let Some(i) = m.rfind("anthropic.") {
        m = m[i + "anthropic.".len()..].to_owned();
    }
    if let Some(i) = m.rfind('/') {
        m = m[i + 1..].to_owned();
    }
    for suffix in ["-v1:0", "-v1", ":0"] {
        if let Some(s) = m.strip_suffix(suffix) {
            m = s.to_owned();
        }
    }
    if let Some((head, tail)) = m.rsplit_once('-')
        && tail.len() == 8
        && tail.bytes().all(|b| b.is_ascii_digit())
    {
        m = head.to_owned();
    }
    // Antigravity names the thinking level in the id
    // (`gemini-4-hydrogen-tiered-xhigh`, `claude-opus-5-5-medium`); the
    // price is the base model's.
    if let Some(i) = m.find("-tiered") {
        m.truncate(i);
    }
    for effort in ["-minimal", "-low", "-medium", "-high", "-xhigh", "-max"] {
        if m.starts_with("claude-")
            && let Some(s) = m.strip_suffix(effort)
        {
            m = s.to_owned();
        }
    }
    m
}

/// Prices for a model id, or None when the model has no published price
/// here. `prompt` is the request's whole prompt (input + cache reads +
/// writes); it picks Claude Haiku 5.5's above-100,000 tier and OpenAI's Long
/// tier.
pub fn lookup(model: &str, prompt: u64) -> Option<Price> {
    let id = normalize(model);
    let long = prompt > OPENAI_LONG;
    match id.as_str() {
        "gpt-6.2-sol" if long => return Some(o(4.0, 0.20, 15.0, 5.0, 10.0)),
        "gpt-6.2-sol" => return Some(o(2.0, 0.10, 10.0, 2.50, 5.0)),
        "gpt-6.1-terra" if long => return Some(o(2.0, 0.10, 7.50, 2.50, 5.0)),
        "gpt-6.1-terra" => return Some(o(1.0, 0.05, 5.0, 1.25, 2.50)),
        "gpt-6-luna" if long => return Some(o(0.20, 0.02, 0.75, 0.25, 0.50)),
        "gpt-6-luna" => return Some(o(0.10, 0.01, 0.50, 0.125, 0.25)),
        "gemini-4-carbon" => return Some(g(4.0, 0.20, 20.0, M)),
        "gemini-4-neon" => return Some(g(3.0, 0.15, 15.0, M)),
        "gemini-4-hydrogen" => return Some(g(1.50, 0.075, 7.50, M)),
        "big-pickle" | "deepseek-v4.1-flash-free" => return Some(g(0.0, 0.0, 0.0, 0)),
        _ => {}
    }
    let id = id.strip_prefix("claude-")?;
    Some(match id {
        "fable-5-2" | "mythos-5-2" => p(8.0, 0.20, 40.0, true, M),
        "fable-5-1" | "mythos-5-1" => p(10.0, 0.25, 50.0, false, M),
        "fable-5" | "mythos-5" => p(10.0, 1.0, 50.0, false, M),
        "opus-5-5" => p(4.0, 0.20, 20.0, true, M),
        "opus-5" => p(5.0, 0.50, 25.0, true, M),
        "opus-4-8" | "opus-4-7" | "opus-4-6" => p(5.0, 0.50, 25.0, false, M),
        "opus-4-5" => p(5.0, 0.50, 25.0, false, K200),
        "opus-4-1" | "opus-4" | "opus-4-0" => p(15.0, 1.50, 75.0, false, K200),
        "sonnet-5-5" => p(2.0, 0.10, 10.0, false, M),
        "sonnet-5" => p(2.0, 0.20, 10.0, false, M),
        "sonnet-4-6" => p(3.0, 0.30, 15.0, false, M),
        "sonnet-4-5" | "sonnet-4" | "sonnet-4-0" => p(3.0, 0.30, 15.0, false, K200),
        "haiku-5-5" if prompt > 100_000 => p(0.50, 0.05, 2.50, false, M),
        "haiku-5-5" => p(0.10, 0.01, 0.50, false, M),
        "haiku-4-5" => p(1.0, 0.10, 5.0, false, K200),
        _ => return None,
    })
}

/// Estimated USD for one request, or None for an unknown model.
pub fn cost(model: &str, t: &Tokens, fast: bool) -> Option<f64> {
    let price = lookup(model, t.prompt())?;
    let scale = if fast && price.fast { 2.0 } else { 1.0 };
    let usd = (t.input as f64 * price.input
        + t.cache_5m as f64 * price.write_5m
        + t.cache_1h as f64 * price.write_1h
        + t.cache_read as f64 * price.read
        + t.output as f64 * price.output)
        / 1_000_000.0;
    Some(usd * scale)
}

pub fn context_window(model: &str) -> Option<u64> {
    let tagged = model.to_ascii_lowercase().contains("[1m]");
    lookup(model, 0)
        .filter(|p| p.context > 0)
        .map(|p| if tagged { p.context.max(M) } else { p.context })
}
