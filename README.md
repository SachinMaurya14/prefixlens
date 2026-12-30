# PrefixLens `v0.2.0`

**Local-first LLM Prefix-Cache Linter, KV-Cache Cost Simulator, Prometheus Calibrator & CI Regression Gate.**

- **Live Demo (WASM, zero upload):** https://prefixlens.vercel.app/
- **Release `v0.2.0` (CLI binary, Python wheel, offline HTML):** https://github.com/SachinMaurya14/prefixlens/releases/tag/v0.2.0

PrefixLens helps inference, agent, and platform teams running **vLLM**, **SGLang**, **TensorRT-LLM / Dynamo**, or cached-input LLM APIs catch silent prefix-cache regressions—like dynamic timestamps, `request_id` headers, unsorted JSON tool schemas, early RAG blocks, mid-loop system reminders, tool-schema churn, and rolling context compaction—**before** they multiply GPU VRAM and TTFT costs.

Built on a **single pure-Rust core** (`prefixlens-core`) compiled to:
- **Native CLI (`prefixlens`)** — streaming JSONL analyzer, `--verify-parity`, `calibrate`, `patch`, `ci-check`, static pre-log `lint`, and offline single-file HTML report generator (`--html`).
- **Python SDK (`prefixlens` via PyO3/`maturin`)** — native bindings, optional HuggingFace `tokenizers` / `tiktoken` bridge (`external_token_ids`), `calibrate`, `patch`, `verify_golden_parity`, and `pytest` assertion helpers.
- **WebAssembly (`prefixlens-wasm`) + React/TypeScript UI** — 100% client-side precision instrument (zero data uploads, zero external network calls, light/dark neutral palette, compact 48px toolbar, 5 focused tabs, inline Parity & Calibration drawers, annotated turn cliffs, and Top-3 unified diff patches).

---

## v0.2.0 Quickstart (Zero GPU Required)

### 1. Scan with Exact Block-Hash & BPE Boundary Parity (`--verify-parity`)
```bash
cargo build --release -p prefixlens-cli
./target/release/prefixlens gen-sample --scenario mcp_unsorted_tools --requests 60 --seed 42 --output mcp60.jsonl
./target/release/prefixlens scan mcp60.jsonl \
  --engine vllm --block-size 16 --model llama-3.1-70b --precision bf16 \
  --verify-parity --html report.html
```
Reports honest `parity_report.tokenizer_mode`:
- `"native_exact"` — native CLI/Rust deterministic exact block-hash and BPE boundary parity check.
- `"external_token_ids"` — caller-supplied token IDs (e.g., HuggingFace `tokenizers` or `tiktoken` via Python SDK) for exact serving-engine vocabulary parity.
- `"approximate_wasm"` — browser/WASM pure-Rust heuristic tokenizer (never disguised as exact serving-engine tokenization).

### 2. Calibrate Against Live Prometheus or JSON Metrics (`prefixlens calibrate`)
```bash
./target/release/prefixlens calibrate \
  --trace mcp60.jsonl \
  --metrics fixtures/golden/vllm_prom_sample.prom \
  --engine vllm --block-size 16 --model llama-3.1-70b --precision bf16 \
  --max-mae 0.05 --format md
```
> **Fixture honesty note:** `fixtures/golden/vllm_prom_sample.prom` and `fixtures/golden/sglang_prom_sample.json` are **synthetic sample fixtures** (not live GPU scrapes), included solely for deterministic offline tests and CLI/WASM reproduction. See [Zero-Cost Calibration Guide](docs/calibration.md) to compare against live vLLM / SGLang `/metrics`.

Computes `observed_hit_rate` (`EXACT`), `simulated_hit_rate` (`SIMULATED`), `mae`, `bias` (`simulated - observed`), optional TTFT histogram p50/p95 buckets, and `PASS` / `WARN` / `FAIL` status.

### 3. Deterministic Top-3 Cheapest Fixes (`prefixlens patch`)
```bash
./target/release/prefixlens patch mcp60.jsonl --top 3 --max-risk medium --format diff
```
Zero LLM calls. Ranks fixes strictly by `(risk_tier ASC, monthly_savings_usd DESC)` with unified diffs and verified re-simulated deltas.

### 4. CI / PR Regression & Blast-Radius Gates (`prefixlens ci-check`)
```bash
./target/release/prefixlens ci-check baseline.jsonl candidate.jsonl \
  --engine vllm --model llama-3.1-70b \
  --max-hit-rate-drop 2.0 \
  --fail-on-blast-radius-usd 100.0 \
  --verify-parity --format md
```
Exit codes: `0` pass, `1` gate/parity/lint failure, `2` invalid input.

### 5. Python SDK (`PyO3` / `maturin`)
```python
import prefixlens

jsonl = prefixlens.generate_sample("mcp_unsorted_tools", requests=60, seed=42)
rep = prefixlens.analyze(jsonl, {"engine": "vllm", "block_size": 16}, verify_parity=True)
# Uses synthetic sample fixture (not a live GPU scrape):
cal = prefixlens.calibrate(jsonl, open("fixtures/golden/vllm_prom_sample.prom").read())
top = prefixlens.patch(jsonl, top=3, max_risk="medium")
golden = prefixlens.verify_golden_parity()
```

### 6. WASM Web App & Single-File HTML Report
```bash
wasm-pack build crates/prefixlens-wasm --target web --out-dir ../../packages/web/src/wasm-pkg --release
npm --prefix packages/web run build
```

---

## Provenance Honesty Model
- **`EXACT`** — token counts, infinite-cache block hit rate, `kv_bytes_per_token` from model `config.json`, observed Prometheus counters.
- **`SIMULATED`** — LRU pool eviction, multi-replica routing comparison, miss-ratio curve, turn-by-turn cliffs.
- **`ESTIMATED`** — analytical first-order prefill latency (TTFT), HBM KV read overhead, dual self-hosted GPU / API cost projections.

## Documentation
- [Canonical IR & RedactedBundle Spec](docs/ir-spec.md)
- [Zero-Cost Calibration Guide](docs/calibration.md)
- [Security & Privacy Architecture](docs/security.md)

## License
Apache-2.0 — see [LICENSE](LICENSE).
