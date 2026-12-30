pub mod breakers;
pub mod calibrate;
pub mod cliffs;
pub mod cost;
pub mod diff;
pub mod formats;
pub mod html;
pub mod ir;
pub mod linter;
pub mod parity;
pub mod parser;
pub mod patcher;
pub mod presets;
pub mod radix;
pub mod redact;
pub mod refactor;
pub mod samples;
pub mod simulator;
pub mod tokenizer;

use crate::breakers::detect_breakers;
use crate::cliffs::detect_trajectory_cliffs;
use crate::cost::{compute_cost_breakdown, kv_bytes_per_token};
use crate::ir::{
    AnalysisConfig, AnalysisReport, MetricSummary, ParseStats, ProvenanceTag, RedactedBundle,
    RefactorComparison, Result, RiskLevel, TraceEvent, IR_VERSION, REPORT_SCHEMA_VERSION,
};
use crate::parity::build_parity_report;
use crate::parser::parse_str;
use crate::patcher::rank_top_patches;
use crate::presets::{get_hardware, get_model, get_pricing};
use crate::radix::RadixTree;
use crate::redact::{hash_token_id, safe_preview, salt_fingerprint};
use crate::refactor::{apply_patches, build_patch_catalog, candidate_patch_ids};
use crate::simulator::{
    ratio, simulate_routing, simulate_workload, sweep_miss_ratio_curve, SimRequest,
};
use crate::tokenizer::DeterministicTokenizer;
use std::collections::HashMap;

pub fn analyze_jsonl(input: &str, config: &AnalysisConfig) -> Result<AnalysisReport> {
    let parsed = parse_str(input);
    analyze_events(&parsed.events, parsed.stats, config)
}

