use crate::*;

const CLAUDE: &str = r#"{"type":"assistant","timestamp":"2026-12-15T06:00:00.000Z","sessionId":"s1","requestId":"req_1","message":{"id":"msg_1","model":"claude-opus-5-5","content":[{"type":"text","text":"secret words"}],"usage":{"input_tokens":1000,"output_tokens":2000,"cache_creation_input_tokens":4000,"cache_read_input_tokens":100000,"cache_creation":{"ephemeral_5m_input_tokens":3000,"ephemeral_1h_input_tokens":1000}}}}"#;

#[test]
fn claude_line_keeps_counts_not_text() {
    let r = claude::parse_line(CLAUDE.as_bytes()).unwrap();
    assert_eq!(r.model, "claude-opus-5-5");
    assert_eq!(r.tokens.cache_5m, 3000);
    assert_eq!(r.tokens.cache_1h, 1000);
    assert_eq!(r.context, 105_000);
    assert_eq!(r.window, Some(1_000_000));
    assert!(!format!("{r:?}").contains("secret"));
    // user lines and synthetic models are skipped
    assert!(claude::parse_line(br#"{"type":"user","message":{"usage":{}}}"#).is_none());
    assert!(
        claude::parse_line(CLAUDE.replace("claude-opus-5-5", "<synthetic>").as_bytes()).is_none()
    );
    // $4 in, $5 5m write, $8 1h write, $0.20 read, $20 out per MTok
    let usd = price::cost(&r.model, &r.tokens, false).unwrap();
    let want = (1000.0 * 4.0 + 3000.0 * 5.0 + 1000.0 * 8.0 + 100_000.0 * 0.2 + 2000.0 * 20.0) / 1e6;
    assert!((usd - want).abs() < 1e-9);
    assert!((price::cost(&r.model, &r.tokens, true).unwrap() - want * 2.0).abs() < 1e-9);
}

#[test]
fn prices_follow_ids() {
    assert_eq!(
        price::normalize("claude-sonnet-4-5-20250929[1m]"),
        "claude-sonnet-4-5"
    );
    assert_eq!(
        price::normalize("us.anthropic.claude-haiku-4-5-20251001-v1:0"),
        "claude-haiku-4-5"
    );
    assert_eq!(
        price::context_window("claude-sonnet-4-5[1m]"),
        Some(1_000_000)
    );
    assert_eq!(price::context_window("claude-haiku-4-5"), Some(200_000));
    assert_eq!(
        price::lookup("claude-haiku-5-5", 50_000).unwrap().input,
        0.10
    );
    assert_eq!(
        price::lookup("claude-haiku-5-5", 150_000).unwrap().input,
        0.50
    );
    assert!(price::lookup("gpt-5-codex", 0).is_none());
    // no fast premium on a model without fast mode
    let t = Tokens {
        output: 1_000_000,
        ..Tokens::default()
    };
    assert_eq!(price::cost("claude-sonnet-5-5", &t, true), Some(10.0));
}

#[test]
fn codex_deltas_and_limits() {
    let lines = [
        r#"{"timestamp":"2026-12-15T05:00:00Z","type":"session_meta","payload":{"id":"cx1","base_instructions":"long"}}"#,
        r#"{"timestamp":"2026-12-15T05:00:01Z","type":"turn_context","payload":{"model":"gpt-5-codex"}}"#,
        r#"{"timestamp":"2026-12-15T05:00:02Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":10,"reasoning_output_tokens":5},"last_token_usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":10},"model_context_window":200000},"rate_limits":{"primary":{"used_percent":42.0,"window_minutes":300,"resets_in_seconds":600},"secondary":{"used_percent":10.0,"resets_at":1800000000}}}}"#,
        r#"{"timestamp":"2026-12-15T05:00:03Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":10,"reasoning_output_tokens":5}}}}"#,
        r#"{"timestamp":"2026-12-15T05:01:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":250,"cached_input_tokens":140,"output_tokens":30,"reasoning_output_tokens":5},"last_token_usage":{"input_tokens":150,"cached_input_tokens":100,"output_tokens":20}}}}"#,
    ];
    let mut st = codex::State::default();
    let (mut recs, mut lims) = (Vec::new(), Vec::new());
    for l in lines {
        codex::parse_line(&mut st, l.as_bytes(), &mut recs, &mut lims);
    }
    assert_eq!(recs.len(), 2, "repeated totals are not counted twice");
    assert_eq!(recs[0].tokens.input, 60);
    assert_eq!(recs[0].tokens.cache_read, 40);
    assert_eq!(recs[1].tokens.input, 50);
    assert_eq!(recs[1].tokens.cache_read, 100);
    assert_eq!(recs[1].tokens.output, 20);
    assert_eq!(recs[0].session, "cx1");
    assert_eq!(recs[0].model, "gpt-5-codex");
    assert_eq!(lims.len(), 2);
    let start = parse_time("2026-12-15T05:00:02Z").unwrap();
    assert_eq!(lims[0].resets_at, start + 600);
    assert_eq!(lims[1].window_minutes, 10_080);
}

#[test]
fn pace_labels() {
    let now = 1_000_000;
    let l = |used, left| Limit {
        provider: Provider::Codex,
        window_minutes: 300,
        used_percent: used,
        resets_at: now + left,
        seen_at: now,
    };
    // half the window gone
    assert_eq!(pace(&l(80.0, 9000), now).pace, "ahead");
    assert_eq!(pace(&l(50.0, 9000), now).pace, "on");
    assert_eq!(pace(&l(10.0, 9000), now).pace, "under");
    assert_eq!(pace(&l(10.0, 0), now).pace, "reset");
}

#[test]
fn report_days_blocks_dedupe_alerts() {
    let base = claude::parse_line(CLAUDE.as_bytes()).unwrap();
    let now = base.at + 1800;
    let mut recs = vec![base.clone(), base.clone()];
    let mut older = base.clone();
    older.at -= 3 * 86_400;
    older.key = None;
    recs.push(older);
    dedupe(&mut recs);
    assert_eq!(recs.len(), 2);
    let lim = Limit {
        provider: Provider::Codex,
        window_minutes: 300,
        used_percent: 91.0,
        resets_at: now + 600,
        seen_at: now,
    };
    let r = build(
        &recs,
        &[lim],
        Options {
            now,
            offset: 19_800,
            days: 7,
            limit_alert: 80.0,
        },
    );
    assert_eq!(r.days.len(), 7);
    assert_eq!(r.days.last().unwrap().label, "2026-12-15");
    assert_eq!(r.today.calls, 1);
    assert_eq!(r.week.calls, 2);
    assert_eq!(r.hours.len(), 24);
    let block = r.block.unwrap();
    assert!(block.active);
    assert_eq!(block.start, base.at / 3600 * 3600);
    assert_eq!(r.sessions.len(), 1);
    assert_eq!(r.sessions[0].fill_percent, Some(10.5));
    assert!(matches!(r.alerts[0], Alert::Limit { .. }));
    assert_eq!(r.models[0].model, "claude-opus-5-5");
}

#[test]
fn range_aggregation_has_buckets_sessions_shares_and_filter() {
    let base = claude::parse_line(CLAUDE.as_bytes()).unwrap();
    let now = base.at + 3600;
    let mut duplicate = base.clone();
    duplicate.at += 60;
    let mut codex = base.clone();
    codex.provider = Provider::Codex;
    codex.model = "gpt-5-codex".into();
    codex.session = "cx".into();
    codex.at += 120;
    let rows = vec![base.clone(), duplicate, codex.clone()];
    let day = build_range(&rows, now, 0, "7d", None);
    assert_eq!(day.buckets.len(), 7);
    assert_eq!(day.buckets[0].providers.len(), 0);
    assert_eq!(day.totals.sessions, 2);
    assert_eq!(day.providers.iter().map(|p| p.share).sum::<f64>(), 1.0);
    assert_eq!(
        day.buckets.last().unwrap().providers[&Provider::Claude].sessions,
        1
    );
    let hours = build_range(&rows, now, 0, "24h", Some(Provider::Claude));
    assert_eq!(hours.buckets.len(), 24);
    assert_eq!(hours.providers.len(), 1);
    assert!(hours.totals.cache_savings.is_some());
    assert_eq!(
        hours
            .buckets
            .iter()
            .filter(|b| b.providers.contains_key(&Provider::Claude))
            .count(),
        1
    );
    // The call lands in its own hour, not the first bucket.
    let hit = hours
        .buckets
        .iter()
        .find(|b| b.providers.contains_key(&Provider::Claude))
        .unwrap();
    assert!(hit.start <= base.at && base.at < hit.start + 3600);
    let codex_only = build_range(&[codex], now, 0, "7d", None);
    assert_eq!(codex_only.totals.cache_savings, None);
}

#[test]
fn otel_keeps_only_safe_attributes_and_deltas() {
    let body = |v: u64| {
        format!(
            r#"{{"resourceMetrics":[{{"resource":{{"attributes":[{{"key":"user.email","value":{{"stringValue":"a@b.c"}}}}]}},"scopeMetrics":[{{"metrics":[
        {{"name":"claude_code.token.usage","sum":{{"aggregationTemporality":2,"dataPoints":[{{"asInt":"{v}","startTimeUnixNano":"1000000000","timeUnixNano":"1765778400000000000","attributes":[{{"key":"type","value":{{"stringValue":"input"}}}},{{"key":"user.email","value":{{"stringValue":"a@b.c"}}}},{{"key":"session.id","value":{{"stringValue":"s"}}}}]}}]}}}},
        {{"name":"other.metric","gauge":{{"dataPoints":[{{"asDouble":1}}]}}}}]}}]}}]}}"#
        )
    };
    let p = otel::parse(body(100).as_bytes()).unwrap();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].key, "claude_code.token.usage|type=input");
    let now = 1_765_778_400 + 60;
    let mut s = otel::Store::default();
    s.ingest(&p, now);
    s.ingest(&otel::parse(body(250).as_bytes()).unwrap(), now);
    assert_eq!(s.totals(0)["claude_code.token.usage|type=input"], 250.0);
    assert!(!serde_json::to_string(&s).unwrap().contains("a@b.c"));
    assert!(otel::parse(b"nope").is_err());
}
