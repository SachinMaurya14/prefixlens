import type {
  AnalysisConfig,
  AnalysisReport,
  CalibrationReport,
  LintFinding,
  PatchReport,
  PresetCatalog,
  RedactedBundle,
} from '../types';

declare const __PREFIXLENS_SINGLEFILE__: boolean | undefined;

export function isSingleFileMode(): boolean {
  return typeof __PREFIXLENS_SINGLEFILE__ !== 'undefined' && __PREFIXLENS_SINGLEFILE__ === true;
}

export function readEmbeddedReport(): AnalysisReport | null {
  if (typeof document === 'undefined') {
    return null;
  }
  const el = document.getElementById('prefixlens-data');
  if (!el || !el.textContent?.trim()) {
    return null;
  }
  try {
    const parsed = JSON.parse(el.textContent) as AnalysisReport | RedactedBundle;
    if ('report' in parsed && parsed.report) {
      return parsed.report;
    }
    if ('metrics' in parsed && 'radix_tree' in parsed) {
      return parsed;
    }
    return null;
  } catch {
    return null;
  }
}

class WasmClient {
  private worker: Worker | null = null;
  private nextId = 1;
  private pending = new Map<
    number,
    { resolve: (v: string) => void; reject: (e: Error) => void }
  >();

  private getWorker(): Worker {
    if (!this.worker) {
      this.worker = new Worker(new URL('./worker.ts', import.meta.url), {
        type: 'module',
      });
      this.worker.onmessage = (
        e: MessageEvent<{ id: number; ok: boolean; payload?: string; error?: string }>
      ) => {
        const entry = this.pending.get(e.data.id);
        if (!entry) return;
        this.pending.delete(e.data.id);
        if (e.data.ok && typeof e.data.payload === 'string') {
          entry.resolve(e.data.payload);
        } else {
          entry.reject(new Error(e.data.error ?? 'WASM worker error'));
        }
      };
      this.worker.onerror = (ev) => {
        const err = new Error(ev.message || 'WASM worker crashed');
        this.pending.forEach((p) => p.reject(err));
        this.pending.clear();
      };
    }
    return this.worker;
  }

  private call(msg: Record<string, unknown>): Promise<string> {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.getWorker().postMessage({ id, ...msg });
    });
  }

  async listPresets(): Promise<PresetCatalog> {
    const raw = await this.call({ op: 'presets' });
    return JSON.parse(raw) as PresetCatalog;
  }

  async generateDemo(scenario: string, requests = 120, seed = 42): Promise<string> {
    return this.call({ op: 'generate_demo', scenario, requests, seed });
  }

  async analyze(jsonl: string, config: AnalysisConfig): Promise<AnalysisReport> {
    const raw = await this.call({
      op: 'analyze',
      jsonl,
      configJson: JSON.stringify(config),
    });
    return JSON.parse(raw) as AnalysisReport;
  }

  async calibrate(
    jsonl: string,
    metricsText: string,
    config: AnalysisConfig,
    maxMae = 0.05
  ): Promise<CalibrationReport> {
    const raw = await this.call({
      op: 'calibrate',
      jsonl,
      metricsText,
      configJson: JSON.stringify(config),
      maxMae,
    });
    return JSON.parse(raw) as CalibrationReport;
  }

  async patch(
    jsonl: string,
    config: AnalysisConfig,
    topK = 3,
    maxRisk = 'medium'
  ): Promise<PatchReport> {
    const raw = await this.call({
      op: 'patch',
      jsonl,
      configJson: JSON.stringify(config),
      topK,
      maxRisk,
    });
    return JSON.parse(raw) as PatchReport;
  }

  async exportRedacted(jsonl: string, config: AnalysisConfig): Promise<string> {
    return this.call({
      op: 'export_redacted',
      jsonl,
      configJson: JSON.stringify({ ...config, redact: true }),
    });
  }

  async lint(fileName: string, content: string): Promise<LintFinding[]> {
    const raw = await this.call({ op: 'lint', fileName, content });
    return JSON.parse(raw) as LintFinding[];
  }
}

export const wasmClient = new WasmClient();

export const DEFAULT_CONFIG: AnalysisConfig = {
  engine: 'vllm',
  block_size: null,
  model_id: 'llama-3.1-70b',
  precision: 'bf16',
  kv_budget_gb: 64,
  replicas: 4,
  routing: 'prefix_aware',
  hardware_id: 'h100-sxm-80gb',
  pricing_id: 'self-hosted-default',
  tokenizer: 'deterministic_subword',
  monthly_requests: 1_000_000,
  redact: false,
  redact_salt: null,
  apply_patch_ids: [],
  max_tree_nodes: 140,
  verify_parity: true,
};
