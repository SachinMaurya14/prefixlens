"""Pytest assertion helpers for PrefixLens CI cache-regression gating."""

from __future__ import annotations

from typing import Any, Mapping


def assert_min_hit_rate(
    report: Mapping[str, Any],
    min_percent: float,
    *,
    simulated: bool = False,
) -> None:
    """Assert that exact (or simulated) prefix cache hit rate meets `min_percent` (0-100)."""
    metrics = report["metrics"]
    key = "simulated_hit_rate" if simulated else "infinite_hit_rate"
    actual_pct = float(metrics[key]) * 100.0
    if actual_pct < min_percent:
        label = "simulated" if simulated else "infinite-cache"
        raise AssertionError(
            f"PrefixLens gate failed: {label} hit rate {actual_pct:.2f}% < minimum {min_percent:.2f}%"
        )


def assert_no_high_risk_breakers(report: Mapping[str, Any]) -> None:
    """Assert that zero high-severity cache breakers exist in the analyzed trace."""
    high = [b for b in report.get("breakers", []) if b.get("severity") == "high"]
    if high:
        summary = ", ".join(f"{b['rule_code']} ({b['category']})" for b in high)
        raise AssertionError(f"PrefixLens gate failed: high-risk cache breaker(s): {summary}")


def assert_max_regression(diff_report: Mapping[str, Any]) -> None:
    """Assert that a `prefixlens.diff(...)` result passed all configured CI gates."""
    if not diff_report.get("passed", False):
        reasons = "; ".join(diff_report.get("gate_reasons", ["unknown regression"]))
        raise AssertionError(f"PrefixLens diff gate failed: {reasons}")
