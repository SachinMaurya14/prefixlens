use crate::ir::{
    AnalysisReport, CalibrationReport, CalibrationStatus, EngineKind, PrefixLensError,
    ProvenanceTag, Result, TtftBucketComparison, REPORT_SCHEMA_VERSION,
};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct ParsedObservedMetrics {
    pub hits_total: Option<f64>,
    pub queries_total: Option<f64>,
    pub hit_rate_gauges: Vec<f64>,
    pub ttft_buckets: Vec<(Option<f64>, f64)>, // (le_seconds or None for +Inf, cumulative_count)
    pub source_format: String,
}

/// Parses either Prometheus text exposition format or a JSON metrics snapshot.
pub fn parse_metrics(input: &str) -> Result<ParsedObservedMetrics> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(PrefixLensError::InvalidInput("metrics file is empty".to_string()));
    }
    if trimmed.starts_with('{') {
        parse_metrics_json(trimmed)
    } else {
        parse_metrics_prometheus(trimmed)
    }
}

fn parse_metrics_json(input: &str) -> Result<ParsedObservedMetrics> {
    let val: Value = serde_json::from_str(input)?;
    let obj = val
        .as_object()
        .ok_or_else(|| PrefixLensError::InvalidInput("metrics JSON must be an object".to_string()))?;

    let mut out = ParsedObservedMetrics {
        source_format: "json_snapshot".to_string(),
        ..Default::default()
    };

    let get_num = |keys: &[&str]| -> Option<f64> {
        for k in keys {
            if let Some(v) = obj.get(*k).and_then(|x| x.as_f64()) {
                return Some(v);
            }
        }
        None
    };

    out.hits_total = get_num(&[
        "vllm:prefix_cache_hits_total",
        "sglang:prefix_cache_hits_total",
        "trtllm:prefix_cache_hits_total",
        "prefix_cache_hits_total",
        "hits_total",
    ]);
    out.queries_total = get_num(&[
        "vllm:prefix_cache_queries_total",
        "sglang:prefix_cache_queries_total",
        "trtllm:prefix_cache_queries_total",
        "prefix_cache_queries_total",
        "queries_total",
    ]);
    if let Some(rate) = get_num(&[
        "vllm:gpu_prefix_cache_hit_rate",
        "sglang:cache_hit_rate",
        "trtllm:kv_cache_hit_rate",
        "observed_hit_rate",
        "hit_rate",
    ]) {
        out.hit_rate_gauges.push(rate);
    }

    if let Some(arr) = obj.get("ttft_buckets_seconds").and_then(|v| v.as_array()) {
        for item in arr {
            let le = match item.get("le") {
                Some(Value::Number(n)) => n.as_f64(),
                Some(Value::String(s)) if s == "+Inf" || s.eq_ignore_ascii_case("inf") => None,
                Some(Value::String(s)) => s.parse::<f64>().ok(),
                _ => continue,
            };
            if let Some(cum) = item.get("cumulative").and_then(|c| c.as_f64()) {
                out.ttft_buckets.push((le, cum));
            }
        }
    }

    if out.hits_total.is_none() && out.hit_rate_gauges.is_empty() {
        return Err(PrefixLensError::InvalidInput(
            "no supported prefix-cache hit-rate or hits/queries metrics found in JSON".to_string(),
        ));
    }
    Ok(out)
}

