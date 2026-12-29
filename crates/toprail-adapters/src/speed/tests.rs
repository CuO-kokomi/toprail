use std::fs::{self, OpenOptions};
use std::io::Write;

use serde_json::{json, Value};

use super::{claude::Claude, codex::Codex, *};

const T: i64 = 1_800_000_000_000;

fn cx(ms: i64, kind: &str, payload: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"type":kind, "timestamp":T+ms, "payload":payload})).unwrap()
}

fn start() -> Vec<u8> {
    cx(0, "turn_context", json!({"model":"default"}))
}

fn usage(ms: i64, id: &str, model: &str, tokens: u64) -> Vec<u8> {
    cx(
        ms,
        "token_usage_record",
        json!({
            "model": model, "response_id": id,
            "usage":{"input_tokens":1_000_000, "output_tokens":tokens,"reasoning_output_tokens":100},
            "thread_token_usage":{"output_tokens":123_456}
        }),
    )
}

fn token_count(ms: i64, tokens: u64, total: u64) -> Vec<u8> {
    cx(
        ms,
        "event_msg",
        json!({"type":"token_count","info":{
            "last_token_usage":{"output_tokens":tokens},
            "total_token_usage":{"output_tokens":total}
        }}),
    )
}

#[test]
fn codex_prefers_actual_response_and_preserves_next_start_across_snapshot() {
    let mut parser = Codex::default();
    let mut rows = Vec::new();
    for line in [
        start(),
        cx(
            2500,
            "event_msg",
            json!({"type":"item_completed","item":{"type":"Reasoning"},"started_at_ms":T+1000}),
        ),
        cx(
            3900,
            "event_msg",
            json!({"type":"item_completed","item":{"type":"AgentMessage"},"started_at_ms":T+3000}),
        ),
        usage(4000, "a", "model-one", 600),
        cx(
            64000,
            "response_item",
            json!({"type":"custom_tool_call_output"}),
        ),
        token_count(64001, 600, 600),
        usage(69000, "b", "model-two", 500),
        token_count(69010, 500, 1100),
    ] {
        parser.read(&line, &mut rows);
    }
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].model, "model-one");
    assert_eq!(rows[0].generation, Some(3000));
    assert_eq!(rows[0].request, Some(4000));
    assert_eq!(rows[0].output, 600);
    assert_eq!(rows[1].model, "model-two");
    assert_eq!(rows[1].request, Some(5000));
    assert_eq!(rows[1].generation, None);
    let stats = report(rows.iter(), T, T + 70000, 0, false);
    let gen = stats.generation.all.unwrap();
    assert_eq!(gen.average, 200.0);
    assert_eq!(gen.first_ms, Some(1000.));
    assert_eq!(gen.paired, 1);
    assert_eq!(gen.bands.iter().map(|band| band.output).sum::<u64>(), 600);
    assert_eq!(stats.days.iter().map(|day| day.output).sum::<u64>(), 1100);
    assert_eq!(stats.request.models.len(), 2);
}

#[test]
fn codex_legacy_tool_wait_and_repeated_snapshots_are_not_generation() {
    let mut parser = Codex::default();
    let mut rows = Vec::new();
    for line in [
        start(),
        cx(3000, "response_item", json!({"type":"function_call"})),
        cx(
            70000,
            "response_item",
            json!({"type":"function_call_output"}),
        ),
        token_count(70001, 300, 300),
        token_count(70004, 300, 300),
        token_count(79000, 400, 700),
        cx(80000, "event_msg", json!({"type":"turn_aborted"})),
        token_count(99000, 800, 1500),
    ] {
        parser.read(&line, &mut rows);
    }
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].request, Some(3000));
    assert_eq!(rows[1].request, Some(9000));
    assert_eq!(rows[1].output, 400);
}

#[test]
fn codex_does_not_inherit_stale_timing_or_missing_snapshots() {
    let mut p = Codex::default();
    let mut rows = Vec::new();
    let total = |ms, output: u64| {
        cx(
            ms,
            "event_msg",
            json!({
                "type":"token_count", "info":{"total_token_usage":{"output_tokens":output}}
            }),
        )
    };
    for line in [
        start(),
        total(500, 100_000),
        total(1500, 100_500), // no new start: no invented request duration
        cx(2000, "event_msg", json!({"type":"task_started"})),
        total(5000, 100_800),
        cx(5500, "event_msg", json!({"type":"task_started"})),
        usage(7500, "modern", "new", 450), // no token_count before the next task
        cx(8000, "event_msg", json!({"type":"task_started"})),
        token_count(9000, 250, 101_500),
    ] {
        p.read(&line, &mut rows);
    }
    let durations: Vec<_> = rows.iter().map(|s| (s.output, s.request)).collect();
    assert_eq!(
        durations,
        [(300, Some(3000)), (450, Some(2000)), (250, Some(1000))]
    );
}

