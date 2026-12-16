// Only invoked by the owner's usage preview. No prompts or credential files.
use super::{agy, claude, codex, guard, opencode};
use pigeon_usage::{Limit, Provider};
use serde_json::Value;
use std::{io::Read, sync::atomic::AtomicBool};

#[derive(Default)]
pub(crate) struct Snapshot {
    pub signed_in: Vec<Provider>,
    pub limits: Vec<Limit>,
}

pub(crate) fn snapshot(settings: &crate::usage::Settings, now: u64) -> Snapshot {
    let mut result = Snapshot::default();
    let probes: [(Provider, bool, &dyn super::Provider); 4] = [
        (Provider::Claude, settings.claude, &claude::Adapter),
        (Provider::Codex, settings.codex, &codex::Adapter),
        (Provider::Antigravity, settings.antigravity, &agy::Adapter),
        (Provider::OpenCode, settings.opencode, &opencode::Adapter),
    ];
    std::thread::scope(|scope| {
        let jobs: Vec<_> = probes
            .into_iter()
            .filter(|(_, enabled, _)| *enabled)
            .map(|(id, _, adapter)| {
                scope.spawn(move || {
                    let ready = adapter.detect();
                    if !ready.installed || ready.signed_in != Some(true) {
                        return None;
                    }
                    let limits = match id {
                        Provider::Antigravity => agy_readings(now).unwrap_or_default(),
                        _ => vec![],
                    };
                    Some((id, limits))
                })
            })
            .collect();
        for job in jobs {
            if let Ok(Some((id, limits))) = job.join() {
                result.signed_in.push(id);
                result.limits.extend(limits);
            }
        }
    });
    if result
        .signed_in
        .iter()
        .any(|p| matches!(p, Provider::Claude | Provider::Codex))
        && let Some(data) = orca_readings()
    {
        for &provider in &result.signed_in {
            result.limits.extend(orca_limits(&data, provider, now));
        }
    }
    result
}

fn orca_readings() -> Option<Value> {
    let home = std::env::home_dir()?;
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        home.join(".config")
    };
    let file = rustix::fs::open(
        base.join("orca/orca-usage-readings.json"),
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK,
        rustix::fs::Mode::empty(),
    )
    .ok()?;
    let file = std::fs::File::from(file);
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
        return None;
    }
    serde_json::from_reader(file.take(4 * 1024 * 1024)).ok()
}

fn orca_limits(data: &Value, provider: Provider, now: u64) -> Vec<Limit> {
    // Never pick up another managed profile or a remote machine.
    let name = match provider {
        Provider::Claude => "claude",
        Provider::Codex => "codex",
        _ => return vec![],
    };
    [("session", 300), ("weekly", 10080)]
        .into_iter()
        .filter_map(|(key, window_minutes)| {
            let series = &data["series"][format!("local|{name}|default|{key}")];
            if series["windowMinutes"].as_u64()? != window_minutes {
                return None;
            }
            let point = series["points"].as_array()?.last()?;
            let seen_at = point[0].as_u64()?;
            let used_percent = point[1].as_f64()?;
            let resets_at = point[2].as_u64()?;
            if seen_at > now
                || resets_at <= now
                || resets_at > seen_at.saturating_add(window_minutes * 60 + 300)
                || !(0.0..=100.0).contains(&used_percent)
            {
                return None;
            }
            Some(Limit {
                provider,
                window_minutes,
                used_percent,
                resets_at,
                seen_at,
            })
        })
        .collect()
}

fn agy_readings(now: u64) -> Option<Vec<Limit>> {
    let dir = guard::workspace().ok()?;
    let out = guard::run(
        &guard::executable("agy")?,
        &["usage", "--json"],
        "",
        dir.path(),
        15,
        &AtomicBool::new(false),
    )
    .ok()?;
    if !out.success {
        return None;
    }
    Some(agy_limits(&serde_json::from_str(&out.stdout).ok()?, now))
}

fn agy_limits(data: &Value, now: u64) -> Vec<Limit> {
    // The first group is the primary pool. Do not blend in additional pools.
    let buckets = &data["command"]["data"]["groups"][0]["buckets"];
    buckets
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let window_minutes = match b["window"].as_str()? {
                "5h" => 300,
                "weekly" => 10080,
                _ => return None,
            };
            let left = b["remaining_fraction"].as_f64()?;
            if !(0.0..=1.0).contains(&left) {
                return None;
            }
            let resets_at = match &b["reset_time"] {
                Value::Null if left == 1.0 => 0,
                t => pigeon_usage::parse_time(t.as_str()?).filter(|t| *t > now)?,
            };
            Some(Limit {
                provider: Provider::Antigravity,
                window_minutes,
                used_percent: (1.0 - left) * 100.0,
                resets_at,
                seen_at: now,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn claude_only_current_default_account() {
        let data = json!({"series":{"local|claude|default|session":{"windowMinutes":300,"points":[[1,15,10],[20,48,500]]},"local|claude|other|weekly":{"windowMinutes":10080,"points":[[10,77,600]]},"local|claude|default|weekly":{"windowMinutes":10080,"points":[[10,30,19]]}}});
        let limits = orca_limits(&data, Provider::Claude, 25);
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].used_percent, 48.0);
        assert!(orca_limits(&data, Provider::Claude, 501).is_empty());
    }
    #[test]
    fn antigravity_converts_primary_remaining_fraction() {
        let data = json!({"command":{"data":{"groups":[{"buckets":[{"window":"5h","remaining_fraction":0.75,"reset_time":"2026-12-16T20:00:00Z"},{"window":"weekly","remaining_fraction":0.1,"reset_time":"2026-12-21T12:00:00Z"},{"window":"5h","remaining_fraction":2}]},{"buckets":[{"window":"5h","remaining_fraction":1}]}]}}});
        let limits = agy_limits(&data, 1);
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0].used_percent, 25.0);
        assert_eq!(limits[1].window_minutes, 10080);
    }
}