fn parse_metrics_prometheus(input: &str) -> Result<ParsedObservedMetrics> {
    let mut hits_sum = 0.0f64;
    let mut hits_seen = false;
    let mut queries_sum = 0.0f64;
    let mut queries_seen = false;
    let mut hit_rate_gauges = Vec::new();
    let mut buckets: BTreeMap<String, (Option<f64>, f64)> = BTreeMap::new();

    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (metric_and_labels, value_str) = match split_prom_line(trimmed) {
            Some(p) => p,
            None => continue,
        };
        let value: f64 = match value_str.parse::<f64>() {
            Ok(v) if v.is_finite() => v,
            _ => continue,
        };

        let (name, labels) = match metric_and_labels.find('{') {
            Some(idx) => (&metric_and_labels[..idx], &metric_and_labels[idx + 1..]),
            None => (metric_and_labels, ""),
        };
        let clean_name = name.trim();

        match clean_name {
            "vllm:prefix_cache_hits_total"
            | "sglang:prefix_cache_hits_total"
            | "trtllm:prefix_cache_hits_total"
            | "prefix_cache_hits_total"
            | "vllm:gpu_prefix_cache_hits_total" => {
                hits_sum += value;
                hits_seen = true;
            }
            "vllm:prefix_cache_queries_total"
            | "sglang:prefix_cache_queries_total"
            | "trtllm:prefix_cache_queries_total"
            | "prefix_cache_queries_total"
            | "vllm:gpu_prefix_cache_queries_total" => {
                queries_sum += value;
                queries_seen = true;
            }
            "vllm:gpu_prefix_cache_hit_rate"
            | "vllm:prefix_cache_hit_rate"
            | "sglang:cache_hit_rate"
            | "trtllm:kv_cache_hit_rate"
            | "prefix_cache_hit_rate" => {
                // Normalize percentage values (> 1.0) only if clearly in 0..=100
                let normalized = if value > 1.0 && value <= 100.0 {
                    value / 100.0
                } else {
                    value
                };
                hit_rate_gauges.push(normalized);
            }
            "vllm:time_to_first_token_seconds_bucket"
            | "sglang:time_to_first_token_seconds_bucket"
            | "trtllm:time_to_first_token_seconds_bucket"
            | "time_to_first_token_seconds_bucket" => {
                if let Some(le_raw) = extract_label(labels, "le") {
                    let le_opt = if le_raw == "+Inf" || le_raw.eq_ignore_ascii_case("inf") {
                        None
                    } else {
                        le_raw.parse::<f64>().ok()
                    };
                    let key = le_raw.to_string();
                    let entry = buckets.entry(key).or_insert((le_opt, 0.0));
                    entry.1 += value;
                }
            }
            _ => {}
        }
    }

    if !hits_seen && hit_rate_gauges.is_empty() {
        return Err(PrefixLensError::InvalidInput(
            "no supported prefix-cache metrics found in Prometheus text exposition".to_string(),
        ));
    }

    let mut ttft_buckets: Vec<(Option<f64>, f64)> = buckets.into_values().collect();
    ttft_buckets.sort_by(|a, b| match (a.0, b.0) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });

    Ok(ParsedObservedMetrics {
        hits_total: if hits_seen { Some(hits_sum) } else { None },
        queries_total: if queries_seen { Some(queries_sum) } else { None },
        hit_rate_gauges,
        ttft_buckets,
        source_format: "prometheus_text".to_string(),
    })
}

fn split_prom_line(line: &str) -> Option<(&str, &str)> {
    // Handle optional labels containing spaces inside quotes: split on last whitespace outside braces.
    let after_labels = line.rfind('}').map(|i| i + 1).unwrap_or(0);
    let tail = &line[after_labels..];
    let rel_ws = tail.find(char::is_whitespace)?;
    let metric_part = line[..after_labels + rel_ws].trim();
    let rest = tail[rel_ws..].trim();
    let val_str = rest.split_whitespace().next()?;
    Some((metric_part, val_str))
}

