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
fn prices_for_codex_antigravity_and_opencode_models() {
    // OpenAI Standard: input $2, cached $0.10, output $10 per MTok for Sol;
    // Long rates above 272,000 input tokens; Fast is twice Standard.
    let t = Tokens {
        input: 60,
        cache_read: 40,
        output: 10,
        reasoning: 5,
        ..Tokens::default()
    };
    let usd = price::cost("gpt-6.2-sol", &t, false).unwrap();
    // reasoning is inside output and cached tokens are billed once, at the
    // cached rate
    assert!((usd - (60.0 * 2.0 + 40.0 * 0.10 + 10.0 * 10.0) / 1e6).abs() < 1e-12);
    assert!((price::cost("gpt-6.2-sol", &t, true).unwrap() - usd * 2.0).abs() < 1e-12);
    assert_eq!(price::lookup("gpt-6-luna", 0).unwrap().input, 0.10);
    assert_eq!(price::lookup("gpt-6-luna", 300_000).unwrap().input, 0.20);
    assert_eq!(price::lookup("gpt-6.1-terra", 0).unwrap().read, 0.05);
    assert_eq!(
        price::lookup("gpt-6.1-terra", 272_001).unwrap().output,
        7.50
    );
    assert_eq!(
        price::context_window("gpt-6-luna"),
        None,
        "Codex reports its own window"
    );
    // Antigravity ids carry a thinking level; the base model's price applies.
    assert_eq!(
        price::normalize("gemini-4-hydrogen-tiered-xhigh"),
        "gemini-4-hydrogen"
    );
    assert_eq!(
        price::normalize("claude-opus-5-5-medium"),
        "claude-opus-5-5"
    );
    assert_eq!(price::lookup("gemini-4-neon", 0).unwrap().output, 15.0);
    assert_eq!(
        price::lookup("gemini-4-hydrogen-tiered-high", 0)
            .unwrap()
            .read,
        0.075
    );
    assert_eq!(
        price::lookup("claude-opus-5-5-medium", 0).unwrap().input,
        4.0
    );
    // OpenCode Zen lists these as free: priced, at zero.
    assert_eq!(price::cost("big-pickle", &t, false), Some(0.0));
    assert_eq!(
        price::cost("opencode/deepseek-v4.1-flash-free", &t, false),
        Some(0.0)
    );
    // No published price: stays unpriced.
    assert!(price::lookup("gpt-6-cyber-unlisted", 0).is_none());
    assert!(price::lookup("gemini-4-unknown", 0).is_none());
}

#[test]
fn codex_fast_tier_marks_calls() {
    let lines = [
        r#"{"timestamp":"2026-12-15T05:00:00Z","type":"turn_context","payload":{"model":"gpt-6-luna"}}"#,
        r#"{"timestamp":"2026-12-15T05:00:01Z","type":"event_msg","payload":{"type":"thread_settings_applied","thread_settings":{"service_tier":"fast"}}}"#,
        r#"{"timestamp":"2026-12-15T05:00:02Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":10,"output_tokens":1}}}}"#,
        r#"{"timestamp":"2026-12-15T05:00:03Z","type":"event_msg","payload":{"type":"thread_settings_applied","thread_settings":{"service_tier":"default"}}}"#,
        r#"{"timestamp":"2026-12-15T05:00:04Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":20,"output_tokens":2}}}}"#,
    ];
    let mut st = codex::State::default();
    let (mut recs, mut lims) = (Vec::new(), Vec::new());
    for l in lines {
        codex::parse_line(&mut st, l.as_bytes(), &mut recs, &mut lims);
    }
    assert_eq!(
        recs.iter().map(|r| r.fast).collect::<Vec<_>>(),
        [true, false]
    );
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

/// Protobuf helpers for the Antigravity fixture.
fn pb_varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
fn pb_int(field: u64, v: u64) -> Vec<u8> {
    let mut o = Vec::new();
    pb_varint(field << 3, &mut o);
    pb_varint(v, &mut o);
    o
}
fn pb_bytes(field: u64, b: &[u8]) -> Vec<u8> {
    let mut o = Vec::new();
    pb_varint((field << 3) | 2, &mut o);
    pb_varint(b.len() as u64, &mut o);
    o.extend_from_slice(b);
    o
}

#[test]
fn antigravity_reads_counts_model_and_step_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("conv-1.db");
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE TABLE steps (idx integer primary key, metadata blob);
         CREATE TABLE gen_metadata (idx integer primary key, data blob);",
    )
    .unwrap();
    let usage = [
        pb_int(1, 1532),
        pb_int(2, 1000),
        pb_int(3, 505),
        pb_int(5, 9000),
        pb_bytes(7, b"msg-id"),
        pb_int(9, 332),
        pb_int(10, 173),
    ]
    .concat();
    let entry = [pb_bytes(1, b"last_step_index"), pb_bytes(2, b"4")].concat();
    let call = [
        pb_bytes(4, &usage),
        pb_bytes(19, b"gemini-4-hydrogen-tiered-xhigh"),
        pb_bytes(20, &entry),
        pb_bytes(21, b"secret prompt words"),
    ]
    .concat();
    c.execute(
        "INSERT INTO gen_metadata VALUES (0, ?1)",
        [pb_bytes(1, &call)],
    )
    .unwrap();
    let meta = pb_bytes(1, &pb_int(1, 1_797_382_248));
    c.execute("INSERT INTO steps VALUES (4, ?1)", [meta])
        .unwrap();
    drop(c);
    let recs = antigravity::read(&path, 0);
    assert_eq!(recs.len(), 1);
    let r = &recs[0];
    assert_eq!(r.provider, Provider::Antigravity);
    assert_eq!(r.at, 1_797_382_248);
    assert_eq!(r.session, "conv-1");
    assert_eq!(r.tokens.input, 1000);
    assert_eq!(r.tokens.cache_read, 9000);
    assert_eq!(r.tokens.output, 505);
    assert_eq!(r.tokens.reasoning, 332);
    assert_eq!(price::normalize(&r.model), "gemini-4-hydrogen");
    assert!(!format!("{r:?}").contains("secret"));
    // $1.50 in, $0.075 cached, $7.50 out per MTok
    let usd = price::cost(&r.model, &r.tokens, false).unwrap();
    assert!((usd - (1000.0 * 1.5 + 9000.0 * 0.075 + 505.0 * 7.5) / 1e6).abs() < 1e-12);
    assert!(antigravity::read(&path, 1_797_382_249).is_empty());
}

