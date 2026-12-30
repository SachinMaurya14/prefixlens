use crate::ir::{
    AnalysisReport, CalibrationReport, DiffReport, LintFinding, PatchReport, RiskLevel,
};
use serde_json::json;

pub fn format_report_markdown(report: &AnalysisReport) -> String {
    let mut md = String::new();
    md.push_str("## PrefixLens Cache Audit\n\n");
    md.push_str(&format!(
        "- **Engine:** `{}` (block size: `{}` tokens) | **Model:** `{}` (`{:?}`, `{}`)\n",
        report.config.engine.display_name(),
        report.config.effective_block_size(),
        report.model.display_name,
        report.model.cache_arch,
        report.config.precision.label()
    ));
    md.push_str(&format!(
        "- **Requests:** `{}` | **Tokens:** `{}` | **Tokenizer:** `{}`{}\n\n",
        report.metrics.total_requests,
        report.metrics.total_prompt_tokens,
        report.metrics.tokenizer_label,
        if report.redacted { " | **REDACTED**" } else { "" }
    ));

    md.push_str("| Metric | Value | Provenance |\n|---|---:|---|\n");
    md.push_str(&format!(
        "| Infinite-cache hit rate | `{:.2}%` | `EXACT` |\n",
        report.metrics.infinite_hit_rate * 100.0
    ));
    md.push_str(&format!(
        "| Simulated hit rate ({:.1} GB pool) | `{:.2}%` | `SIMULATED` |\n",
        report.config.kv_budget_gb,
        report.metrics.simulated_hit_rate * 100.0
    ));
    md.push_str(&format!(
        "| KV memory per token | `{:.0} B` | `EXACT` |\n",
        report.metrics.kv_bytes_per_token
    ));
    md.push_str(&format!(
        "| Avg prefill TTFT | `{:.2} ms` (p95 `{:.2} ms`) | `ESTIMATED` |\n",
        report.cost.avg_prefill_ms_current, report.cost.p95_prefill_ms_current
    ));
    md.push_str(&format!(
        "| Projected monthly cost | `${:.2}` (no-cache: `${:.2}`) | `ESTIMATED` |\n",
        report.cost.monthly_cost_current_usd, report.cost.monthly_cost_no_cache_usd
    ));
    md.push_str(&format!(
        "| Post-refactor hit rate | `{:.2}%` (`{:+.2}pp`) | `EXACT` |\n\n",
        report.refactor_comparison.refactored_hit_rate * 100.0,
        report.refactor_comparison.hit_rate_delta_pp
    ));

    if !report.breakers.is_empty() {
        md.push_str("### Detected Cache Breakers\n\n");
        md.push_str("| Rule | Severity | Category | Affected Reqs | Blast Radius (toks) | Est. Monthly Waste |\n|---|---|---|---:|---:|---:|\n");
        for b in &report.breakers {
            md.push_str(&format!(
                "| `{}` | `{:?}` | {} | {} | {} | `${:.2}` |\n",
                b.rule_code,
                b.severity,
                b.category.label(),
                b.affected_requests,
                b.blast_radius_tokens,
                b.estimated_monthly_waste_usd
            ));
        }
        md.push('\n');
    }

    if let Some(p) = &report.parity_report {
        md.push_str("### Tokenizer & Block-Hash Parity\n\n");
        md.push_str(&format!(
            "- **Tokenizer mode:** `{}` | **Block size:** `{}` | **Golden parity:** `{}` ({}/{})\n",
            p.tokenizer_mode.as_str(),
            p.block_size,
            if p.golden_parity_passed { "PASS" } else { "FAIL" },
            p.golden_checks_passed,
            p.golden_checks_run
        ));
        md.push_str(&format!(
            "- **BPE boundary-merge splits:** `{}` | **Block-alignment misses:** `{}`\n\n",
            p.bpe_boundary_merge_splits_count, p.block_alignment_misses_count
        ));
    }

    if !report.trajectory_cliffs.is_empty() {
        md.push_str("### Turn-by-Turn Trajectory Cliffs\n\n");
        md.push_str("| Turn | Cliff Type | Rule | Hit Before → After | Tokens Lost/Turn | Detail |\n|---:|---|---|---|---:|---|\n");
        for c in &report.trajectory_cliffs {
            md.push_str(&format!(
                "| `T{}` | `{}` | `{}` | `{:.1}% → {:.1}%` | `{}` | {} |\n",
                c.turn_idx,
                c.cliff_type.label(),
                c.rule_code,
                c.hit_rate_before * 100.0,
                c.hit_rate_after * 100.0,
                c.tokens_lost_per_turn,
                c.detail
            ));
        }
        md.push('\n');
    }

    md
}

