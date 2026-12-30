# prefixlens (Python SDK)

Python bindings (PyO3) for **PrefixLens** — backed by the pure-Rust `prefixlens-core` engine.

```python
import prefixlens

jsonl = prefixlens.generate_sample("mcp_unsorted_tools", requests=80, seed=42)
report = prefixlens.analyze(jsonl, {"engine": "vllm", "model_id": "llama-3.1-70b", "precision": "fp8"})
prefixlens.assert_min_hit_rate(report, min_percent=20.0)
```

See the main repository README for full CLI, WASM web app, GitHub Action, and calibration documentation.
