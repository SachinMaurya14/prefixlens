"""PrefixLens Python SDK — backed by the Rust prefixlens-core engine."""

from __future__ import annotations

import json
from typing import Any, Mapping, Sequence

from . import _prefixlens
from .pytest_plugin import (
    assert_max_regression,
    assert_min_hit_rate,
    assert_no_high_risk_breakers,
)

__version__ = "0.2.0"
__all__ = [
    "__version__",
    "analyze",
    "analyze_events",
    "diff",
    "calibrate",
    "patch",
    "verify_golden_parity",
    "export_redacted_bundle",
    "lint",
    "generate_sample",
    "list_presets",
    "attach_external_token_ids",
    "assert_min_hit_rate",
    "assert_no_high_risk_breakers",
    "assert_max_regression",
]


def _dump_cfg(config: Mapping[str, Any] | None) -> str | None:
    return json.dumps(dict(config)) if config is not None else None


def analyze(
    jsonl: str,
    config: Mapping[str, Any] | None = None,
    *,
    verify_parity: bool = False,
) -> dict[str, Any]:
    """Analyze JSONL prompt logs or agent trajectories and return the structured v2.0 report dict."""
    cfg = dict(config) if config is not None else {}
    if verify_parity:
        cfg["verify_parity"] = True
    return json.loads(_prefixlens.analyze_jsonl_json(jsonl, _dump_cfg(cfg)))


def analyze_events(
    events: Sequence[Mapping[str, Any]],
    config: Mapping[str, Any] | None = None,
    *,
    verify_parity: bool = False,
) -> dict[str, Any]:
    """Analyze canonical TraceEvent dicts (supports optional `external_token_ids`)."""
    cfg = dict(config) if config is not None else {}
    if verify_parity:
        cfg["verify_parity"] = True
    return json.loads(_prefixlens.analyze_events_json(json.dumps(list(events)), _dump_cfg(cfg)))


def diff(
    baseline_jsonl: str,
    candidate_jsonl: str,
    config: Mapping[str, Any] | None = None,
    *,
    min_hit_rate_delta_pp: float | None = None,
    max_monthly_cost_delta_usd: float | None = None,
    max_hit_rate_drop_pp: float | None = None,
    fail_on_blast_radius_usd: float | None = None,
) -> dict[str, Any]:
    """Compare baseline vs candidate JSONL traces and evaluate CI regression/blast-radius gates."""
    return json.loads(
        _prefixlens.diff_jsonl_json(
            baseline_jsonl,
            candidate_jsonl,
            _dump_cfg(config),
            min_hit_rate_delta_pp,
            max_monthly_cost_delta_usd,
            max_hit_rate_drop_pp,
            fail_on_blast_radius_usd,
        )
    )


def calibrate(
    trace_jsonl: str,
    metrics_text: str,
    config: Mapping[str, Any] | None = None,
    *,
    max_mae: float = 0.05,
    metrics_source: str = "python",
) -> dict[str, Any]:
    """Compare simulated hit rate & TTFT against live Prometheus text or JSON metrics."""
    return json.loads(
        _prefixlens.calibrate_json(
            trace_jsonl,
            metrics_text,
            _dump_cfg(config),
            max_mae,
            metrics_source,
        )
    )


def patch(
    jsonl: str,
    config: Mapping[str, Any] | None = None,
    *,
    top: int = 3,
    max_risk: str = "medium",
) -> dict[str, Any]:
    """Emit deterministic Top-K lowest-risk, highest-savings unified diffs (zero LLM calls)."""
    return json.loads(_prefixlens.patch_json(jsonl, _dump_cfg(config), top, max_risk))


def verify_golden_parity() -> dict[str, Any]:
    """Run embedded block-alignment (16/32/64) and BPE boundary-merge golden vectors."""
    return json.loads(_prefixlens.verify_golden_parity_json())


def export_redacted_bundle(
    jsonl: str,
    config: Mapping[str, Any] | None = None,
) -> dict[str, Any]:
    """Export a privacy-safe HMAC-salted redacted proof bundle dict."""
    return json.loads(_prefixlens.export_redacted_bundle_json(jsonl, _dump_cfg(config)))


def lint(file_name: str, content: str) -> list[dict[str, Any]]:
    """Statically lint prompt templates or tool JSON definitions before traffic exists."""
    return json.loads(_prefixlens.lint_template_json(file_name, content))


def generate_sample(
    scenario: str = "mcp_unsorted_tools",
    requests: int = 120,
    seed: int = 42,
) -> str:
    """Generate deterministic synthetic disaster JSONL traces."""
    return _prefixlens.generate_sample(scenario, requests, seed)


def list_presets() -> dict[str, Any]:
    """Return embedded verified model, hardware, and pricing presets."""
    return json.loads(_prefixlens.list_presets_json())


def attach_external_token_ids(
    events: Sequence[Mapping[str, Any]],
    encode_fn: Any,
) -> list[dict[str, Any]]:
    """Attach exact model token IDs from HuggingFace `tokenizers` or `tiktoken`.

    When passed to `analyze_events()`, `parity_report["tokenizer_mode"]` is reported
    as `"external_token_ids"`.
    """
    out: list[dict[str, Any]] = []
    for ev in events:
        copy = dict(ev)
        joined = "\n".join(str(seg.get("content", "")) for seg in copy.get("segments", []))
        copy["external_token_ids"] = [int(t) for t in encode_fn(joined)]
        out.append(copy)
    return out
