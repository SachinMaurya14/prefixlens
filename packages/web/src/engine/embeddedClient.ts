import type {
  AnalysisConfig,
  AnalysisReport,
  CalibrationReport,
  LintFinding,
  PatchReport,
  PresetCatalog,
  RedactedBundle,
} from '../types';

export function isSingleFileMode(): boolean {
  return true;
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

export const wasmClient = {
  async listPresets(): Promise<PresetCatalog> {
    throw new Error('Interactive WASM disabled in single-file snapshot mode.');
  },
  async generateDemo(): Promise<string> {
    throw new Error('Interactive WASM disabled in single-file snapshot mode.');
  },
  async analyze(): Promise<AnalysisReport> {
    throw new Error('Interactive WASM disabled in single-file snapshot mode.');
  },
  async calibrate(): Promise<CalibrationReport> {
    throw new Error('Interactive WASM disabled in single-file snapshot mode.');
  },
  async patch(): Promise<PatchReport> {
    throw new Error('Interactive WASM disabled in single-file snapshot mode.');
  },
  async exportRedacted(): Promise<string> {
    throw new Error('Interactive WASM disabled in single-file snapshot mode.');
  },
  async lint(): Promise<LintFinding[]> {
    throw new Error('Interactive WASM disabled in single-file snapshot mode.');
  },
};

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