pub fn format_diff_markdown(diff: &DiffReport) -> String {
    let status = if diff.passed { "PASS" } else { "FAIL" };
    let mut md = format!("## PrefixLens CI Cache Gate: **{status}**\n\n");
    md.push_str("| Metric | Baseline | Candidate | Delta |\n|---|---:|---:|---:|\n");
    md.push_str(&format!(
        "| Infinite-cache hit rate (`EXACT`) | `{:.2}%` | `{:.2}%` | **`{:+.2}pp`** |\n",
        diff.baseline_hit_rate * 100.0,
        diff.candidate_hit_rate * 100.0,
        diff.hit_rate_delta_pp
    ));
    md.push_str(&format!(
        "| Simulated hit rate (`SIMULATED`) | `{:.2}%` | `{:.2}%` | **`{:+.2}pp`** |\n",
        diff.baseline_simulated_hit_rate * 100.0,
        diff.candidate_simulated_hit_rate * 100.0,
        diff.simulated_hit_rate_delta_pp
    ));
    md.push_str(&format!(
        "| Est. prefill TTFT (`ESTIMATED`) | `{:.2} ms` | `{:.2} ms` | `{:+.2} ms` |\n",
        diff.baseline_ttft_ms, diff.candidate_ttft_ms, diff.ttft_delta_ms
    ));
    md.push_str(&format!(
        "| Est. monthly cost (`ESTIMATED`) | `${:.2}` | `${:.2}` | **`${:+.2}`** |\n",
        diff.baseline_monthly_cost_usd,
        diff.candidate_monthly_cost_usd,
        diff.monthly_cost_delta_usd
    ));
    md.push_str(&format!(
        "| Candidate blast radius (`ESTIMATED`) | — | `${:.2}/mo` | `${:+.2}/mo` |\n\n",
        diff.candidate_blast_radius_usd, diff.blast_radius_delta_usd
    ));
    if !diff.gate_reasons.is_empty() {
        md.push_str("### Gate Failures\n");
        for r in &diff.gate_reasons {
            md.push_str(&format!("- {r}\n"));
        }
    }
    if !diff.new_breakers.is_empty() {
        md.push_str("\n### New Breakers Introduced\n");
        for b in &diff.new_breakers {
            md.push_str(&format!("- `{}` {}: {}\n", b.rule_code, b.category.label(), b.summary));
        }
    }
    md
}

pub fn format_lint_markdown(findings: &[LintFinding]) -> String {
    if findings.is_empty() {
        return "## PrefixLens Static Lint: **CLEAN** (0 issues)\n".to_string();
    }
    let mut md = format!("## PrefixLens Static Lint: {} finding(s)\n\n", findings.len());
    md.push_str("| Location | Rule | Severity | Message | Fix |\n|---|---|---|---|---|\n");
    for f in findings {
        md.push_str(&format!(
            "| `{}:{}:{}` | `{}` | `{:?}` | {} | {} |\n",
            f.file, f.line, f.column, f.rule_code, f.severity, f.message, f.suggestion
        ));
    }
    md
}

pub fn format_report_sarif(report: &AnalysisReport, artifact_uri: &str) -> String {
    let mut results: Vec<_> = report
        .breakers
        .iter()
        .map(|b| {
            json!({
                "ruleId": b.rule_code,
                "level": sarif_level(b.severity),
                "message": { "text": format!("{} ({} reqs, blast radius {} tokens, est. ${:.2}/mo). Fix: {}", b.summary, b.affected_requests, b.blast_radius_tokens, b.estimated_monthly_waste_usd, b.recommendation) },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": artifact_uri },
                        "region": { "startLine": 1 }
                    }
                }]
            })
        })
        .collect();

    if let Some(p) = &report.parity_report {
        if !p.golden_parity_passed {
            results.push(json!({
                "ruleId": "PL_PARITY",
                "level": "error",
                "message": { "text": format!("Golden parity check failed: {}", p.golden_failures.join("; ")) },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": artifact_uri },
                        "region": { "startLine": 1 }
                    }
                }]
            }));
        }
    }

    for c in &report.trajectory_cliffs {
        results.push(json!({
            "ruleId": c.rule_code,
            "level": "warning",
            "message": { "text": format!("[{}] Turn {}: {} ({} tokens lost/turn)", c.cliff_type.label(), c.turn_idx, c.detail, c.tokens_lost_per_turn) },
            "locations": [{
                "physicalLocation": {
                    "artifactLocation": { "uri": artifact_uri },
                    "region": { "startLine": c.turn_idx + 1 }
                }
            }]
        }));
    }

    serde_json::to_string_pretty(&json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": { "name": "PrefixLens", "version": env!("CARGO_PKG_VERSION") } },
            "properties": {
                "parity_report": report.parity_report
            },
            "results": results
        }]
    }))
    .unwrap_or_else(|_| "{}".to_string())
}

