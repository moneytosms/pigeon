//! Claude Code OpenTelemetry metrics, received as OTLP/HTTP JSON on a
//! loopback port. Only `claude_code.*` metrics are kept, with three attribute
//! keys (type, model, decision); user, account, organisation and session ids
//! are dropped on arrival. Values are kept in hourly buckets.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const KEEP: [&str; 3] = ["type", "model", "decision"];
const MAX_POINTS: usize = 4096;
const MAX_KEYS_PER_HOUR: usize = 128;
pub const RETAIN_SECS: u64 = 35 * 86_400;

#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// `name` plus kept attributes, like `claude_code.token.usage|type=input|model=x`.
    pub key: String,
    pub at: u64,
    pub value: f64,
    pub cumulative: bool,
    pub start: u64,
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
    .filter(|f: &f64| f.is_finite() && *f >= 0.0)
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn nanos(v: &Value) -> u64 {
    num(v).map_or(0, |n| (n / 1e9) as u64)
}

fn clean(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']'))
        .take(max)
        .collect()
}

/// Parses an OTLP `ExportMetricsServiceRequest` in JSON form.
pub fn parse(body: &[u8]) -> Result<Vec<Point>, &'static str> {
    let v: Value = serde_json::from_slice(body).map_err(|_| "invalid_json")?;
    let mut out = Vec::new();
    for rm in arr(&v, "resourceMetrics") {
        for sm in arr(rm, "scopeMetrics") {
            for m in arr(sm, "metrics") {
                let Some(name) = m.get("name").and_then(Value::as_str) else {
                    continue;
                };
                if !name.starts_with("claude_code.") || name.len() > 64 {
                    continue;
                }
                let (data, cumulative) = if let Some(sum) = m.get("sum") {
                    let t = sum
                        .get("aggregationTemporality")
                        .and_then(num)
                        .unwrap_or(1.0);
                    (sum, t == 2.0)
                } else if let Some(g) = m.get("gauge") {
                    (g, false)
                } else {
                    continue;
                };
                for dp in arr(data, "dataPoints") {
                    let Some(value) = dp.get("asDouble").or(dp.get("asInt")).and_then(num) else {
                        continue;
                    };
                    let mut attrs = BTreeMap::new();
                    for a in arr(dp, "attributes") {
                        let (Some(k), Some(val)) = (
                            a.get("key").and_then(Value::as_str),
                            a.pointer("/value/stringValue").and_then(Value::as_str),
                        ) else {
                            continue;
                        };
                        if KEEP.contains(&k) {
                            attrs.insert(k.to_owned(), clean(val, 48));
                        }
                    }
                    let mut key = clean(name, 64);
                    for (k, val) in attrs {
                        key.push_str(&format!("|{k}={val}"));
                    }
                    out.push(Point {
                        key,
                        at: dp.get("timeUnixNano").map_or(0, nanos),
                        value,
                        cumulative,
                        start: dp.get("startTimeUnixNano").map_or(0, nanos),
                    });
                    if out.len() > MAX_POINTS {
                        return Err("too_many_points");
                    }
                }
            }
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Store {
    /// Unix hour -> metric key -> summed value.
    pub hours: BTreeMap<u64, BTreeMap<String, f64>>,
    /// Last value per cumulative series, to turn cumulative points into deltas.
    #[serde(default)]
    pub series: BTreeMap<String, (u64, f64)>,
}

impl Store {
    pub fn ingest(&mut self, points: &[Point], now: u64) {
        for p in points {
            let at = if p.at == 0 || p.at > now + 300 {
                now
            } else {
                p.at
            };
            if now.saturating_sub(at) > RETAIN_SECS {
                continue;
            }
            let delta = if p.cumulative {
                let series = format!("{}@{}", p.key, p.start);
                let prev = self.series.insert(series, (at, p.value));
                match prev {
                    Some((_, last)) if p.value >= last => p.value - last,
                    _ => p.value,
                }
            } else {
                p.value
            };
            if delta == 0.0 {
                continue;
            }
            let bucket = self.hours.entry(at / 3600).or_default();
            if bucket.len() >= MAX_KEYS_PER_HOUR && !bucket.contains_key(&p.key) {
                continue;
            }
            *bucket.entry(p.key.clone()).or_default() += delta;
        }
        self.prune(now);
    }

    pub fn prune(&mut self, now: u64) {
        let oldest = now.saturating_sub(RETAIN_SECS) / 3600;
        self.hours.retain(|h, _| *h >= oldest);
        self.series
            .retain(|_, (at, _)| now.saturating_sub(*at) <= 2 * 86_400);
    }

    /// Sums per metric key since `since`.
    pub fn totals(&self, since: u64) -> BTreeMap<String, f64> {
        let mut out = BTreeMap::new();
        for (_, bucket) in self.hours.range(since / 3600..) {
            for (k, v) in bucket {
                *out.entry(k.clone()).or_default() += v;
            }
        }
        out
    }
}
