import { useState } from 'react';
import { wasmClient } from '../engine/wasmClient';
import type { LintFinding } from '../types';
import { RiskBadge } from './ProvenanceBadge';

const DEFAULT_TEMPLATE = `Current time: {{ utcnow() }}
request_id: {{ uuid() }}
You are a helpful SRE copilot.
Always follow policy SEC-402.`;

export function StaticLinterPanel({ interactive }: { interactive: boolean }) {
  const [fileName, setFileName] = useState('system_prompt.jinja');
  const [content, setContent] = useState(DEFAULT_TEMPLATE);
  const [findings, setFindings] = useState<LintFinding[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function runLint() {
    setError(null);
    try {
      const res = await wasmClient.lint(fileName, content);
      setFindings(res);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>Pre-Log Static Template &amp; Tool Linter</h2>
        <button type="button" className="btn btn-primary btn-sm" onClick={runLint} disabled={!interactive}>
          Run static lint
        </button>
      </div>
      <p className="panel-desc">
        Catch unstable JSON tool keys, CRLF drift, and dynamic template variables before shipping to production.
      </p>
      {!interactive && (
        <div className="banner banner-warn" style={{ marginBottom: 12 }}>
          Static linter runs live in the WASM web app (<code>prefixlens lint</code> on CLI). This single-file HTML report is a read-only snapshot.
        </div>
      )}
      <div className="field" style={{ marginBottom: 10 }}>
        <label htmlFor="lint-filename">File name (use <code>.json</code> to enable canonical key/tool check)</label>
        <input
          id="lint-filename"
          type="text"
          value={fileName}
          onChange={(e) => setFileName(e.target.value)}
        />
      </div>
      <div className="field" style={{ marginBottom: 12 }}>
        <label htmlFor="lint-content">Prompt template or tool schema JSON</label>
        <textarea
          id="lint-content"
          rows={7}
          className="mono"
          value={content}
          onChange={(e) => setContent(e.target.value)}
        />
      </div>
      {error && <div className="banner banner-error">{error}</div>}
      {findings && (
        findings.length === 0 ? (
          <div className="banner"><span className="tone-hit">✓ Clean — zero static prefix-cache violations detected.</span></div>
        ) : (
          <div className="table-wrap scroller">
            <table>
              <thead>
                <tr>
                  <th>Location</th>
                  <th>Rule</th>
                  <th>Severity</th>
                  <th>Issue &amp; Fix</th>
                </tr>
              </thead>
              <tbody>
                {findings.map((f, i) => (
                  <tr key={`${f.rule_code}-${f.line}-${i}`}>
                    <td className="mono">{f.file}:{f.line}:{f.column}</td>
                    <td className="mono">{f.rule_code}</td>
                    <td><RiskBadge level={f.severity} /></td>
                    <td>
                      <div>{f.message}</div>
                      <div className="kpi-sub"><strong>Fix:</strong> {f.suggestion}</div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )
      )}
    </section>
  );
}
