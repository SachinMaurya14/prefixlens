import { useEffect, useMemo, useState } from 'react';
import type { RadixNodeSummary } from '../types';
import { formatInt } from './ProvenanceBadge';

interface RectNode {
  node: RadixNodeSummary;
  x: number;
  y: number;
  w: number;
  h: number;
  depth: number;
}

const ROW_H = 30;
const MAX_DEPTH = 10;
const VIEW_W = 1000;

function layoutIcicle(root: RadixNodeSummary): { rects: RectNode[]; maxDepth: number } {
  const rects: RectNode[] = [];
  let maxDepthSeen = 0;

  function visit(node: RadixNodeSummary, x: number, w: number, depth: number) {
    if (depth > MAX_DEPTH || w < 2) return;
    maxDepthSeen = Math.max(maxDepthSeen, depth);
    rects.push({ node, x, y: depth * (ROW_H + 2), w, h: ROW_H, depth });
    if (!node.children.length) return;
    const totalChildVisits = node.children.reduce((acc, c) => acc + Math.max(c.visit_count, 1), 0);
    let cursor = x;
    for (const child of node.children) {
      const cw = (Math.max(child.visit_count, 1) / totalChildVisits) * w;
      visit(child, cursor, cw, depth + 1);
      cursor += cw;
    }
  }

  visit(root, 0, VIEW_W, 0);
  return { rects, maxDepth: maxDepthSeen };
}

function findPath(root: RadixNodeSummary, targetId: number): RadixNodeSummary[] | null {
  if (root.id === targetId) return [root];
  for (const ch of root.children) {
    const sub = findPath(ch, targetId);
    if (sub) return [root, ...sub];
  }
  return null;
}

function nodeFill(status: string): string {
  switch (status) {
    case 'hit':
      return 'var(--hit)';
    case 'breaker':
      return 'var(--bad)';
    case 'miss':
      return 'var(--warn)';
    case 'root':
      return 'var(--accent)';
    default:
      return 'var(--node-collapsed)';
  }
}

