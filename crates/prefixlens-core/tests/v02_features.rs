use prefixlens_core::analyze_jsonl;
use prefixlens_core::calibrate::calibrate_report;
use prefixlens_core::diff::diff_reports_with_gates;
use prefixlens_core::ir::{
    AnalysisConfig, CalibrationStatus, CliffType, EngineKind, KvPrecision, ParityTokenizerMode,
    RiskLevel,
};
use prefixlens_core::parity::verify_golden_vectors;
use prefixlens_core::parser::parse_str;
use prefixlens_core::patcher::build_patch_report;
use prefixlens_core::samples::{generate_sample_events, generate_sample_jsonl, DemoScenario};
use proptest::prelude::*;

const VLLM_PROM: &str = include_str!("../../../fixtures/golden/vllm_prom_sample.prom");
const SGLANG_JSON: &str = include_str!("../../../fixtures/golden/sglang_prom_sample.json");

#[test]
fn golden_parity_vectors_all_pass() {
    let (passed, run, ok, failures) = verify_golden_vectors();
    assert!(passed, "golden parity failures: {failures:?}");
    assert_eq!(run, ok);
    assert!(run >= 10, "expected >=10 golden parity vectors, got {run}");
}

#[test]
fn analysis_report_exposes_honest_parity_metadata_and_cliffs() {
    let jsonl = generate_sample_jsonl(DemoScenario::McpUnsortedTools, 60, 42);
    let cfg = AnalysisConfig {
        engine: EngineKind::Vllm,
        block_size: Some(16),
        model_id: "llama-3.1-70b".into(),
        precision: KvPrecision::Bf16,
        verify_parity: true,
        ..Default::default()
    };
    let rep = analyze_jsonl(&jsonl, &cfg).unwrap();
    let parity = rep.parity_report.expect("parity_report must be present");
    assert_eq!(parity.tokenizer_mode, ParityTokenizerMode::NativeExact);
    assert!(parity.golden_parity_passed);
    assert_eq!(parity.block_size, 16);
    assert!(parity.block_alignment_misses_count > 0);

    // MCP demo has both tool schema churn and mid-loop reminder injection
    assert!(rep
        .trajectory_cliffs
        .iter()
        .any(|c| c.cliff_type == CliffType::ToolSchemaMutation));
    assert!(rep
        .trajectory_cliffs
        .iter()
        .any(|c| c.cliff_type == CliffType::SystemReminderInjection));

    // Coding agent demo must trigger CONTEXT_COMPACTION_RESET
    let code_jsonl = generate_sample_jsonl(DemoScenario::CodingAgentCompaction, 48, 42);
    let code_rep = analyze_jsonl(&code_jsonl, &cfg).unwrap();
    assert!(code_rep
        .trajectory_cliffs
        .iter()
        .any(|c| c.cliff_type == CliffType::ContextCompactionReset));
}

#[test]
fn calibrate_vllm_prometheus_and_sglang_json_fixtures() {
    let jsonl = generate_sample_jsonl(DemoScenario::McpUnsortedTools, 60, 42);
    let cfg = AnalysisConfig {
        engine: EngineKind::Vllm,
        block_size: Some(16),
        model_id: "llama-3.1-70b".into(),
        precision: KvPrecision::Bf16,
        ..Default::default()
    };
    let rep = analyze_jsonl(&jsonl, &cfg).unwrap();
    let cal = calibrate_report(&rep, VLLM_PROM, EngineKind::Vllm, 0.05, "vllm_prom_sample.prom").unwrap();
    assert_eq!(cal.calibration_status, CalibrationStatus::Pass);
    assert!((cal.mae - cal.bias.abs()).abs() < 1e-6);
    assert!(cal.mae <= 0.02, "expected MAE <= 0.02, got {}", cal.mae);
    assert!(cal.observed_ttft_p50_ms.is_some());
    assert!(cal.observed_ttft_p95_ms.is_some());
    assert_eq!(cal.ttft_buckets.len(), 6);

    // Tight threshold should trigger WARN/FAIL
    let strict = calibrate_report(&rep, VLLM_PROM, EngineKind::Vllm, 0.002, "vllm_prom_sample.prom").unwrap();
    assert_ne!(strict.calibration_status, CalibrationStatus::Pass);

    // SGLang JSON snapshot fixture
    let sg_cal = calibrate_report(&rep, SGLANG_JSON, EngineKind::Sglang, 0.05, "sglang_prom_sample.json").unwrap();
    assert_eq!(sg_cal.calibration_status, CalibrationStatus::Pass);
    assert!((sg_cal.observed_hit_rate - 0.242).abs() < 0.001);
}