fn extract_label<'a>(labels: &'a str, target: &str) -> Option<&'a str> {
    let needle = format!("{target}=\"");
    let start = labels.find(&needle)? + needle.len();
    let rest = &labels[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn interpolate_quantile_ms(buckets: &[(Option<f64>, f64)], q: f64) -> Option<f64> {
    let total = buckets.last().map(|b| b.1).unwrap_or(0.0);
    if total <= 0.0 {
        return None;
    }
    let rank = q * total;
    let mut prev_le: f64 = 0.0;
    let mut prev_cum: f64 = 0.0;
    for &(le_opt, cum) in buckets {
        let Some(le) = le_opt else {
            return Some((prev_le * 1000.0 * 100.0).round() / 100.0);
        };
        if cum >= rank {
            let bucket_count = (cum - prev_cum).max(1e-9);
            let frac = ((rank - prev_cum) / bucket_count).clamp(0.0, 1.0);
            let secs = prev_le + frac * (le - prev_le);
            return Some((secs * 1000.0 * 100.0).round() / 100.0);
        }
        prev_le = le;
        prev_cum = cum;
    }
    Some((prev_le * 1000.0 * 100.0).round() / 100.0)
}

pub fn calibrate_report(
    report: &AnalysisReport,
    metrics_text: &str,
    engine: EngineKind,
    max_mae: f64,
    metrics_source: &str,
) -> Result<CalibrationReport> {
    let parsed = parse_metrics(metrics_text)?;
    let (observed_hit_rate, rate_source_note) = match (parsed.hits_total, parsed.queries_total) {
        (Some(hits), Some(queries)) if queries > 0.0 => (
            (hits / queries).clamp(0.0, 1.0),
            format!("Derived from counter ratio hits/queries ({hits:.0}/{queries:.0})."),
        ),
        _ if !parsed.hit_rate_gauges.is_empty() => {
            let avg = parsed.hit_rate_gauges.iter().sum::<f64>()
                / (parsed.hit_rate_gauges.len() as f64);
            (
                avg.clamp(0.0, 1.0),
                format!(
                    "Read from {} hit-rate gauge sample(s).",
                    parsed.hit_rate_gauges.len()
                ),
            )
        }
        _ => {
            return Err(PrefixLensError::InvalidInput(
                "prefix_cache_hits_total found without queries_total > 0 or hit_rate gauge"
                    .to_string(),
            ));
        }
    };

    let sim_hit = report.metrics.simulated_hit_rate;
    let mae = ((sim_hit - observed_hit_rate).abs() * 10_000.0).round() / 10_000.0;
    let bias = ((sim_hit - observed_hit_rate) * 10_000.0).round() / 10_000.0;
    let threshold = max_mae.max(0.0001);

    let status = if mae <= threshold {
        CalibrationStatus::Pass
    } else if mae <= threshold * 2.0 {
        CalibrationStatus::Warn
    } else {
        CalibrationStatus::Fail
    };

    let obs_total = parsed.ttft_buckets.last().map(|b| b.1).unwrap_or(0.0);
    let obs_p50 = interpolate_quantile_ms(&parsed.ttft_buckets, 0.50);
    let obs_p95 = interpolate_quantile_ms(&parsed.ttft_buckets, 0.95);

    // Compare simulated average/p95 prefill latency CDF approximation against observed buckets.
    let sim_avg_s = report.cost.avg_prefill_ms_current / 1000.0;
    let sim_p95_s = report.cost.p95_prefill_ms_current / 1000.0;
    let ttft_buckets: Vec<TtftBucketComparison> = parsed
        .ttft_buckets
        .iter()
        .map(|&(le_opt, cum)| {
            let obs_share = if obs_total > 0.0 {
                (cum / obs_total * 1000.0).round() / 1000.0
            } else {
                0.0
            };
            let sim_share = match le_opt {
                None => 1.0,
                Some(le) if le >= sim_p95_s => 0.95,
                Some(le) if le >= sim_avg_s => 0.50,
                Some(le) if sim_avg_s > 0.0 => ((le / sim_avg_s) * 0.50 * 1000.0).round() / 1000.0,
                Some(_) => 0.0,
            };
            TtftBucketComparison {
                le: match le_opt {
                    Some(v) => format!("{v}"),
                    None => "+Inf".to_string(),
                },
                observed_cumulative: cum,
                observed_share: obs_share,
                simulated_share: sim_share.min(1.0),
            }
        })
        .collect();

    let mut notes = vec![
        format!("Metrics format: {} ({metrics_source}).", parsed.source_format),
        rate_source_note,
        format!(
            "Bias = simulated - observed ({:+.4}); threshold max_mae = {:.4}.",
            bias, threshold
        ),
    ];
    if report
        .parity_report
        .as_ref()
        .is_some_and(|p| p.tokenizer_mode != crate::ir::ParityTokenizerMode::ExternalTokenIds)
    {
        notes.push(
            "For tightest parity against live engine counters, pass exact serving tokenizer IDs via Python attach_external_token_ids().".to_string(),
        );
    }

    Ok(CalibrationReport {
        report_schema_version: REPORT_SCHEMA_VERSION.to_string(),
        engine,
        metrics_source: metrics_source.to_string(),
        simulated_hit_rate: sim_hit,
        simulated_hit_rate_provenance: ProvenanceTag::Simulated,
        observed_hit_rate: (observed_hit_rate * 10_000.0).round() / 10_000.0,
        observed_hit_rate_provenance: ProvenanceTag::Exact,
        observed_hits_total: parsed.hits_total,
        observed_queries_total: parsed.queries_total,
        mae,
        bias,
        max_mae: threshold,
        calibration_status: status,
        observed_ttft_p50_ms: obs_p50,
        observed_ttft_p95_ms: obs_p95,
        simulated_ttft_p50_ms: report.cost.avg_prefill_ms_current,
        simulated_ttft_p95_ms: report.cost.p95_prefill_ms_current,
        ttft_buckets,
        notes,
    })
}