export function RadixTreeView({ tree }: { tree: RadixNodeSummary }) {
  const [zoomId, setZoomId] = useState<number>(tree.id);
  const [selectedId, setSelectedId] = useState<number>(tree.id);

  useEffect(() => {
    setZoomId(tree.id);
    setSelectedId(tree.id);
  }, [tree]);

  const path = useMemo(() => findPath(tree, zoomId) ?? [tree], [tree, zoomId]);
  const zoomNode = path[path.length - 1] ?? tree;
  const selectedPath = useMemo(() => findPath(tree, selectedId) ?? [zoomNode], [tree, selectedId, zoomNode]);
  const selected = selectedPath[selectedPath.length - 1] ?? zoomNode;

  const { rects, maxDepth } = useMemo(() => layoutIcicle(zoomNode), [zoomNode]);
  const viewH = Math.max(150, (maxDepth + 1) * (ROW_H + 2) + 4);

  return (
    <section className="panel" aria-labelledby="radix-title">
      <div className="panel-header">
        <div>
          <h2 id="radix-title">Prefix Radix Flamegraph</h2>
          <p className="panel-desc" style={{ marginBottom: 0 }}>
            Click a frame to inspect blast radius; double-click or use breadcrumbs to zoom into a subtree.
          </p>
        </div>
        <button
          type="button"
          className="btn btn-sm"
          onClick={() => {
            setZoomId(tree.id);
            setSelectedId(tree.id);
          }}
        >
          Reset zoom
        </button>
      </div>

      <nav className="breadcrumbs" aria-label="Radix tree zoom path">
        {path.map((p, idx) => (
          <span key={p.id}>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => {
                setZoomId(p.id);
                setSelectedId(p.id);
              }}
            >
              {idx === 0 ? 'ROOT' : `D${p.depth_tokens} (${p.visit_count})`}
            </button>
            {idx < path.length - 1 && <span aria-hidden="true" style={{ color: 'var(--ink-muted)' }}> / </span>}
          </span>
        ))}
      </nav>

      <div className="icicle-wrap scroller">
        <svg
          className="chart-svg"
          viewBox={`0 0 ${VIEW_W} ${viewH}`}
          role="img"
          aria-label="Interactive prefix radix tree icicle chart"
        >
          {rects.map(({ node, x, y, w, h }) => {
            const isSelected = node.id === selected.id;
            const showText = w > 54;
            const label =
              node.label.length > Math.floor(w / 7.2)
                ? `${node.label.slice(0, Math.max(3, Math.floor(w / 7.2) - 1))}…`
                : node.label;
            return (
              <g
                key={`${node.id}-${node.depth_tokens}`}
                transform={`translate(${x.toFixed(1)}, ${y})`}
                style={{ cursor: 'pointer' }}
                onClick={() => setSelectedId(node.id)}
                onDoubleClick={() => {
                  if (node.children.length > 0) setZoomId(node.id);
                }}
              >
                <rect
                  x={0.5}
                  y={0.5}
                  width={Math.max(1, w - 1)}
                  height={h - 1}
                  rx={1}
                  fill={nodeFill(node.hit_status)}
                  fillOpacity={node.hit_status === 'collapsed' ? 0.55 : isSelected ? 1 : 0.82}
                  stroke={isSelected ? 'var(--ink)' : 'var(--bg-canvas)'}
                  strokeWidth={isSelected ? 1.5 : 0.75}
                />
                {showText && (
                  <text
                    x={6}
                    y={h / 2 + 3.5}
                    fontSize={10.5}
                    fontFamily="var(--font-mono)"
                    fill={node.hit_status === 'collapsed' ? 'var(--ink)' : '#0b0c0e'}
                    fontWeight={600}
                    style={{ pointerEvents: 'none' }}
                  >
                    {label}
                  </text>
                )}
              </g>
            );
          })}
        </svg>
      </div>

      <div className="chart-legend">
        <span><span className="legend-dot" style={{ background: 'var(--accent)' }} />Root prefix</span>
        <span><span className="legend-dot" style={{ background: 'var(--hit)' }} />Shared HIT (≥2 reqs)</span>
        <span><span className="legend-dot" style={{ background: 'var(--bad)' }} />Hot BREAKER split</span>
        <span><span className="legend-dot" style={{ background: 'var(--warn)' }} />Unique MISS branch</span>
      </div>

      <div className="node-inspector" aria-live="polite">
        <div>
          <div className="kpi-label">Status</div>
          <div className="mono">{selected.hit_status.toUpperCase()}</div>
        </div>
        <div>
          <div className="kpi-label">Depth / Edge (toks)</div>
          <div className="mono">{formatInt(selected.depth_tokens)} / +{formatInt(selected.edge_tokens)}</div>
        </div>
        <div>
          <div className="kpi-label">Requests / Branches</div>
          <div className="mono">{formatInt(selected.visit_count)} / {formatInt(selected.branch_count)}</div>
        </div>
        <div>
          <div className="kpi-label">Blast Radius (toks)</div>
          <div className={`mono ${selected.blast_radius_tokens > 0 ? 'tone-bad' : ''}`}>
            {formatInt(selected.blast_radius_tokens)}
          </div>
        </div>
        <div>
          <div className="kpi-label">Breaker Hint</div>
          <div className="mono">{selected.breaker_category ?? '—'}</div>
        </div>
        <div>
          <div className="kpi-label">Action</div>
          <button
            type="button"
            className="btn btn-sm"
            disabled={selected.children.length === 0 || selected.id === zoomNode.id}
            onClick={() => setZoomId(selected.id)}
          >
            Zoom subtree
          </button>
        </div>
        <pre>{selected.label}</pre>
      </div>
    </section>
  );
}
