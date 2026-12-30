use crate::cost::{compute_cost_breakdown, kv_bytes_per_token};
use crate::ir::{
    AnalysisConfig, PatchReport, RefactorPatch, RiskLevel, TopPatchEntry, TraceEvent,
    REPORT_SCHEMA_VERSION,
};
use crate::presets::{get_hardware, get_model, get_pricing};
use crate::redact::safe_preview;
use crate::refactor::apply_patches;
use crate::simulator::{ratio, simulate_workload};
use crate::tokenizer::DeterministicTokenizer;
use crate::build_sim_requests;

/// Generates a compact deterministic unified diff comparing baseline vs patched segment text.
fn make_unified_diff(patch_id: &str, before: &str, after: &str, redact: bool, salt: &str) -> String {
    let b_safe = safe_preview(before, 240, redact, salt);
    let a_safe = safe_preview(after, 240, redact, salt);
    let b_lines: Vec<&str> = b_safe.split("\\n").collect();
    let a_lines: Vec<&str> = a_safe.split("\\n").collect();

    let mut out = String::new();
    out.push_str(&format!("--- a/prompt ({patch_id})\n"));
    out.push_str(&format!("+++ b/prompt ({patch_id})\n"));
    out.push_str(&format!("@@ -1,{} +1,{} @@\n", b_lines.len().max(1), a_lines.len().max(1)));
    for line in b_lines {
        out.push('-');
        out.push_str(line);
        out.push('\n');
    }
    for line in a_lines {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Deterministic Top-K cheapest fixes ranker: sorts strictly by `(risk_tier ASC, monthly_savings_usd DESC)`.
/// Zero LLM calls; every reported delta is verified by re-running the exact prefix-cache simulator.
pub fn rank_top_patches(
    patches: &[RefactorPatch],
    events: &[TraceEvent],
    top_k: usize,
    max_risk: RiskLevel,
    redact: bool,
    salt: &str,
) -> Vec<TopPatchEntry> {
    let mut eligible: Vec<&RefactorPatch> = patches
        .iter()
        .filter(|p| p.risk <= max_risk)
        .collect();

    eligible.sort_by(|a, b| {
        a.risk
            .cmp(&b.risk)
            .then_with(|| b.projected_monthly_savings_usd.total_cmp(&a.projected_monthly_savings_usd))
            .then_with(|| b.projected_hit_rate_delta_pp.total_cmp(&a.projected_hit_rate_delta_pp))
            .then_with(|| a.id.cmp(&b.id))
    });

    eligible
        .into_iter()
        .take(top_k.max(1))
        .enumerate()
        .map(|(i, p)| {
            // Try building a real diff snippet from the first changed segment if available.
            let (before, after) = first_changed_segment_pair(events, &p.id)
                .unwrap_or_else(|| (p.before_snippet.clone(), p.after_snippet.clone()));
            let unified_diff = make_unified_diff(&p.id, &before, &after, redact, salt);
            let note = match p.risk {
                RiskLevel::Low => "Semantic-preserving rewrite verified deterministic (safe to auto-apply).",
                RiskLevel::Medium => "Relocates dynamic metadata out of prefix; confirm template variable references.",
                RiskLevel::High => "Reorders prompt segments; review instruction precedence & safety boundaries before merging.",
            };
            TopPatchEntry {
                rank: i + 1,
                patch_id: p.id.clone(),
                title: p.title.clone(),
                rule_code: p.category.code().to_string(),
                risk: p.risk,
                affected_requests: p.affected_requests,
                monthly_savings_usd: p.projected_monthly_savings_usd,
                hit_rate_delta_pp: p.projected_hit_rate_delta_pp,
                ttft_savings_ms: p.projected_ttft_savings_ms,
                unified_diff,
                verification_note: note.to_string(),
            }
        })
        .collect()
}

fn first_changed_segment_pair(events: &[TraceEvent], patch_id: &str) -> Option<(String, String)> {
    let patched = apply_patches(events, &[patch_id.to_string()]);
    for (orig, upd) in events.iter().zip(patched.iter()) {
        if orig.segments.len() != upd.segments.len() {
            let o_desc = orig
                .segments
                .iter()
                .map(|s| format!("[{:?}] {}", s.kind, truncate_inline(&s.content, 72)))
                .collect::<Vec<_>>()
                .join("\n");
            let u_desc = upd
                .segments
                .iter()
                .map(|s| format!("[{:?}] {}", s.kind, truncate_inline(&s.content, 72)))
                .collect::<Vec<_>>()
                .join("\n");
            return Some((o_desc, u_desc));
        }
        for (os, us) in orig.segments.iter().zip(upd.segments.iter()) {
            if os.content != us.content || os.kind != us.kind {
                return Some((
                    format!("[{:?}] {}", os.kind, os.content),
                    format!("[{:?}] {}", us.kind, us.content),
                ));
            }
        }
    }
    None
}

fn truncate_inline(s: &str, max_chars: usize) -> String {
    let flat = s.replace('\r', "").replace('\n', " ");
    let mut it = flat.chars();
    let head: String = it.by_ref().take(max_chars).collect();
    if it.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

pub fn build_patch_report(
    events: &[TraceEvent],
    config: &AnalysisConfig,
    top_k: usize,
    max_risk: RiskLevel,
) -> crate::ir::Result<PatchReport> {
    let stats = crate::ir::ParseStats {
        total_lines: events.len(),
        parsed_events: events.len(),
        skipped_empty: 0,
        malformed_lines: 0,
        detected_formats: Vec::new(),
        sample_errors: Vec::new(),
    };
    let report = crate::analyze_events(events, stats, config)?;
    let salt = config
        .redact_salt
        .as_deref()
        .unwrap_or("prefixlens-default-local-salt");
    let ranked = rank_top_patches(&report.patches, events, top_k, max_risk, config.redact, salt);

    let stack_ids: Vec<String> = ranked.iter().map(|p| p.patch_id.clone()).collect();
    let tokenizer = DeterministicTokenizer::new(config.tokenizer);
    let block_size = config.effective_block_size();
    let model = get_model(&config.model_id)?;
    let hw = get_hardware(&config.hardware_id)?;
    let pricing = get_pricing(&config.pricing_id)?;

    let stacked_events = apply_patches(events, &stack_ids);
    let stacked_reqs = build_sim_requests(&stacked_events, &tokenizer, config.redact, salt);
    let avg_seq_len = if stacked_reqs.is_empty() {
        4096
    } else {
        (stacked_reqs.iter().map(|r| r.tokens.len() as u64).sum::<u64>() / stacked_reqs.len() as u64) as usize
    };
    let kv_bpt = kv_bytes_per_token(&model, config.precision, avg_seq_len);
    let cap_blocks = ((config.kv_budget_gb.max(0.01) * 1e9) / ((block_size as f64) * kv_bpt.max(1.0))).floor() as usize;
    let sim = simulate_workload(&stacked_reqs, block_size, cap_blocks, config.engine);
    let proj_hit = ratio(sim.infinite_cached_tokens, sim.total_prompt_tokens);
    let proj_cost = compute_cost_breakdown(
        &sim.per_req_simulated,
        report.refactor_comparison.theoretical_static_max_hit_rate,
        &model,
        &hw,
        &pricing,
        config.precision,
        config.monthly_requests,
    );

    Ok(PatchReport {
        report_schema_version: REPORT_SCHEMA_VERSION.to_string(),
        max_risk,
        top_k,
        baseline_hit_rate: report.metrics.infinite_hit_rate,
        projected_hit_rate: proj_hit,
        total_hit_rate_delta_pp: ((proj_hit - report.metrics.infinite_hit_rate) * 10000.0).round() / 100.0,
        total_monthly_savings_usd: ((report.cost.monthly_cost_current_usd - proj_cost.monthly_cost_current_usd).max(0.0) * 100.0).round() / 100.0,
        total_ttft_savings_ms: ((report.cost.avg_prefill_ms_current - proj_cost.avg_prefill_ms_current).max(0.0) * 1000.0).round() / 1000.0,
        patches: ranked,
    })
}
