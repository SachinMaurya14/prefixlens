import { useState } from 'react';
import type {
  BpeBoundaryWarning,
  BreakerFinding,
  RefactorComparison,
  RefactorPatch,
  TopPatchEntry,
} from '../types';
import { formatInt, formatPct, formatUsd, ProvenanceBadge, RiskBadge } from './ProvenanceBadge';

interface Props {
  breakers: BreakerFinding[];
  bpeWarnings: BpeBoundaryWarning[];
  patches: RefactorPatch[];
  topPatches: TopPatchEntry[];
  comparison: RefactorComparison;
  interactive: boolean;
  onTogglePatch: (patchId: string) => void;
}

function UnifiedDiffBlock({ diff }: { diff: string }) {
  return (
    <div className="unified-diff scroller" role="region" aria-label="Unified diff">
      {diff.split('\n').map((line, i) => {
        if (!line && i === diff.split('\n').length - 1) return null;
        const cls = line.startsWith('+++') || line.startsWith('---') || line.startsWith('@@')
          ? 'diff-line diff-line-hdr'
          : line.startsWith('+')
          ? 'diff-line diff-line-add'
          : line.startsWith('-')
          ? 'diff-line diff-line-del'
          : 'diff-line';
        return (
          <div key={i} className={cls}>
            {line}
          </div>
        );
      })}
    </div>
  );
}

function formatSignedPp(v: number): string {
  const clean = Math.abs(v) < 0.005 ? 0 : v;
  return `${clean >= 0 ? '+' : ''}${clean.toFixed(2)}pp`;
}

function formatSavingsMs(v: number): string {
  if (Math.abs(v) < 0.005) return '0.00 ms';
  return `${v > 0 ? '-' : '+'}${Math.abs(v).toFixed(2)} ms`;
}

