//! API list prices per million tokens, from the Claude pricing page
//! (platform.claude.com/docs/en/about-claude/pricing, read 2026-12-15).
//! Costs are an API-equivalent estimate: a Pro or Max plan does not bill per
//! token, and partner clouds, data residency and discounts are not modelled.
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
    m
}

/// Prices for a model id, or None when the model is not a known Claude model.
/// `prompt` is the request's whole prompt (input + cache reads + writes); it
/// only matters for Claude Haiku 5.5, which bills more above 100,000 tokens.
pub fn lookup(model: &str, prompt: u64) -> Option<Price> {
    let id = normalize(model);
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
    lookup(model, 0).map(|p| if tagged { p.context.max(M) } else { p.context })
}
