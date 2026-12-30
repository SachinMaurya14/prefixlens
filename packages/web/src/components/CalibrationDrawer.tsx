import { useEffect, useRef, useState } from 'react';
import { wasmClient } from '../engine/wasmClient';
import type { AnalysisConfig, CalibrationReport } from '../types';
import { formatPct, ProvenanceBadge } from './ProvenanceBadge';

interface Props {
  rawJsonl: string;
  config: AnalysisConfig;
  interactive: boolean;
}

const MIN_MAX_MAE = 0.005;
const MAX_MAX_MAE = 0.5;

export function CalibrationDrawer({ rawJsonl, config, interactive }: Props) {
  const fileRef = useRef<HTMLInputElement>(null);
  const reqSeqRef = useRef(0);
  const [dragging, setDragging] = useState(false);
  const [maxMae, setMaxMae] = useState(0.05);
  const [maxMaeDraft, setMaxMaeDraft] = useState('0.05');
  const [lastMetrics, setLastMetrics] = useState<{ name: string; text: string } | null>(null);
  const [cal, setCal] = useState<CalibrationReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sourceName, setSourceName] = useState<string>('');

  async function evaluateMetrics(name: string, text: string, threshold: number) {
    if (!interactive || !rawJsonl) {
      setError('Calibration requires an active trace in the WASM web app.');
      return;
    }
    const seq = ++reqSeqRef.current;
    setError(null);
    setSourceName(name);
    try {
      const res = await wasmClient.calibrate(rawJsonl, text, config, threshold);
      if (seq === reqSeqRef.current) {
        setCal(res);
      }
    } catch (e) {
      if (seq === reqSeqRef.current) {
        setCal(null);
        setError(e instanceof Error ? e.message : String(e));
      }
    }
  }

  useEffect(() => {
    if (!rawJsonl) {
      setCal(null);
      setLastMetrics(null);
      setSourceName('');
      return;
    }
    if (lastMetrics && interactive) {
      void evaluateMetrics(lastMetrics.name, lastMetrics.text, maxMae);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rawJsonl, config, maxMae, interactive]);

  function handleFile(file: File | undefined) {
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        const text = reader.result;
        setLastMetrics({ name: file.name, text });
        void evaluateMetrics(file.name, text, maxMae);
      }
    };
    reader.readAsText(file);
  }

  function commitMaxMae(raw: string) {
    const parsed = Number(raw);
    const clamped =
      raw.trim() === '' || !Number.isFinite(parsed)
        ? 0.05
        : Math.min(MAX_MAX_MAE, Math.max(MIN_MAX_MAE, parsed));
    setMaxMae(clamped);
    setMaxMaeDraft(String(clamped));
  }

  const badgeCls =
    cal?.calibration_status === 'PASS'
      ? 'badge-pass'
      : cal?.calibration_status === 'WARN'
      ? 'badge-warn'
      : cal?.calibration_status === 'FAIL'
      ? 'badge-fail'
      : 'badge-estimated';

  return (
    <details className="disclosure" id="calibration-drawer">
      <summary>
        <span>Prometheus / OTEL Calibration</span>
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
          {cal ? (
            <>
              <span className="mono" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                MAE {cal.mae.toFixed(4)} ({(cal.mae * 100).toFixed(2)}pp) · bias {cal.bias >= 0 ? '+' : ''}
                {cal.bias.toFixed(4)}
              </span>
              <span className={`badge ${badgeCls}`}>{cal.calibration_status}</span>
            </>
          ) : (
            <span className="badge">DROP .PROM / .JSON</span>
          )}
        </span>
      </summary>
      <div className="disclosure-body">
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10, alignItems: 'center', marginBottom: 10 }}>
          <div
            className={`dropzone-inline ${dragging ? 'is-drag' : ''}`}
            style={{ flex: '1 1 260px' }}
            role="button"
            tabIndex={0}
            aria-label="Upload Prometheus .prom or JSON metrics snapshot for calibration"
            onClick={() => interactive && fileRef.current?.click()}
            onKeyDown={(e) => {
              if (interactive && (e.key === 'Enter' || e.key === ' ')) {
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
              if (interactive) handleFile(e.dataTransfer.files[0]);
            }}
          >
            {interactive
              ? 'Drop vLLM / SGLang .prom or .json metrics snapshot (runs locally in WASM)'
              : 'Calibration runs live in WASM mode or via CLI: prefixlens calibrate --trace ... --metrics ...'}
          </div>
          <input
            ref={fileRef}
            id="calibration-file-input"
            type="file"
            accept=".prom,.txt,.json"
            style={{ display: 'none' }}
            onChange={(e) => {
              handleFile(e.target.files?.[0]);
              e.target.value = '';
            }}
          />
          <div className="field" style={{ width: 120 }}>
            <label htmlFor="cal-max-mae">Max MAE</label>
            <input
              id="cal-max-mae"
              type="number"
              min={MIN_MAX_MAE}
              max={MAX_MAX_MAE}
              step={0.005}
              value={maxMaeDraft}
              disabled={!interactive}
              onChange={(e) => {
                const raw = e.target.value;
                setMaxMaeDraft(raw);
                const parsed = Number(raw);
                if (raw.trim() !== '' && Number.isFinite(parsed) && parsed >= MIN_MAX_MAE && parsed <= MAX_MAX_MAE) {
                  setMaxMae(parsed);
                }
              }}
              onBlur={() => commitMaxMae(maxMaeDraft)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') commitMaxMae(maxMaeDraft);
              }}
            />
          </div>
        </div>

        {error && <div className="banner banner-error" style={{ marginBottom: 8 }}>{error}</div>}

        {cal && (
          <div>
            <div className="kpi-strip" style={{ marginBottom: 10 }}>
              <div className="kpi-cell">
                <div className="kpi-head">
                  <span className="kpi-label">Observed Hit Rate</span>
                  <ProvenanceBadge tag="exact" />
                </div>
                <div className="kpi-value" style={{ fontSize: 18 }}>{formatPct(cal.observed_hit_rate)}</div>
                <div className="kpi-sub mono">{sourceName}</div>
              </div>
              <div className="kpi-cell">
                <div className="kpi-head">
                  <span className="kpi-label">Simulated Hit Rate</span>
                  <ProvenanceBadge tag="simulated" />
                </div>
                <div className="kpi-value" style={{ fontSize: 18 }}>{formatPct(cal.simulated_hit_rate)}</div>
                <div className="kpi-sub mono">bias {cal.bias >= 0 ? '+' : ''}{cal.bias.toFixed(4)}</div>
              </div>
              <div className="kpi-cell">
                <div className="kpi-head">
                  <span className="kpi-label">MAE vs Threshold</span>
                  <span className={`badge ${badgeCls}`}>{cal.calibration_status}</span>
                </div>
                <div className="kpi-value" style={{ fontSize: 18 }}>{cal.mae.toFixed(4)}</div>
                <div className="kpi-sub mono">max_mae {cal.max_mae.toFixed(4)}</div>
              </div>
              {cal.observed_ttft_p50_ms !== null && (
                <div className="kpi-cell">
                  <div className="kpi-head">
                    <span className="kpi-label">TTFT p50 / p95 (obs)</span>
                    <ProvenanceBadge tag="exact" />
                  </div>
                  <div className="kpi-value" style={{ fontSize: 18 }}>
                    {cal.observed_ttft_p50_ms.toFixed(0)} / {(cal.observed_ttft_p95_ms ?? 0).toFixed(0)} ms
                  </div>
                  <div className="kpi-sub mono">
                    sim {cal.simulated_ttft_p50_ms.toFixed(0)} / {cal.simulated_ttft_p95_ms.toFixed(0)} ms
                  </div>
                </div>
              )}
            </div>

            {cal.ttft_buckets.length > 0 && (
              <div className="table-wrap scroller">
                <table>
                  <thead>
                    <tr>
                      <th>TTFT bucket (le s)</th>
                      <th className="num">Observed Cum</th>
                      <th className="num">Observed Share</th>
                      <th className="num">Simulated Share</th>
                    </tr>
                  </thead>
                  <tbody>
                    {cal.ttft_buckets.map((b) => (
                      <tr key={b.le}>
                        <td className="mono">{b.le}</td>
                        <td className="num">{Math.round(b.observed_cumulative)}</td>
                        <td className="num">{(b.observed_share * 100).toFixed(1)}%</td>
                        <td className="num">{(b.simulated_share * 100).toFixed(1)}%</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        )}
      </div>
    </details>
  );
}