#[test]
fn claude_retries_and_multiple_blocks_yield_one_request_per_model() {
    let mut p = Claude::default();
    let mut rows = Vec::new();
    for data in [
        json!({"timestamp":T, "type":"user"}),
        json!({"timestamp":T+1,"type":"api-request","id":"retry1"}),
        json!({"timestamp":T+30001,"type":"api-request","id":"retry2"}),
        json!({"timestamp":T+33001,"type":"assistant","apiBlockIndex":0,"requestRef":"retry2","thinkingDurationMs":2000,
             "message":{"id":"m1","model":"a","usage":{"output_tokens":500}}}),
        json!({"timestamp":T+36001,"type":"assistant","apiBlockIndex":1,"requestRef":"retry2",
             "message":{"id":"m1","model":"a","usage":{"output_tokens":500}}}),
        json!({"timestamp":T+55001,"type":"user"}),
        json!({"timestamp":T+57001,"type":"assistant","message":{"id":"m2","model":"b","usage":{"output_tokens":300}}}),
        json!({"timestamp":T+65001,"type":"user"}),
        json!({"timestamp":T+66001,"type":"assistant","isApiErrorMessage":true,"message":{"id":"e","model":"b","usage":{"output_tokens":300}}}),
    ] {
        p.read(&serde_json::to_vec(&data).unwrap(), &mut rows);
    }
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].generation, Some(5000));
    assert_eq!(rows[0].request, Some(6000));
    assert_eq!(rows[1].generation, None);
    assert_eq!(rows[1].request, Some(2000));
    assert_eq!(rows[1].model, "b");
}

#[test]
fn rejects_missing_or_unreliable_timings_but_counts_observed_output() {
    for (tokens, delta) in [
        (199, 1000),
        (900, 0),
        (200, -1000),
        (300, 700_000),
        (300, 1),
    ] {
        let s = Sample::new(
            AgentId::Codex,
            "a",
            "x".into(),
            tokens,
            T,
            Some(T - delta),
            None,
        )
        .unwrap();
        assert!(s.request.is_none() && s.generation.is_none());
    }
    let s = Sample::new(AgentId::Codex, "a", "x".into(), 300, T, None, None).unwrap();
    assert!(s.request.is_none() && s.generation.is_none());
    let r = report([&s].into_iter(), T, T, 0, false);
    assert_eq!(r.days[0].output, 300);
    assert!(r.request.all.is_none() && r.generation.all.is_none());
    assert!(Sample::new(AgentId::Codex, "", "x".into(), 300, T, None, Some(T - 1000)).is_none());
    assert!(Sample::new(
        AgentId::Codex,
        "a",
        "x".into(),
        200,
        T,
        None,
        Some(T - 1000)
    )
    .is_some());
}

#[test]
fn speed_is_token_time_weighted_and_periods_filter_on_response_time() {
    let sample = |id: &str, at: i64, tokens, ms| {
        Sample::new(
            AgentId::Codex,
            "one",
            id.into(),
            tokens,
            at,
            Some(at - ms),
            None,
        )
        .unwrap()
    };
    let rows = [
        sample("ignored", T - 1, 1000, 1000),
        sample("two", T + 1, 900, 9000),
        sample("one", T, 400, 1000),
        sample("two", T + 1, 900, 9000),
        sample("future", T + 3, 600, 1000),
    ];
    let data = report(rows.iter(), T, T + 2, 0, false);
    let s = data.request.all.unwrap();
    assert_eq!(s.count, 2);
    assert_eq!(s.output_tokens, 1300);
    assert_eq!(s.average, 130.0);
    assert_eq!(s.median, 250.0);
    assert_eq!(s.p90, 400.0);
    assert_eq!(s.recent[1].at_ms, T + 1);
    assert!(data.generation.all.is_none());
    let now = Utc::now();
    assert_eq!(
        SpeedRange::Week.cutoff(now),
        now.timestamp_millis() - 604800000
    );
    assert_eq!(
        SpeedRange::Month.cutoff(now),
        now.timestamp_millis() - 2592000000
    );
    assert!(SpeedRange::Today.cutoff(now) <= now.timestamp_millis());
}

