export type ProvenanceTag = 'exact' | 'simulated' | 'estimated';
export type EngineKind = 'vllm' | 'sglang' | 'trtllm';
export type RoutingPolicy = 'round_robin' | 'session_sticky' | 'prefix_aware';
export type KvPrecision = 'bf16' | 'fp16' | 'fp8' | 'int8' | 'int4';
export type RiskLevel = 'low' | 'medium' | 'high';
export type TokenizerMode = 'deterministic_subword' | 'lexical';
export type ParityTokenizerMode = 'native_exact' | 'external_token_ids' | 'approximate_wasm';
export type CalibrationStatus = 'PASS' | 'WARN' | 'FAIL';
export type CliffType =
  | 'TOOL_SCHEMA_MUTATION'
  | 'CONTEXT_COMPACTION_RESET'
  | 'SYSTEM_REMINDER_INJECTION';

export type BreakerCategory =
  | 'iso_timestamp'
  | 'uuid_or_request_id'
  | 'unsorted_json_keys'
  | 'early_dynamic_segment'
  | 'system_reminder_injection'
  | 'whitespace_or_template_drift'
  | 'rolling_context_truncation';

export interface ModelPreset {
  id: string;
  display_name: string;
  source: string;
  cache_arch: string;
  num_hidden_layers: number;
  num_attention_heads: number;
  num_key_value_heads: number;
  head_dim: number;
  hidden_size: number;
  intermediate_size: number;
  num_params_billions: number;
  active_params_billions: number;
  max_position_embeddings: number;
  attention_layers: number;
  notes: string;
}

export interface HardwarePreset {
  id: string;
  display_name: string;
  vram_gb: number;
  hbm_bw_tbps: number;
  bf16_dense_tflops: number;
  fp8_dense_tflops: number;
  default_hourly_usd: number;
  supports_fp8: boolean;
}

export interface PricingPreset {
  id: string;
  display_name: string;
  mode: 'self_hosted' | 'api';
  gpu_hourly_usd: number;
  target_mfu: number;
  api_uncached_per_1m_usd: number;
  api_cached_per_1m_usd: number;
  notes: string;
}

export interface PresetCatalog {
  models: ModelPreset[];
  hardware: HardwarePreset[];
  pricing: PricingPreset[];
}

export interface AnalysisConfig {
  engine: EngineKind;
  block_size: number | null;
  model_id: string;
  precision: KvPrecision;
  kv_budget_gb: number;
  replicas: number;
  routing: RoutingPolicy;
  hardware_id: string;
  pricing_id: string;
  tokenizer: TokenizerMode;
  monthly_requests: number | null;
  redact: boolean;
  redact_salt: string | null;
  apply_patch_ids: string[];
  max_tree_nodes: number | null;
  verify_parity?: boolean;
}

export interface MetricSummary {
  total_requests: number;
  total_prompt_tokens: number;
  infinite_cached_tokens: number;
  infinite_uncached_tokens: number;
  partial_tail_uncached_tokens: number;
  infinite_hit_rate: number;
  infinite_hit_rate_provenance: ProvenanceTag;
  simulated_cached_tokens: number;
  simulated_uncached_tokens: number;
  structural_miss_tokens: number;
  eviction_miss_tokens: number;
  simulated_hit_rate: number;
  simulated_hit_rate_provenance: ProvenanceTag;
  kv_bytes_per_token: number;
  kv_bytes_per_token_provenance: ProvenanceTag;
  pool_capacity_blocks: number;
  pool_capacity_tokens: number;
  total_unique_kv_gb: number;
  wasted_kv_gb_per_pass: number;
  avg_prompt_tokens: number;
  p95_prompt_tokens: number;
  tokenizer_mode: TokenizerMode;
  tokenizer_label: string;
}

export interface CostBreakdown {
  provenance: ProvenanceTag;
  hardware_id: string;
  pricing_id: string;
  pricing_mode: 'self_hosted' | 'api';
  monthly_requests_basis: number;
  avg_prefill_ms_no_cache: number;
  avg_prefill_ms_current: number;
  p95_prefill_ms_current: number;
  avg_ttft_savings_vs_no_cache_ms: number;
  prefix_flops_skipped_pct: number;
  hbm_kv_read_overhead_ms: number;
  monthly_gpu_hours_current: number;
  monthly_gpu_hours_no_cache: number;
  monthly_cost_current_usd: number;
  monthly_cost_no_cache_usd: number;
  monthly_api_cost_current_usd: number;
  monthly_api_cost_no_cache_usd: number;
  monthly_waste_vs_theoretical_usd: number;
  notes: string[];
}

export interface BreakerFinding {
  id: string;
  category: BreakerCategory;
  rule_code: string;
  severity: RiskLevel;
  affected_requests: number;
  split_depth_tokens: number;
  blast_radius_tokens: number;
  estimated_monthly_waste_usd: number;
  summary: string;
  sample_preview: string;
  recommendation: string;
  related_patch_id: string | null;
}

export interface BpeBoundaryWarning {
  request_id: string;
  segment_index: number;
  separate_tokens: number;
  merged_tokens: number;
  delta_tokens: number;
  preview: string;
}

export interface BpeMergeSplit {
  request_id: string;
  segment_index: number;
  char_offset: number;
  token_offset: number;
  separate_tokens: number;
  merged_tokens: number;
  delta_tokens: number;
  preview: string;
}

export interface BlockAlignmentMiss {
  request_id: string;
  block_size: number;
  first_divergent_token: number;
  misaligned_block_indices: number[];
  partial_tail_tokens: number;
}

