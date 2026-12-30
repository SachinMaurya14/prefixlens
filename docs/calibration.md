# Zero-Cost Live Calibration Guide (`v0.2.0`)

PrefixLens runs 100% on CPU with **\$0 GPU spend**. You can verify simulator accuracy both offline against bundled sample fixtures and online against live **vLLM** / **SGLang** / **TensorRT-LLM** Prometheus counters.

## 1. Quick Offline Calibration Check (Bundled Fixture)
Reproduce the reference calibration check immediately with zero GPUs:

```bash
./target/release/prefixlens gen-sample --scenario mcp_unsorted_tools --requests 60 --seed 42 --output /tmp/mcp60.jsonl
./target/release/prefixlens calibrate \
  --trace /tmp/mcp60.jsonl \
  --metrics fixtures/golden/vllm_prom_sample.prom \
  --engine vllm --block-size 16 --model llama-3.1-70b --precision bf16 \
  --max-mae 0.05 --format md
```

> **Note:** Both `fixtures/golden/vllm_prom_sample.prom` and `fixtures/golden/sglang_prom_sample.json` are **synthetic sample fixtures** (not live GPU scrapes), constructed to match the deterministic `mcp_unsorted_tools` demo trace (`60` requests, seed `42`, `block_size=16`) for automated tests and zero-GPU reproduction.

Both Prometheus text exposition (`fixtures/golden/vllm_prom_sample.prom`) and JSON snapshots (`fixtures/golden/sglang_prom_sample.json`) are supported.

Supported metric names:
- Counters: `vllm:prefix_cache_hits_total`, `vllm:prefix_cache_queries_total`, `sglang:prefix_cache_hits_total`, `sglang:prefix_cache_queries_total`, `trtllm:prefix_cache_hits_total`, `trtllm:prefix_cache_queries_total`, generic `prefix_cache_hits_total` / `prefix_cache_queries_total`
- Gauges: `vllm:gpu_prefix_cache_hit_rate`, `sglang:cache_hit_rate`, `trtllm:kv_cache_hit_rate`
- Histograms: `time_to_first_token_seconds_bucket` (prefixed or unprefixed)

Status bands:
- `PASS`: `mae <= max_mae` (default `0.05`)
- `WARN`: `max_mae < mae <= 2 * max_mae`
- `FAIL`: `mae > 2 * max_mae` (exits `1`)

## 2. Live Free-Tier GPU Smoke Test (vLLM / SGLang)
Spin up a small open model (e.g. `Qwen/Qwen2.5-0.5B-Instruct`) on a free-tier T4 notebook:

```bash
pip install vllm prefixlens
vllm serve Qwen/Qwen2.5-0.5B-Instruct --enable-prefix-caching --block-size 16 --port 8000
```

Replay a trace sequentially, scrape `/metrics` to `live.prom`, and run:

```bash
curl -s http://localhost:8000/metrics > live.prom
prefixlens calibrate --trace demo.jsonl --metrics live.prom --engine vllm --block-size 16 --model qwen-2.5-7b --max-mae 0.05
```

For exact parity with a live serving engine's BPE vocabulary, pre-tokenize via Python `prefixlens.attach_external_token_ids(events, enc.encode)` so `parity_report.tokenizer_mode` reads `"external_token_ids"`.

## 3. Browser WASM Calibration
Open the standalone PrefixLens web app → **Overview** tab → expand the **Calibration MAE** drawer and drop any `.prom` or `.json` metrics snapshot to compare live in WebAssembly with zero upload.
