use prefixlens_core::breakers::canonicalize_json;
use prefixlens_core::ir::{AnalysisConfig, EngineKind, KvPrecision};
use prefixlens_core::samples::{generate_sample_events, generate_sample_jsonl, DemoScenario};
use prefixlens_core::simulator::{simulate_workload, SimRequest};
use prefixlens_core::{analyze_events, analyze_jsonl, parser::parse_str};
use proptest::prelude::*;
use serde_json::json;

#[test]
fn all_demo_scenarios_detect_breakers_and_improve_after_refactor() {
    for scenario in [
        DemoScenario::McpUnsortedTools,
        DemoScenario::RagTimestampHeader,
        DemoScenario::CodingAgentCompaction,
    ] {
        let jsonl = generate_sample_jsonl(scenario, 60, 42);
        let cfg = AnalysisConfig {
            engine: EngineKind::Vllm,
            block_size: Some(16),
            model_id: "llama-3.1-70b".to_string(),
            precision: KvPrecision::Bf16,
            kv_budget_gb: 64.0,
            replicas: 4,
            ..Default::default()
        };
        let report = analyze_jsonl(&jsonl, &cfg).expect("analysis should succeed");
        assert_eq!(report.metrics.total_requests, 60);
        assert_eq!(
            report.metrics.infinite_cached_tokens + report.metrics.infinite_uncached_tokens,
            report.metrics.total_prompt_tokens
        );
        assert_eq!(
            report.metrics.simulated_cached_tokens + report.metrics.simulated_uncached_tokens,
            report.metrics.total_prompt_tokens
        );
        assert!(report.metrics.simulated_cached_tokens <= report.metrics.infinite_cached_tokens);
        assert!(
            !report.breakers.is_empty(),
            "scenario {} should detect breakers",
            scenario.id()
        );
        assert!(
            report.refactor_comparison.refactored_hit_rate
                >= report.refactor_comparison.baseline_hit_rate,
            "scenario {} should not regress after refactor: {} -> {}",
            scenario.id(),
            report.refactor_comparison.baseline_hit_rate,
            report.refactor_comparison.refactored_hit_rate
        );
        // MCP and RAG should show substantial improvement!
        if matches!(
            scenario,
            DemoScenario::McpUnsortedTools | DemoScenario::RagTimestampHeader
        ) {
            assert!(
                report.refactor_comparison.hit_rate_delta_pp > 10.0,
                "expected >10pp gain for {}, got {}pp",
                scenario.id(),
                report.refactor_comparison.hit_rate_delta_pp
            );
        }
    }
}

#[test]
fn redaction_preserves_topology_and_hit_rate_while_stripping_raw_text() {
    let jsonl = generate_sample_jsonl(DemoScenario::RagTimestampHeader, 32, 7);
    let plain_cfg = AnalysisConfig::default();
    let mut red_cfg = AnalysisConfig::default();
    red_cfg.redact = true;
    red_cfg.redact_salt = Some("test-salt-123".to_string());

    let plain = analyze_jsonl(&jsonl, &plain_cfg).unwrap();
    let redacted = analyze_jsonl(&jsonl, &red_cfg).unwrap();

    assert!(redacted.redacted);
    assert!(redacted.redaction_salt_fingerprint.is_some());
    assert_eq!(
        plain.metrics.infinite_hit_rate,
        redacted.metrics.infinite_hit_rate
    );
    assert_eq!(
        plain.metrics.simulated_hit_rate,
        redacted.metrics.simulated_hit_rate
    );
    assert_eq!(plain.metrics.total_prompt_tokens, redacted.metrics.total_prompt_tokens);

    let serialized = serde_json::to_string(&redacted).unwrap();
    assert!(!serialized.contains("financial compliance and policy assistant"));
}

#[test]
fn canonical_json_sort_preserves_exact_json_equality() {
    let a = json!({"z": 1, "a": {"d": true, "b": [3, 2, 1]}, "m": "hi"});
    let b = json!({"a": {"b": [3, 2, 1], "d": true}, "m": "hi", "z": 1});
    assert_eq!(a, b);
    assert_eq!(
        serde_json::to_string(&canonicalize_json(&a)).unwrap(),
        serde_json::to_string(&canonicalize_json(&b)).unwrap()
    );
}

