use crate::ir::{Segment, SegmentKind, SegmentRole, TraceEvent};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DemoScenario {
    McpUnsortedTools,
    RagTimestampHeader,
    CodingAgentCompaction,
}

impl DemoScenario {
    pub fn id(self) -> &'static str {
        match self {
            DemoScenario::McpUnsortedTools => "mcp_unsorted_tools",
            DemoScenario::RagTimestampHeader => "rag_timestamp_header",
            DemoScenario::CodingAgentCompaction => "coding_agent_compaction",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s {
            "mcp_unsorted_tools" | "mcp" => Some(Self::McpUnsortedTools),
            "rag_timestamp_header" | "rag" => Some(Self::RagTimestampHeader),
            "coding_agent_compaction" | "agent" => Some(Self::CodingAgentCompaction),
            _ => None,
        }
    }
}

/// Generates deterministic realistic "disaster" traces with known root causes.
/// Uses a simple xorshift64 PRNG so outputs are byte-identical on Linux, macOS, Windows, Python, and WASM.
pub fn generate_sample_events(scenario: DemoScenario, count: usize, seed: u64) -> Vec<TraceEvent> {
    let n = count.clamp(1, 200_000);
    let mut state = seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut next_u64 = || -> u64 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };

    let base_ts = 1_767_000_000_000u64;
    let mut events = Vec::with_capacity(n);

    match scenario {
        DemoScenario::McpUnsortedTools => {
            let static_sys = "You are an enterprise SRE and deployment copilot connected to MCP tools. Always validate rollout readiness, check SLO error budgets, verify Kubernetes pod health, and never execute destructive mutations without explicit confirmation. Cite exact metrics and timestamps from tool responses. Keep responses concise, structured, and actionable for on-call engineers responding to production incidents across multi-region clusters. Follow change-management policy SEC-402 and preserve auditability for every diagnostic step you perform.";
            let tool_specs: Vec<(&str, &str, Vec<&str>)> = vec![
                ("query_prometheus", "Execute PromQL range or instant query against cluster metrics.", vec!["query", "step", "window"]),
                ("get_pod_logs", "Fetch recent container logs from a namespace and pod.", vec!["namespace", "pod", "tail_lines"]),
                ("list_deployments", "List rollout status and replica counts for deployments.", vec!["cluster", "namespace"]),
                ("inspect_trace", "Load distributed OpenTelemetry trace spans by trace identifier.", vec!["trace_id", "service", "limit"]),
                ("check_slo_budget", "Compute remaining error budget burn rate for a service SLO.", vec!["slo_id", "window_hours"]),
                ("list_recent_deploys", "Fetch recent CI/CD rollout events and git commit SHAs.", vec!["env", "service", "hours"]),
            ];

            for i in 0..n {
                let session = format!("mcp_sess_{}", i / 4);
                let turn = i % 4;
                let r = next_u64();
                let mut indices: Vec<usize> = (0..tool_specs.len()).collect();
                for k in (1..indices.len()).rev() {
                    let j = (next_u64() % ((k + 1) as u64)) as usize;
                    indices.swap(k, j);
                }
                let tools_str_vec: Vec<String> = indices
                    .iter()
                    .enumerate()
                    .map(|(pos, &ti)| {
                        let (name, desc, mut params) = tool_specs[ti].clone();
                        let req_field = params[0];
                        if (next_u64() & 1) == 1 {
                            params.reverse();
                        }
                        let props = params
                            .iter()
                            .map(|p| format!("\"{p}\":{{\"type\":\"string\"}}"))
                            .collect::<Vec<_>>()
                            .join(",");
                        if (r.wrapping_add(pos as u64)) % 2 == 0 {
                            format!("{{\"type\":\"function\",\"function\":{{\"name\":\"{name}\",\"description\":\"{desc}\",\"parameters\":{{\"type\":\"object\",\"properties\":{{{props}}},\"required\":[\"{req_field}\"]}}}}}}")
                        } else {
                            format!("{{\"function\":{{\"parameters\":{{\"required\":[\"{req_field}\"],\"properties\":{{{props}}},\"type\":\"object\"}},\"description\":\"{desc}\",\"name\":\"{name}\"}},\"type\":\"function\"}}")
                        }
                    })
                    .collect();
                let tool_json = format!("[{}]", tools_str_vec.join(","));
                let mut segs = vec![
                    Segment {
                        role: SegmentRole::System,
                        kind: SegmentKind::StaticInstructions,
                        content: static_sys.to_string(),
                        raw_order_index: 0,
                    },
                    Segment {
                        role: SegmentRole::Tools,
                        kind: SegmentKind::ToolDefinitions,
                        content: tool_json,
                        raw_order_index: 1,
                    },
                ];
                if turn >= 2 {
                    segs.push(Segment {
                        role: SegmentRole::System,
                        kind: SegmentKind::SystemReminder,
                        content: format!("<system-reminder>Remaining tool budget: {} calls for session {session}.</system-reminder>", 12 - turn),
                        raw_order_index: 2,
                    });
                }
                segs.push(Segment {
                    role: SegmentRole::User,
                    kind: SegmentKind::ChatMessage,
                    content: format!("Investigate elevated p99 latency on payments-api in us-east-{} (turn {turn}). Check CPU throttling and recent rollouts.", (r % 3) + 1),
                    raw_order_index: segs.len(),
                });
                events.push(TraceEvent {
                    request_id: format!("mcp_{i:05}"),
                    timestamp_ms: Some(base_ts + (i as u64) * 250),
                    session_id: Some(session),
                    turn_index: Some(turn),
                    model: Some("llama-3.1-70b".to_string()),
                    segments: segs,
                    source_format: "agent_mcp".to_string(),
                    external_token_ids: None,
                });
            }
        }
        DemoScenario::RagTimestampHeader => {
            let static_sys = "You are a financial compliance and policy assistant. Answer strictly from the retrieved regulatory corpus below. Do not speculate beyond cited clauses. Format answers with clause numbers, effective dates, risk severity, and remediation checklists suitable for internal audit review. Maintain neutral executive tone and flag any missing evidence explicitly. Always verify jurisdictional applicability across EU, US, and APAC regulatory guidelines before issuing final conclusions.";
            let tools = r#"[{"name":"cite_clause","description":"Return exact legal citation span.","parameters":{"type":"object","properties":{"clause_id":{"type":"string"},"source":{"type":"string"}}}}]"#;

            for i in 0..n {
                let r = next_u64();
                let sec = (i % 59) as u64;
                let min = ((i / 59) % 59) as u64;
                let uuid = format!(
                    "{:08x}-{:04x}-4{:03x}-a{:03x}-{:012x}",
                    r as u32,
                    (r >> 32) as u16,
                    (r >> 48) & 0x0fff,
                    next_u64() & 0x0fff,
                    next_u64() & 0xffff_ffff_ffff
                );
                let doc_id = r % 5;
                let rag = format!(
                    "Retrieved Context (doc #{doc_id}): Section 4.{doc_id} requires immutable audit trails for automated inference pipelines, retaining hashed metadata without customer PII for 365 days across production regions. Cross-border prompt egress must be prohibited unless approved by Security Architecture Review."
                );
                let sys_with_header = format!(
                    "timestamp: 2026-12-29T10:{min:02}:{sec:02}Z\nrequest_id: {uuid}\n{static_sys}"
                );

                events.push(TraceEvent {
                    request_id: format!("rag_{i:05}"),
                    timestamp_ms: Some(base_ts + (i as u64) * 300),
                    session_id: Some(format!("rag_sess_{}", i / 2)),
                    turn_index: Some(i % 2),
                    model: Some("qwen-2.5-72b".to_string()),
                    segments: vec![
                        Segment {
                            role: SegmentRole::Context,
                            kind: SegmentKind::RagContext,
                            content: rag,
                            raw_order_index: 0,
                        },
                        Segment {
                            role: SegmentRole::System,
                            kind: SegmentKind::StaticInstructions,
                            content: sys_with_header,
                            raw_order_index: 1,
                        },
                        Segment {
                            role: SegmentRole::Tools,
                            kind: SegmentKind::ToolDefinitions,
                            content: tools.to_string(),
                            raw_order_index: 2,
                        },
                        Segment {
                            role: SegmentRole::User,
                            kind: SegmentKind::ChatMessage,
                            content: format!("Does workflow #{} comply with retention clause 4.{doc_id}?", i % 11),
                            raw_order_index: 3,
                        },
                    ],
                    source_format: "openai".to_string(),
                    external_token_ids: None,
                });
            }
        }
        DemoScenario::CodingAgentCompaction => {
            let static_sys = "You are an autonomous software engineering agent working inside a Rust and TypeScript monorepo. Always read relevant files before proposing edits, preserve existing public interfaces and docstrings, run unit tests after every change, and keep commits minimal and strictly scoped to the task. Avoid unsafe Rust unless justified and documented. Never expose secrets or credentials in logs or error messages.";
            let turns_per_session = 8usize;

            for i in 0..n {
                let sess_idx = i / turns_per_session;
                let turn = i % turns_per_session;
                let r = next_u64();
                let mut segs = Vec::new();
                // Turns 0..3 keep a stable prefix; turns 4..7 suffer rolling truncation & whitespace drift!
                let sys_text = if turn >= 4 {
                    format!("{static_sys}  \r\n")
                } else {
                    static_sys.to_string()
                };
                if turn >= 4 {
                    segs.push(Segment {
                        role: SegmentRole::User,
                        kind: SegmentKind::ChatMessage,
                        content: format!("[compacted summary from turn {}] Continuing refactor of crate prefixlens-core session {sess_idx}.", turn - 2),
                        raw_order_index: 0,
                    });
                }
                segs.push(Segment {
                    role: SegmentRole::System,
                    kind: SegmentKind::StaticInstructions,
                    content: sys_text,
                    raw_order_index: segs.len(),
                });
                if turn >= 5 {
                    segs.push(Segment {
                        role: SegmentRole::System,
                        kind: SegmentKind::SystemReminder,
                        content: format!("<system-reminder>Context window at {}%. Compact oldest tool outputs.</system-reminder>", 68 + turn * 4),
                        raw_order_index: segs.len(),
                    });
                }
                // Accumulate simulated conversation context across turns
                let history_depth = if turn < 4 { turn + 1 } else { 3 };
                for h in 0..history_depth {
                    segs.push(Segment {
                        role: if h % 2 == 0 {
                            SegmentRole::User
                        } else {
                            SegmentRole::Assistant
                        },
                        kind: SegmentKind::ChatMessage,
                        content: format!(
                            "Step {h} in session {sess_idx}: inspected src/simulator.rs and validated block-hash chaining and LRU eviction invariants (check {}).",
                            (r + h as u64) % 97
                        ),
                        raw_order_index: segs.len(),
                    });
                }

                events.push(TraceEvent {
                    request_id: format!("code_{i:05}"),
                    timestamp_ms: Some(base_ts + (i as u64) * 500),
                    session_id: Some(format!("agent_sess_{sess_idx}")),
                    turn_index: Some(turn),
                    model: Some("deepseek-v3".to_string()),
                    segments: segs,
                    source_format: "agent_mcp".to_string(),
                    external_token_ids: None,
                });
            }
        }
    }

    events
}

pub fn generate_sample_jsonl(scenario: DemoScenario, count: usize, seed: u64) -> String {
    let events = generate_sample_events(scenario, count, seed);
    let mut out = String::with_capacity(events.len() * 512);
    for ev in events {
        if let Ok(line) = serde_json::to_string(&ev) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}
