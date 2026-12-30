import { useEffect, useRef, useState } from 'react';
import {
  Activity,
  GitCompareArrows,
  Layers,
  Moon,
  ShieldAlert,
  Sun,
  TerminalSquare,
  Upload,
} from 'lucide-react';
import { CalibrationDrawer } from './components/CalibrationDrawer';
import {
  MissRatioChart,
  ReuseHistogramCard,
  RoutingComparisonCard,
  TurnDecayChart,
} from './components/Charts';
import { ControlsSidebar, DEMO_SCENARIOS } from './components/ControlsSidebar';
import { DiffRefactorPanel } from './components/DiffRefactorPanel';
import { ParityDrawer } from './components/ParityDrawer';
import { formatInt, formatPct, formatUsd, ProvenanceBadge } from './components/ProvenanceBadge';
import { RadixTreeView } from './components/RadixTreeView';
import { StaticLinterPanel } from './components/StaticLinterPanel';
import {
  DEFAULT_CONFIG,
  isSingleFileMode,
  readEmbeddedReport,
  wasmClient,
} from './engine/wasmClient';
import type { AnalysisConfig, AnalysisReport, PresetCatalog, RedactedBundle } from './types';

type TabId = 'overview' | 'radix' | 'pool' | 'diff' | 'lint';

const TABS: { id: TabId; label: string; icon: typeof Activity }[] = [
  { id: 'overview', label: 'Overview', icon: Activity },
  { id: 'radix', label: 'Radix Tree', icon: Layers },
  { id: 'pool', label: 'Turn Decay & Pool', icon: GitCompareArrows },
  { id: 'diff', label: 'Breakers & Diff', icon: ShieldAlert },
  { id: 'lint', label: 'Static Linter', icon: TerminalSquare },
];

function formatEngineName(engine: string): string {
  switch (engine) {
    case 'vllm':
      return 'vLLM';
    case 'sglang':
      return 'SGLang';
    case 'trtllm':
      return 'TRT-LLM';
    default:
      return engine.toUpperCase();
  }
}

