use prefixlens_core::calibrate::calibrate_report;
use prefixlens_core::diff::diff_reports_with_gates;
use prefixlens_core::ir::{AnalysisConfig, RiskLevel};
use prefixlens_core::linter::lint_text;
use prefixlens_core::parity::verify_golden_vectors;
use prefixlens_core::parser::parse_str;
use prefixlens_core::patcher::build_patch_report;
use prefixlens_core::presets::load_catalog;
use prefixlens_core::samples::{generate_sample_jsonl, DemoScenario};
use prefixlens_core::{analyze_jsonl, build_redacted_bundle};
use wasm_bindgen::prelude::*;

fn parse_cfg(config_json: &str) -> Result<AnalysisConfig, JsValue> {
    if config_json.trim().is_empty() {
        Ok(AnalysisConfig::default())
    } else {
        serde_json::from_str(config_json)
            .map_err(|e| JsValue::from_str(&format!("invalid config: {e}")))
    }
}

fn parse_risk(s: &str) -> RiskLevel {
    match s.to_ascii_lowercase().as_str() {
        "low" => RiskLevel::Low,
        "high" => RiskLevel::High,
        _ => RiskLevel::Medium,
    }
}

#[wasm_bindgen]
pub fn analyze_jsonl_json(jsonl: &str, config_json: &str) -> Result<String, JsValue> {
    let cfg = parse_cfg(config_json)?;
    let report = analyze_jsonl(jsonl, &cfg).map_err(|e| JsValue::from_str(&e.to_string()))?;
    serde_json::to_string(&report).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn calibrate_prom_json(
    jsonl: &str,
    metrics_text: &str,
    config_json: &str,
    max_mae: Option<f64>,
) -> Result<String, JsValue> {
    let mut cfg = parse_cfg(config_json)?;
    cfg.verify_parity = true;
    let rep = analyze_jsonl(jsonl, &cfg).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let cal = calibrate_report(
        &rep,
        metrics_text,
        cfg.engine,
        max_mae.unwrap_or(0.05),
        "browser-upload",
    )
    .map_err(|e| JsValue::from_str(&e.to_string()))?;
    serde_json::to_string(&cal).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn generate_patch_json(
    jsonl: &str,
    config_json: &str,
    top_k: Option<usize>,
    max_risk: &str,
) -> Result<String, JsValue> {
    let cfg = parse_cfg(config_json)?;
    let parsed = parse_str(jsonl);
    let patch_rep = build_patch_report(&parsed.events, &cfg, top_k.unwrap_or(3), parse_risk(max_risk))
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    serde_json::to_string(&patch_rep).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn verify_parity_json(jsonl: &str, config_json: &str) -> Result<String, JsValue> {
    let mut cfg = parse_cfg(config_json)?;
    cfg.verify_parity = true;
    let rep = analyze_jsonl(jsonl, &cfg).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let (passed, run, ok, failures) = verify_golden_vectors();
    serde_json::to_string(&serde_json::json!({
        "parity_report": rep.parity_report,
        "golden_parity_passed": passed,
        "golden_checks_run": run,
        "golden_checks_passed": ok,
        "golden_failures": failures,
    }))
    .map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn generate_demo_jsonl(scenario_id: &str, requests: usize, seed: u32) -> Result<String, JsValue> {
    let scen = DemoScenario::from_id(scenario_id)
        .ok_or_else(|| JsValue::from_str(&format!("unknown scenario: {scenario_id}")))?;
    Ok(generate_sample_jsonl(scen, requests, seed as u64))
}

#[wasm_bindgen]
pub fn load_demo_report_json(
    scenario_id: &str,
    requests: usize,
    config_json: &str,
) -> Result<String, JsValue> {
    let jsonl = generate_demo_jsonl(scenario_id, requests, 42)?;
    analyze_jsonl_json(&jsonl, config_json)
}

#[wasm_bindgen]
pub fn export_redacted_bundle_json(jsonl: &str, config_json: &str) -> Result<String, JsValue> {
    let mut cfg = parse_cfg(config_json)?;
    cfg.redact = true;
    let report = analyze_jsonl(jsonl, &cfg).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let bundle = build_redacted_bundle(&report);
    serde_json::to_string_pretty(&bundle).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn diff_jsonl_json(
    baseline_jsonl: &str,
    candidate_jsonl: &str,
    config_json: &str,
    min_hit_rate_delta_pp: Option<f64>,
    max_monthly_cost_delta_usd: Option<f64>,
    max_hit_rate_drop_pp: Option<f64>,
    fail_on_blast_radius_usd: Option<f64>,
) -> Result<String, JsValue> {
    let cfg = parse_cfg(config_json)?;
    let b = analyze_jsonl(baseline_jsonl, &cfg).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let c = analyze_jsonl(candidate_jsonl, &cfg).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let d = diff_reports_with_gates(
        &b,
        &c,
        min_hit_rate_delta_pp,
        max_monthly_cost_delta_usd,
        max_hit_rate_drop_pp,
        fail_on_blast_radius_usd,
    );
    serde_json::to_string(&d).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn lint_template_json(file_name: &str, content: &str) -> Result<String, JsValue> {
    let findings = lint_text(file_name, content);
    serde_json::to_string(&findings).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[wasm_bindgen]
pub fn list_presets_json() -> Result<String, JsValue> {
    let catalog = load_catalog().map_err(|e| JsValue::from_str(&e.to_string()))?;
    serde_json::to_string(&catalog).map_err(|e| JsValue::from_str(&e.to_string()))
}
