use crate::ir::{ParseStats, Segment, SegmentKind, SegmentRole, TraceEvent};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::BufRead;

pub struct ParsedWorkload {
    pub events: Vec<TraceEvent>,
    pub stats: ParseStats,
}

/// Parses JSONL (canonical IR, OpenAI chat, Anthropic messages, Agent/MCP trajectory, or raw JSON)
/// from any `BufRead` stream with bounded line errors and zero panics on malformed records.
pub fn parse_reader<R: BufRead>(reader: R) -> ParsedWorkload {
    let mut events = Vec::new();
    let mut total_lines = 0usize;
    let mut skipped_empty = 0usize;
    let mut malformed_lines = 0usize;
    let mut format_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut sample_errors = Vec::new();

    for (idx, line_res) in reader.lines().enumerate() {
        total_lines += 1;
        let line_no = idx + 1;
        let line = match line_res {
            Ok(l) => l,
            Err(e) => {
                malformed_lines += 1;
                if sample_errors.len() < 5 {
                    sample_errors.push(format!("line {line_no}: io read error: {e}"));
                }
                continue;
            }
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            skipped_empty += 1;
            continue;
        }

        // If it starts with '{', parse as JSON; otherwise treat as raw prompt line.
        if trimmed.starts_with('{') {
            match serde_json::from_str::<Value>(trimmed) {
                Ok(val) => match parse_json_value(&val, line_no) {
                    Ok(mut evs) => {
                        for ev in evs.drain(..) {
                            *format_counts.entry(ev.source_format.clone()).or_insert(0) += 1;
                            events.push(ev);
                        }
                    }
                    Err(msg) => {
                        malformed_lines += 1;
                        if sample_errors.len() < 5 {
                            sample_errors.push(format!("line {line_no}: {msg}"));
                        }
                    }
                },
                Err(e) => {
                    malformed_lines += 1;
                    if sample_errors.len() < 5 {
                        sample_errors.push(format!("line {line_no}: invalid JSON: {e}"));
                    }
                }
            }
        } else {
            let ev = TraceEvent {
                request_id: format!("raw_{line_no}"),
                timestamp_ms: None,
                session_id: None,
                turn_index: None,
                model: None,
                segments: vec![Segment {
                    role: SegmentRole::User,
                    kind: SegmentKind::RawPrompt,
                    content: trimmed.to_string(),
                    raw_order_index: 0,
                }],
                source_format: "raw".to_string(),
                external_token_ids: None,
            };
            *format_counts.entry("raw".to_string()).or_insert(0) += 1;
            events.push(ev);
        }
    }

    let parsed_events = events.len();
    ParsedWorkload {
        events,
        stats: ParseStats {
            total_lines,
            parsed_events,
            skipped_empty,
            malformed_lines,
            detected_formats: format_counts.into_iter().collect(),
            sample_errors,
        },
    }
}

pub fn parse_str(input: &str) -> ParsedWorkload {
    parse_reader(input.as_bytes())
}

