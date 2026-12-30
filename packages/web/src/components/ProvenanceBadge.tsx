import type { ProvenanceTag, RiskLevel } from '../types';

export function ProvenanceBadge({ tag }: { tag: ProvenanceTag }) {
  const symbol = tag === 'exact' ? '●' : tag === 'simulated' ? '◐' : '○';
  const label = tag.toUpperCase();
  return (
    <span className={`badge badge-${tag}`} title={`Metric provenance: ${label}`}>
      <span aria-hidden="true">{symbol}</span>
      {label}
    </span>
  );
}

export function RiskBadge({ level }: { level: RiskLevel }) {
  const symbol = level === 'low' ? '✓' : level === 'medium' ? '!' : '▲';
  return (
    <span className={`badge badge-${level}`}>
      <span aria-hidden="true">{symbol}</span>
      {level.toUpperCase()} RISK
    </span>
  );
}

export function formatPct(v: number): string {
  return `${(v * 100).toFixed(2)}%`;
}

export function formatUsd(v: number): string {
  return `$${v.toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
}

export function formatInt(v: number): string {
  return Math.round(v).toLocaleString('en-US');
}