#[test]
fn forked_sessions_prefer_complete_results_regardless_of_scan_order() {
    let response = |agent, output, at, first| {
        Sample::new(
            agent,
            "same-model",
            "same-key".into(),
            output,
            at,
            Some(T),
            first,
        )
        .unwrap()
    };
    let rows = [
        response(AgentId::ClaudeCode, 200, T + 1000, Some(T + 500)),
        response(AgentId::ClaudeCode, 400, T + 3500, None),
        response(AgentId::ClaudeCode, 400, T + 3500, Some(T + 1500)),
        response(AgentId::Codex, 600, T + 3500, None),
    ];
    let data = report(rows.iter(), T, T + 4000, 0, false);
    let reverse = report(rows.iter().rev(), T, T + 4000, 0, false);
    assert_eq!(
        serde_json::to_value(&data).unwrap(),
        serde_json::to_value(&reverse).unwrap()
    );
    assert_eq!(data.request.models.len(), 2);
    assert_eq!(data.request.all.unwrap().output_tokens, 1000);
    assert_eq!(data.generation.all.unwrap().average, 200.0);
}

#[test]
fn each_trend_has_a_chronological_tail_not_just_the_fastest_responses() {
    let rows = (1..=60)
        .rev()
        .map(|n| {
            Sample::new(
                AgentId::Codex,
                if n % 2 == 0 { "a" } else { "b" },
                n.to_string(),
                1000 - n as u64,
                T + n,
                Some(T + n - 1000),
                None,
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    let result = report(rows.iter(), T, T + 60, 0, false).request;
    let all = result.all.unwrap();
    assert_eq!(all.count, 60);
    assert_eq!(all.recent.len(), RECENT);
    assert_eq!(all.recent[0].at_ms, T + 37);
    assert_eq!(all.recent.last().unwrap().at_ms, T + 60);
    assert_eq!(all.p90, 993.0);
    for m in result.models {
        assert_eq!(m.stats.count, 30);
        assert_eq!(m.stats.recent.len(), RECENT);
        assert!(m.stats.recent.iter().all(|p| p.model == m.model));
        assert!(m.stats.recent.windows(2).all(|p| p[1].at_ms > p[0].at_ms));
    }
}

#[test]
fn panel_cache_handles_appends_truncation_and_deletion_without_disclosing_ids() {
    let now = Utc::now();
    let base = std::env::temp_dir().join(format!(
        "toprail-speed-{}-{}",
        std::process::id(),
        now.timestamp_nanos_opt().unwrap()
    ));
    let dir = base.join("sessions");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("rollout-secret.jsonl");
    let at = now.timestamp_millis() - 10000;
    let write = |time, kind: &str, payload: Value| {
        writeln!(
            OpenOptions::new()
                .append(true)
                .create(true)
                .open(&file)
                .unwrap(),
            "{}",
            json!({"timestamp":at+time,"type":kind,"payload":payload})
        )
        .unwrap();
    };
    write(
        0i64,
        "turn_context",
        json!({"model":"primary","cwd":"secret"}),
    );
    write(
        1000,
        "token_usage_record",
        json!({"response_id":"secret","usage":{"output_tokens":200}}),
    );
    let mut cache = SpeedCache::default();
    let mut scan = || cache.scan(&base, &base, SpeedRange::Week, now);
    let first = scan();
    assert!(!serde_json::to_string(&first).unwrap().contains("secret"));
    assert_eq!(first.request.all.unwrap().count, 1);
    assert_eq!(scan().request.all.unwrap().count, 1);
    write(
        2000,
        "response_item",
        json!({"type":"function_call_output"}),
    );
    write(
        6000,
        "token_usage_record",
        json!({"response_id":"b","model":"second","usage":{"output_tokens":400}}),
    );
    assert_eq!(scan().request.models.len(), 2);
    // A replacement may be larger than the original while reusing its path.
    fs::write(&file, vec![b' '; 2048]).unwrap();
    write(0, "turn_context", json!({"model":"replacement"}));
    let raw = json!({"type":"token_usage_record","timestamp":at+1000,"payload":{
         "response_id":"new","usage":{"output_tokens":320}}})
    .to_string();
    let mut writer = OpenOptions::new().append(true).open(&file).unwrap();
    writer.write_all(&raw.as_bytes()[..20]).unwrap();
    assert!(scan().request.all.is_none());
    writer.write_all(&raw.as_bytes()[20..]).unwrap();
    let next = scan().request;
    assert_eq!(next.all.unwrap().count, 1);
    assert_eq!(next.models[0].model, "replacement");
    writeln!(writer).unwrap();
    drop(writer);
    assert_eq!(scan().request.all.unwrap().count, 1);
    fs::write(&file, b"invalid\n").unwrap();
    assert!(scan().request.all.is_none());
    write(0, "turn_context", json!({"model":"other"}));
    write(
        5000,
        "token_usage_record",
        json!({"response_id":"b","usage":{"output_tokens":200}}),
    );
    assert_eq!(scan().request.all.unwrap().count, 1);
    fs::remove_file(&file).unwrap();
    assert!(scan().request.all.is_none());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn calendar_covers_local_days_and_unmeasured_requests_without_biasing_rates() {
    let now = DateTime::<Utc>::from_timestamp_millis(T).unwrap();
    let local = now.with_timezone(&Local);
    let date = local.date_naive();
    let midnight = date
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .earliest()
        .unwrap()
        .timestamp_millis();
    let sample = |key: &str, agent: AgentId, ms: i64, output: u64, wait: Option<i64>| {
        Sample::new(
            agent,
            "model-a",
            key.to_string(),
            output,
            ms,
            wait.map(|w| ms - 5000 - w),
            wait.map(|_| ms - 5000),
        )
        .unwrap()
    };
    let samples = [
        sample("a", AgentId::Codex, midnight - 1, 500, Some(2000)),
        sample("b", AgentId::Codex, midnight + 1, 200, Some(1000)),
        sample("b", AgentId::Codex, midnight + 1, 200, Some(1000)),
        sample("b", AgentId::ClaudeCode, midnight + 1, 90, None),
        sample("c", AgentId::Codex, midnight + 2, 80, Some(400)),
        sample("d", AgentId::Codex, midnight + 3, 900, None),
        sample("future", AgentId::Codex, midnight + 9000, 200, Some(0)),
        sample(
            "old",
            AgentId::Codex,
            midnight - 190 * 86_400_000,
            200,
            Some(0),
        ),
    ];
    let data = report(
        samples.iter(),
        SpeedRange::Calendar.cutoff(now),
        midnight + 8000,
        0,
        false,
    );
    let calendar = report(
        samples.iter(),
        SpeedRange::Calendar.cutoff(now),
        midnight + 8000,
        0,
        true,
    );
    assert!(calendar.request.all.is_none() && calendar.generation.by_agent.is_empty());
    assert!(calendar
        .days
        .iter()
        .all(|d| d.request.is_none() && d.generation.is_none()));
    assert_eq!(
        calendar.days.iter().map(|d| d.output).sum::<u64>(),
        data.days.iter().map(|d| d.output).sum::<u64>()
    );
    let timed_output = data
        .days
        .iter()
        .filter_map(|d| d.generation.as_ref())
        .map(|g| g.output)
        .sum::<u64>();
    assert_eq!(timed_output, 700);
    assert!(timed_output < data.days.iter().map(|d| d.output).sum::<u64>());
    assert_eq!(data.days.len(), 3);
    assert_eq!(data.days[0].date, date.pred_opt().unwrap().to_string());
    assert_eq!(data.days[1].date, date.to_string());
    assert_eq!(data.days.iter().map(|d| d.requests).sum::<usize>(), 5);
    assert_eq!(data.days.iter().map(|d| d.output).sum::<u64>(), 1770);
    let gen = data.generation.all.unwrap();
    assert_eq!(gen.count, 2);
    assert_eq!((gen.p10, gen.p90), (40., 100.));
    assert_eq!(gen.first_ms, Some(1500.));
    assert_eq!(gen.bands[3].count, 1);
    assert_eq!(gen.bands[0].output, 200);
    assert_eq!(gen.bands[0].duration_ms, 5000);
    assert_eq!(data.request.all.unwrap().output_tokens, 700);
}

#[test]
fn agent_speed_is_weighted_from_all_its_samples_and_never_crosses_agents() {
    let make = |agent, model: &str, key: &str, output, duration| {
        Sample::new(
            agent,
            model,
            key.into(),
            output,
            T,
            Some(T - duration - 400),
            Some(T - duration),
        )
        .unwrap()
    };
    let rows = [
        make(AgentId::Codex, "a", "one", 1000, 10000),
        make(AgentId::Codex, "b", "two", 500, 1000),
        make(AgentId::ClaudeCode, "a", "one", 4000, 20000),
    ];
    let data = report(rows.iter(), T - 60000, T, 0, false);
    let agent = &data.generation.by_agent[&AgentId::Codex];
    assert_eq!(agent.count, 2);
    assert_eq!(agent.average, 1500. / 11.);
    assert_eq!(agent.median, 300.);
    assert_eq!(agent.p90, 500.);
    assert_eq!(agent.first_ms, Some(400.));
    assert!(agent.recent.iter().all(|p| p.agent_id == AgentId::Codex));
    assert_eq!(data.request.by_agent[&AgentId::ClaudeCode].count, 1);
    assert_eq!(data.generation.all.as_ref().unwrap().count, 3);
    assert_eq!(
        serde_json::to_value(&data).unwrap()["generation"]["by_agent"]["codex"]["count"],
        2
    );
}