#[test]
fn top_k_patcher_orders_by_risk_then_savings_and_emits_unified_diff() {
    let events = generate_sample_events(DemoScenario::RagTimestampHeader, 60, 42);
    let cfg = AnalysisConfig {
        engine: EngineKind::Vllm,
        block_size: Some(16),
        model_id: "llama-3.1-70b".into(),
        ..Default::default()
    };
    let p_all = build_patch_report(&events, &cfg, 3, RiskLevel::High).unwrap();
    assert!(!p_all.patches.is_empty());
    assert!(p_all.patches.len() <= 3);
    for w in p_all.patches.windows(2) {
        assert!(
            w[0].risk < w[1].risk
                || (w[0].risk == w[1].risk && w[0].monthly_savings_usd >= w[1].monthly_savings_usd)
        );
    }
    assert!(p_all.patches[0].unified_diff.contains("--- a/prompt"));
    assert!(p_all.patches[0].unified_diff.contains("+++ b/prompt"));

    let p_low = build_patch_report(&events, &cfg, 3, RiskLevel::Low).unwrap();
    assert!(p_low.patches.iter().all(|p| p.risk == RiskLevel::Low));
}

#[test]
fn ci_check_new_gates_fail_on_blast_radius_and_drop() {
    let clean = parse_str(
        r#"{"request_id":"a","segments":[{"role":"system","kind":"static_instructions","content":"Alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi"}]}
{"request_id":"b","segments":[{"role":"system","kind":"static_instructions","content":"Alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi"}]}"#,
    );
    let broken = generate_sample_jsonl(DemoScenario::RagTimestampHeader, 40, 42);
    let cfg = AnalysisConfig::default();
    let base_rep = prefixlens_core::analyze_events(&clean.events, clean.stats, &cfg).unwrap();
    let cand_rep = analyze_jsonl(&broken, &cfg).unwrap();

    let d_fail = diff_reports_with_gates(&base_rep, &cand_rep, None, None, Some(5.0), Some(1.0));
    assert!(!d_fail.passed);
    assert!(d_fail.gate_reasons.iter().any(|r| r.contains("--max-hit-rate-drop")));
    assert!(d_fail.gate_reasons.iter().any(|r| r.contains("--fail-on-blast-radius-usd")));
}

proptest! {
    #[test]
    fn calibration_mae_equals_abs_bias_and_clamps_status(
        obs_rate in 0.0f64..=1.0f64,
        max_mae in 0.01f64..=0.25f64,
    ) {
        let jsonl = generate_sample_jsonl(DemoScenario::McpUnsortedTools, 12, 1);
        let rep = analyze_jsonl(&jsonl, &AnalysisConfig::default()).unwrap();
        let metrics = format!("vllm:gpu_prefix_cache_hit_rate {obs_rate:.4}\n");
        let cal = calibrate_report(&rep, &metrics, EngineKind::Vllm, max_mae, "prop").unwrap();
        prop_assert!((cal.mae - cal.bias.abs()).abs() < 1e-3);
        if cal.mae <= max_mae {
            prop_assert_eq!(cal.calibration_status, CalibrationStatus::Pass);
        }
    }
}

#[test]
fn refactor_savings_never_exceed_static_max_waste() {
    for scenario in [
        DemoScenario::McpUnsortedTools,
        DemoScenario::RagTimestampHeader,
        DemoScenario::CodingAgentCompaction,
    ] {
        let jsonl = generate_sample_jsonl(scenario, 120, 42);
        for pricing_id in ["self-hosted-default", "api-mid-tier-example"] {
            let cfg = AnalysisConfig {
                engine: EngineKind::Vllm,
                block_size: Some(16),
                model_id: "llama-3.1-70b".into(),
                precision: KvPrecision::Bf16,
                pricing_id: pricing_id.into(),
                ..Default::default()
            };
            let rep = analyze_jsonl(&jsonl, &cfg).unwrap();
            assert!(
                rep.refactor_comparison.monthly_savings_usd
                    <= rep.cost.monthly_waste_vs_theoretical_usd + 1e-6,
                "scenario={scenario:?} pricing={pricing_id}: savings {} > waste {}",
                rep.refactor_comparison.monthly_savings_usd,
                rep.cost.monthly_waste_vs_theoretical_usd
            );
            assert!(
                (rep.refactor_comparison.monthly_savings_usd
                    - rep.cost.monthly_waste_vs_theoretical_usd)
                    .abs()
                    < 0.01,
                "expected exact penny parity when evaluating full recommended stack: {} vs {}",
                rep.refactor_comparison.monthly_savings_usd,
                rep.cost.monthly_waste_vs_theoretical_usd
            );
        }
    }
}

