use crate::ir::{
    BpeBoundaryWarning, BreakerCategory, BreakerFinding, RiskLevel, SegmentKind, SegmentRole,
    TraceEvent,
};
use crate::redact::safe_preview;
use crate::tokenizer::{detect_boundary_merge, DeterministicTokenizer};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

fn iso_ts_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\b20\d{2}-\d{2}-\d{2}[T ]\d{2}:\d{2}(?::\d{2})?(?:\.\d+)?Z?\b|(?:current\s+(?:date|time)|today\s+is)\s*[:\-]?\s*\S+|\b\d{10,13}\b)").unwrap()
    })
}

fn uuid_req_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b|\b(?:request_id|req_id|trace_id|span_id|correlation_id)\s*[:=]\s*['\x22]?[a-zA-Z0-9_\-]{6,})").unwrap()
    })
}

fn reminder_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:<system-reminder>|\[system notice\]|<ephemeral_reminder>)").unwrap()
    })
}

/// Returns recursively key-sorted canonical JSON string (preserves exact JSON semantics).
pub fn canonicalize_json(val: &Value) -> Value {
    match val {
        Value::Object(map) => {
            let mut sorted: BTreeMap<String, Value> = BTreeMap::new();
            for (k, v) in map {
                sorted.insert(k.clone(), canonicalize_json(v));
            }
            let mut out = serde_json::Map::new();
            for (k, v) in sorted {
                out.insert(k, v);
            }
            Value::Object(out)
        }
        Value::Array(arr) => {
            // Sort arrays of tool definition objects deterministically by `function.name` or `name`
            let mut items: Vec<Value> = arr.iter().map(canonicalize_json).collect();
            let all_named_tools = !items.is_empty()
                && items.iter().all(|item| extract_tool_name(item).is_some());
            if all_named_tools {
                items.sort_by_key(|item| extract_tool_name(item).unwrap_or_default());
            }
            Value::Array(items)
        }
        other => other.clone(),
    }
}

pub fn extract_tool_name(v: &Value) -> Option<String> {
    v.get("name")
        .and_then(|n| n.as_str())
        .or_else(|| {
            v.get("function")
                .and_then(|f| f.get("name"))
                .and_then(|n| n.as_str())
        })
        .map(|s| s.to_string())
}

