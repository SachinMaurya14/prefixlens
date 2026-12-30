/// <reference lib="webworker" />

import initWasm, {
  analyze_jsonl_json,
  calibrate_prom_json,
  export_redacted_bundle_json,
  generate_demo_jsonl,
  generate_patch_json,
  lint_template_json,
  list_presets_json,
  verify_parity_json,
} from '../wasm-pkg/prefixlens_wasm.js';

let readyPromise: Promise<void> | null = null;

function ensureInit(): Promise<void> {
  if (!readyPromise) {
    readyPromise = initWasm().then(() => undefined);
  }
  return readyPromise;
}

export type WorkerRequest =
  | { id: number; op: 'presets' }
  | { id: number; op: 'generate_demo'; scenario: string; requests: number; seed: number }
  | { id: number; op: 'analyze'; jsonl: string; configJson: string }
  | { id: number; op: 'calibrate'; jsonl: string; metricsText: string; configJson: string; maxMae: number }
  | { id: number; op: 'patch'; jsonl: string; configJson: string; topK: number; maxRisk: string }
  | { id: number; op: 'verify_parity'; jsonl: string; configJson: string }
  | { id: number; op: 'export_redacted'; jsonl: string; configJson: string }
  | { id: number; op: 'lint'; fileName: string; content: string };

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const req = event.data;
  try {
    await ensureInit();
    let payload: string;
    switch (req.op) {
      case 'presets':
        payload = list_presets_json();
        break;
      case 'generate_demo':
        payload = generate_demo_jsonl(req.scenario, req.requests, req.seed);
        break;
      case 'analyze':
        payload = analyze_jsonl_json(req.jsonl, req.configJson);
        break;
      case 'calibrate':
        payload = calibrate_prom_json(req.jsonl, req.metricsText, req.configJson, req.maxMae);
        break;
      case 'patch':
        payload = generate_patch_json(req.jsonl, req.configJson, req.topK, req.maxRisk);
        break;
      case 'verify_parity':
        payload = verify_parity_json(req.jsonl, req.configJson);
        break;
      case 'export_redacted':
        payload = export_redacted_bundle_json(req.jsonl, req.configJson);
        break;
      case 'lint':
        payload = lint_template_json(req.fileName, req.content);
        break;
    }
    self.postMessage({ id: req.id, ok: true, payload });
  } catch (err) {
    self.postMessage({
      id: req.id,
      ok: false,
      error: err instanceof Error ? err.message : String(err),
    });
  }
};
