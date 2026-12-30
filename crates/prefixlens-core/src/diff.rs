use crate::ir::{AnalysisReport, DiffReport, REPORT_SCHEMA_VERSION};
use std::collections::HashSet;

pub fn diff_reports(
    baseline: &AnalysisReport,
    candidate: &AnalysisReport,
    min_hit_rate_delta_pp: Option<f64>,
    max_monthly_cost_delta_usd: Option<f64>,
) -> DiffReport {
    diff_reports_with_gates(
        baseline,
        candidate,
        min_hit_rate_delta_pp,
        max_monthly_cost_delta_usd,
        None,
        None,
    )
}

pub fn diff_reports_with_gates(
    baseline: &AnalysisReport,
    candidate: &AnalysisReport,
    min_hit_rate_delta_pp: Option<f64>,
    max_monthly_cost_delta_usd: Option<f64>,
    max_hit_rate_drop_pp: Option<f64>,
    fail_on_blast_radius_usd: Option<f64>,
) -> DiffReport {
    let hit_rate_delta_pp =
        round2((candidate.metrics.infinite_hit_rate - baseline.metrics.infinite_hit_rate) * 100.0);
    let sim_delta_pp =
        round2((candidate.metrics.simulated_hit_rate - baseline.metrics.simulated_hit_rate) * 100.0);
    let monthly_cost_delta_usd =
        round2(candidate.cost.monthly_cost_current_usd - baseline.cost.monthly_cost_current_usd);
    let ttft_delta_ms =
        round3(candidate.cost.avg_prefill_ms_current - baseline.cost.avg_prefill_ms_current);

    let candidate_blast_usd = round2(candidate.cost.monthly_waste_vs_theoretical_usd);
    let blast_delta_usd = round2(
        candidate.cost.monthly_waste_vs_theoretical_usd
            - baseline.cost.monthly_waste_vs_theoretical_usd,
    );

    let base_codes: HashSet<&str> = baseline
        .breakers
        .iter()
        .map(|b| b.rule_code.as_str())
        .collect();
    let cand_codes: HashSet<&str> = candidate
        .breakers
        .iter()
        .map(|b| b.rule_code.as_str())
        .collect();

    let new_breakers = candidate
        .breakers
        .iter()
        .filter(|b| !base_codes.contains(b.rule_code.as_str()))
        .cloned()
        .collect::<Vec<_>>();

    let mut resolved_breaker_codes: Vec<String> = base_codes
        .difference(&cand_codes)
        .map(|s| s.to_string())
        .collect();
    resolved_breaker_codes.sort();

    let mut gate_reasons = Vec::new();
    if let Some(min_delta) = min_hit_rate_delta_pp {
        if hit_rate_delta_pp < min_delta {
            gate_reasons.push(format!(
                "Hit rate delta {hit_rate_delta_pp:+.2}pp breached threshold {min_delta:+.2}pp"
            ));
        }
    }
    if let Some(max_drop) = max_hit_rate_drop_pp {
        let drop_pp = (-hit_rate_delta_pp).max(0.0);
        if drop_pp > max_drop.abs() {
            gate_reasons.push(format!(
                "Hit rate dropped {drop_pp:.2}pp, exceeding --max-hit-rate-drop {:.2}pp",
                max_drop.abs()
            ));
        }
    }
    if let Some(max_cost) = max_monthly_cost_delta_usd {
        if monthly_cost_delta_usd > max_cost {
            gate_reasons.push(format!(
                "Projected monthly cost delta ${monthly_cost_delta_usd:+.2} exceeded max ${max_cost:+.2}"
            ));
        }
    }
    if let Some(blast_limit) = fail_on_blast_radius_usd {
        if candidate_blast_usd > blast_limit {
            gate_reasons.push(format!(
                "Candidate breaker blast radius ${candidate_blast_usd:.2}/mo exceeded --fail-on-blast-radius-usd ${blast_limit:.2}/mo"
            ));
        }
    }

    DiffReport {
        report_schema_version: REPORT_SCHEMA_VERSION.to_string(),
        baseline_hit_rate: baseline.metrics.infinite_hit_rate,
        candidate_hit_rate: candidate.metrics.infinite_hit_rate,
        hit_rate_delta_pp,
        baseline_simulated_hit_rate: baseline.metrics.simulated_hit_rate,
        candidate_simulated_hit_rate: candidate.metrics.simulated_hit_rate,
        simulated_hit_rate_delta_pp: sim_delta_pp,
        baseline_monthly_cost_usd: baseline.cost.monthly_cost_current_usd,
        candidate_monthly_cost_usd: candidate.cost.monthly_cost_current_usd,
        monthly_cost_delta_usd,
        baseline_ttft_ms: baseline.cost.avg_prefill_ms_current,
        candidate_ttft_ms: candidate.cost.avg_prefill_ms_current,
        ttft_delta_ms,
        candidate_blast_radius_usd: candidate_blast_usd,
        blast_radius_delta_usd: blast_delta_usd,
        new_breakers,
        resolved_breaker_codes,
        passed: gate_reasons.is_empty(),
        gate_reasons,
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