fn parse_json_value(val: &Value, line_no: usize) -> std::result::Result<Vec<TraceEvent>, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "expected JSON object".to_string())?;

    // 1. Canonical TraceEvent (has `segments` array)
    if obj.contains_key("segments") {
        let ev: TraceEvent =
            serde_json::from_value(val.clone()).map_err(|e| format!("invalid canonical event: {e}"))?;
        return Ok(vec![ev]);
    }

    let req_id = obj
        .get("request_id")
        .or_else(|| obj.get("id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("req_{line_no}"));

    let timestamp_ms = extract_timestamp_ms(obj);
    let model = obj.get("model").and_then(|v| v.as_str()).map(|s| s.to_string());
    let session_id = obj
        .get("session_id")
        .or_else(|| obj.get("trajectory_id"))
        .or_else(|| obj.get("conversation_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let turn_index = obj
        .get("turn_index")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);

    // 2. Agent / MCP multi-turn trajectory (`turns` or `steps` array)
    if let Some(turns) = obj
        .get("turns")
        .or_else(|| obj.get("steps"))
        .and_then(|v| v.as_array())
    {
        let mut out = Vec::with_capacity(turns.len());
        let shared_tools = obj
            .get("tool_definitions")
            .or_else(|| obj.get("tools"))
            .map(stringify_json_raw);
        let shared_system = obj.get("system").and_then(|v| v.as_str()).map(|s| s.to_string());

        for (t_idx, turn) in turns.iter().enumerate() {
            let tobj = match turn.as_object() {
                Some(o) => o,
                None => continue,
            };
            let mut segs = Vec::new();
            let mut order = 0usize;

            let sys = tobj
                .get("system")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| shared_system.clone());
            if let Some(s) = sys {
                segs.push(classify_segment(SegmentRole::System, s, &mut order));
            }
            if let Some(t) = tobj
                .get("tool_definitions")
                .or_else(|| tobj.get("tools"))
                .map(stringify_json_raw)
                .or_else(|| shared_tools.clone())
            {
                segs.push(Segment {
                    role: SegmentRole::Tools,
                    kind: SegmentKind::ToolDefinitions,
                    content: t,
                    raw_order_index: next_order(&mut order),
                });
            }
            if let Some(msgs) = tobj.get("messages").and_then(|v| v.as_array()) {
                append_messages(msgs, &mut segs, &mut order);
            } else if let Some(prompt) = tobj.get("prompt").and_then(|v| v.as_str()) {
                segs.push(Segment {
                    role: SegmentRole::User,
                    kind: SegmentKind::RawPrompt,
                    content: prompt.to_string(),
                    raw_order_index: next_order(&mut order),
                });
            }

            if !segs.is_empty() {
                out.push(TraceEvent {
                    request_id: format!("{req_id}_t{t_idx}"),
                    timestamp_ms: extract_timestamp_ms(tobj)
                        .or_else(|| timestamp_ms.map(|ts| ts + (t_idx as u64) * 1000)),
                    session_id: session_id.clone().or_else(|| Some(req_id.clone())),
                    turn_index: Some(t_idx),
                    model: model.clone(),
                    segments: segs,
                    source_format: "agent_mcp".to_string(),
                    external_token_ids: None,
                });
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }

    // 3. Anthropic Messages format (`system` top-level + `messages`)
    if obj.contains_key("system") && obj.get("messages").is_some_and(|m| m.is_array()) {
        let mut segs = Vec::new();
        let mut order = 0usize;

        if let Some(sys) = obj.get("system") {
            match sys {
                Value::String(s) => segs.push(classify_segment(SegmentRole::System, s.clone(), &mut order)),
                Value::Array(arr) => {
                    for item in arr {
                        let text = item
                            .get("text")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| stringify_json_raw(item));
                        segs.push(classify_segment(SegmentRole::System, text, &mut order));
                    }
                }
                other => segs.push(classify_segment(
                    SegmentRole::System,
                    stringify_json_raw(other),
                    &mut order,
                )),
            }
        }
        if let Some(tools) = obj.get("tools") {
            segs.push(Segment {
                role: SegmentRole::Tools,
                kind: SegmentKind::ToolDefinitions,
                content: stringify_json_raw(tools),
                raw_order_index: next_order(&mut order),
            });
        }
        if let Some(msgs) = obj.get("messages").and_then(|v| v.as_array()) {
            append_messages(msgs, &mut segs, &mut order);
        }
        return Ok(vec![TraceEvent {
            request_id: req_id,
            timestamp_ms,
            session_id,
            turn_index,
            model,
            segments: segs,
            source_format: "anthropic".to_string(),
            external_token_ids: None,
        }]);
    }

    // 4. OpenAI Chat Completions format (`messages` + optional `tools`)
    if let Some(msgs) = obj.get("messages").and_then(|v| v.as_array()) {
        let mut segs = Vec::new();
        let mut order = 0usize;
        if let Some(header) = obj.get("metadata_header").and_then(|v| v.as_str()) {
            segs.push(Segment {
                role: SegmentRole::Metadata,
                kind: SegmentKind::DynamicMetadata,
                content: header.to_string(),
                raw_order_index: next_order(&mut order),
            });
        }
        if let Some(tools) = obj.get("tools").or_else(|| obj.get("functions")) {
            segs.push(Segment {
                role: SegmentRole::Tools,
                kind: SegmentKind::ToolDefinitions,
                content: stringify_json_raw(tools),
                raw_order_index: next_order(&mut order),
            });
        }
        append_messages(msgs, &mut segs, &mut order);
        return Ok(vec![TraceEvent {
            request_id: req_id,
            timestamp_ms,
            session_id,
            turn_index,
            model,
            segments: segs,
            source_format: "openai".to_string(),
            external_token_ids: None,
        }]);
    }

    // 5. Raw prompt JSON (`{"prompt": "..."}` or `{"text": "..."}`)
    if let Some(prompt) = obj
        .get("prompt")
        .or_else(|| obj.get("text"))
        .or_else(|| obj.get("input"))
        .and_then(|v| v.as_str())
    {
        return Ok(vec![TraceEvent {
            request_id: req_id,
            timestamp_ms,
            session_id,
            turn_index,
            model,
            segments: vec![Segment {
                role: SegmentRole::User,
                kind: SegmentKind::RawPrompt,
                content: prompt.to_string(),
                raw_order_index: 0,
            }],
            source_format: "raw".to_string(),
            external_token_ids: None,
        }]);
    }

    Err("unrecognized JSON trace schema (expected segments, messages, turns, or prompt)".to_string())
}

fn append_messages(msgs: &[Value], segs: &mut Vec<Segment>, order: &mut usize) {
    for msg in msgs {
        let mobj = match msg.as_object() {
            Some(o) => o,
            None => continue,
        };
        let role_str = mobj.get("role").and_then(|v| v.as_str()).unwrap_or("user");
        let role = match role_str {
            "system" => SegmentRole::System,
            "developer" => SegmentRole::Developer,
            "tool" | "function" => SegmentRole::ToolResult,
            "assistant" => SegmentRole::Assistant,
            "context" => SegmentRole::Context,
            _ => SegmentRole::User,
        };
        let content = match mobj.get("content") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(parts)) => parts
                .iter()
                .map(|p| {
                    p.get("text")
                        .and_then(|t| t.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| stringify_json_raw(p))
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Some(other) => stringify_json_raw(other),
            None => String::new(),
        };
        if !content.is_empty() {
            segs.push(classify_segment(role, content, order));
        }
        if let Some(tc) = mobj.get("tool_calls") {
            segs.push(Segment {
                role: SegmentRole::Assistant,
                kind: SegmentKind::ChatMessage,
                content: stringify_json_raw(tc),
                raw_order_index: next_order(order),
            });
        }
    }
}

fn classify_segment(role: SegmentRole, content: String, order: &mut usize) -> Segment {
    let lower = content.to_ascii_lowercase();
    let kind = if lower.contains("<system-reminder>") || lower.contains("[system notice]") {
        SegmentKind::SystemReminder
    } else if role == SegmentRole::Context
        || lower.starts_with("<context>")
        || lower.starts_with("retrieved context:")
        || lower.starts_with("## retrieved documents")
    {
        SegmentKind::RagContext
    } else if role == SegmentRole::Metadata {
        SegmentKind::DynamicMetadata
    } else if matches!(role, SegmentRole::System | SegmentRole::Developer) {
        SegmentKind::StaticInstructions
    } else if role == SegmentRole::Tools {
        SegmentKind::ToolDefinitions
    } else {
        SegmentKind::ChatMessage
    };
    Segment {
        role,
        kind,
        content,
        raw_order_index: next_order(order),
    }
}

fn next_order(order: &mut usize) -> usize {
    let cur = *order;
    *order += 1;
    cur
}

fn extract_timestamp_ms(obj: &serde_json::Map<String, Value>) -> Option<u64> {
    if let Some(v) = obj.get("timestamp_ms").and_then(|v| v.as_u64()) {
        return Some(v);
    }
    if let Some(v) = obj.get("timestamp").or_else(|| obj.get("created")) {
        if let Some(n) = v.as_u64() {
            return Some(if n < 10_000_000_000 { n * 1000 } else { n });
        }
        if let Some(s) = v.as_str() {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                return Some(dt.timestamp_millis().max(0) as u64);
            }
        }
    }
    None
}

/// Preserves exact raw JSON serialization order (critical for detecting unsorted JSON keys!).
pub fn stringify_json_raw(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}