pub fn analyze_events(
    events: &[TraceEvent],
    parse_stats: ParseStats,
    config: &AnalysisConfig,
) -> Result<AnalysisReport> {
    let model = get_model(&config.model_id)?;
    let hardware = get_hardware(&config.hardware_id)?;
    let pricing = get_pricing(&config.pricing_id)?;
    let tokenizer = DeterministicTokenizer::new(config.tokenizer);
    let block_size = config.effective_block_size();

    let salt = config
        .redact_salt
        .clone()
        .unwrap_or_else(|| "prefixlens-default-local-salt".to_string());
    let salt_fp = if config.redact {
        Some(salt_fingerprint(&salt))
    } else {
        None
    };

    // Active refactor preview applies user-selected patches, or compares against baseline cleanly.
    let active_ids: Vec<String> = config.apply_patch_ids.clone();
    let baseline_sim_reqs = build_sim_requests(events, &tokenizer, config.redact, &salt);

    // Average sequence length for SWA models
    let total_tok_prelim: u64 = baseline_sim_reqs
        .iter()
        .map(|r| r.tokens.len() as u64)
        .sum();
    let avg_seq_len = if baseline_sim_reqs.is_empty() {
        4096
    } else {
        (total_tok_prelim / baseline_sim_reqs.len() as u64) as usize
    };
    let kv_bpt = kv_bytes_per_token(&model, config.precision, avg_seq_len);
    let bytes_per_block = (block_size as f64) * kv_bpt.max(1.0);
    let cap_blocks = ((config.kv_budget_gb.max(0.01) * 1e9) / bytes_per_block).floor() as usize;
    let cap_tokens = cap_blocks * block_size;

    let sim = simulate_workload(&baseline_sim_reqs, block_size, cap_blocks, config.engine);
    let inf_hit = ratio(sim.infinite_cached_tokens, sim.total_prompt_tokens);
    let sim_hit = ratio(sim.simulated_cached_tokens, sim.total_prompt_tokens);

    // Build radix tree on baseline tokens
    let mut tree = RadixTree::new();
    let mut tok_lens: Vec<usize> = Vec::with_capacity(events.len());
    for (ev, req) in events.iter().zip(baseline_sim_reqs.iter()) {
        tok_lens.push(req.tokens.len());
        let joined = ev
            .segments
            .iter()
            .map(|s| s.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let pieces = tokenizer.tokenize_with_text(&joined);
        tree.insert(&req.tokens, &|offset, edge_len| {
            let take = edge_len.min(12);
            let s = if offset < pieces.len() {
                pieces[offset..(offset + take).min(pieces.len())]
                    .iter()
                    .map(|(_, t)| t.as_str())
                    .collect::<String>()
            } else {
                String::new()
            };
            safe_preview(&s, 48, config.redact, &salt)
        });
    }

    tok_lens.sort_unstable();
    let p95_idx = (((tok_lens.len() as f64) * 0.95).ceil() as usize).saturating_sub(1);
    let p95_prompt_tokens = tok_lens
        .get(p95_idx.min(tok_lens.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0);
    let avg_prompt_tokens = if events.is_empty() {
        0.0
    } else {
        (sim.total_prompt_tokens as f64 / events.len() as f64 * 10.0).round() / 10.0
    };

    // Compute theoretical static-prefix-first max by applying all safe refactors
    let all_patch_ids: Vec<String> = candidate_patch_ids()
        .iter()
        .map(|s| s.to_string())
        .collect();
    let all_refactored_events = apply_patches(events, &all_patch_ids);
    let all_ref_reqs = build_sim_requests(&all_refactored_events, &tokenizer, config.redact, &salt);
    let all_ref_sim = simulate_workload(&all_ref_reqs, block_size, cap_blocks, config.engine);
    let theoretical_static_max =
        ratio(all_ref_sim.infinite_cached_tokens, all_ref_sim.total_prompt_tokens).max(inf_hit);

    let mut cost = compute_cost_breakdown(
        &sim.per_req_simulated,
        theoretical_static_max,
        &model,
        &hardware,
        &pricing,
        config.precision,
        config.monthly_requests,
    );
    let all_ref_cost = compute_cost_breakdown(
        &all_ref_sim.per_req_simulated,
        theoretical_static_max,
        &model,
        &hardware,
        &pricing,
        config.precision,
        config.monthly_requests,
    );
    // Align waste vs. static max to the exact same prefill/HBM cost model as refactor savings
    // so refactor savings never exceed theoretical static-max waste (quadratic attention + HBM KV parity).
    cost.monthly_waste_vs_theoretical_usd =
        round2((cost.monthly_cost_current_usd - all_ref_cost.monthly_cost_current_usd).max(0.0));

    let (breakers, bpe_warnings) = detect_breakers(
        events,
        &tokenizer,
        cost.monthly_waste_vs_theoretical_usd,
        config.redact,
        &salt,
    );

    // Annotate hot split nodes in radix tree with top breaker category if available
    if let Some(top_b) = breakers.first() {
        let hot = tree.hot_split_nodes(2);
        for (nid, _) in hot.into_iter().take(4) {
            tree.annotate_breaker(nid, top_b.category);
        }
    }

    // Build refactor patches & compute individual delta if toggled one-by-one!
    let mut patches = build_patch_catalog(events, &active_ids, config.redact, &salt);
    for patch in &mut patches {
        let p_events = apply_patches(events, &[patch.id.clone()]);
        let p_reqs = build_sim_requests(&p_events, &tokenizer, config.redact, &salt);
        let p_sim = simulate_workload(&p_reqs, block_size, cap_blocks, config.engine);
        let p_hit = ratio(p_sim.infinite_cached_tokens, p_sim.total_prompt_tokens);
        let p_cost = compute_cost_breakdown(
            &p_sim.per_req_simulated,
            theoretical_static_max,
            &model,
            &hardware,
            &pricing,
            config.precision,
            config.monthly_requests,
        );
        patch.projected_hit_rate_delta_pp = round2((p_hit - inf_hit) * 100.0);
        patch.projected_monthly_savings_usd =
            round2((cost.monthly_cost_current_usd - p_cost.monthly_cost_current_usd).max(0.0));
        patch.projected_ttft_savings_ms =
            round3((cost.avg_prefill_ms_current - p_cost.avg_prefill_ms_current).max(0.0));
    }

    // Compute combined RefactorComparison (if user selected specific patches, measure those; else measure all recommended)
    let eval_ids = if active_ids.is_empty() {
        all_patch_ids.clone()
    } else {
        active_ids.clone()
    };
    let ref_events = apply_patches(events, &eval_ids);
    let ref_reqs = build_sim_requests(&ref_events, &tokenizer, config.redact, &salt);
    let ref_sim = simulate_workload(&ref_reqs, block_size, cap_blocks, config.engine);
    let ref_hit = ratio(ref_sim.infinite_cached_tokens, ref_sim.total_prompt_tokens);
    let ref_sim_hit = ratio(ref_sim.simulated_cached_tokens, ref_sim.total_prompt_tokens);
    let ref_cost = compute_cost_breakdown(
        &ref_sim.per_req_simulated,
        theoretical_static_max,
        &model,
        &hardware,
        &pricing,
        config.precision,
        config.monthly_requests,
    );

    let refactor_comparison = RefactorComparison {
        baseline_hit_rate: inf_hit,
        refactored_hit_rate: ref_hit,
        hit_rate_delta_pp: round2((ref_hit - inf_hit) * 100.0),
        baseline_simulated_hit_rate: sim_hit,
        refactored_simulated_hit_rate: ref_sim_hit,
        baseline_ttft_ms: cost.avg_prefill_ms_current,
        refactored_ttft_ms: ref_cost.avg_prefill_ms_current,
        ttft_delta_ms: round3(ref_cost.avg_prefill_ms_current - cost.avg_prefill_ms_current),
        baseline_monthly_cost_usd: cost.monthly_cost_current_usd,
        refactored_monthly_cost_usd: ref_cost.monthly_cost_current_usd,
        monthly_savings_usd: round2(
            (cost.monthly_cost_current_usd - ref_cost.monthly_cost_current_usd).max(0.0),
        ),
        applied_patch_ids: active_ids,
        theoretical_static_max_hit_rate: theoretical_static_max,
    };

    let miss_ratio_curve = sweep_miss_ratio_curve(
        &baseline_sim_reqs,
        block_size,
        kv_bpt,
        config.kv_budget_gb,
        sim.unique_blocks,
        config.engine,
    );
    let routing_comparison =
        simulate_routing(&baseline_sim_reqs, block_size, cap_blocks, config.replicas);

    let total_unique_kv_gb =
        round3((sim.unique_blocks as f64 * (block_size as f64) * kv_bpt) / 1e9);
    let wasted_kv_gb_per_pass =
        round3((sim.simulated_uncached_tokens as f64 * kv_bpt) / 1e9);

    let mut warnings = Vec::new();
    if parse_stats.malformed_lines > 0 {
        warnings.push(format!(
            "Skipped {} malformed line(s) during streaming parse.",
            parse_stats.malformed_lines
        ));
    }
    if events.iter().any(|e| e.external_token_ids.is_some()) {
        warnings.push(
            "External token IDs detected (e.g. HF/tiktoken Python bridge). Refactor previews re-tokenize with pure-Rust deterministic subword mode.".to_string(),
        );
    }

    let radix_tree = tree.to_summary(config.max_tree_nodes.unwrap_or(120), config.redact, &salt);
    let parity_report = Some(build_parity_report(
        events,
        &baseline_sim_reqs,
        &tokenizer,
        block_size,
        config.redact,
        &salt,
    ));
    let trajectory_cliffs = detect_trajectory_cliffs(events, &baseline_sim_reqs, &sim.per_req_simulated);
    let top_patches = rank_top_patches(&patches, events, 3, RiskLevel::High, config.redact, &salt);

    Ok(AnalysisReport {
        report_schema_version: REPORT_SCHEMA_VERSION.to_string(),
        ir_version: IR_VERSION.to_string(),
        redacted: config.redact,
        redaction_salt_fingerprint: salt_fp,
        config: config.clone(),
        model,
        hardware,
        pricing,
        parse_stats,
        metrics: MetricSummary {
            total_requests: events.len(),
            total_prompt_tokens: sim.total_prompt_tokens,
            infinite_cached_tokens: sim.infinite_cached_tokens,
            infinite_uncached_tokens: sim.infinite_uncached_tokens,
            partial_tail_uncached_tokens: sim.partial_tail_uncached_tokens,
            infinite_hit_rate: inf_hit,
            infinite_hit_rate_provenance: ProvenanceTag::Exact,
            simulated_cached_tokens: sim.simulated_cached_tokens,
            simulated_uncached_tokens: sim.simulated_uncached_tokens,
            structural_miss_tokens: sim.structural_miss_tokens,
            eviction_miss_tokens: sim.eviction_miss_tokens,
            simulated_hit_rate: sim_hit,
            simulated_hit_rate_provenance: ProvenanceTag::Simulated,
            kv_bytes_per_token: kv_bpt,
            kv_bytes_per_token_provenance: ProvenanceTag::Exact,
            pool_capacity_blocks: cap_blocks,
            pool_capacity_tokens: cap_tokens,
            total_unique_kv_gb,
            wasted_kv_gb_per_pass,
            avg_prompt_tokens,
            p95_prompt_tokens,
            tokenizer_mode: config.tokenizer,
            tokenizer_label: if events.iter().any(|e| e.external_token_ids.is_some()) {
                "external_token_ids (HF/tiktoken bridge)".to_string()
            } else if cfg!(target_arch = "wasm32") {
                "approximate_wasm (deterministic subword)".to_string()
            } else {
                tokenizer.label().to_string()
            },
        },
        cost,
        breakers,
        bpe_warnings,
        patches,
        refactor_comparison,
        radix_tree,
        turn_decay: sim.turn_decay,
        miss_ratio_curve,
        reuse_distance_histogram: sim.reuse_distance_histogram,
        routing_comparison,
        warnings,
        parity_report,
        trajectory_cliffs,
        top_patches,
    })
}

pub fn build_redacted_bundle(report: &AnalysisReport) -> RedactedBundle {
    let fp = report
        .redaction_salt_fingerprint
        .clone()
        .unwrap_or_else(|| salt_fingerprint("prefixlens-default-local-salt"));
    RedactedBundle {
        bundle_schema_version: REPORT_SCHEMA_VERSION.to_string(),
        salt_fingerprint: fp,
        note: "All raw prompt text stripped; topology and token identities HMAC-SHA256 salted. Safe for offline review.".to_string(),
        report: report.clone(),
    }
}

pub(crate) fn build_sim_requests(
    events: &[TraceEvent],
    tokenizer: &DeterministicTokenizer,
    redact: bool,
    salt: &str,
) -> Vec<SimRequest> {
    let mut session_turn_counters: HashMap<String, usize> = HashMap::new();
    events
        .iter()
        .enumerate()
        .map(|(i, ev)| {
            let mut tokens = if let Some(ext) = &ev.external_token_ids {
                ext.clone()
            } else {
                let joined = ev
                    .segments
                    .iter()
                    .map(|s| s.content.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                tokenizer.tokenize(&joined)
            };
            if redact {
                for t in &mut tokens {
                    *t = hash_token_id(salt, *t);
                }
            }
            let session_key = ev
                .session_id
                .clone()
                .unwrap_or_else(|| ev.request_id.clone());
            let inferred_turn = session_turn_counters.entry(session_key.clone()).or_insert(0);
            let turn_index = ev.turn_index.unwrap_or(*inferred_turn);
            *inferred_turn += 1;

            SimRequest {
                request_id: ev.request_id.clone(),
                timestamp_ms: ev.timestamp_ms.unwrap_or((i as u64) * 100),
                session_key,
                turn_index,
                tokens,
            }
        })
        .collect()
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
