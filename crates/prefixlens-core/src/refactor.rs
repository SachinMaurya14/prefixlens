use crate::breakers::canonicalize_json;
use crate::ir::{
    BreakerCategory, RefactorPatch, RiskLevel, Segment, SegmentKind, SegmentRole, TraceEvent,
};
use crate::redact::safe_preview;
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

fn dynamic_header_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?im)^(?:(?:timestamp|date|time|current\s+(?:date|time)|request_id|req_id|trace_id|span_id|correlation_id)\s*[:=].*)$").unwrap()
    })
}

fn inline_ts_uuid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:20\d{2}-\d{2}-\d{2}[T ]\d{2}:\d{2}(?::\d{2})?(?:\.\d+)?Z?|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})").unwrap()
    })
}

pub fn candidate_patch_ids() -> [&'static str; 5] {
    [
        "patch_canonical_json",
        "patch_normalize_whitespace",
        "patch_move_dynamic_headers",
        "patch_move_reminders",
        "patch_static_prefix_order",
    ]
}

/// Applies selected risk-tiered refactor patches to a trace without dropping semantic content.
pub fn apply_patches(events: &[TraceEvent], patch_ids: &[String]) -> Vec<TraceEvent> {
    let apply_json = patch_ids.iter().any(|p| p == "patch_canonical_json");
    let apply_ws = patch_ids.iter().any(|p| p == "patch_normalize_whitespace");
    let apply_dyn = patch_ids.iter().any(|p| p == "patch_move_dynamic_headers");
    let apply_rem = patch_ids.iter().any(|p| p == "patch_move_reminders");
    let apply_order = patch_ids.iter().any(|p| p == "patch_static_prefix_order");

    events
        .iter()
        .map(|ev| {
            let mut static_segs = Vec::new();
            let mut tool_segs = Vec::new();
            let mut middle_segs = Vec::new();
            let mut trailing_dynamic = Vec::new();
            let mut trailing_reminders = Vec::new();
            let mut raw_segs = Vec::new();

            for seg in &ev.segments {
                let mut content = seg.content.clone();

                if apply_ws {
                    content = normalize_whitespace(&content);
                }

                if apply_json
                    && (seg.kind == SegmentKind::ToolDefinitions
                        || (content.trim_start().starts_with('[')
                            || content.trim_start().starts_with('{')))
                {
                    if let Ok(val) = serde_json::from_str::<Value>(&content) {
                        content =
                            serde_json::to_string(&canonicalize_json(&val)).unwrap_or(content);
                    }
                }

                if apply_dyn
                    && matches!(
                        seg.role,
                        SegmentRole::System | SegmentRole::Developer | SegmentRole::Metadata
                    )
                    && (dynamic_header_line_re().is_match(&content)
                        || inline_ts_uuid_re().is_match(&content))
                {
                    let mut kept_lines = Vec::new();
                    let mut moved_lines = Vec::new();
                    for line in content.lines() {
                        if dynamic_header_line_re().is_match(line.trim()) {
                            moved_lines.push(line.to_string());
                        } else if inline_ts_uuid_re().is_match(line) && line.len() < 120 {
                            moved_lines.push(line.to_string());
                        } else {
                            kept_lines.push(line.to_string());
                        }
                    }
                    if !moved_lines.is_empty() {
                        trailing_dynamic.push(Segment {
                            role: SegmentRole::Metadata,
                            kind: SegmentKind::DynamicMetadata,
                            content: moved_lines.join("\n"),
                            raw_order_index: seg.raw_order_index,
                        });
                        content = kept_lines.join("\n");
                        if content.trim().is_empty() {
                            continue;
                        }
                    }
                }

                let updated = Segment {
                    role: seg.role,
                    kind: seg.kind,
                    content,
                    raw_order_index: seg.raw_order_index,
                };

                if apply_rem && updated.kind == SegmentKind::SystemReminder {
                    trailing_reminders.push(updated);
                    continue;
                }

                if apply_order {
                    match updated.kind {
                        SegmentKind::StaticInstructions => static_segs.push(updated),
                        SegmentKind::ToolDefinitions => tool_segs.push(updated),
                        SegmentKind::DynamicMetadata => trailing_dynamic.push(updated),
                        SegmentKind::SystemReminder => trailing_reminders.push(updated),
                        SegmentKind::RagContext | SegmentKind::ChatMessage | SegmentKind::RawPrompt => {
                            middle_segs.push(updated)
                        }
                    }
                } else {
                    raw_segs.push(updated);
                }
            }

            let mut out_segs = if apply_order {
                let mut combined = Vec::with_capacity(ev.segments.len() + 2);
                combined.extend(static_segs);
                combined.extend(tool_segs);
                combined.extend(middle_segs);
                combined.extend(trailing_dynamic);
                combined.extend(trailing_reminders);
                combined
            } else {
                raw_segs.extend(trailing_dynamic);
                raw_segs.extend(trailing_reminders);
                raw_segs
            };

            for (i, s) in out_segs.iter_mut().enumerate() {
                s.raw_order_index = i;
            }

            TraceEvent {
                request_id: ev.request_id.clone(),
                timestamp_ms: ev.timestamp_ms,
                session_id: ev.session_id.clone(),
                turn_index: ev.turn_index,
                model: ev.model.clone(),
                segments: out_segs,
                source_format: ev.source_format.clone(),
                // Force re-tokenization on refactored text
                external_token_ids: None,
            }
        })
        .collect()
}