export function App() {
  const embedded = useRef<AnalysisReport | null>(readEmbeddedReport());
  const singleFile = isSingleFileMode() && embedded.current !== null;
  const interactive = !singleFile;
  const topFileRef = useRef<HTMLInputElement>(null);
  const emptyFileRef = useRef<HTMLInputElement>(null);
  const reqSeqRef = useRef(0);

  const [theme, setTheme] = useState<'system' | 'light' | 'dark'>('system');
  const [tab, setTab] = useState<TabId>('overview');
  const [parityOpen, setParityOpen] = useState(false);
  const [emptyDragging, setEmptyDragging] = useState(false);
  const [presets, setPresets] = useState<PresetCatalog | null>(null);
  const [config, setConfig] = useState<AnalysisConfig>(
    embedded.current?.config ?? DEFAULT_CONFIG
  );
  const [rawJsonl, setRawJsonl] = useState<string>('');
  const [sourceLabel, setSourceLabel] = useState<string>(
    embedded.current ? 'Embedded CLI Report' : 'No trace loaded'
  );
  const [isSyntheticSample, setIsSyntheticSample] = useState<boolean>(false);
  const [activeDemo, setActiveDemo] = useState<string>('');
  const [report, setReport] = useState<AnalysisReport | null>(embedded.current);
  const [busy, setBusy] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const [readOnlyBundle, setReadOnlyBundle] = useState<boolean>(singleFile);

  useEffect(() => {
    const root = document.documentElement;
    if (theme === 'system') {
      root.removeAttribute('data-theme');
    } else {
      root.setAttribute('data-theme', theme);
    }
  }, [theme]);

  useEffect(() => {
    if (!interactive) return;
    let cancelled = false;
    (async () => {
      try {
        const cat = await wasmClient.listPresets();
        if (!cancelled) {
          setPresets(cat);
        }
      } catch (e) {
        if (!cancelled) {
          setError(e instanceof Error ? e.message : String(e));
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [interactive]);

  async function runAnalysis(jsonl: string, nextCfg: AnalysisConfig) {
    const seq = ++reqSeqRef.current;
    setBusy(true);
    setError(null);
    try {
      const rep = await wasmClient.analyze(jsonl, nextCfg);
      if (seq !== reqSeqRef.current) return;
      setReport(rep);
      if (rep.parse_stats.parsed_events === 0) {
        setError('Uploaded file contained 0 valid trace events. Load a JSONL trace or .prefixlens.json bundle.');
      }
    } catch (e) {
      if (seq !== reqSeqRef.current) return;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (seq === reqSeqRef.current) {
        setBusy(false);
      }
    }
  }

  function handleConfigChange(next: AnalysisConfig) {
    setConfig(next);
    if (interactive && rawJsonl && !readOnlyBundle) {
      void runAnalysis(rawJsonl, next);
    }
  }

  async function handleSelectDemo(scenarioId: string) {
    if (!scenarioId) return;
    const seq = ++reqSeqRef.current;
    setReadOnlyBundle(false);
    setActiveDemo(scenarioId);
    setIsSyntheticSample(true);
    const nextCfg: AnalysisConfig = { ...config, apply_patch_ids: [] };
    setConfig(nextCfg);
    setBusy(true);
    setError(null);
    try {
      const demo = await wasmClient.generateDemo(scenarioId, 120, 42);
      if (seq !== reqSeqRef.current) return;
      setRawJsonl(demo);
      const niceName = DEMO_SCENARIOS.find((d) => d.id === scenarioId)?.title ?? scenarioId;
      setSourceLabel(`${niceName} (120 synthetic reqs)`);
      const rep = await wasmClient.analyze(demo, nextCfg);
      if (seq !== reqSeqRef.current) return;
      setReport(rep);
    } catch (e) {
      if (seq !== reqSeqRef.current) return;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (seq === reqSeqRef.current) {
        setBusy(false);
      }
    }
  }

  function handleUploadFile(fileName: string, content: string) {
    reqSeqRef.current += 1;
    setActiveDemo('');
    setIsSyntheticSample(false);
    setError(null);
    if (!content.trim()) {
      setReadOnlyBundle(false);
      setRawJsonl('');
      setReport(null);
      setSourceLabel(fileName);
      setError('Uploaded file is empty (0 bytes / whitespace only).');
      return;
    }
    if (content.trimStart().startsWith('{') && fileName.endsWith('.json')) {
      try {
        const parsed = JSON.parse(content) as RedactedBundle | AnalysisReport;
        if ('bundle_schema_version' in parsed && parsed.report) {
          setReport(parsed.report);
          setConfig(parsed.report.config);
          setSourceLabel(`${fileName} (redacted bundle)`);
          setReadOnlyBundle(true);
          setRawJsonl('');
          return;
        }
        if ('report_schema_version' in parsed && parsed.radix_tree) {
          setReport(parsed);
          setConfig(parsed.config);
          setSourceLabel(`${fileName} (report snapshot)`);
          setReadOnlyBundle(true);
          setRawJsonl('');
          return;
        }
      } catch {
        // Fall through to JSONL parse in WASM.
      }
    }
    setReadOnlyBundle(false);
    setRawJsonl(content);
    setSourceLabel(fileName);
    const nextCfg = { ...config, apply_patch_ids: [] };
    setConfig(nextCfg);
    void runAnalysis(content, nextCfg);
  }

  function handleTogglePatch(patchId: string) {
    const exists = config.apply_patch_ids.includes(patchId);
    const nextIds = exists
      ? config.apply_patch_ids.filter((id) => id !== patchId)
      : [...config.apply_patch_ids, patchId];
    handleConfigChange({ ...config, apply_patch_ids: nextIds });
  }

  async function handleExportRedacted() {
    if (!rawJsonl) return;
    try {
      const bundleJson = await wasmClient.exportRedacted(rawJsonl, config);
      const blob = new Blob([bundleJson], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `${activeDemo || 'trace'}.prefixlens.json`;
      a.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  function cycleTheme() {
    setTheme((t) => (t === 'system' ? 'dark' : t === 'dark' ? 'light' : 'system'));
  }

  const parity = report?.parity_report;
  const parityShort = parity
    ? parity.tokenizer_mode === 'approximate_wasm' && parity.golden_parity_passed
      ? `approx_wasm · golden ${parity.golden_checks_passed}/${parity.golden_checks_run}`
      : `${parity.tokenizer_mode} · ${
          parity.golden_parity_passed
            ? `golden ${parity.golden_checks_passed}/${parity.golden_checks_run}`
            : 'PARITY FAIL'
        }`
    : singleFile
    ? 'offline_snapshot'
    : 'no trace · wasm ready';

  return (
    <div className="app-shell">
      <div className="sticky-chrome">
      <header className="topbar">
        <div className="topbar-left">
          <div className="brand">
            <div className="brand-mark" aria-hidden="true">PL</div>
            <h1>PrefixLens</h1>
            <span className="brand-ver">v0.2</span>
          </div>

          {interactive && (
            <select
              id="demo-selector"
              aria-label="Select demo trace"
              className="toolbar-select"
              value={activeDemo}
              disabled={busy}
              onChange={(e) => void handleSelectDemo(e.target.value)}
            >
              {activeDemo === '' && (
                <option value="">{report ? 'Custom uploaded trace' : 'No trace loaded'}</option>
              )}
              {DEMO_SCENARIOS.map((d) => (
                <option key={d.id} value={d.id}>
                  Demo: {d.title}
                </option>
              ))}
            </select>
          )}

          <button
            type="button"
            id="parity-toggle-btn"
            className="parity-pill"
            aria-expanded={parityOpen}
            disabled={!parity}
            onClick={() => setParityOpen((v) => !v)}
            title="Inspect tokenizer mode, BPE boundary merges, and block-alignment misses"
          >
            <span
              className={`status-dot ${
                !parity
                  ? 'status-dot-idle'
                  : !parity.golden_parity_passed
                  ? 'status-dot-bad'
                  : parity.tokenizer_mode === 'approximate_wasm'
                  ? 'status-dot-warn'
                  : ''
              }`}
              aria-hidden="true"
            />
            <span>{parityShort}</span>
          </button>
        </div>

        <div className="topbar-right">
          {interactive && (
            <>
              <button
                type="button"
                className="btn"
                onClick={() => topFileRef.current?.click()}
              >
                <Upload size={13} aria-hidden="true" />
                Load trace
              </button>
              <input
                ref={topFileRef}
                type="file"
                accept=".jsonl,.json,.txt,.log"
                style={{ display: 'none' }}
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  if (!file) return;
                  const reader = new FileReader();
                  reader.onload = () => {
                    if (typeof reader.result === 'string') handleUploadFile(file.name, reader.result);
                  };
                  reader.readAsText(file);
                  e.target.value = '';
                }}
              />
              <button
                type="button"
                id="export-redacted-btn"
                className="btn"
                disabled={busy || !rawJsonl}
                onClick={() => void handleExportRedacted()}
              >
                Export redacted
              </button>
            </>
          )}
          <button
            type="button"
            id="theme-toggle-btn"
            className="btn"
            onClick={cycleTheme}
            aria-label={`Theme: ${theme}. Click to cycle`}
          >
            {theme === 'light' ? <Sun size={13} aria-hidden="true" /> : <Moon size={13} aria-hidden="true" />}
            {theme === 'system' ? 'Auto' : theme === 'light' ? 'Light' : 'Dark'}
          </button>
        </div>
      </header>

      {parityOpen && parity && (
        <ParityDrawer parity={parity} onClose={() => setParityOpen(false)} />
      )}
      </div>

      <div className="workspace">
        <ControlsSidebar
          config={config}
          presets={presets}
          interactive={interactive && !readOnlyBundle}
          onConfigChange={handleConfigChange}
          onUploadFile={handleUploadFile}
        />

        <main className="content">
          <div className="status-line">
            <div style={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 6 }}>
              <span>
                <strong style={{ color: 'var(--ink)' }}>Trace:</strong>{' '}
                <span className="mono">{sourceLabel}</span>
              </span>
              {isSyntheticSample && report && (
                <span className="badge badge-synthetic">SYNTHETIC SAMPLE</span>
              )}
              {report?.redacted && (
                <span className="badge badge-exact">
                  REDACTED ({report.redaction_salt_fingerprint})
                </span>
              )}
              {busy && <span className="tone-accent">Computing in WASM…</span>}
            </div>
            {report && (
              <div className="mono" style={{ fontSize: 11.5 }}>
                {report.model.display_name} · {formatEngineName(report.config.engine)} (block=
                {report.config.block_size ?? (report.config.engine === 'vllm' ? 16 : report.config.engine === 'trtllm' ? 32 : 1)}) · {report.config.precision.toUpperCase()}
              </div>
            )}
          </div>

          {error && <div className="banner banner-error" role="alert">{error}</div>}
          {report && report.warnings.length > 0 && (
            <div className="banner banner-warn">{report.warnings.join(' · ')}</div>
          )}

          <div
            className="tabs"
            role="tablist"
            aria-label="PrefixLens analysis views"
            onKeyDown={(e) => {
              const idx = TABS.findIndex((t) => t.id === tab);
              if (e.key === 'ArrowRight') {
                setTab(TABS[(idx + 1) % TABS.length].id);
              } else if (e.key === 'ArrowLeft') {
                setTab(TABS[(idx - 1 + TABS.length) % TABS.length].id);
              }
            }}
          >
            {TABS.map(({ id, label, icon: Icon }) => (
              <button
                key={id}
                id={`tab-${id}`}
                type="button"
                role="tab"
                className="tab-btn"
                aria-selected={tab === id}
                aria-controls={`panel-${id}`}
                tabIndex={tab === id ? 0 : -1}
                onClick={() => setTab(id)}
              >
                <Icon size={13} aria-hidden="true" />
                {label}
              </button>
            ))}
          </div>

          {tab === 'lint' ? (
            <div id="panel-lint" role="tabpanel" aria-labelledby="tab-lint">
              <StaticLinterPanel interactive={interactive} />
            </div>
          ) : !report && !busy ? (
            <section
              id={`panel-${tab}`}
              role="tabpanel"
              aria-labelledby={`tab-${tab}`}
              className={`empty-state ${emptyDragging ? 'is-drag' : ''}`}
              onDragOver={(e) => {
                e.preventDefault();
                setEmptyDragging(true);
              }}
              onDragLeave={() => setEmptyDragging(false)}
              onDrop={(e) => {
                e.preventDefault();
                setEmptyDragging(false);
                const file = e.dataTransfer.files[0];
                if (!file) return;
                const reader = new FileReader();
                reader.onload = () => {
                  if (typeof reader.result === 'string') handleUploadFile(file.name, reader.result);
                };
                reader.readAsText(file);
              }}
            >
              <div className="empty-state-inner">
                <h2>Load local JSONL or <code>.prefixlens.json</code> trace</h2>
                <p className="panel-desc" style={{ marginBottom: 14 }}>
                  100% client-side WebAssembly analysis — zero uploads, zero network calls, zero GPU required.
                  Drop a trace file here or pick one from disk to inspect radix prefixes, KV VRAM waste, and cache breakers.
                </p>
                {interactive && (
                  <>
                    <div style={{ display: 'flex', justifyContent: 'center', marginBottom: 18 }}>
                      <button
                        type="button"
                        id="empty-load-trace-btn"
                        className="btn btn-accent"
                        onClick={() => emptyFileRef.current?.click()}
                      >
                        <Upload size={13} aria-hidden="true" />
                        Load local trace file
                      </button>
                      <input
                        ref={emptyFileRef}
                        type="file"
                        accept=".jsonl,.json,.txt,.log"
                        style={{ display: 'none' }}
                        onChange={(e) => {
                          const file = e.target.files?.[0];
                          if (!file) return;
                          const reader = new FileReader();
                          reader.onload = () => {
                            if (typeof reader.result === 'string') handleUploadFile(file.name, reader.result);
                          };
                          reader.readAsText(file);
                          e.target.value = '';
                        }}
                      />
                    </div>
                    <div className="empty-sample-divider" />
                    <p className="empty-sample-label">Load synthetic sample:</p>
                    <div className="sample-row">
                      {DEMO_SCENARIOS.map((d) => (
                        <button
                          key={d.id}
                          type="button"
                          id={`sample-btn-${d.id}`}
                          className="btn"
                          onClick={() => void handleSelectDemo(d.id)}
                          title={d.desc}
                        >
                          {d.id === 'mcp_unsorted_tools'
                            ? 'MCP Unsorted Tools'
                            : d.id === 'rag_timestamp_header'
                            ? 'RAG Timestamp Prefix'
                            : 'Coding Agent Compaction'}
                        </button>
                      ))}
                    </div>
                  </>
                )}
              </div>
            </section>
          ) : report ? (
            <div id={`panel-${tab}`} role="tabpanel" aria-labelledby={`tab-${tab}`}>
              {tab === 'overview' && (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                  <div className="kpi-strip">
                    <div className="kpi-cell">
                      <div className="kpi-head">
                        <span className="kpi-label">Infinite-Cache Hit Rate</span>
                        <ProvenanceBadge tag={report.metrics.infinite_hit_rate_provenance} />
                      </div>
                      <div className={`kpi-value ${report.metrics.infinite_hit_rate >= 0.7 ? 'tone-hit' : report.metrics.infinite_hit_rate >= 0.4 ? 'tone-warn' : 'tone-bad'}`}>
                        {formatPct(report.metrics.infinite_hit_rate)}
                      </div>
                      <div className="kpi-sub mono">
                        {formatInt(report.metrics.infinite_cached_tokens)} / {formatInt(report.metrics.total_prompt_tokens)} toks
                      </div>
                    </div>

                    <div className="kpi-cell">
                      <div className="kpi-head">
                        <span className="kpi-label">Pool Hit ({report.config.kv_budget_gb} GB)</span>
                        <ProvenanceBadge tag={report.metrics.simulated_hit_rate_provenance} />
                      </div>
                      <div className="kpi-value">{formatPct(report.metrics.simulated_hit_rate)}</div>
                      <div className="kpi-sub mono">
                        eviction loss: {formatInt(report.metrics.eviction_miss_tokens)} toks
                      </div>
                    </div>

                    <div className="kpi-cell">
                      <div className="kpi-head">
                        <span className="kpi-label">Post-Refactor Target</span>
                        <ProvenanceBadge tag="exact" />
                      </div>
                      <div className="kpi-value tone-hit">{formatPct(report.refactor_comparison.refactored_hit_rate)}</div>
                      <div className="kpi-sub mono" style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                        <span>
                          {report.refactor_comparison.hit_rate_delta_pp >= 0 ? '+' : ''}
                          {report.refactor_comparison.hit_rate_delta_pp.toFixed(2)}pp
                        </span>
                        <span>·</span>
                        <span className="inline-est" title="Estimated monthly savings based on analytical prefill/cost model">
                          {formatUsd(report.refactor_comparison.monthly_savings_usd)}/mo
                          <span className="inline-est-tag" aria-label="Estimated">○ EST</span>
                        </span>
                      </div>
                    </div>

                    <div className="kpi-cell">
                      <div className="kpi-head">
                        <span className="kpi-label">Prefill TTFT (avg / p95)</span>
                        <ProvenanceBadge tag={report.cost.provenance} />
                      </div>
                      <div className="kpi-value">
                        {report.cost.avg_prefill_ms_current.toFixed(1)}<span style={{ fontSize: 13 }}> ms</span>
                      </div>
                      <div className="kpi-sub mono">
                        p95 {report.cost.p95_prefill_ms_current.toFixed(1)} ms · no-cache {report.cost.avg_prefill_ms_no_cache.toFixed(1)} ms
                      </div>
                    </div>
                  </div>

                  <CalibrationDrawer
                    rawJsonl={rawJsonl}
                    config={config}
                    interactive={interactive && !readOnlyBundle}
                  />

                  <div className="two-col">
                    <section className="panel">
                      <div className="panel-header">
                        <h2>KV-Cache Memory Footprint</h2>
                        <ProvenanceBadge tag="exact" />
                      </div>
                      <div className="table-wrap">
                        <table>
                          <tbody>
                            <tr>
                              <td>Architecture</td>
                              <td className="num">{report.model.cache_arch.toUpperCase()}</td>
                            </tr>
                            <tr>
                              <td>KV bytes per token</td>
                              <td className="num">{formatInt(report.metrics.kv_bytes_per_token)} B</td>
                            </tr>
                            <tr>
                              <td>Pool capacity</td>
                              <td className="num">{formatInt(report.metrics.pool_capacity_blocks)} blks ({formatInt(report.metrics.pool_capacity_tokens)} toks)</td>
                            </tr>
                            <tr>
                              <td>Unique working set KV</td>
                              <td className="num">{report.metrics.total_unique_kv_gb.toFixed(3)} GB</td>
                            </tr>
                            <tr>
                              <td>Uncached KV per pass</td>
                              <td className="num tone-warn">{report.metrics.wasted_kv_gb_per_pass.toFixed(3)} GB</td>
                            </tr>
                            <tr>
                              <td>Partial-tail uncached</td>
                              <td className="num">{formatInt(report.metrics.partial_tail_uncached_tokens)} toks</td>
                            </tr>
                          </tbody>
                        </table>
                      </div>
                    </section>

                    <section className="panel">
                      <div className="panel-header">
                        <h2>Dual Cost Projection</h2>
                        <ProvenanceBadge tag="estimated" />
                      </div>
                      <p className="panel-desc" style={{ marginTop: -4 }}>
                        Basis: {formatInt(report.cost.monthly_requests_basis)} requests/month
                      </p>
                      <div className="table-wrap">
                        <table>
                          <tbody>
                            <tr>
                              <td>
                                {report.cost.pricing_mode === 'api'
                                  ? 'API cached-input (active)'
                                  : 'Self-hosted GPU prefill'}
                              </td>
                              <td className="num">{formatUsd(report.cost.monthly_cost_current_usd)} / mo</td>
                            </tr>
                            <tr>
                              <td>No-cache baseline</td>
                              <td className="num">{formatUsd(report.cost.monthly_cost_no_cache_usd)} / mo</td>
                            </tr>
                            <tr>
                              <td>
                                {report.cost.pricing_mode === 'api'
                                  ? 'API no-cache reference'
                                  : 'API cached-input lens'}
                              </td>
                              <td className="num">
                                {formatUsd(
                                  report.cost.pricing_mode === 'api'
                                    ? report.cost.monthly_api_cost_no_cache_usd
                                    : report.cost.monthly_api_cost_current_usd
                                )}{' '}
                                / mo
                              </td>
                            </tr>
                            <tr>
                              <td>Waste vs. static max</td>
                              <td className="num tone-bad">{formatUsd(report.cost.monthly_waste_vs_theoretical_usd)} / mo</td>
                            </tr>
                            <tr>
                              <td>HBM KV read overhead</td>
                              <td className="num">{report.cost.hbm_kv_read_overhead_ms.toFixed(3)} ms / req</td>
                            </tr>
                            <tr>
                              <td>Prefix FLOPs skipped</td>
                              <td className="num tone-hit">{report.cost.prefix_flops_skipped_pct.toFixed(1)}%</td>
                            </tr>
                          </tbody>
                        </table>
                      </div>
                    </section>
                  </div>

                  <RoutingComparisonCard routing={report.routing_comparison} selectedPolicy={config.routing} />

                  <footer className="footer-note">
                    <span>
                      Parsed {formatInt(report.parse_stats.parsed_events)} reqs ({formatInt(report.parse_stats.malformed_lines)} skipped) · {report.trajectory_cliffs.length} cliff(s) · Zero-upload local execution
                    </span>
                    <span className="mono">schema v{report.report_schema_version}</span>
                  </footer>
                </div>
              )}

              {tab === 'radix' && <RadixTreeView tree={report.radix_tree} />}

              {tab === 'pool' && (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                  <TurnDecayChart data={report.turn_decay} cliffs={report.trajectory_cliffs} />
                  <div className="two-col">
                    <MissRatioChart data={report.miss_ratio_curve} currentBudgetGb={config.kv_budget_gb} />
                    <ReuseHistogramCard buckets={report.reuse_distance_histogram} />
                  </div>
                  <RoutingComparisonCard routing={report.routing_comparison} selectedPolicy={config.routing} />
                </div>
              )}

              {tab === 'diff' && (
                <DiffRefactorPanel
                  breakers={report.breakers}
                  bpeWarnings={report.bpe_warnings}
                  patches={report.patches}
                  topPatches={report.top_patches ?? []}
                  comparison={report.refactor_comparison}
                  interactive={interactive && !readOnlyBundle}
                  onTogglePatch={handleTogglePatch}
                />
              )}
            </div>
          ) : null}
        </main>
      </div>
    </div>
  );
}
export default App;