export interface ParityReport {
  tokenizer_mode: ParityTokenizerMode;
  tokenizer_detail: string;
  block_size: number;
  bpe_boundary_merge_splits_count: number;
  bpe_boundary_merge_splits: BpeMergeSplit[];
  block_alignment_misses_count: number;
  block_alignment_misses: BlockAlignmentMiss[];
  golden_parity_passed: boolean;
  golden_checks_run: number;
  golden_checks_passed: number;
  golden_failures: string[];
}

export interface TtftBucketComparison {
  le: string;
  observed_cumulative: number;
  observed_share: number;
  simulated_share: number;
}

export interface CalibrationReport {
  report_schema_version: string;
  engine: EngineKind;
  metrics_source: string;
  simulated_hit_rate: number;
  simulated_hit_rate_provenance: ProvenanceTag;
  observed_hit_rate: number;
  observed_hit_rate_provenance: ProvenanceTag;
  observed_hits_total: number | null;
  observed_queries_total: number | null;
  mae: number;
  bias: number;
  max_mae: number;
  calibration_status: CalibrationStatus;
  observed_ttft_p50_ms: number | null;
  observed_ttft_p95_ms: number | null;
  simulated_ttft_p50_ms: number;
  simulated_ttft_p95_ms: number;
  ttft_buckets: TtftBucketComparison[];
  notes: string[];
}

export interface TrajectoryCliff {
  session_id: string;
  turn_idx: number;
  cliff_type: CliffType;
  hit_rate_before: number;
  hit_rate_after: number;
  tokens_lost: number;
  tokens_lost_per_turn: number;
  rule_code: string;
  detail: string;
}

export interface TopPatchEntry {
  rank: number;
  patch_id: string;
  title: string;
  rule_code: string;
  risk: RiskLevel;
  affected_requests: number;
  monthly_savings_usd: number;
  hit_rate_delta_pp: number;
  ttft_savings_ms: number;
  unified_diff: string;
  verification_note: string;
}

export interface PatchReport {
  report_schema_version: string;
  max_risk: RiskLevel;
  top_k: number;
  baseline_hit_rate: number;
  projected_hit_rate: number;
  total_hit_rate_delta_pp: number;
  total_monthly_savings_usd: number;
  total_ttft_savings_ms: number;
  patches: TopPatchEntry[];
}

export interface RefactorPatch {
  id: string;
  title: string;
  category: BreakerCategory;
  risk: RiskLevel;
  affected_requests: number;
  description: string;
  before_snippet: string;
  after_snippet: string;
  projected_hit_rate_delta_pp: number;
  projected_monthly_savings_usd: number;
  projected_ttft_savings_ms: number;
  applied: boolean;
}

export interface RadixNodeSummary {
  id: number;
  parent_id: number | null;
  depth_tokens: number;
  edge_tokens: number;
  visit_count: number;
  branch_count: number;
  is_split_hot: boolean;
  blast_radius_tokens: number;
  hit_status: 'root' | 'hit' | 'breaker' | 'miss' | 'collapsed' | string;
  breaker_category: BreakerCategory | null;
  label: string;
  children: RadixNodeSummary[];
}

export interface TurnDecayPoint {
  turn_index: number;
  requests: number;
  avg_prompt_tokens: number;
  hit_rate: number;
  evicted_rate: number;
}

export interface MissRatioPoint {
  kv_budget_gb: number;
  capacity_blocks: number;
  hit_rate: number;
  eviction_miss_rate: number;
  structural_miss_rate: number;
}

export interface ReuseDistanceBucket {
  label: string;
  count: number;
}

export interface RoutingResult {
  policy: RoutingPolicy;
  replicas: number;
  hit_rate: number;
  cached_tokens: number;
  uncached_tokens: number;
  eviction_miss_tokens: number;
}

export interface RoutingComparison {
  provenance: ProvenanceTag;
  replicas: number;
  results: RoutingResult[];
}

export interface RefactorComparison {
  baseline_hit_rate: number;
  refactored_hit_rate: number;
  hit_rate_delta_pp: number;
  baseline_simulated_hit_rate: number;
  refactored_simulated_hit_rate: number;
  baseline_ttft_ms: number;
  refactored_ttft_ms: number;
  ttft_delta_ms: number;
  baseline_monthly_cost_usd: number;
  refactored_monthly_cost_usd: number;
  monthly_savings_usd: number;
  applied_patch_ids: string[];
  theoretical_static_max_hit_rate: number;
}

export interface ParseStats {
  total_lines: number;
  parsed_events: number;
  skipped_empty: number;
  malformed_lines: number;
  detected_formats: [string, number][];
  sample_errors: string[];
}

export interface AnalysisReport {
  report_schema_version: string;
  ir_version: string;
  redacted: boolean;
  redaction_salt_fingerprint: string | null;
  config: AnalysisConfig;
  model: ModelPreset;
  hardware: HardwarePreset;
  pricing: PricingPreset;
  parse_stats: ParseStats;
  metrics: MetricSummary;
  cost: CostBreakdown;
  breakers: BreakerFinding[];
  bpe_warnings: BpeBoundaryWarning[];
  patches: RefactorPatch[];
  refactor_comparison: RefactorComparison;
  radix_tree: RadixNodeSummary;
  turn_decay: TurnDecayPoint[];
  miss_ratio_curve: MissRatioPoint[];
  reuse_distance_histogram: ReuseDistanceBucket[];
  routing_comparison: RoutingComparison;
  warnings: string[];
  parity_report?: ParityReport;
  trajectory_cliffs: TrajectoryCliff[];
  top_patches: TopPatchEntry[];
}

export interface LintFinding {
  file: string;
  line: number;
  column: number;
  rule_code: string;
  category: BreakerCategory;
  severity: RiskLevel;
  message: string;
  suggestion: string;
}

export interface RedactedBundle {
  bundle_schema_version: string;
  salt_fingerprint: string;
  note: string;
  report: AnalysisReport;
}
