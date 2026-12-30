use prefixlens_core::calibrate::calibrate_report;
use prefixlens_core::diff::diff_reports_with_gates;
use prefixlens_core::ir::{AnalysisConfig, ParseStats, RiskLevel, TraceEvent};
use prefixlens_core::linter::lint_text;
use prefixlens_core::parity::verify_golden_vectors;
use prefixlens_core::parser::parse_str;
use prefixlens_core::patcher::build_patch_report;
use prefixlens_core::presets::load_catalog;
use prefixlens_core::samples::{generate_sample_jsonl, DemoScenario};
use prefixlens_core::{analyze_events, analyze_jsonl, build_redacted_bundle};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

fn parse_config(config_json: Option<&str>) -> PyResult<AnalysisConfig> {
    match config_json {
        Some(s) if !s.trim().is_empty() => {
            serde_json::from_str(s).map_err(|e| PyValueError::new_err(format!("invalid config: {e}")))
        }
        _ => Ok(AnalysisConfig::default()),
    }
}

fn parse_risk(s: &str) -> RiskLevel {
    match s.to_ascii_lowercase().as_str() {
        "low" => RiskLevel::Low,
        "high" => RiskLevel::High,
        _ => RiskLevel::Medium,
    }
}

#[pyfunction]
#[pyo3(signature = (jsonl, config_json=None))]
fn analyze_jsonl_json(jsonl: &str, config_json: Option<&str>) -> PyResult<String> {
    let cfg = parse_config(config_json)?;
    let report = analyze_jsonl(jsonl, &cfg).map_err(|e| PyValueError::new_err(e.to_string()))?;
    serde_json::to_string(&report).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (events_json, config_json=None))]
fn analyze_events_json(events_json: &str, config_json: Option<&str>) -> PyResult<String> {
    let cfg = parse_config(config_json)?;
    let events: Vec<TraceEvent> = serde_json::from_str(events_json)
        .map_err(|e| PyValueError::new_err(format!("invalid events JSON: {e}")))?;
    let count = events.len();
    let stats = ParseStats {
        total_lines: count,
        parsed_events: count,
        skipped_empty: 0,
        malformed_lines: 0,
        detected_formats: vec![("python_ir".to_string(), count)],
        sample_errors: Vec::new(),
    };
    let report =
        analyze_events(&events, stats, &cfg).map_err(|e| PyValueError::new_err(e.to_string()))?;
    serde_json::to_string(&report).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (baseline_jsonl, candidate_jsonl, config_json=None, min_hit_rate_delta_pp=None, max_monthly_cost_delta_usd=None, max_hit_rate_drop_pp=None, fail_on_blast_radius_usd=None))]
fn diff_jsonl_json(
    baseline_jsonl: &str,
    candidate_jsonl: &str,
    config_json: Option<&str>,
    min_hit_rate_delta_pp: Option<f64>,
    max_monthly_cost_delta_usd: Option<f64>,
    max_hit_rate_drop_pp: Option<f64>,
    fail_on_blast_radius_usd: Option<f64>,
) -> PyResult<String> {
    let cfg = parse_config(config_json)?;
    let base = analyze_jsonl(baseline_jsonl, &cfg).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let cand = analyze_jsonl(candidate_jsonl, &cfg).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let d = diff_reports_with_gates(
        &base,
        &cand,
        min_hit_rate_delta_pp,
        max_monthly_cost_delta_usd,
        max_hit_rate_drop_pp,
        fail_on_blast_radius_usd,
    );
    serde_json::to_string(&d).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (trace_jsonl, metrics_text, config_json=None, max_mae=0.05, metrics_source="python"))]
fn calibrate_json(
    trace_jsonl: &str,
    metrics_text: &str,
    config_json: Option<&str>,
    max_mae: f64,
    metrics_source: &str,
) -> PyResult<String> {
    let mut cfg = parse_config(config_json)?;
    cfg.verify_parity = true;
    let rep = analyze_jsonl(trace_jsonl, &cfg).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let cal = calibrate_report(&rep, metrics_text, cfg.engine, max_mae, metrics_source)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    serde_json::to_string(&cal).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (jsonl, config_json=None, top_k=3, max_risk="medium"))]
fn patch_json(
    jsonl: &str,
    config_json: Option<&str>,
    top_k: usize,
    max_risk: &str,
) -> PyResult<String> {
    let cfg = parse_config(config_json)?;
    let parsed = parse_str(jsonl);
    let rep = build_patch_report(&parsed.events, &cfg, top_k, parse_risk(max_risk))
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    serde_json::to_string(&rep).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
fn verify_golden_parity_json() -> PyResult<String> {
    let (passed, run, ok, failures) = verify_golden_vectors();
    serde_json::to_string(&serde_json::json!({
        "golden_parity_passed": passed,
        "golden_checks_run": run,
        "golden_checks_passed": ok,
        "golden_failures": failures,
    }))
    .map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (jsonl, config_json=None))]
fn export_redacted_bundle_json(jsonl: &str, config_json: Option<&str>) -> PyResult<String> {
    let mut cfg = parse_config(config_json)?;
    cfg.redact = true;
    let report = analyze_jsonl(jsonl, &cfg).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let bundle = build_redacted_bundle(&report);
    serde_json::to_string_pretty(&bundle).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
fn lint_template_json(file_name: &str, content: &str) -> PyResult<String> {
    let findings = lint_text(file_name, content);
    serde_json::to_string(&findings).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (scenario_id="mcp_unsorted_tools", requests=120, seed=42))]
fn generate_sample(scenario_id: &str, requests: usize, seed: u64) -> PyResult<String> {
    let scen = DemoScenario::from_id(scenario_id)
        .ok_or_else(|| PyValueError::new_err(format!("unknown scenario: {scenario_id}")))?;
    Ok(generate_sample_jsonl(scen, requests, seed))
}

#[pyfunction]
fn list_presets_json() -> PyResult<String> {
    let cat = load_catalog().map_err(|e| PyValueError::new_err(e.to_string()))?;
    serde_json::to_string(&cat).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pymodule]
fn _prefixlens(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(analyze_jsonl_json, m)?)?;
    m.add_function(wrap_pyfunction!(analyze_events_json, m)?)?;
    m.add_function(wrap_pyfunction!(diff_jsonl_json, m)?)?;
    m.add_function(wrap_pyfunction!(calibrate_json, m)?)?;
    m.add_function(wrap_pyfunction!(patch_json, m)?)?;
    m.add_function(wrap_pyfunction!(verify_golden_parity_json, m)?)?;
    m.add_function(wrap_pyfunction!(export_redacted_bundle_json, m)?)?;
    m.add_function(wrap_pyfunction!(lint_template_json, m)?)?;
    m.add_function(wrap_pyfunction!(generate_sample, m)?)?;
    m.add_function(wrap_pyfunction!(list_presets_json, m)?)?;
    Ok(())
}