pub fn normalize_whitespace(input: &str) -> String {
    let lf = input.replace("\r\n", "\n").replace('\r', "\n");
    lf.lines()
        .map(|l| l.trim_end())
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_string()
}

/// Builds descriptive refactor patches with realistic before/after snippets.
pub fn build_patch_catalog(
    events: &[TraceEvent],
    active_patch_ids: &[String],
    redact: bool,
    salt: &str,
) -> Vec<RefactorPatch> {
    let mut patches = Vec::new();

    // 1. Canonical JSON
    let json_count = events
        .iter()
        .filter(|ev| {
            ev.segments.iter().any(|s| {
                if s.kind == SegmentKind::ToolDefinitions
                    || s.content.trim_start().starts_with('[')
                    || s.content.trim_start().starts_with('{')
                {
                    if let Ok(val) = serde_json::from_str::<Value>(&s.content) {
                        let canon =
                            serde_json::to_string(&canonicalize_json(&val)).unwrap_or_default();
                        return s.content.trim() != canon;
                    }
                }
                false
            })
        })
        .count();
    if json_count > 0 {
        let sample = events
            .iter()
            .flat_map(|e| e.segments.iter())
            .find(|s| s.kind == SegmentKind::ToolDefinitions)
            .map(|s| {
                let canon = serde_json::from_str::<Value>(&s.content)
                    .ok()
                    .and_then(|v| serde_json::to_string(&canonicalize_json(&v)).ok())
                    .unwrap_or_else(|| s.content.clone());
                (
                    safe_preview(&s.content, 110, redact, salt),
                    safe_preview(&canon, 110, redact, salt),
                )
            })
            .unwrap_or_else(|| ("{\"b\":1,\"a\":2}".to_string(), "{\"a\":2,\"b\":1}".to_string()));
        patches.push(RefactorPatch {
            id: "patch_canonical_json".to_string(),
            title: "Canonicalize JSON & tool schema ordering".to_string(),
            category: BreakerCategory::UnsortedJsonKeys,
            risk: RiskLevel::Low,
            affected_requests: json_count,
            description: "Recursively sorts object keys alphabetically and orders tool arrays by tool name. 100% semantically equivalent for JSON parsers.".to_string(),
            before_snippet: sample.0,
            after_snippet: sample.1,
            projected_hit_rate_delta_pp: 0.0,
            projected_monthly_savings_usd: 0.0,
            projected_ttft_savings_ms: 0.0,
            applied: active_patch_ids.iter().any(|p| p == "patch_canonical_json"),
        });
    }

    // 2. Whitespace normalization
    let ws_count = events
        .iter()
        .filter(|ev| {
            ev.segments
                .iter()
                .any(|s| s.content != normalize_whitespace(&s.content))
        })
        .count();
    if ws_count > 0 {
        patches.push(RefactorPatch {
            id: "patch_normalize_whitespace".to_string(),
            title: "Normalize line endings & trailing whitespace".to_string(),
            category: BreakerCategory::WhitespaceOrTemplateDrift,
            risk: RiskLevel::Low,
            affected_requests: ws_count,
            description: "Converts CRLF to LF and strips trailing whitespace per line to eliminate invisible BPE prefix divergence.".to_string(),
            before_snippet: "You are an assistant.  \\r\\nFollow policy.\\r\\n".to_string(),
            after_snippet: "You are an assistant.\\nFollow policy.".to_string(),
            projected_hit_rate_delta_pp: 0.0,
            projected_monthly_savings_usd: 0.0,
            projected_ttft_savings_ms: 0.0,
            applied: active_patch_ids.iter().any(|p| p == "patch_normalize_whitespace"),
        });
    }

    // 3. Move dynamic timestamp/request_id headers to suffix
    let dyn_count = events
        .iter()
        .filter(|ev| {
            ev.segments.iter().any(|s| {
                matches!(
                    s.role,
                    SegmentRole::System | SegmentRole::Developer | SegmentRole::Metadata
                ) && (dynamic_header_line_re().is_match(&s.content)
                    || inline_ts_uuid_re().is_match(&s.content))
            })
        })
        .count();
    if dyn_count > 0 {
        let before = events
            .iter()
            .flat_map(|e| e.segments.iter())
            .find(|s| {
                matches!(s.role, SegmentRole::System | SegmentRole::Metadata)
                    && (dynamic_header_line_re().is_match(&s.content)
                        || inline_ts_uuid_re().is_match(&s.content))
            })
            .map(|s| safe_preview(&s.content, 110, redact, salt))
            .unwrap_or_else(|| "timestamp=2026-12-29T10:00Z\\nrequest_id=req-123\\nSystem...".to_string());
        patches.push(RefactorPatch {
            id: "patch_move_dynamic_headers".to_string(),
            title: "Relocate timestamps & request IDs to trailing suffix".to_string(),
            category: BreakerCategory::IsoTimestamp,
            risk: RiskLevel::Medium,
            affected_requests: dyn_count,
            description: "Extracts dynamic timestamp, date, and UUID/request_id lines from system headers into a trailing metadata segment after static instructions and tools.".to_string(),
            before_snippet: before,
            after_snippet: if redact {
                safe_preview("static_prefix_then_trailing_metadata", 60, true, salt)
            } else {
                "[static system + tools first]\\n---\\n[trailing metadata: timestamp / request_id]".to_string()
            },
            projected_hit_rate_delta_pp: 0.0,
            projected_monthly_savings_usd: 0.0,
            projected_ttft_savings_ms: 0.0,
            applied: active_patch_ids.iter().any(|p| p == "patch_move_dynamic_headers"),
        });
    }

    // 4. Move system reminders to tail
    let rem_count = events
        .iter()
        .filter(|ev| {
            ev.segments
                .iter()
                .any(|s| s.kind == SegmentKind::SystemReminder)
        })
        .count();
    if rem_count > 0 {
        patches.push(RefactorPatch {
            id: "patch_move_reminders".to_string(),
            title: "Defer ephemeral system reminders to turn suffix".to_string(),
            category: BreakerCategory::SystemReminderInjection,
            risk: RiskLevel::Medium,
            affected_requests: rem_count,
            description: "Appends <system-reminder> blocks after shared history so prior conversation KV blocks stay reusable across turns.".to_string(),
            before_snippet: "[system] -> [<system-reminder>] -> [tools] -> [history]".to_string(),
            after_snippet: "[system] -> [tools] -> [history] -> [<system-reminder>]".to_string(),
            projected_hit_rate_delta_pp: 0.0,
            projected_monthly_savings_usd: 0.0,
            projected_ttft_savings_ms: 0.0,
            applied: active_patch_ids.iter().any(|p| p == "patch_move_reminders"),
        });
    }

    // 5. Static-prefix-first segment reordering
    let order_count = events
        .iter()
        .filter(|ev| {
            let mut seen_dyn = false;
            ev.segments.iter().any(|s| match s.kind {
                SegmentKind::DynamicMetadata | SegmentKind::RagContext => {
                    seen_dyn = true;
                    false
                }
                SegmentKind::StaticInstructions | SegmentKind::ToolDefinitions => seen_dyn,
                _ => false,
            })
        })
        .count();
    if order_count > 0 {
        patches.push(RefactorPatch {
            id: "patch_static_prefix_order".to_string(),
            title: "Reorder segments static-prefix-first".to_string(),
            category: BreakerCategory::EarlyDynamicSegment,
            risk: RiskLevel::High,
            affected_requests: order_count,
            description: "Places StaticInstructions → ToolDefinitions → RAG/Chat → DynamicMetadata. Review prompt precedence and safety boundaries before shipping.".to_string(),
            before_snippet: "[RAG / DynamicMetadata] -> [StaticInstructions] -> [Tools]".to_string(),
            after_snippet: "[StaticInstructions] -> [Tools] -> [RAG / Chat] -> [DynamicMetadata]".to_string(),
            projected_hit_rate_delta_pp: 0.0,
            projected_monthly_savings_usd: 0.0,
            projected_ttft_savings_ms: 0.0,
            applied: active_patch_ids.iter().any(|p| p == "patch_static_prefix_order"),
        });
    }

    patches
}
