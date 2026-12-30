use crate::ir::{
    CacheArch, CostBreakdown, HardwarePreset, KvPrecision, ModelPreset, PricingMode, PricingPreset,
    ProvenanceTag,
};

/// Exact per-token KV cache memory in bytes derived from model `config.json` dimensions.
pub fn kv_bytes_per_token(model: &ModelPreset, precision: KvPrecision, avg_seq_len: usize) -> f64 {
    let elem = precision.bytes_per_element();
    match model.cache_arch {
        CacheArch::Mha | CacheArch::Gqa => {
            2.0 * (model.num_hidden_layers as f64)
                * (model.num_key_value_heads as f64)
                * (model.head_dim as f64)
                * elem
        }
        CacheArch::Mla => {
            let latent = model.kv_lora_rank.unwrap_or(512) + model.qk_rope_head_dim.unwrap_or(64);
            (model.num_hidden_layers as f64) * (latent as f64) * elem
        }
        CacheArch::SlidingWindow => {
            let window = model.sliding_window.unwrap_or(4096) as f64;
            let raw = 2.0
                * (model.num_hidden_layers as f64)
                * (model.num_key_value_heads as f64)
                * (model.head_dim as f64)
                * elem;
            if (avg_seq_len as f64) > window && avg_seq_len > 0 {
                raw * (window / (avg_seq_len as f64))
            } else {
                raw
            }
        }
        CacheArch::HybridSsm => {
            2.0 * (model.attention_layers as f64)
                * (model.num_key_value_heads as f64)
                * (model.head_dim as f64)
                * elem
        }
    }
}

/// First-order analytical prefill latency model (in ms) for a single request.
/// Explicitly separates:
/// 1) Projection/MLP FLOPs (linear in `uncached_tokens`)
/// 2) Self-attention over uncached suffix (`uncached^2`)
/// 3) Cross-attention from uncached suffix to cached prefix (`2 * uncached * cached`)
/// 4) HBM read overhead of cached KV bytes
pub fn estimate_prefill_ms(
    cached_tokens: u64,
    uncached_tokens: u64,
    model: &ModelPreset,
    hw: &HardwarePreset,
    precision: KvPrecision,
    target_mfu: f64,
) -> (f64, f64) {
    let mfu = target_mfu.clamp(0.10, 0.85);
    let peak_tflops = match precision {
        KvPrecision::Fp8 | KvPrecision::Int8 | KvPrecision::Int4 if hw.supports_fp8 => {
            hw.fp8_dense_tflops
        }
        _ => hw.bf16_dense_tflops,
    };
    let eff_flops_per_sec = peak_tflops * 1e12 * mfu;

    let n_new = uncached_tokens as f64;
    let n_cached = cached_tokens as f64;
    let active_params = model.active_params_billions * 1e9;

    // 2 * P flops/token for linear/MLP projections (prefill)
    let linear_flops = 2.0 * active_params * n_new;

    // Attention FLOPs (QK^T + AV across attention layers):
    // 4 * layers * d_model * (uncached^2 / 2 + uncached * cached)
    let attn_layers = if matches!(model.cache_arch, CacheArch::HybridSsm) {
        model.attention_layers as f64
    } else {
        model.num_hidden_layers as f64
    };
    let d_attn = (model.num_attention_heads * model.head_dim) as f64;
    let attn_flops = 4.0 * attn_layers * d_attn * (0.5 * n_new * n_new + n_new * n_cached);

    let compute_ms = ((linear_flops + attn_flops) / eff_flops_per_sec) * 1000.0;

    // HBM read of cached KV + model weights (amortized lower bound per prefill batch assumed = 1x weights read factor 0.15)
    let kv_bpt = kv_bytes_per_token(model, precision, (cached_tokens + uncached_tokens) as usize);
    let kv_read_bytes = n_cached * kv_bpt;
    let hbm_bw_bytes_per_sec = hw.hbm_bw_tbps * 1e12 * 0.70;
    let hbm_kv_ms = (kv_read_bytes / hbm_bw_bytes_per_sec) * 1000.0;

    (compute_ms + hbm_kv_ms, hbm_kv_ms)
}