pub fn format_lint_sarif(findings: &[LintFinding]) -> String {
    let results: Vec<_> = findings
        .iter()
        .map(|f| {
            json!({
                "ruleId": f.rule_code,
                "level": sarif_level(f.severity),
                "message": { "text": format!("{} Suggestion: {}", f.message, f.suggestion) },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": f.file },
                        "region": { "startLine": f.line, "startColumn": f.column }
                    }
                }]
            })
        })
        .collect();

    serde_json::to_string_pretty(&json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": { "name": "PrefixLens", "version": env!("CARGO_PKG_VERSION") } },
            "results": results
        }]
    }))
    .unwrap_or_else(|_| "{}".to_string())
}

pub fn format_diff_sarif(diff: &DiffReport, artifact_uri: &str) -> String {
    let mut results = Vec::new();
    for r in &diff.gate_reasons {
        results.push(json!({
            "ruleId": "PL_GATE",
            "level": "error",
            "message": { "text": r },
            "locations": [{
                "physicalLocation": {
                    "artifactLocation": { "uri": artifact_uri },
                    "region": { "startLine": 1 }
                }
            }]
        }));
    }
    for b in &diff.new_breakers {
        results.push(json!({
            "ruleId": b.rule_code,
            "level": sarif_level(b.severity),
            "message": { "text": format!("New regression breaker: {}", b.summary) },
            "locations": [{
                "physicalLocation": {
                    "artifactLocation": { "uri": artifact_uri },
                    "region": { "startLine": 1 }
                }
            }]
        }));
    }

    serde_json::to_string_pretty(&json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": { "name": "PrefixLens", "version": env!("CARGO_PKG_VERSION") } },
            "results": results
        }]
    }))
    .unwrap_or_else(|_| "{}".to_string())
}

fn sarif_level(s: RiskLevel) -> &'static str {
    match s {
        RiskLevel::High => "error",
        RiskLevel::Medium => "warning",
        RiskLevel::Low => "note",
    }
}

pub fn format_calibration_text(cal: &CalibrationReport) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "PrefixLens Calibration v{} — {} | Status: {:?}\n",
        cal.report_schema_version,
        cal.engine.display_name(),
        cal.calibration_status
    ));
    s.push_str(&format!(
        "Observed hit rate [EXACT]:     {:>6.2}%\n",
        cal.observed_hit_rate * 100.0
    ));
    s.push_str(&format!(
        "Simulated hit rate [SIMULATED]: {:>6.2}%\n",
        cal.simulated_hit_rate * 100.0
    ));
    s.push_str(&format!(
        "MAE: {:.4} ({:.2}pp) | Bias (sim-obs): {:+.4} ({:+.2}pp) | Max MAE: {:.4}\n",
        cal.mae,
        cal.mae * 100.0,
        cal.bias,
        cal.bias * 100.0,
        cal.max_mae
    ));
    if let (Some(p50), Some(p95)) = (cal.observed_ttft_p50_ms, cal.observed_ttft_p95_ms) {
        s.push_str(&format!(
            "TTFT p50/p95: observed {:.1}/{:.1} ms vs simulated {:.1}/{:.1} ms\n",
            p50, p95, cal.simulated_ttft_p50_ms, cal.simulated_ttft_p95_ms
        ));
    }
    for n in &cal.notes {
        s.push_str(&format!("Note: {n}\n"));
    }
    s
}

