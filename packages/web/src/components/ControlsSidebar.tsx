import { useEffect, useRef, useState } from 'react';
import type { AnalysisConfig, EngineKind, KvPrecision, PresetCatalog, RoutingPolicy } from '../types';

export const DEMO_SCENARIOS = [
  {
    id: 'mcp_unsorted_tools',
    title: 'MCP Unsorted Tool Schemas',
    desc: '6-tool JSON permutation & mid-loop reminder',
  },
  {
    id: 'rag_timestamp_header',
    title: 'RAG + Timestamp at Line 1',
    desc: 'UUID + ISO date + early RAG before system',
  },
  {
    id: 'coding_agent_compaction',
    title: 'Coding Agent Compaction',
    desc: '8-turn loop crashing at turn 4 truncation',
  },
] as const;

interface Props {
  config: AnalysisConfig;
  presets: PresetCatalog | null;
  interactive: boolean;
  onConfigChange: (next: AnalysisConfig) => void;
  onUploadFile: (fileName: string, content: string) => void;
}

const MIN_MONTHLY_REQS = 1000;
const MAX_MONTHLY_REQS = 10_000_000_000;

export function ControlsSidebar({
  config,
  presets,
  interactive,
  onConfigChange,
  onUploadFile,
}: Props) {
  const fileRef = useRef<HTMLInputElement>(null);
  const [dragging, setDragging] = useState(false);
  const [monthlyDraft, setMonthlyDraft] = useState(String(config.monthly_requests ?? 1000000));

  useEffect(() => {
    setMonthlyDraft(String(config.monthly_requests ?? 1000000));
  }, [config.monthly_requests]);

  function readFile(file: File | undefined) {
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        onUploadFile(file.name, reader.result);
      }
    };
    reader.readAsText(file);
  }

  function update<K extends keyof AnalysisConfig>(key: K, value: AnalysisConfig[K]) {
    onConfigChange({ ...config, [key]: value });
  }

  function commitMonthly(raw: string) {
    const parsed = Number(raw);
    const next =
      raw.trim() === '' || !Number.isFinite(parsed)
        ? 1_000_000
        : Math.min(MAX_MONTHLY_REQS, Math.max(MIN_MONTHLY_REQS, Math.round(parsed)));
    setMonthlyDraft(String(next));
    if (next !== (config.monthly_requests ?? 1_000_000)) {
      update('monthly_requests', next);
    }
  }

  return (
    <aside className="sidebar scroller" aria-label="Simulator parameters">
      {interactive && (
        <div className="sidebar-group">
          <p className="section-label">Local Trace Input</p>
          <div
            className={`dropzone-inline ${dragging ? 'is-drag' : ''}`}
            role="button"
            tabIndex={0}
            aria-label="Upload JSONL log or redacted .prefixlens.json bundle"
            onClick={() => fileRef.current?.click()}
            onKeyDown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                fileRef.current?.click();
              }
            }}
            onDragOver={(e) => {
              e.preventDefault();
              setDragging(true);
            }}
            onDragLeave={() => setDragging(false)}
            onDrop={(e) => {
              e.preventDefault();
              setDragging(false);
              readFile(e.dataTransfer.files[0]);
            }}
          >
            Drop JSONL / <code>.prefixlens.json</code>
          </div>
          <input
            ref={fileRef}
            type="file"
            accept=".jsonl,.json,.txt,.log"
            style={{ display: 'none' }}
            onChange={(e) => {
              readFile(e.target.files?.[0]);
              e.target.value = '';
            }}
          />
        </div>
      )}

      <div className="sidebar-group">
        <p className="section-label">Engine &amp; Model</p>

        <div className="field">
          <label htmlFor="cfg-engine">Serving Engine</label>
          <select
            id="cfg-engine"
            value={config.engine}
            disabled={!interactive}
            onChange={(e) => {
              const engine = e.target.value as EngineKind;
              onConfigChange({ ...config, engine, block_size: null });
            }}
          >
            <option value="vllm">vLLM APC (block=16)</option>
            <option value="sglang">SGLang RadixAttention (block=1)</option>
            <option value="trtllm">TensorRT-LLM KV Reuse (block=32)</option>
          </select>
        </div>

        <div className="field">
          <label htmlFor="cfg-block">Block / Page Size</label>
          <select
            id="cfg-block"
            value={config.block_size ?? ''}
            disabled={!interactive}
            onChange={(e) => update('block_size', e.target.value ? Number(e.target.value) : null)}
          >
            <option value="">Engine default</option>
            <option value="1">1 token</option>
            <option value="16">16 tokens</option>
            <option value="32">32 tokens</option>
            <option value="64">64 tokens</option>
          </select>
        </div>

        <div className="field">
          <label htmlFor="cfg-model">Model Preset</label>
          <select
            id="cfg-model"
            value={config.model_id}
            disabled={!interactive}
            onChange={(e) => update('model_id', e.target.value)}
          >
            {(presets?.models ?? [{ id: config.model_id, display_name: config.model_id }]).map((m) => (
              <option key={m.id} value={m.id}>
                {m.display_name}
              </option>
            ))}
          </select>
        </div>

        <div className="field">
          <label htmlFor="cfg-precision">KV Precision</label>
          <select
            id="cfg-precision"
            value={config.precision}
            disabled={!interactive}
            onChange={(e) => update('precision', e.target.value as KvPrecision)}
          >
            <option value="bf16">BF16 (2 B/elem)</option>
            <option value="fp16">FP16 (2 B/elem)</option>
            <option value="fp8">FP8 (1 B/elem)</option>
            <option value="int8">INT8 (1 B/elem)</option>
            <option value="int4">INT4 (0.5 B/elem)</option>
          </select>
        </div>
      </div>

      <div className="sidebar-group">
        <p className="section-label">Pool &amp; Routing</p>

        <div className="field">
          <div className="field-row">
            <label htmlFor="cfg-kv-budget">KV Budget / Replica</label>
            <span className="mono">{config.kv_budget_gb.toFixed(0)} GB</span>
          </div>
          <input
            id="cfg-kv-budget"
            type="range"
            min={1}
            max={256}
            step={1}
            value={config.kv_budget_gb}
            disabled={!interactive}
            onChange={(e) => update('kv_budget_gb', Number(e.target.value))}
          />
        </div>

        <div className="field">
          <div className="field-row">
            <label htmlFor="cfg-replicas">Cluster Replicas</label>
            <span className="mono">{config.replicas}×</span>
          </div>
          <input
            id="cfg-replicas"
            type="range"
            min={1}
            max={16}
            step={1}
            value={config.replicas}
            disabled={!interactive}
            onChange={(e) => update('replicas', Number(e.target.value))}
          />
        </div>

        <div className="field">
          <label htmlFor="cfg-routing">Routing Policy (Highlight)</label>
          <select
            id="cfg-routing"
            value={config.routing}
            disabled={!interactive}
            onChange={(e) => update('routing', e.target.value as RoutingPolicy)}
          >
            <option value="prefix_aware">Prefix-Aware</option>
            <option value="session_sticky">Session-Sticky</option>
            <option value="round_robin">Round-Robin</option>
          </select>
          <span className="field-hint">Highlights target row in multi-replica comparison.</span>
        </div>
      </div>

      <div className="sidebar-group">
        <p className="section-label">Cost Model</p>
        <div className="field">
          <label htmlFor="cfg-hw">Hardware Profile</label>
          <select
            id="cfg-hw"
            value={config.hardware_id}
            disabled={!interactive}
            onChange={(e) => update('hardware_id', e.target.value)}
          >
            {(presets?.hardware ?? [{ id: config.hardware_id, display_name: config.hardware_id }]).map((h) => (
              <option key={h.id} value={h.id}>
                {h.display_name}
              </option>
            ))}
          </select>
        </div>

        <div className="field">
          <label htmlFor="cfg-pricing">Pricing Profile</label>
          <select
            id="cfg-pricing"
            value={config.pricing_id}
            disabled={!interactive}
            onChange={(e) => update('pricing_id', e.target.value)}
          >
            {(presets?.pricing ?? [{ id: config.pricing_id, display_name: config.pricing_id }]).map((p) => (
              <option key={p.id} value={p.id}>
                {p.display_name}
              </option>
            ))}
          </select>
        </div>

        <div className="field">
          <label htmlFor="cfg-monthly">Monthly Requests</label>
          <input
            id="cfg-monthly"
            type="number"
            min={MIN_MONTHLY_REQS}
            max={MAX_MONTHLY_REQS}
            step={100000}
            value={monthlyDraft}
            disabled={!interactive}
            onChange={(e) => {
              const raw = e.target.value;
              setMonthlyDraft(raw);
              const parsed = Number(raw);
              if (raw.trim() !== '' && Number.isFinite(parsed) && parsed >= MIN_MONTHLY_REQS && parsed <= MAX_MONTHLY_REQS) {
                update('monthly_requests', Math.round(parsed));
              }
            }}
            onBlur={() => commitMonthly(monthlyDraft)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                commitMonthly(monthlyDraft);
              }
            }}
          />
        </div>
      </div>
    </aside>
  );
}