pub fn compute_cost_breakdown(
    per_req_tokens: &[(u64, u64)], // (cached, uncached)
    theoretical_max_hit_rate: f64,
    model: &ModelPreset,
    hw: &HardwarePreset,
    pricing: &PricingPreset,
    precision: KvPrecision,
    monthly_requests_override: Option<f64>,
) -> CostBreakdown {
    let n = per_req_tokens.len().max(1);
    let monthly_reqs = monthly_requests_override.unwrap_or(1_000_000.0).max(1.0);
    let target_mfu = if pricing.target_mfu > 0.0 {
        pricing.target_mfu
    } else {
        0.45
    };

    let mut cur_ms_list = Vec::with_capacity(n);
    let mut sum_no_cache_ms = 0.0;
    let mut sum_cur_ms = 0.0;
    let mut sum_hbm_kv_ms = 0.0;
    let mut total_tokens = 0u64;
    let mut total_cached = 0u64;
    let mut total_uncached = 0u64;
    let mut total_no_cache_flops = 0.0;
    let mut total_skipped_flops = 0.0;

    for &(cached, uncached) in per_req_tokens {
        let total = cached + uncached;
        total_tokens += total;
        total_cached += cached;
        total_uncached += uncached;

        let (no_cache_ms, _) = estimate_prefill_ms(0, total, model, hw, precision, target_mfu);
        let (cur_ms, kv_ms) = estimate_prefill_ms(cached, uncached, model, hw, precision, target_mfu);

        sum_no_cache_ms += no_cache_ms;
        sum_cur_ms += cur_ms;
        sum_hbm_kv_ms += kv_ms;
        cur_ms_list.push(cur_ms);

        total_no_cache_flops += total as f64;
        total_skipped_flops += cached as f64;
    }

    cur_ms_list.sort_by(|a, b| a.total_cmp(b));
    let p95_idx = (((cur_ms_list.len() as f64) * 0.95).ceil() as usize).saturating_sub(1);
    let p95_ms = cur_ms_list
        .get(p95_idx.min(cur_ms_list.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0.0);

    let avg_no_cache_ms = sum_no_cache_ms / n as f64;
    let avg_cur_ms = sum_cur_ms / n as f64;
    let avg_hbm_kv_ms = sum_hbm_kv_ms / n as f64;
    let avg_savings_ms = (avg_no_cache_ms - avg_cur_ms).max(0.0);

    // GPU-hours for prefill compute over monthly_reqs
    let monthly_gpu_hours_cur = (avg_cur_ms / 1000.0 / 3600.0) * monthly_reqs;
    let monthly_gpu_hours_no_cache = (avg_no_cache_ms / 1000.0 / 3600.0) * monthly_reqs;
    let gpu_rate = if pricing.gpu_hourly_usd > 0.0 {
        pricing.gpu_hourly_usd
    } else {
        hw.default_hourly_usd
    };
    let monthly_gpu_cost_cur = monthly_gpu_hours_cur * gpu_rate;
    let monthly_gpu_cost_no_cache = monthly_gpu_hours_no_cache * gpu_rate;

    // API pricing lens (uses selected pricing rates if API mode, else editable example fallback)
    let (uncached_rate, cached_rate) = if pricing.mode == PricingMode::Api {
        (pricing.api_uncached_per_1m_usd, pricing.api_cached_per_1m_usd)
    } else {
        (2.50, 0.25)
    };
    let scale = monthly_reqs / (n as f64);
    let monthly_api_cost_cur =
        ((total_uncached as f64 * scale) / 1e6) * uncached_rate
            + ((total_cached as f64 * scale) / 1e6) * cached_rate;
    let monthly_api_cost_no_cache = ((total_tokens as f64 * scale) / 1e6) * uncached_rate;

    // Theoretical waste = cost delta vs achieving theoretical_max_hit_rate
    let cur_hit_rate = if total_tokens > 0 {
        total_cached as f64 / total_tokens as f64
    } else {
        0.0
    };
    let extra_cacheable_tokens =
        ((theoretical_max_hit_rate - cur_hit_rate).max(0.0)) * (total_tokens as f64);
    let monthly_waste_usd = if pricing.mode == PricingMode::Api {
        (extra_cacheable_tokens * scale / 1e6) * (uncached_rate - cached_rate).max(0.0)
    } else {
        let extra_ratio = (theoretical_max_hit_rate - cur_hit_rate).max(0.0);
        // Scale relative to no-cache prefill hours as conservative first-order waste estimate
        monthly_gpu_cost_no_cache * extra_ratio
    };

    let (monthly_cost_current_usd, monthly_cost_no_cache_usd) = match pricing.mode {
        PricingMode::SelfHosted => (monthly_gpu_cost_cur, monthly_gpu_cost_no_cache),
        PricingMode::Api => (monthly_api_cost_cur, monthly_api_cost_no_cache),
    };

    let mut notes = vec![
        "Analytical first-order prefill model (excludes queueing, decode, TP all-reduce, and kernel launch overhead).".to_string(),
        format!(
            "Monthly basis: {:.0} requests ({} pricing profile: {}).",
            monthly_reqs,
            match pricing.mode {
                PricingMode::SelfHosted => "self-hosted GPU",
                PricingMode::Api => "API cached-input",
            },
            pricing.id
        ),
    ];
    if matches!(precision, KvPrecision::Fp8 | KvPrecision::Int8 | KvPrecision::Int4) && !hw.supports_fp8 {
        notes.push(format!(
            "{} lacks native FP8 Tensor Cores; compute latency falls back to BF16 peak TFLOPS while KV memory still shrinks.",
            hw.display_name
        ));
    }

    CostBreakdown {
        provenance: ProvenanceTag::Estimated,
        hardware_id: hw.id.clone(),
        pricing_id: pricing.id.clone(),
        pricing_mode: pricing.mode,
        monthly_requests_basis: monthly_reqs,
        avg_prefill_ms_no_cache: round3(avg_no_cache_ms),
        avg_prefill_ms_current: round3(avg_cur_ms),
        p95_prefill_ms_current: round3(p95_ms),
        avg_ttft_savings_vs_no_cache_ms: round3(avg_savings_ms),
        prefix_flops_skipped_pct: if total_no_cache_flops > 0.0 {
            round2((total_skipped_flops / total_no_cache_flops) * 100.0)
        } else {
            0.0
        },
        hbm_kv_read_overhead_ms: round3(avg_hbm_kv_ms),
        monthly_gpu_hours_current: round2(monthly_gpu_hours_cur),
        monthly_gpu_hours_no_cache: round2(monthly_gpu_hours_no_cache),
        monthly_cost_current_usd: round2(monthly_cost_current_usd),
        monthly_cost_no_cache_usd: round2(monthly_cost_no_cache_usd),
        monthly_api_cost_current_usd: round2(monthly_api_cost_cur),
        monthly_api_cost_no_cache_usd: round2(monthly_api_cost_no_cache),
        monthly_waste_vs_theoretical_usd: round2(monthly_waste_usd),
        notes,
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
