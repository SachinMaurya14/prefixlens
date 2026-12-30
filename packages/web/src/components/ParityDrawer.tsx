import { useEffect } from 'react';
import type { ParityReport } from '../types';
import { formatInt } from './ProvenanceBadge';

export function ParityDrawer({
  parity,
  onClose,
}: {
  parity: ParityReport;
  onClose: () => void;
}) {
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === 'Escape') {
        onClose();
        document.getElementById('parity-toggle-btn')?.focus();
      }
    }
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  return (
    <div className="drawer" role="region" aria-label="Tokenizer and block-hash parity details">
      <div className="panel-header" style={{ marginBottom: 4 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <h2 style={{ margin: 0, fontSize: 13 }}>Tokenizer Mode &amp; Block-Hash Parity</h2>
          <span className={`badge ${parity.golden_parity_passed ? 'badge-pass' : 'badge-fail'}`}>
            {parity.golden_parity_passed ? 'GOLDEN PASS' : 'GOLDEN FAIL'} ({parity.golden_checks_passed}/{parity.golden_checks_run})
          </span>
          <span className="badge mono">{parity.tokenizer_mode}</span>
        </div>
        <button type="button" className="btn btn-sm" onClick={onClose}>
          Close
        </button>
      </div>
      <p className="panel-desc" style={{ marginBottom: 6 }}>
        {parity.tokenizer_detail}
      </p>

      <div className="drawer-grid">
        <div className="panel" style={{ padding: 10 }}>
          <div className="kpi-label">BPE Boundary-Merge Splits</div>
          <div className="kpi-value" style={{ fontSize: 18 }}>
            {formatInt(parity.bpe_boundary_merge_splits_count)}
          </div>
          {parity.bpe_boundary_merge_splits.length > 0 ? (
            <div className="table-wrap scroller" style={{ marginTop: 6, maxHeight: 140 }}>
              <table>
                <thead>
                  <tr>
                    <th>Req</th>
                    <th className="num">Char@</th>
                    <th className="num">Tok@</th>
                    <th>Boundary</th>
                  </tr>
                </thead>
                <tbody>
                  {parity.bpe_boundary_merge_splits.slice(0, 6).map((s, i) => (
                    <tr key={`${s.request_id}-${i}`}>
                      <td className="mono">{s.request_id}</td>
                      <td className="num">{s.char_offset}</td>
                      <td className="num">{s.token_offset}</td>
                      <td className="mono">{s.preview}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (
            <div className="kpi-sub" style={{ marginTop: 4 }}>Zero cross-segment token merges detected.</div>
          )}
        </div>

        <div className="panel" style={{ padding: 10 }}>
          <div className="kpi-label">Block-Alignment Misses (block={parity.block_size})</div>
          <div className="kpi-value" style={{ fontSize: 18 }}>
            {formatInt(parity.block_alignment_misses_count)}
          </div>
          {parity.block_alignment_misses.length > 0 ? (
            <div className="table-wrap scroller" style={{ marginTop: 6, maxHeight: 140 }}>
              <table>
                <thead>
                  <tr>
                    <th>Req</th>
                    <th className="num">Div Tok</th>
                    <th>Misaligned Blocks</th>
                    <th className="num">Tail</th>
                  </tr>
                </thead>
                <tbody>
                  {parity.block_alignment_misses.slice(0, 6).map((m, i) => (
                    <tr key={`${m.request_id}-${i}`}>
                      <td className="mono">{m.request_id}</td>
                      <td className="num">{m.first_divergent_token}</td>
                      <td className="mono">[{m.misaligned_block_indices.join(', ')}]</td>
                      <td className="num">{m.partial_tail_tokens}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (
            <div className="kpi-sub" style={{ marginTop: 4 }}>All shared prefixes land cleanly on block boundaries.</div>
          )}
        </div>
      </div>
    </div>
  );
}
