import { useEffect, useState } from 'react';
import type {
  MissRatioPoint,
  ReuseDistanceBucket,
  RoutingComparison,
  RoutingPolicy,
  TrajectoryCliff,
  TurnDecayPoint,
} from '../types';
import { formatInt, ProvenanceBadge } from './ProvenanceBadge';

function cliffShort(t: TrajectoryCliff['cliff_type']): string {
  switch (t) {
    case 'TOOL_SCHEMA_MUTATION':
      return 'TOOL';
    case 'CONTEXT_COMPACTION_RESET':
      return 'COMPACT';
    case 'SYSTEM_REMINDER_INJECTION':
      return 'REMIND';
  }
}

export function TurnDecayChart({
  data,
  cliffs,
}: {
  data: TurnDecayPoint[];
  cliffs: TrajectoryCliff[];
}) {
  const [selectedTurn, setSelectedTurn] = useState<number | null>(
    cliffs.length > 0 ? cliffs[0].turn_idx : null
  );

  useEffect(() => {
    setSelectedTurn(cliffs.length > 0 ? cliffs[0].turn_idx : null);
  }, [cliffs]);

  if (!data.length) {
    return (
      <section className="panel">
        <div className="panel-header">
          <h2>Multi-Turn Trajectory Decay</h2>
          <ProvenanceBadge tag="simulated" />
        </div>
        <p className="panel-desc">No multi-turn session data detected.</p>
      </section>
    );
  }
  const w = 540;
  const h = 230;
  const padL = 42;
  const padB = 34;
  const padT = 26;
  const padR = 14;
  const chartW = w - padL - padR;
  const chartH = h - padT - padB;
  const barW = Math.max(12, Math.min(42, chartW / data.length - 8));

  const cliffsByTurn = new Map<number, TrajectoryCliff[]>();
  for (const c of cliffs) {
    const arr = cliffsByTurn.get(c.turn_idx) ?? [];
    arr.push(c);
    cliffsByTurn.set(c.turn_idx, arr);
  }

  const activeCliffs = selectedTurn !== null ? cliffsByTurn.get(selectedTurn) ?? [] : [];

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>Multi-Turn Trajectory Decay &amp; Prefix Cliffs</h2>
        <ProvenanceBadge tag="simulated" />
      </div>
      <p className="panel-desc">
        Annotated markers indicate turn-by-turn tool churn, compaction resets, or mid-loop reminder injections. Click a turn marker to inspect lost tokens.
      </p>
      <svg
        className="chart-svg"
        viewBox={`0 0 ${w} ${h}`}
        role="img"
        aria-label="Turn-by-turn cache hit rate bar chart with prefix cliff markers"
      >
        {[0, 0.25, 0.5, 0.75, 1].map((t) => {
          const y = padT + chartH * (1 - t);
          return (
            <g key={t}>
              <line x1={padL} y1={y} x2={w - padR} y2={y} stroke="var(--border)" strokeDasharray="2 3" />
              <text
                x={padL - 6}
                y={y + 3}
                textAnchor="end"
                fontSize={9.5}
                fill="var(--ink-muted)"
                fontFamily="var(--font-mono)"
              >
                {Math.round(t * 100)}%
              </text>
            </g>
          );
        })}
        {data.map((d, i) => {
          const step = chartW / data.length;
          const x = padL + i * step + (step - barW) / 2;
          const hitH = d.hit_rate * chartH;
          const evH = d.evicted_rate * chartH;
          const turnCliffs = cliffsByTurn.get(d.turn_index) ?? [];
          const hasCliff = turnCliffs.length > 0;
          const isSelected = selectedTurn === d.turn_index;
          const cx = x + barW / 2;

          return (
            <g
              key={d.turn_index}
              style={{ cursor: hasCliff ? 'pointer' : 'default' }}
              onClick={() => hasCliff && setSelectedTurn(d.turn_index)}
            >
              <title>{`Turn ${d.turn_index}: Hit ${(d.hit_rate * 100).toFixed(1)}%, Evicted ${(d.evicted_rate * 100).toFixed(1)}% (${d.requests} reqs)${hasCliff ? ` | ${turnCliffs.map((c) => c.cliff_type).join(', ')}` : ''}`}</title>
              <rect
                x={x}
                y={padT + chartH - hitH}
                width={barW}
                height={Math.max(1, hitH)}
                fill={hasCliff ? 'var(--bad)' : 'var(--hit)'}
                fillOpacity={isSelected ? 1 : 0.85}
                stroke={isSelected ? 'var(--ink)' : 'none'}
                strokeWidth={isSelected ? 1.5 : 0}
                rx={1}
              />
              {evH > 0.5 && (
                <rect
                  x={x}
                  y={padT + chartH - hitH - evH}
                  width={barW}
                  height={evH}
                  fill="var(--warn)"
                />
              )}
              {hasCliff && (
                <g>
                  <line
                    x1={cx}
                    y1={padT - 8}
                    x2={cx}
                    y2={padT + chartH - hitH - evH}
                    stroke="var(--bad)"
                    strokeWidth={1}
                    strokeDasharray="2 2"
                  />
                  <polygon
                    points={`${cx},${padT - 2} ${cx - 4.5},${padT - 10} ${cx + 4.5},${padT - 10}`}
                    fill={isSelected ? 'var(--accent)' : 'var(--bad)'}
                  />
                  <text
                    x={cx}
                    y={padT - 13}
                    textAnchor="middle"
                    fontSize={turnCliffs.length > 1 ? 7 : 8}
                    fontWeight={600}
                    fontFamily="var(--font-mono)"
                    fill={isSelected ? 'var(--accent)' : 'var(--bad)'}
                  >
                    {turnCliffs.length > 1
                      ? turnCliffs.map((c) => cliffShort(c.cliff_type).slice(0, 3)).join('+')
                      : cliffShort(turnCliffs[0].cliff_type)}
                  </text>
                </g>
              )}
              <text
                x={cx}
                y={h - 14}
                textAnchor="middle"
                fontSize={10}
                fontWeight={isSelected ? 700 : 400}
                fill={isSelected ? 'var(--accent)' : 'var(--ink-muted)'}
                fontFamily="var(--font-mono)"
              >
                T{d.turn_index}
              </text>
            </g>
          );
        })}
      </svg>

      <div className="chart-legend">
        <span><span className="legend-dot" style={{ background: 'var(--hit)' }} />Hit rate</span>
        <span><span className="legend-dot" style={{ background: 'var(--warn)' }} />Eviction loss</span>
        <span><span className="legend-dot" style={{ background: 'var(--bad)' }} />Annotated prefix cliff</span>
      </div>

      {cliffs.length > 0 && (
        <div style={{ marginTop: 10 }}>
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 5, marginBottom: 8 }}>
            {Array.from(cliffsByTurn.keys()).map((t) => (
              <button
                key={t}
                type="button"
                id={`cliff-turn-${t}`}
                className="cliff-chip"
                aria-pressed={selectedTurn === t}
                onClick={() => setSelectedTurn(t)}
              >
                T{t} · {cliffsByTurn.get(t)?.map((c) => cliffShort(c.cliff_type)).join('+')}
              </button>
            ))}
          </div>
          {activeCliffs.length > 0 && (
            <div className="table-wrap scroller">
              <table>
                <thead>
                  <tr>
                    <th>Turn</th>
                    <th>Cliff Type</th>
                    <th>Rule</th>
                    <th className="num">Hit Before → After</th>
                    <th className="num">Tokens Lost / Turn</th>
                    <th>Detail</th>
                  </tr>
                </thead>
                <tbody>
                  {activeCliffs.map((c, i) => (
                    <tr key={`${c.turn_idx}-${c.cliff_type}-${i}`}>
                      <td className="mono">T{c.turn_idx}</td>
                      <td className="mono tone-bad">{c.cliff_type}</td>
                      <td className="mono">{c.rule_code}</td>
                      <td className="num">
                        {(c.hit_rate_before * 100).toFixed(1)}% → {(c.hit_rate_after * 100).toFixed(1)}%
                      </td>
                      <td className="num tone-bad">{formatInt(c.tokens_lost_per_turn)}</td>
                      <td>{c.detail}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}
    </section>
  );
}

export function MissRatioChart({
  data,
  currentBudgetGb,
}: {
  data: MissRatioPoint[];
  currentBudgetGb: number;
}) {
  if (!data.length) return null;
  const w = 520;
  const h = 210;
  const padL = 42;
  const padB = 30;
  const padT = 14;
  const padR = 16;
  const chartW = w - padL - padR;
  const chartH = h - padT - padB;
  const maxGb = Math.max(...data.map((d) => d.kv_budget_gb), currentBudgetGb, 1);

  const pts = data
    .map((d) => {
      const x = padL + (d.kv_budget_gb / maxGb) * chartW;
      const y = padT + chartH * (1 - d.hit_rate);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(' ');

  const curX = padL + (Math.min(currentBudgetGb, maxGb) / maxGb) * chartW;

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>KV Budget vs. Hit Rate Curve</h2>
        <ProvenanceBadge tag="simulated" />
      </div>
      <p className="panel-desc">Sweeps KV-cache pool size (GB) to separate capacity thrashing from prefix-breaker waste.</p>
      <svg className="chart-svg" viewBox={`0 0 ${w} ${h}`} role="img" aria-label="Cache hit rate versus KV-cache budget GB">
        {[0, 0.25, 0.5, 0.75, 1].map((t) => {
          const y = padT + chartH * (1 - t);
          return (
            <g key={t}>
              <line x1={padL} y1={y} x2={w - padR} y2={y} stroke="var(--border)" strokeDasharray="2 3" />
              <text x={padL - 6} y={y + 3} textAnchor="end" fontSize={9.5} fill="var(--ink-muted)" fontFamily="var(--font-mono)">
                {Math.round(t * 100)}%
              </text>
            </g>
          );
        })}
        <line x1={curX} y1={padT} x2={curX} y2={padT + chartH} stroke="var(--warn)" strokeWidth={1.25} strokeDasharray="3 3" />
        <polyline fill="none" stroke="var(--accent)" strokeWidth={2} points={pts} />
        {data.map((d) => {
          const x = padL + (d.kv_budget_gb / maxGb) * chartW;
          const y = padT + chartH * (1 - d.hit_rate);
          return (
            <g key={d.kv_budget_gb}>
              <title>{`${d.kv_budget_gb} GB (${d.capacity_blocks} blks): Hit ${(d.hit_rate * 100).toFixed(2)}%, Evict ${(d.eviction_miss_rate * 100).toFixed(2)}%`}</title>
              <circle cx={x} cy={y} r={3.2} fill="var(--accent)" stroke="var(--bg-panel)" strokeWidth={1.25} />
            </g>
          );
        })}
        <text x={padL} y={h - 10} fontSize={9.5} fill="var(--ink-muted)" fontFamily="var(--font-mono)">0 GB</text>
        <text x={w - padR} y={h - 10} textAnchor="end" fontSize={9.5} fill="var(--ink-muted)" fontFamily="var(--font-mono)">
          {maxGb.toFixed(1)} GB
        </text>
      </svg>
      <div className="chart-legend">
        <span><span className="legend-dot" style={{ background: 'var(--accent)' }} />Hit rate across pool budgets</span>
        <span><span className="legend-dot" style={{ background: 'var(--warn)' }} />Current budget ({currentBudgetGb.toFixed(1)} GB)</span>
      </div>
    </section>
  );
}

export function RoutingComparisonCard({
  routing,
  selectedPolicy,
}: {
  routing: RoutingComparison;
  selectedPolicy?: RoutingPolicy;
}) {
  const labelMap: Record<string, string> = {
    round_robin: 'Round-Robin',
    session_sticky: 'Session-Sticky',
    prefix_aware: 'Prefix-Aware (Dynamo / SGLang)',
  };

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>
          Multi-Replica Routing ({routing.replicas}× {routing.replicas === 1 ? 'Replica' : 'Replicas'})
        </h2>
        <ProvenanceBadge tag="simulated" />
      </div>
      <p className="panel-desc">Compares cache fragmentation and eviction across replicas with identical per-replica KV VRAM pools.</p>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        {routing.results.map((r) => {
          const pct = Math.max(0, Math.min(100, r.hit_rate * 100));
          const isSelected = selectedPolicy === r.policy;
          const color =
            r.policy === 'prefix_aware'
              ? 'var(--hit)'
              : r.policy === 'session_sticky'
              ? 'var(--accent)'
              : 'var(--warn)';
          return (
            <div key={r.policy} className={isSelected ? 'routing-row-active' : undefined}>
              <div className="field-row" style={{ marginBottom: 3 }}>
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontWeight: 500 }}>
                  {labelMap[r.policy] ?? r.policy}
                  {isSelected && <span className="badge badge-active">TARGET</span>}
                </span>
                <span className="mono">{pct.toFixed(2)}% hit</span>
              </div>
              <div style={{ height: 8, borderRadius: 2, background: 'var(--bg-subtle)', overflow: 'hidden' }}>
                <div style={{ width: `${pct}%`, height: '100%', background: color }} />
              </div>
              <div className="kpi-sub mono" style={{ marginTop: 2 }}>
                cached {formatInt(r.cached_tokens)} · miss vs. ideal {formatInt(r.eviction_miss_tokens)} toks
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}

export function ReuseHistogramCard({ buckets }: { buckets: ReuseDistanceBucket[] }) {
  const maxC = Math.max(...buckets.map((b) => b.count), 1);
  return (
    <section className="panel">
      <div className="panel-header">
        <h2>Block Reuse-Distance Histogram</h2>
        <ProvenanceBadge tag="exact" />
      </div>
      <p className="panel-desc">Block accesses between repeat prefix hits; informs HBM sizing and CPU offloading thresholds.</p>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 7 }}>
        {buckets.map((b) => (
          <div key={b.label} style={{ display: 'grid', gridTemplateColumns: '104px 1fr 56px', gap: 8, alignItems: 'center' }}>
            <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{b.label}</span>
            <div style={{ height: 8, borderRadius: 2, background: 'var(--bg-subtle)', overflow: 'hidden' }}>
              <div style={{ width: `${(b.count / maxC) * 100}%`, height: '100%', background: 'var(--accent)' }} />
            </div>
            <span className="mono" style={{ fontSize: 11, textAlign: 'right' }}>{formatInt(b.count)}</span>
          </div>
        ))}
      </div>
    </section>
  );
}