export function DiffRefactorPanel({
  breakers,
  bpeWarnings,
  patches,
  topPatches,
  comparison,
  interactive,
  onTogglePatch,
}: Props) {
  const [copiedId, setCopiedId] = useState<string | null>(null);

  function copyDiff(id: string, diff: string) {
    if (!navigator.clipboard?.writeText) return;
    void navigator.clipboard
      .writeText(diff)
      .then(() => {
        setCopiedId(id);
        setTimeout(() => setCopiedId((cur) => (cur === id ? null : cur)), 1500);
      })
      .catch(() => {
        // Clipboard permission unavailable; leave button state unchanged.
      });
  }

  const targetModeLabel =
    comparison.applied_patch_ids.length === 0
      ? 'Projected Target (All Recommended)'
      : `Selected Patch Stack (${comparison.applied_patch_ids.length} active)`;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <div className="kpi-strip">
        <div className="kpi-cell">
          <div className="kpi-head">
            <span className="kpi-label">{targetModeLabel}</span>
            <ProvenanceBadge tag="exact" />
          </div>
          <div className="kpi-value" style={{ fontSize: 18 }}>
            {formatPct(comparison.baseline_hit_rate)} → <span className="tone-hit">{formatPct(comparison.refactored_hit_rate)}</span>
          </div>
          <div className="kpi-sub mono">
            {formatSignedPp(comparison.hit_rate_delta_pp)} · max {formatPct(comparison.theoretical_static_max_hit_rate)}
          </div>
        </div>
        <div className="kpi-cell">
          <div className="kpi-head">
            <span className="kpi-label">Est. Prefill TTFT</span>
            <ProvenanceBadge tag="estimated" />
          </div>
          <div className="kpi-value" style={{ fontSize: 18 }}>
            {comparison.baseline_ttft_ms.toFixed(2)} → <span className="tone-hit">{comparison.refactored_ttft_ms.toFixed(2)} ms</span>
          </div>
          <div className="kpi-sub mono">delta {comparison.ttft_delta_ms.toFixed(2)} ms</div>
        </div>
        <div className="kpi-cell">
          <div className="kpi-head">
            <span className="kpi-label">Est. Monthly Savings</span>
            <ProvenanceBadge tag="estimated" />
          </div>
          <div className="kpi-value tone-hit" style={{ fontSize: 18 }}>
            {formatUsd(comparison.monthly_savings_usd)}/mo
          </div>
          <div className="kpi-sub mono">
            {formatUsd(comparison.baseline_monthly_cost_usd)} → {formatUsd(comparison.refactored_monthly_cost_usd)}
          </div>
        </div>
      </div>

      {topPatches.length > 0 && (
        <section className="panel" aria-labelledby="top-patches-title">
          <div className="panel-header">
            <h2 id="top-patches-title">Top-{topPatches.length} Cheapest Fixes (Ranked: Risk ASC, Savings DESC)</h2>
            <span className="badge badge-exact">DETERMINISTIC · ZERO LLM</span>
          </div>
          <p className="panel-desc">
            Copy unified diffs directly into your prompt/serializer pipeline. Every delta is verified by re-simulation.
          </p>
          <div className="patch-list">
            {topPatches.map((tp) => (
              <div key={tp.patch_id} className="patch-item">
                <div className="patch-head">
                  <div className="patch-title-group">
                    <span className="badge mono">#{tp.rank}</span>
                    <span style={{ fontWeight: 600 }}>{tp.title}</span>
                    <span className="badge mono">{tp.rule_code}</span>
                    <RiskBadge level={tp.risk} />
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <span className="mono" style={{ fontSize: 11.5 }}>
                      <span className={tp.hit_rate_delta_pp >= 0 ? 'tone-hit' : 'tone-warn'}>
                        {formatSignedPp(tp.hit_rate_delta_pp)}
                      </span>{' '}
                      · {formatUsd(tp.monthly_savings_usd)}/mo · {formatSavingsMs(tp.ttft_savings_ms)}
                    </span>
                    <button
                      type="button"
                      id={`copy-patch-${tp.patch_id}`}
                      className="btn btn-sm"
                      onClick={() => copyDiff(tp.patch_id, tp.unified_diff)}
                    >
                      {copiedId === tp.patch_id ? 'Copied' : 'Copy patch'}
                    </button>
                  </div>
                </div>
                <div className="kpi-sub">{tp.verification_note}</div>
                <UnifiedDiffBlock diff={tp.unified_diff} />
              </div>
            ))}
          </div>
        </section>
      )}

      <section className="panel">
        <div className="panel-header">
          <h2>Detected Cache Breakers (Ranked by Blast Radius)</h2>
          <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{breakers.length} finding(s)</span>
        </div>
        {breakers.length === 0 ? (
          <p className="panel-desc">No prefix-cache breakers detected in this trace.</p>
        ) : (
          <div className="table-wrap scroller">
            <table>
              <thead>
                <tr>
                  <th>Rule</th>
                  <th>Severity</th>
                  <th>Category &amp; Recommendation</th>
                  <th className="num">Affected</th>
                  <th className="num">Blast Radius</th>
                  <th className="num">Est. Waste/mo</th>
                </tr>
              </thead>
              <tbody>
                {breakers.map((b) => (
                  <tr key={b.id}>
                    <td className="mono">{b.rule_code}</td>
                    <td><RiskBadge level={b.severity} /></td>
                    <td>
                      <div style={{ fontWeight: 600 }}>{b.category.replace(/_/g, ' ')}</div>
                      <div className="kpi-sub">{b.summary}</div>
                      <div className="kpi-sub" style={{ marginTop: 3 }}><strong>Fix:</strong> {b.recommendation}</div>
                      <div className="diff-box" style={{ marginTop: 5 }}>{b.sample_preview}</div>
                    </td>
                    <td className="num">{formatInt(b.affected_requests)}</td>
                    <td className="num">{formatInt(b.blast_radius_tokens)} toks</td>
                    <td className="num tone-bad">{formatUsd(b.estimated_monthly_waste_usd)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      <section className="panel">
        <div className="panel-header">
          <h2>Interactive What-If Patch Stack</h2>
          <span className="kpi-sub">
            {interactive
              ? 'All unchecked = previewing full recommended stack above; toggle any box to isolate a subset'
              : 'Static report snapshot'}
          </span>
        </div>
        {patches.length === 0 ? (
          <p className="panel-desc">No automated refactors needed.</p>
        ) : (
          <div className="patch-list">
            {patches.map((p) => (
              <div key={p.id} className="patch-item">
                <div className="patch-head">
                  <div className="patch-title-group">
                    <input
                      type="checkbox"
                      id={`chk-${p.id}`}
                      checked={p.applied}
                      disabled={!interactive}
                      onChange={() => onTogglePatch(p.id)}
                    />
                    <label htmlFor={`chk-${p.id}`} style={{ fontWeight: 600, cursor: interactive ? 'pointer' : 'default' }}>
                      {p.title}
                    </label>
                    <RiskBadge level={p.risk} />
                  </div>
                  <div className="mono" style={{ fontSize: 11.5 }}>
                    <span className={p.projected_hit_rate_delta_pp >= 0 ? 'tone-hit' : 'tone-warn'}>
                      {formatSignedPp(p.projected_hit_rate_delta_pp)}
                    </span>{' '}
                    · {formatUsd(p.projected_monthly_savings_usd)}/mo · {formatSavingsMs(p.projected_ttft_savings_ms)}
                  </div>
                </div>
                <p className="panel-desc">{p.description}</p>
                <div className="diff-grid">
                  <div className="diff-box">
                    <span className="diff-label tone-bad">Before</span>
                    {p.before_snippet}
                  </div>
                  <div className="diff-box">
                    <span className="diff-label tone-hit">After</span>
                    {p.after_snippet}
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {bpeWarnings.length > 0 && (
        <section className="panel">
          <div className="panel-header">
            <h2>BPE Boundary-Merge Audit</h2>
            <ProvenanceBadge tag="exact" />
          </div>
          <p className="panel-desc">Adjacent segments without delimiters shifted token IDs across the boundary.</p>
          <div className="table-wrap scroller">
            <table>
              <thead>
                <tr>
                  <th>Request</th>
                  <th>Boundary Preview</th>
                  <th className="num">Separate</th>
                  <th className="num">Merged</th>
                  <th className="num">Delta</th>
                </tr>
              </thead>
              <tbody>
                {bpeWarnings.map((w, i) => (
                  <tr key={`${w.request_id}-${w.segment_index}-${i}`}>
                    <td className="mono">{w.request_id}</td>
                    <td className="mono">{w.preview}</td>
                    <td className="num">{w.separate_tokens}</td>
                    <td className="num">{w.merged_tokens}</td>
                    <td className="num tone-warn">{w.delta_tokens >= 0 ? `+${w.delta_tokens}` : w.delta_tokens}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}
    </div>
  );
}