pub fn detect_breakers(
    events: &[TraceEvent],
    tokenizer: &DeterministicTokenizer,
    total_monthly_waste_usd: f64,
    redact: bool,
    salt: &str,
) -> (Vec<BreakerFinding>, Vec<BpeBoundaryWarning>) {
    if events.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let mut ts_reqs = HashSet::new();
    let mut ts_sample = String::new();
    let mut ts_depth = usize::MAX;
    let mut ts_blast = 0u64;

    let mut uuid_reqs = HashSet::new();
    let mut uuid_sample = String::new();
    let mut uuid_depth = usize::MAX;
    let mut uuid_blast = 0u64;

    let mut json_raw_variants: HashMap<String, HashSet<String>> = HashMap::new();
    let mut json_reqs = HashSet::new();
    let mut json_sample = String::new();
    let mut json_depth = usize::MAX;
    let mut json_blast = 0u64;

    let mut early_dyn_reqs = HashSet::new();
    let mut early_dyn_sample = String::new();
    let mut early_dyn_depth = usize::MAX;
    let mut early_dyn_blast = 0u64;

    let mut rem_reqs = HashSet::new();
    let mut rem_sample = String::new();
    let mut rem_depth = usize::MAX;
    let mut rem_blast = 0u64;

    let mut ws_variants: HashMap<String, HashSet<String>> = HashMap::new();
    let mut ws_reqs = HashSet::new();
    let mut ws_sample = String::new();
    let mut ws_depth = usize::MAX;
    let mut ws_blast = 0u64;

    let mut trunc_reqs = HashSet::new();
    let mut trunc_sample = String::new();
    let mut trunc_depth = usize::MAX;
    let mut trunc_blast = 0u64;

    let mut bpe_warnings = Vec::new();
    let mut session_first_prefix: HashMap<String, (usize, String)> = HashMap::new();

    for ev in events {
        let seg_tok_lens: Vec<usize> = ev
            .segments
            .iter()
            .map(|s| tokenizer.tokenize(&s.content).len())
            .collect();
        let total_toks: u64 = seg_tok_lens.iter().map(|&l| l as u64).sum();

        // Check BPE boundary merges on adjacent segments (first 5 warnings kept)
        if bpe_warnings.len() < 8 {
            for i in 0..ev.segments.len().saturating_sub(1) {
                let left = &ev.segments[i].content;
                let right = &ev.segments[i + 1].content;
                if let Some((sep, merged, delta)) = detect_boundary_merge(tokenizer, left, right) {
                    let l_tail: String = left
                        .chars()
                        .rev()
                        .take(12)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    let r_head: String = right.chars().take(12).collect();
                    bpe_warnings.push(BpeBoundaryWarning {
                        request_id: ev.request_id.clone(),
                        segment_index: i,
                        separate_tokens: sep,
                        merged_tokens: merged,
                        delta_tokens: delta,
                        preview: safe_preview(&format!("{l_tail}|{r_head}"), 36, redact, salt),
                    });
                    break;
                }
            }
        }

        // Check rolling context truncation within sessions
        if let Some(sid) = &ev.session_id {
            if let Some(first_seg) = ev
                .segments
                .iter()
                .find(|s| matches!(s.role, SegmentRole::User | SegmentRole::System | SegmentRole::Assistant))
            {
                let norm_head: String = first_seg.content.chars().take(80).collect();
                let turn = ev.turn_index.unwrap_or(0);
                if let Some((prev_turn, prev_head)) = session_first_prefix.get(sid) {
                    if turn > *prev_turn && !norm_head.is_empty() && norm_head != *prev_head {
                        trunc_reqs.insert(ev.request_id.clone());
                        trunc_depth = trunc_depth.min(0);
                        trunc_blast += total_toks;
                        if trunc_sample.is_empty() {
                            trunc_sample = safe_preview(
                                &format!("turn {turn} head shifted vs turn {prev_turn}: {norm_head}"),
                                72,
                                redact,
                                salt,
                            );
                        }
                    }
                } else {
                    session_first_prefix.insert(sid.clone(), (turn, norm_head));
                }
            }
        }

        let mut offset = 0usize;
        let mut seen_static_or_tools = false;
        let mut dynamic_before_static_tok = None;

        for (s_idx, seg) in ev.segments.iter().enumerate() {
            let slen = seg_tok_lens[s_idx];
            let downstream = total_toks.saturating_sub(offset as u64);

            // Only scan prefix-critical segments (first ~6 segments or non-last user/assistant)
            let is_prefix_zone = s_idx < 4
                || matches!(
                    seg.role,
                    SegmentRole::System | SegmentRole::Developer | SegmentRole::Tools | SegmentRole::Metadata | SegmentRole::Context
                )
                || seg.kind == SegmentKind::SystemReminder;

            if is_prefix_zone {
                if iso_ts_re().is_match(&seg.content) {
                    if ts_reqs.insert(ev.request_id.clone()) {
                        ts_blast += downstream;
                    }
                    ts_depth = ts_depth.min(offset);
                    if ts_sample.is_empty() {
                        if let Some(m) = iso_ts_re().find(&seg.content) {
                            ts_sample = safe_preview(m.as_str(), 64, redact, salt);
                        }
                    }
                }

                if uuid_req_re().is_match(&seg.content) {
                    if uuid_reqs.insert(ev.request_id.clone()) {
                        uuid_blast += downstream;
                    }
                    uuid_depth = uuid_depth.min(offset);
                    if uuid_sample.is_empty() {
                        if let Some(m) = uuid_req_re().find(&seg.content) {
                            uuid_sample = safe_preview(m.as_str(), 64, redact, salt);
                        }
                    }
                }

                if seg.kind == SegmentKind::SystemReminder || reminder_re().is_match(&seg.content) {
                    if rem_reqs.insert(ev.request_id.clone()) {
                        rem_blast += downstream;
                    }
                    rem_depth = rem_depth.min(offset);
                    if rem_sample.is_empty() {
                        rem_sample = safe_preview(&seg.content, 64, redact, salt);
                    }
                }
            }

            // Detect unsorted JSON / tool definitions across requests
            if seg.kind == SegmentKind::ToolDefinitions
                || (seg.content.trim_start().starts_with('[') || seg.content.trim_start().starts_with('{'))
            {
                if let Ok(parsed) = serde_json::from_str::<Value>(&seg.content) {
                    let canon = serde_json::to_string(&canonicalize_json(&parsed)).unwrap_or_default();
                    let raw = seg.content.trim().to_string();
                    if raw != canon {
                        if json_reqs.insert(ev.request_id.clone()) {
                            json_blast += downstream;
                        }
                        json_depth = json_depth.min(offset);
                        if json_sample.is_empty() {
                            json_sample = safe_preview(&raw, 72, redact, salt);
                        }
                    }
                    let set = json_raw_variants.entry(canon).or_default();
                    set.insert(raw);
                }
            }

            // Track early dynamic segments appearing before static instructions or tool defs
            match seg.kind {
                SegmentKind::DynamicMetadata | SegmentKind::RagContext => {
                    if !seen_static_or_tools {
                        dynamic_before_static_tok.get_or_insert((offset, seg.content.clone(), downstream));
                    }
                }
                SegmentKind::StaticInstructions | SegmentKind::ToolDefinitions => {
                    seen_static_or_tools = true;
                    if let Some((d_off, ref d_text, d_down)) = dynamic_before_static_tok.take() {
                        if early_dyn_reqs.insert(ev.request_id.clone()) {
                            early_dyn_blast += d_down;
                        }
                        early_dyn_depth = early_dyn_depth.min(d_off);
                        if early_dyn_sample.is_empty() {
                            early_dyn_sample = safe_preview(d_text, 64, redact, salt);
                        }
                    }
                }
                _ => {}
            }

            // Detect whitespace / CRLF drift across requests sharing normalized prefix text
            if matches!(seg.role, SegmentRole::System | SegmentRole::Developer) {
                let norm = seg
                    .content
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let key: String = norm.chars().take(120).collect();
                let raw_head: String = seg.content.chars().take(120).collect();
                let set = ws_variants.entry(key).or_default();
                if !set.is_empty() && !set.contains(&raw_head) {
                    if ws_reqs.insert(ev.request_id.clone()) {
                        ws_blast += downstream;
                    }
                    ws_depth = ws_depth.min(offset);
                    if ws_sample.is_empty() {
                        ws_sample = safe_preview(&raw_head, 64, redact, salt);
                    }
                }
                set.insert(raw_head);
            }

            offset += slen;
        }
    }

    // Check if tool JSON varied in raw ordering even if individual entries had non-canonical keys
    for (_canon, raw_set) in &json_raw_variants {
        if raw_set.len() >= 2 && json_reqs.is_empty() {
            json_reqs.insert("schema_order_drift".to_string());
        }
    }

    let mut findings = Vec::new();
    let total_blast_sum = (ts_blast + uuid_blast + json_blast + early_dyn_blast + rem_blast + ws_blast + trunc_blast).max(1) as f64;

    let mut push_finding = |cat: BreakerCategory,
                            severity: RiskLevel,
                            reqs: usize,
                            depth: usize,
                            blast: u64,
                            sample: String,
                            summary: &str,
                            rec: &str,
                            patch_id: Option<&str>| {
        if reqs == 0 {
            return;
        }
        let share = (blast as f64) / total_blast_sum;
        let waste_usd = (total_monthly_waste_usd * share * 100.0).round() / 100.0;
        findings.push(BreakerFinding {
            id: format!("breaker_{}", cat.code().to_lowercase()),
            category: cat,
            rule_code: cat.code().to_string(),
            severity,
            affected_requests: reqs,
            split_depth_tokens: if depth == usize::MAX { 0 } else { depth },
            blast_radius_tokens: blast,
            estimated_monthly_waste_usd: waste_usd,
            summary: summary.to_string(),
            sample_preview: sample,
            recommendation: rec.to_string(),
            related_patch_id: patch_id.map(|s| s.to_string()),
        });
    };

    push_finding(
        BreakerCategory::IsoTimestamp,
        RiskLevel::Medium,
        ts_reqs.len(),
        ts_depth,
        ts_blast,
        ts_sample,
        "Dynamic timestamp/date detected inside the prefix zone, forcing full KV-block invalidation on every interval.",
        "Move current date/time metadata into a trailing dynamic suffix segment after static instructions and tools.",
        Some("patch_move_dynamic_headers"),
    );

    push_finding(
        BreakerCategory::UuidOrRequestId,
        RiskLevel::Medium,
        uuid_reqs.len(),
        uuid_depth,
        uuid_blast,
        uuid_sample,
        "Per-request UUID, request_id, or trace_id found in the shared prefix—reduces effective hit rate toward zero.",
        "Strip correlation IDs from prompt text (pass via HTTP headers/logs) or move to the end of the user turn.",
        Some("patch_move_dynamic_headers"),
    );

    push_finding(
        BreakerCategory::UnsortedJsonKeys,
        RiskLevel::Low,
        json_reqs.len(),
        json_depth,
        json_blast,
        json_sample,
        "Non-canonical JSON key order or unstable tool schema ordering alters token sequences without changing semantics.",
        "Serialize tool definitions with recursive alphabetical key sorting and sort tool arrays by tool name.",
        Some("patch_canonical_json"),
    );

    push_finding(
        BreakerCategory::EarlyDynamicSegment,
        RiskLevel::High,
        early_dyn_reqs.len(),
        early_dyn_depth,
        early_dyn_blast,
        early_dyn_sample,
        "Dynamic metadata or RAG context appears before static instructions or tool definitions.",
        "Reorder segments static-prefix-first (System/Instructions → Tool Definitions → RAG Context → Dynamic User Turn). Review precedence carefully.",
        Some("patch_static_prefix_order"),
    );

    push_finding(
        BreakerCategory::SystemReminderInjection,
        RiskLevel::Medium,
        rem_reqs.len(),
        rem_depth,
        rem_blast,
        rem_sample,
        "Ephemeral <system-reminder> or [System Notice] tags injected early disrupt multi-turn prefix reuse.",
        "Append ephemeral reminders to the latest turn suffix instead of mutating earlier prefix blocks.",
        Some("patch_move_reminders"),
    );

    push_finding(
        BreakerCategory::WhitespaceOrTemplateDrift,
        RiskLevel::Low,
        ws_reqs.len(),
        ws_depth,
        ws_blast,
        ws_sample,
        "Inconsistent line endings (CRLF/LF), trailing spaces, or indentation drift split otherwise identical prefixes.",
        "Normalize line endings to LF and strip trailing whitespace per line in prompt templates.",
        Some("patch_normalize_whitespace"),
    );

    push_finding(
        BreakerCategory::RollingContextTruncation,
        RiskLevel::High,
        trunc_reqs.len(),
        trunc_depth,
        trunc_blast,
        trunc_sample,
        "Multi-turn session head changed across turns (e.g., rolling window drop or early compaction), invalidating cached history.",
        "Keep a pinned static head and compact in coarse block-aligned epochs rather than dropping single turns on every step.",
        None,
    );

    findings.sort_by(|a, b| b.blast_radius_tokens.cmp(&a.blast_radius_tokens));
    (findings, bpe_warnings)
}