pub fn format_calibration_markdown(cal: &CalibrationReport) -> String {
    let mut md = format!(
        "## PrefixLens Calibration: **{:?}** (`{}`)\n\n",
        cal.calibration_status,
        cal.engine.display_name()
    );
    md.push_str("| Metric | Value | Provenance |\n|---|---:|---|\n");
    md.push_str(&format!(
        "| Observed hit rate | `{:.2}%` | `EXACT` |\n",
        cal.observed_hit_rate * 100.0
    ));
    md.push_str(&format!(
        "| Simulated hit rate | `{:.2}%` | `SIMULATED` |\n",
        cal.simulated_hit_rate * 100.0
    ));
    md.push_str(&format!(
        "| MAE | `{:.4}` (`{:.2}pp`) | `EXACT` |\n",
        cal.mae,
        cal.mae * 100.0
    ));
    md.push_str(&format!(
        "| Bias (`simulated - observed`) | `{:+.4}` (`{:+.2}pp`) | `EXACT` |\n",
        cal.bias,
        cal.bias * 100.0
    ));
    md.push_str(&format!(
        "| Threshold (`--max-mae`) | `{:.4}` | — |\n\n",
        cal.max_mae
    ));
    if !cal.ttft_buckets.is_empty() {
        md.push_str("### TTFT Histogram Comparison\n\n| `le` (s) | Observed Cum | Observed Share | Simulated Share |\n|---|---:|---:|---:|\n");
        for b in &cal.ttft_buckets {
            md.push_str(&format!(
                "| `{}` | {:.0} | {:.1}% | {:.1}% |\n",
                b.le,
                b.observed_cumulative,
                b.observed_share * 100.0,
                b.simulated_share * 100.0
            ));
        }
        md.push('\n');
    }
    md
}

pub fn format_patch_diff(patch_rep: &PatchReport) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "# PrefixLens Top-{} Deterministic Fixes (max_risk={:?})\n",
        patch_rep.patches.len(),
        patch_rep.max_risk
    ));
    s.push_str(&format!(
        "# Baseline {:.2}% -> Projected {:.2}% ({:+.2}pp), Est. savings ${:.2}/mo, TTFT -{:.2} ms\n\n",
        patch_rep.baseline_hit_rate * 100.0,
        patch_rep.projected_hit_rate * 100.0,
        patch_rep.total_hit_rate_delta_pp,
        patch_rep.total_monthly_savings_usd,
        patch_rep.total_ttft_savings_ms
    ));
    for p in &patch_rep.patches {
        s.push_str(&format!(
            "# [#{rank}] {title} ({rule}, risk={risk:?}, +${savings:.2}/mo, +{delta:.2}pp)\n{diff}\n",
            rank = p.rank,
            title = p.title,
            rule = p.rule_code,
            risk = p.risk,
            savings = p.monthly_savings_usd,
            delta = p.hit_rate_delta_pp,
            diff = p.unified_diff
        ));
    }
    s
}

pub fn format_patch_markdown(patch_rep: &PatchReport) -> String {
    let mut md = format!(
        "### Top-{} Cheapest Fixes (max risk: `{:?}`)\n\n",
        patch_rep.patches.len(),
        patch_rep.max_risk
    );
    if patch_rep.patches.is_empty() {
        md.push_str("No eligible refactors within the requested risk ceiling.\n");
        return md;
    }
    md.push_str(&format!(
        "Combined verified impact: `{:.2}%` → **`{:.2}%`** (`{:+.2}pp`), **`${:.2}/mo`**, TTFT `-{:.2} ms`.\n\n",
        patch_rep.baseline_hit_rate * 100.0,
        patch_rep.projected_hit_rate * 100.0,
        patch_rep.total_hit_rate_delta_pp,
        patch_rep.total_monthly_savings_usd,
        patch_rep.total_ttft_savings_ms
    ));
    md.push_str("| # | Patch | Rule | Risk | Affected | Delta | Est. Savings/mo |\n|---:|---|---|---|---:|---:|---:|\n");
    for p in &patch_rep.patches {
        md.push_str(&format!(
            "| {} | {} | `{}` | `{:?}` | {} | `{:+.2}pp` | **`${:.2}`** |\n",
            p.rank, p.title, p.rule_code, p.risk, p.affected_requests, p.hit_rate_delta_pp, p.monthly_savings_usd
        ));
    }
    md.push('\n');
    for p in &patch_rep.patches {
        md.push_str(&format!("```diff\n{}```\n", p.unified_diff));
    }
    md
}