#[test]
fn opencode_reads_counts_not_text() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("opencode.db");
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE TABLE session_message (id text, session_id text, type text,
           time_created integer, data text);",
    )
    .unwrap();
    let data = r#"{"model":{"id":"deepseek-v4.1-flash-free","providerID":"opencode"},
        "content":[{"text":"secret words"}],
        "tokens":{"input":499,"output":46,"reasoning":80,"cache":{"read":15872,"write":3}}}"#;
    c.execute(
        "INSERT INTO session_message VALUES ('m1','ses_1','assistant',1797380205389,?1)",
        [data],
    )
    .unwrap();
    c.execute(
        "INSERT INTO session_message VALUES ('m2','ses_1','user',1797380205000,'{}')",
        [],
    )
    .unwrap();
    drop(c);
    let recs = opencode::read(&path, 0);
    assert_eq!(recs.len(), 1);
    let r = &recs[0];
    assert_eq!(r.provider, Provider::OpenCode);
    assert_eq!(r.at, 1_797_380_205);
    assert_eq!(r.session, "ses_1");
    assert_eq!(r.model, "deepseek-v4.1-flash-free");
    assert_eq!(r.tokens.input, 499);
    assert_eq!(r.tokens.output, 126, "reasoning bills as output");
    assert_eq!(r.tokens.cache_read, 15872);
    assert_eq!(r.tokens.cache_5m, 3);
    assert!(!format!("{r:?}").contains("secret"));
    assert_eq!(price::cost(&r.model, &r.tokens, false), Some(0.0));
    assert!(opencode::read(&path, 1_797_380_206).is_empty());
    assert!(opencode::read(&dir.path().join("missing.db"), 0).is_empty());
}

#[test]
fn totals_per_session_for_the_agent_watch() {
    let a = claude::parse_line(CLAUDE.as_bytes()).unwrap();
    let mut b = a.clone();
    b.key = None;
    b.at += 60;
    let mut other = a.clone();
    other.session = "s2".into();
    other.key = None;
    let mut anonymous = a.clone();
    anonymous.session = String::new();
    anonymous.key = None;
    let by = by_session(&[a.clone(), b, other, anonymous]);
    assert_eq!(by.len(), 2);
    let s1 = &by[&(Provider::Claude, "s1".to_owned())];
    assert_eq!(s1.calls, 2);
    assert_eq!(s1.tokens.output, 4000);
    let one = price::cost(&a.model, &a.tokens, false).unwrap();
    assert!((s1.cost - 2.0 * one).abs() < 1e-9);
    assert_eq!(by[&(Provider::Claude, "s2".to_owned())].calls, 1);
}