#[test]
fn parser_handles_openai_anthropic_agent_raw_and_corrupt_lines() {
    let mixed = r#"{"id":"oa1","model":"gpt-4o","messages":[{"role":"system","content":"Sys prompt"},{"role":"user","content":"Hi"}]}
{"id":"an1","system":"Anthropic sys","tools":[{"name":"search","parameters":{}}],"messages":[{"role":"user","content":"Hello"}]}
{"trajectory_id":"tr1","system":"Agent sys","turns":[{"messages":[{"role":"user","content":"step 0"}]},{"messages":[{"role":"user","content":"step 1"}]}]}
{"prompt":"raw json prompt line"}
{this is malformed json
plain raw text prompt
"#;
    let parsed = parse_str(mixed);
    assert_eq!(parsed.stats.parsed_events, 6); // 1 openai + 1 anthropic + 2 turns + 1 raw json + 1 raw text
    assert_eq!(parsed.stats.malformed_lines, 1);
    let rep = analyze_events(&parsed.events, parsed.stats, &AnalysisConfig::default()).unwrap();
    assert_eq!(rep.metrics.total_requests, 6);
}

#[test]
fn engine_parity_sglang_vs_vllm_vs_trtllm_block_alignment() {
    // 20 shared tokens followed by differing tokens ->
    // SGLang (block=1): hits all 20
    // vLLM (block=16): hits 16 (partial block of 4 missed!)
    // TRT-LLM (block=32): hits 0 (no complete block of 32!)
    let mut a: Vec<u32> = (1..=20).collect();
    a.extend(100..120);
    let mut b: Vec<u32> = (1..=20).collect();
    b.extend(200..220);
    let reqs = vec![
        SimRequest {
            request_id: "r1".into(),
            timestamp_ms: 0,
            session_key: "s1".into(),
            turn_index: 0,
            tokens: a,
        },
        SimRequest {
            request_id: "r2".into(),
            timestamp_ms: 100,
            session_key: "s2".into(),
            turn_index: 0,
            tokens: b,
        },
    ];
    let sg = simulate_workload(&reqs, 1, 1000, EngineKind::Sglang);
    let vl = simulate_workload(&reqs, 16, 1000, EngineKind::Vllm);
    let tr = simulate_workload(&reqs, 32, 1000, EngineKind::Trtllm);

    assert_eq!(sg.infinite_cached_tokens, 20);
    assert_eq!(vl.infinite_cached_tokens, 16);
    assert_eq!(tr.infinite_cached_tokens, 0);
}

#[test]
fn xss_payload_in_logs_is_safely_escaped_in_html_injection() {
    let evil = r#"{"prompt":"</script><img src=x onerror=alert(1)> hello"}"#;
    let rep = analyze_jsonl(evil, &AnalysisConfig::default()).unwrap();
    let tpl = "<!doctype html><html><body><!--__PREFIXLENS_DATA__--></body></html>";
    let html = prefixlens_core::html::inject_report_into_html(tpl, &rep).unwrap();
    assert!(!html.contains("</script><img"));
    assert!(html.contains("\\u003c/script\\u003e"));
    assert!(html.contains("\\u003cimg"));
}

#[test]
fn streaming_sample_events_preserve_exact_determinism() {
    let a = generate_sample_events(DemoScenario::McpUnsortedTools, 25, 1337);
    let b = generate_sample_events(DemoScenario::McpUnsortedTools, 25, 1337);
    assert_eq!(a, b);
}

proptest! {
    #[test]
    fn simulator_invariants_hold_for_arbitrary_token_streams(
        seqs in prop::collection::vec(prop::collection::vec(1u32..8u32, 0..80), 1..25),
        block_size in prop_oneof![Just(1usize), Just(4usize), Just(16usize), Just(32usize)],
        cap in 0usize..64usize,
    ) {
        let reqs: Vec<SimRequest> = seqs
            .into_iter()
            .enumerate()
            .map(|(i, tokens)| SimRequest {
                request_id: format!("p{i}"),
                timestamp_ms: i as u64,
                session_key: format!("s{}", i % 3),
                turn_index: i % 4,
                tokens,
            })
            .collect();
        let sim = simulate_workload(&reqs, block_size, cap, EngineKind::Vllm);
        prop_assert_eq!(sim.infinite_cached_tokens + sim.infinite_uncached_tokens, sim.total_prompt_tokens);
        prop_assert_eq!(sim.simulated_cached_tokens + sim.simulated_uncached_tokens, sim.total_prompt_tokens);
        prop_assert!(sim.simulated_cached_tokens <= sim.infinite_cached_tokens);
        prop_assert_eq!(sim.structural_miss_tokens + sim.eviction_miss_tokens, sim.simulated_uncached_tokens);
    }
}
