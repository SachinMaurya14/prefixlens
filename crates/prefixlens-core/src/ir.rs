use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const IR_VERSION: &str = "1.0";
pub const REPORT_SCHEMA_VERSION: &str = "2.0";

#[derive(Error, Debug)]
pub enum PrefixLensError {
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("unknown preset '{kind}': {id}")]
    UnknownPreset { kind: &'static str, id: String },
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("toml parse error: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, PrefixLensError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvenanceTag {
    Exact,
    Simulated,
    Estimated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EngineKind {
    #[default]
    Vllm,
    Sglang,
    Trtllm,
}

impl EngineKind {
    pub fn default_block_size(self) -> usize {
        match self {
            EngineKind::Vllm => 16,
            EngineKind::Sglang => 1,
            EngineKind::Trtllm => 32,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            EngineKind::Vllm => "vLLM APC",
            EngineKind::Sglang => "SGLang RadixAttention",
            EngineKind::Trtllm => "TensorRT-LLM KV Reuse",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RoutingPolicy {
    RoundRobin,
    SessionSticky,
    #[default]
    PrefixAware,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheArch {
    Mha,
    Gqa,
    Mla,
    SlidingWindow,
    HybridSsm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum KvPrecision {
    #[default]
    Bf16,
    Fp16,
    Fp8,
    Int8,
    Int4,
}

impl KvPrecision {
    pub fn bytes_per_element(self) -> f64 {
        match self {
            KvPrecision::Bf16 | KvPrecision::Fp16 => 2.0,
            KvPrecision::Fp8 | KvPrecision::Int8 => 1.0,
            KvPrecision::Int4 => 0.5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            KvPrecision::Bf16 => "BF16",
            KvPrecision::Fp16 => "FP16",
            KvPrecision::Fp8 => "FP8",
            KvPrecision::Int8 => "INT8",
            KvPrecision::Int4 => "INT4",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TokenizerMode {
    /// Deterministic pure-Rust subword/byte-pair-style approximation (identical on native, Python, WASM).
    #[default]
    DeterministicSubword,
    /// Whitespace & punctuation lexical tokenizer.
    Lexical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentRole {
    System,
    Developer,
    Tools,
    Context,
    User,
    Assistant,
    ToolResult,
    Metadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    StaticInstructions,
    ToolDefinitions,
    DynamicMetadata,
    RagContext,
    SystemReminder,
    ChatMessage,
    RawPrompt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub role: SegmentRole,
    pub kind: SegmentKind,
    pub content: String,
    #[serde(default)]
    pub raw_order_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceEvent {
    pub request_id: String,
    #[serde(default)]
    pub timestamp_ms: Option<u64>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub turn_index: Option<usize>,
    #[serde(default)]
    pub model: Option<String>,
    pub segments: Vec<Segment>,
    #[serde(default = "default_source_format")]
    pub source_format: String,
    /// Optional pre-tokenized IDs supplied by Python HF `tokenizers` / `tiktoken` bridge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_token_ids: Option<Vec<u32>>,
}

fn default_source_format() -> String {
    "canonical".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPreset {
    pub id: String,
    pub display_name: String,
    pub source: String,
    pub cache_arch: CacheArch,
    pub num_hidden_layers: usize,
    pub num_attention_heads: usize,
    pub num_key_value_heads: usize,
    pub head_dim: usize,
    pub hidden_size: usize,
    pub intermediate_size: usize,
    pub num_params_billions: f64,
    pub active_params_billions: f64,
    pub max_position_embeddings: usize,
    #[serde(default)]
    pub kv_lora_rank: Option<usize>,
    #[serde(default)]
    pub qk_rope_head_dim: Option<usize>,
    #[serde(default)]
    pub sliding_window: Option<usize>,
    pub attention_layers: usize,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwarePreset {
    pub id: String,
    pub display_name: String,
    pub vram_gb: f64,
    pub hbm_bw_tbps: f64,
    pub bf16_dense_tflops: f64,
    pub fp8_dense_tflops: f64,
    pub default_hourly_usd: f64,
    pub supports_fp8: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PricingMode {
    #[default]
    SelfHosted,
    Api,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricingPreset {
    pub id: String,
    pub display_name: String,
    pub mode: PricingMode,
    pub gpu_hourly_usd: f64,
    pub target_mfu: f64,
    pub api_uncached_per_1m_usd: f64,
    pub api_cached_per_1m_usd: f64,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetCatalog {
    pub models: Vec<ModelPreset>,
    pub hardware: Vec<HardwarePreset>,
    pub pricing: Vec<PricingPreset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisConfig {
    #[serde(default)]
    pub engine: EngineKind,
    #[serde(default)]
    pub block_size: Option<usize>,
    #[serde(default = "default_model_id")]
    pub model_id: String,
    #[serde(default)]
    pub precision: KvPrecision,
    #[serde(default = "default_kv_budget_gb")]
    pub kv_budget_gb: f64,
    #[serde(default = "default_replicas")]
    pub replicas: usize,
    #[serde(default)]
    pub routing: RoutingPolicy,
    #[serde(default = "default_hardware_id")]
    pub hardware_id: String,
    #[serde(default = "default_pricing_id")]
    pub pricing_id: String,
    #[serde(default)]
    pub tokenizer: TokenizerMode,
    #[serde(default)]
    pub monthly_requests: Option<f64>,
    #[serde(default)]
    pub redact: bool,
    #[serde(default)]
    pub redact_salt: Option<String>,
    #[serde(default)]
    pub apply_patch_ids: Vec<String>,
    #[serde(default)]
    pub max_tree_nodes: Option<usize>,
    #[serde(default)]
    pub verify_parity: bool,
}

fn default_model_id() -> String {
    "llama-3.1-70b".to_string()
}
fn default_kv_budget_gb() -> f64 {
    64.0
}
fn default_replicas() -> usize {
    4
}
fn default_hardware_id() -> String {
    "h100-sxm-80gb".to_string()
}
fn default_pricing_id() -> String {
    "self-hosted-default".to_string()
}

impl Default for AnalysisConfig {
    fn default() -> Self {
        Self {
            engine: EngineKind::Vllm,
            block_size: None,
            model_id: default_model_id(),
            precision: KvPrecision::Bf16,
            kv_budget_gb: default_kv_budget_gb(),
            replicas: default_replicas(),
            routing: RoutingPolicy::PrefixAware,
            hardware_id: default_hardware_id(),
            pricing_id: default_pricing_id(),
            tokenizer: TokenizerMode::DeterministicSubword,
            monthly_requests: None,
            redact: false,
            redact_salt: None,
            apply_patch_ids: Vec::new(),
            max_tree_nodes: Some(120),
            verify_parity: false,
        }
    }
}

impl AnalysisConfig {
    pub fn effective_block_size(&self) -> usize {
        self.block_size
            .unwrap_or_else(|| self.engine.default_block_size())
            .max(1)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParseStats {
    pub total_lines: usize,
    pub parsed_events: usize,
    pub skipped_empty: usize,
    pub malformed_lines: usize,
    pub detected_formats: Vec<(String, usize)>,
    pub sample_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricSummary {
    pub total_requests: usize,
    pub total_prompt_tokens: u64,
    pub infinite_cached_tokens: u64,
    pub infinite_uncached_tokens: u64,
    pub partial_tail_uncached_tokens: u64,
    pub infinite_hit_rate: f64,
    pub infinite_hit_rate_provenance: ProvenanceTag,
    pub simulated_cached_tokens: u64,
    pub simulated_uncached_tokens: u64,
    pub structural_miss_tokens: u64,
    pub eviction_miss_tokens: u64,
    pub simulated_hit_rate: f64,
    pub simulated_hit_rate_provenance: ProvenanceTag,
    pub kv_bytes_per_token: f64,
    pub kv_bytes_per_token_provenance: ProvenanceTag,
    pub pool_capacity_blocks: usize,
    pub pool_capacity_tokens: usize,
    pub total_unique_kv_gb: f64,
    pub wasted_kv_gb_per_pass: f64,
    pub avg_prompt_tokens: f64,
    pub p95_prompt_tokens: usize,
    pub tokenizer_mode: TokenizerMode,
    pub tokenizer_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostBreakdown {
    pub provenance: ProvenanceTag,
    pub hardware_id: String,
    pub pricing_id: String,
    pub pricing_mode: PricingMode,
    pub monthly_requests_basis: f64,
    pub avg_prefill_ms_no_cache: f64,
    pub avg_prefill_ms_current: f64,
    pub p95_prefill_ms_current: f64,
    pub avg_ttft_savings_vs_no_cache_ms: f64,
    pub prefix_flops_skipped_pct: f64,
    pub hbm_kv_read_overhead_ms: f64,
    pub monthly_gpu_hours_current: f64,
    pub monthly_gpu_hours_no_cache: f64,
    pub monthly_cost_current_usd: f64,
    pub monthly_cost_no_cache_usd: f64,
    pub monthly_api_cost_current_usd: f64,
    pub monthly_api_cost_no_cache_usd: f64,
    pub monthly_waste_vs_theoretical_usd: f64,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakerCategory {
    IsoTimestamp,
    UuidOrRequestId,
    UnsortedJsonKeys,
    EarlyDynamicSegment,
    SystemReminderInjection,
    WhitespaceOrTemplateDrift,
    RollingContextTruncation,
}

impl BreakerCategory {
    pub fn label(self) -> &'static str {
        match self {
            BreakerCategory::IsoTimestamp => "ISO Timestamp / Date Header",
            BreakerCategory::UuidOrRequestId => "UUID / Request or Trace ID",
            BreakerCategory::UnsortedJsonKeys => "Unsorted JSON / Tool Schema",
            BreakerCategory::EarlyDynamicSegment => "Early Dynamic Segment",
            BreakerCategory::SystemReminderInjection => "System Reminder Injection",
            BreakerCategory::WhitespaceOrTemplateDrift => "Whitespace / Template Drift",
            BreakerCategory::RollingContextTruncation => "Rolling Context Truncation",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            BreakerCategory::IsoTimestamp => "PL001",
            BreakerCategory::UuidOrRequestId => "PL002",
            BreakerCategory::UnsortedJsonKeys => "PL003",
            BreakerCategory::EarlyDynamicSegment => "PL004",
            BreakerCategory::SystemReminderInjection => "PL005",
            BreakerCategory::WhitespaceOrTemplateDrift => "PL006",
            BreakerCategory::RollingContextTruncation => "PL007",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BreakerFinding {
    pub id: String,
    pub category: BreakerCategory,
    pub rule_code: String,
    pub severity: RiskLevel,
    pub affected_requests: usize,
    pub split_depth_tokens: usize,
    pub blast_radius_tokens: u64,
    pub estimated_monthly_waste_usd: f64,
    pub summary: String,
    pub sample_preview: String,
    pub recommendation: String,
    pub related_patch_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BpeBoundaryWarning {
    pub request_id: String,
    pub segment_index: usize,
    pub separate_tokens: usize,
    pub merged_tokens: usize,
    pub delta_tokens: i64,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefactorPatch {
    pub id: String,
    pub title: String,
    pub category: BreakerCategory,
    pub risk: RiskLevel,
    pub affected_requests: usize,
    pub description: String,
    pub before_snippet: String,
    pub after_snippet: String,
    pub projected_hit_rate_delta_pp: f64,
    pub projected_monthly_savings_usd: f64,
    pub projected_ttft_savings_ms: f64,
    pub applied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadixNodeSummary {
    pub id: usize,
    pub parent_id: Option<usize>,
    pub depth_tokens: usize,
    pub edge_tokens: usize,
    pub visit_count: usize,
    pub branch_count: usize,
    pub is_split_hot: bool,
    pub blast_radius_tokens: u64,
    pub hit_status: String,
    pub breaker_category: Option<BreakerCategory>,
    pub label: String,
    pub children: Vec<RadixNodeSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnDecayPoint {
    pub turn_index: usize,
    pub requests: usize,
    pub avg_prompt_tokens: f64,
    pub hit_rate: f64,
    pub evicted_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissRatioPoint {
    pub kv_budget_gb: f64,
    pub capacity_blocks: usize,
    pub hit_rate: f64,
    pub eviction_miss_rate: f64,
    pub structural_miss_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReuseDistanceBucket {
    pub label: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutingResult {
    pub policy: RoutingPolicy,
    pub replicas: usize,
    pub hit_rate: f64,
    pub cached_tokens: u64,
    pub uncached_tokens: u64,
    pub eviction_miss_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutingComparison {
    pub provenance: ProvenanceTag,
    pub replicas: usize,
    pub results: Vec<RoutingResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefactorComparison {
    pub baseline_hit_rate: f64,
    pub refactored_hit_rate: f64,
    pub hit_rate_delta_pp: f64,
    pub baseline_simulated_hit_rate: f64,
    pub refactored_simulated_hit_rate: f64,
    pub baseline_ttft_ms: f64,
    pub refactored_ttft_ms: f64,
    pub ttft_delta_ms: f64,
    pub baseline_monthly_cost_usd: f64,
    pub refactored_monthly_cost_usd: f64,
    pub monthly_savings_usd: f64,
    pub applied_patch_ids: Vec<String>,
    pub theoretical_static_max_hit_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisReport {
    pub report_schema_version: String,
    pub ir_version: String,
    pub redacted: bool,
    pub redaction_salt_fingerprint: Option<String>,
    pub config: AnalysisConfig,
    pub model: ModelPreset,
    pub hardware: HardwarePreset,
    pub pricing: PricingPreset,
    pub parse_stats: ParseStats,
    pub metrics: MetricSummary,
    pub cost: CostBreakdown,
    pub breakers: Vec<BreakerFinding>,
    pub bpe_warnings: Vec<BpeBoundaryWarning>,
    pub patches: Vec<RefactorPatch>,
    pub refactor_comparison: RefactorComparison,
    pub radix_tree: RadixNodeSummary,
    pub turn_decay: Vec<TurnDecayPoint>,
    pub miss_ratio_curve: Vec<MissRatioPoint>,
    pub reuse_distance_histogram: Vec<ReuseDistanceBucket>,
    pub routing_comparison: RoutingComparison,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parity_report: Option<ParityReport>,
    #[serde(default)]
    pub trajectory_cliffs: Vec<TrajectoryCliff>,
    #[serde(default)]
    pub top_patches: Vec<TopPatchEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactedBundle {
    pub bundle_schema_version: String,
    pub salt_fingerprint: String,
    pub note: String,
    pub report: AnalysisReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LintFinding {
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub rule_code: String,
    pub category: BreakerCategory,
    pub severity: RiskLevel,
    pub message: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffReport {
    pub report_schema_version: String,
    pub baseline_hit_rate: f64,
    pub candidate_hit_rate: f64,
    pub hit_rate_delta_pp: f64,
    pub baseline_simulated_hit_rate: f64,
    pub candidate_simulated_hit_rate: f64,
    pub simulated_hit_rate_delta_pp: f64,
    pub baseline_monthly_cost_usd: f64,
    pub candidate_monthly_cost_usd: f64,
    pub monthly_cost_delta_usd: f64,
    pub baseline_ttft_ms: f64,
    pub candidate_ttft_ms: f64,
    pub ttft_delta_ms: f64,
    #[serde(default)]
    pub candidate_blast_radius_usd: f64,
    #[serde(default)]
    pub blast_radius_delta_usd: f64,
    pub new_breakers: Vec<BreakerFinding>,
    pub resolved_breaker_codes: Vec<String>,
    pub passed: bool,
    pub gate_reasons: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParityTokenizerMode {
    NativeExact,
    ExternalTokenIds,
    ApproximateWasm,
}

impl ParityTokenizerMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ParityTokenizerMode::NativeExact => "native_exact",
            ParityTokenizerMode::ExternalTokenIds => "external_token_ids",
            ParityTokenizerMode::ApproximateWasm => "approximate_wasm",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BpeMergeSplit {
    pub request_id: String,
    pub segment_index: usize,
    pub char_offset: usize,
    pub token_offset: usize,
    pub separate_tokens: usize,
    pub merged_tokens: usize,
    pub delta_tokens: i64,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockAlignmentMiss {
    pub request_id: String,
    pub block_size: usize,
    pub first_divergent_token: usize,
    pub misaligned_block_indices: Vec<usize>,
    pub partial_tail_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParityReport {
    pub tokenizer_mode: ParityTokenizerMode,
    pub tokenizer_detail: String,
    pub block_size: usize,
    pub bpe_boundary_merge_splits_count: usize,
    pub bpe_boundary_merge_splits: Vec<BpeMergeSplit>,
    pub block_alignment_misses_count: usize,
    pub block_alignment_misses: Vec<BlockAlignmentMiss>,
    pub golden_parity_passed: bool,
    pub golden_checks_run: usize,
    pub golden_checks_passed: usize,
    pub golden_failures: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CalibrationStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtftBucketComparison {
    pub le: String,
    pub observed_cumulative: f64,
    pub observed_share: f64,
    pub simulated_share: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationReport {
    pub report_schema_version: String,
    pub engine: EngineKind,
    pub metrics_source: String,
    pub simulated_hit_rate: f64,
    pub simulated_hit_rate_provenance: ProvenanceTag,
    pub observed_hit_rate: f64,
    pub observed_hit_rate_provenance: ProvenanceTag,
    pub observed_hits_total: Option<f64>,
    pub observed_queries_total: Option<f64>,
    pub mae: f64,
    pub bias: f64,
    pub max_mae: f64,
    pub calibration_status: CalibrationStatus,
    pub observed_ttft_p50_ms: Option<f64>,
    pub observed_ttft_p95_ms: Option<f64>,
    pub simulated_ttft_p50_ms: f64,
    pub simulated_ttft_p95_ms: f64,
    pub ttft_buckets: Vec<TtftBucketComparison>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CliffType {
    ToolSchemaMutation,
    ContextCompactionReset,
    SystemReminderInjection,
}

impl CliffType {
    pub fn label(self) -> &'static str {
        match self {
            CliffType::ToolSchemaMutation => "TOOL_SCHEMA_MUTATION",
            CliffType::ContextCompactionReset => "CONTEXT_COMPACTION_RESET",
            CliffType::SystemReminderInjection => "SYSTEM_REMINDER_INJECTION",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrajectoryCliff {
    pub session_id: String,
    pub turn_idx: usize,
    pub cliff_type: CliffType,
    pub hit_rate_before: f64,
    pub hit_rate_after: f64,
    pub tokens_lost: u64,
    pub tokens_lost_per_turn: u64,
    pub rule_code: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopPatchEntry {
    pub rank: usize,
    pub patch_id: String,
    pub title: String,
    pub rule_code: String,
    pub risk: RiskLevel,
    pub affected_requests: usize,
    pub monthly_savings_usd: f64,
    pub hit_rate_delta_pp: f64,
    pub ttft_savings_ms: f64,
    pub unified_diff: String,
    pub verification_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchReport {
    pub report_schema_version: String,
    pub max_risk: RiskLevel,
    pub top_k: usize,
    pub baseline_hit_rate: f64,
    pub projected_hit_rate: f64,
    pub total_hit_rate_delta_pp: f64,
    pub total_monthly_savings_usd: f64,
    pub total_ttft_savings_ms: f64,
    pub patches: Vec<TopPatchEntry>,
}
