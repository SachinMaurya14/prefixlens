"""Python SDK & cross-target parity tests (CLI == Python PyO3) for PrefixLens v0.2.0."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import pytest

import prefixlens

ROOT = Path(__file__).resolve().parents[2]
CLI_BIN = ROOT / "target" / "release" / "prefixlens"
VLLM_PROM = ROOT / "fixtures" / "golden" / "vllm_prom_sample.prom"
SGLANG_JSON = ROOT / "fixtures" / "golden" / "sglang_prom_sample.json"


def test_version_and_golden_parity() -> None:
    assert prefixlens.__version__ == "0.2.0"
    g = prefixlens.verify_golden_parity()
    assert g["golden_parity_passed"] is True
    assert g["golden_checks_run"] == g["golden_checks_passed"]
    assert g["golden_checks_run"] >= 10


def test_presets_and_sample_generation() -> None:
    presets = prefixlens.list_presets()
    model_ids = {m["id"] for m in presets["models"]}
    assert {"llama-3.1-8b", "llama-3.1-70b", "qwen-2.5-7b", "deepseek-v3"}.issubset(model_ids)

    jsonl = prefixlens.generate_sample("mcp_unsorted_tools", requests=40, seed=42)
    assert len(jsonl.strip().splitlines()) == 40


def test_analyze_diff_and_pytest_helpers() -> None:
    base_jsonl = prefixlens.generate_sample("rag_timestamp_header", requests=40, seed=42)
    rep = prefixlens.analyze(
        base_jsonl,
        {
            "engine": "vllm",
            "block_size": 16,
            "model_id": "llama-3.1-70b",
            "precision": "fp8",
            "kv_budget_gb": 64.0,
        },
        verify_parity=True,
    )
    assert rep["report_schema_version"] == "2.0"
    assert rep["metrics"]["kv_bytes_per_token"] == 163_840
    assert rep["parity_report"]["tokenizer_mode"] == "native_exact"
    assert rep["parity_report"]["golden_parity_passed"] is True
    assert rep["metrics"]["infinite_cached_tokens"] + rep["metrics"]["infinite_uncached_tokens"] == rep["metrics"]["total_prompt_tokens"]
    assert rep["refactor_comparison"]["hit_rate_delta_pp"] > 10.0

    with pytest.raises(AssertionError, match="high-risk"):
        prefixlens.assert_no_high_risk_breakers(rep)

    # Identical baseline vs candidate must pass gate
    d = prefixlens.diff(base_jsonl, base_jsonl, min_hit_rate_delta_pp=-1.0)
    prefixlens.assert_max_regression(d)

    # Blast-radius budget gate must fail when candidate waste exceeds threshold
    d_blast = prefixlens.diff(base_jsonl, base_jsonl, fail_on_blast_radius_usd=0.5)
    assert d_blast["passed"] is False
    assert any("blast radius" in r for r in d_blast["gate_reasons"])


def test_calibrate_prometheus_and_json() -> None:
    jsonl = prefixlens.generate_sample("mcp_unsorted_tools", requests=60, seed=42)
    cfg = {"engine": "vllm", "block_size": 16, "model_id": "llama-3.1-70b", "precision": "bf16"}
    cal = prefixlens.calibrate(jsonl, VLLM_PROM.read_text(encoding="utf-8"), cfg, max_mae=0.05)
    assert cal["calibration_status"] == "PASS"
    assert cal["mae"] <= 0.05
    assert cal["observed_ttft_p50_ms"] is not None
    assert len(cal["ttft_buckets"]) == 6

    sg_cal = prefixlens.calibrate(jsonl, SGLANG_JSON.read_text(encoding="utf-8"), cfg, max_mae=0.05)
    assert sg_cal["calibration_status"] == "PASS"


def test_patch_top_k_deterministic() -> None:
    jsonl = prefixlens.generate_sample("rag_timestamp_header", requests=60, seed=42)
    p = prefixlens.patch(jsonl, {"engine": "vllm", "model_id": "llama-3.1-70b"}, top=3, max_risk="medium")
    assert len(p["patches"]) >= 1
    assert len(p["patches"]) <= 3
    assert "--- a/prompt" in p["patches"][0]["unified_diff"]
    assert p["projected_hit_rate"] >= p["baseline_hit_rate"]


def test_trajectory_cliffs_detected() -> None:
    jsonl = prefixlens.generate_sample("mcp_unsorted_tools", requests=48, seed=42)
    rep = prefixlens.analyze(jsonl, {"engine": "vllm", "block_size": 16})
    cliff_types = {c["cliff_type"] for c in rep["trajectory_cliffs"]}
    assert "TOOL_SCHEMA_MUTATION" in cliff_types
    assert "SYSTEM_REMINDER_INJECTION" in cliff_types


def test_redacted_bundle_strips_raw_text() -> None:
    jsonl = prefixlens.generate_sample("rag_timestamp_header", requests=24, seed=9)
    bundle = prefixlens.export_redacted_bundle(jsonl, {"redact_salt": "ci-salt-99"})
    assert bundle["report"]["redacted"] is True
    assert "financial compliance and policy assistant" not in json.dumps(bundle)


def test_static_linter_and_external_token_bridge() -> None:
    findings = prefixlens.lint(
        "tools.json",
        '[{"name":"zeta","parameters":{"b":1,"a":2}},{"name":"alpha","parameters":{"c":1}}]',
    )
    assert any(f["rule_code"] == "PL003" for f in findings)

    ev = [
        {
            "request_id": "ext_1",
            "segments": [{"role": "system", "kind": "static_instructions", "content": "alpha beta"}],
        },
        {
            "request_id": "ext_2",
            "segments": [{"role": "system", "kind": "static_instructions", "content": "alpha beta"}],
        },
    ]
    enriched = prefixlens.attach_external_token_ids(
        ev,
        lambda s: [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160],
    )
    rep = prefixlens.analyze_events(enriched, {"engine": "vllm", "block_size": 16}, verify_parity=True)
    assert rep["metrics"]["infinite_cached_tokens"] == 16
    assert rep["parity_report"]["tokenizer_mode"] == "external_token_ids"
    assert rep["parity_report"]["golden_parity_passed"] is True


def test_cli_python_cross_target_parity(tmp_path: Path) -> None:
    if not CLI_BIN.exists():
        pytest.skip(f"CLI binary not built at {CLI_BIN}")

    sample_path = tmp_path / "parity.jsonl"
    jsonl = prefixlens.generate_sample("coding_agent_compaction", requests=48, seed=123)
    sample_path.write_text(jsonl, encoding="utf-8")

    cfg = {
        "engine": "trtllm",
        "block_size": 32,
        "model_id": "deepseek-v3",
        "precision": "bf16",
        "kv_budget_gb": 32.0,
        "replicas": 4,
    }
    py_rep = prefixlens.analyze(jsonl, cfg, verify_parity=True)

    proc = subprocess.run(
        [
            str(CLI_BIN),
            "scan",
            str(sample_path),
            "--engine",
            "trtllm",
            "--block-size",
            "32",
            "--model",
            "deepseek-v3",
            "--precision",
            "bf16",
            "--kv-budget-gb",
            "32",
            "--replicas",
            "4",
            "--verify-parity",
            "--format",
            "json",
        ],
        capture_output=True,
        text=True,
        check=True,
    )
    cli_rep = json.loads(proc.stdout)

    assert cli_rep["metrics"]["total_prompt_tokens"] == py_rep["metrics"]["total_prompt_tokens"]
    assert cli_rep["metrics"]["infinite_cached_tokens"] == py_rep["metrics"]["infinite_cached_tokens"]
    assert cli_rep["metrics"]["infinite_hit_rate"] == py_rep["metrics"]["infinite_hit_rate"]
    assert cli_rep["metrics"]["simulated_hit_rate"] == py_rep["metrics"]["simulated_hit_rate"]
    assert cli_rep["metrics"]["kv_bytes_per_token"] == py_rep["metrics"]["kv_bytes_per_token"]
    assert cli_rep["cost"]["monthly_cost_current_usd"] == py_rep["cost"]["monthly_cost_current_usd"]
    assert cli_rep["refactor_comparison"]["refactored_hit_rate"] == py_rep["refactor_comparison"]["refactored_hit_rate"]
    assert cli_rep["parity_report"]["golden_parity_passed"] == py_rep["parity_report"]["golden_parity_passed"]
    assert cli_rep["parity_report"]["block_alignment_misses_count"] == py_rep["parity_report"]["block_alignment_misses_count"]
    assert len(cli_rep["trajectory_cliffs"]) == len(py_rep["trajectory_cliffs"])
    assert len(cli_rep["top_patches"]) == len(py_rep["top_patches"])
