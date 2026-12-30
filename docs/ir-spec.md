# PrefixLens Canonical IR & Report Specification (`v1.0`)

## Versioning
- `ir_version`: `"1.0"` — canonical normalized input event (`TraceEvent`).
- `report_schema_version`: `"2.0"` — output `AnalysisReport` and `RedactedBundle` (additive v0.2 parity, calibration, cliff, and patch fields).

## Canonical Event (`TraceEvent`)
Every input adapter (OpenAI Chat Completions JSONL, Anthropic Messages JSONL, Agent/MCP trajectories, raw prompts) normalizes into:

| Field | Type | Description |
|---|---|---|
| `request_id` | `string` | Unique or synthetic request identifier |
| `timestamp_ms` | `number?` | Epoch milliseconds (drives LRU eviction ordering) |
| `session_id` | `string?` | Conversation / trajectory ID (drives sticky routing & turn-decay) |
| `turn_index` | `number?` | 0-indexed turn within `session_id` |
| `model` | `string?` | Optional model preset hint from the log |
| `segments` | `Segment[]` | Ordered logical prompt blocks preserving role & kind |
| `source_format` | `string` | `"canonical" \| "openai" \| "anthropic" \| "agent_mcp" \| "raw"` |

### `Segment`
```json
{
  "role": "system | developer | tools | context | user | assistant | tool_result | metadata",
  "kind": "static_instructions | tool_definitions | dynamic_metadata | rag_context | system_reminder | chat_message | raw_prompt",
  "content": "...",
  "raw_order_index": 0
}
```

## Provenance Tags (`ProvenanceTag`)
Every headline metric carries an explicit provenance tag:
- `EXACT` — deterministic mathematical or token/block identity (token counts, infinite-cache block hit rate, `kv_bytes_per_token` derived from model `config.json`).
- `SIMULATED` — discrete-event simulation results (LRU eviction under `kv_budget_gb`, multi-replica routing comparison, miss-ratio sweep).
- `ESTIMATED` — analytical first-order modeling (TTFT ms, HBM/FLOPs, self-hosted GPU and API dollar projections using editable profiles).

## Privacy & Redaction (`RedactedBundle`)
When `--redact` is enabled:
- All raw prompt text is stripped before export.
- Regex secret/PII scrubbers sanitize any residual diagnostic labels (API keys, bearer tokens, emails, IPv4 addresses).
- Each token ID is transformed with `HMAC-SHA256(per_run_salt, token_id)` truncated to `u32` (collision-resistant display token / exact hash chain on `u64` digest for topology equivalence).
- Tree topology, exact hit rates, breaker categories, blast radius counts, and cost/TTFT metrics remain intact.
