/* tslint:disable */
/* eslint-disable */

export function analyze_jsonl_json(jsonl: string, config_json: string): string;

export function calibrate_prom_json(jsonl: string, metrics_text: string, config_json: string, max_mae?: number | null): string;

export function diff_jsonl_json(baseline_jsonl: string, candidate_jsonl: string, config_json: string, min_hit_rate_delta_pp?: number | null, max_monthly_cost_delta_usd?: number | null, max_hit_rate_drop_pp?: number | null, fail_on_blast_radius_usd?: number | null): string;

export function export_redacted_bundle_json(jsonl: string, config_json: string): string;

export function generate_demo_jsonl(scenario_id: string, requests: number, seed: number): string;

export function generate_patch_json(jsonl: string, config_json: string, top_k: number | null | undefined, max_risk: string): string;

export function lint_template_json(file_name: string, content: string): string;

export function list_presets_json(): string;

export function load_demo_report_json(scenario_id: string, requests: number, config_json: string): string;

export function verify_parity_json(jsonl: string, config_json: string): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly analyze_jsonl_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly calibrate_prom_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number, number, number];
    readonly diff_jsonl_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number, n: number) => [number, number, number, number];
    readonly export_redacted_bundle_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly generate_demo_jsonl: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly generate_patch_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly lint_template_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly list_presets_json: () => [number, number, number, number];
    readonly load_demo_report_json: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly verify_parity_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
