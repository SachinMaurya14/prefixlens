use clap::{Parser, Subcommand, ValueEnum};
use prefixlens_core::calibrate::calibrate_report;
use prefixlens_core::diff::diff_reports_with_gates;
use prefixlens_core::formats::{
    format_calibration_markdown, format_calibration_text, format_diff_markdown, format_diff_sarif,
    format_lint_markdown, format_lint_sarif, format_patch_diff, format_patch_markdown,
    format_report_markdown, format_report_sarif,
};
use prefixlens_core::html::inject_report_into_html;
use prefixlens_core::ir::{
    AnalysisConfig, CalibrationStatus, EngineKind, KvPrecision, RiskLevel, RoutingPolicy,
    TokenizerMode,
};
use prefixlens_core::linter::lint_text;
use prefixlens_core::parser::parse_reader;
use prefixlens_core::patcher::build_patch_report;
use prefixlens_core::presets::load_catalog;
use prefixlens_core::samples::{generate_sample_jsonl, DemoScenario};
use prefixlens_core::{analyze_events, build_redacted_bundle};
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::PathBuf;
use std::process::ExitCode;

const HTML_TEMPLATE: &str = include_str!("../assets/single_report.html");

#[derive(Parser)]
#[command(
    name = "prefixlens",
    version,
    about = "Local-first LLM Prefix-Cache Linter, KV-Cache Cost Simulator & CI Regression Gate"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Copy, Clone, ValueEnum)]
enum EngineArg {
    Vllm,
    Sglang,
    Trtllm,
}

impl From<EngineArg> for EngineKind {
    fn from(v: EngineArg) -> Self {
        match v {
            EngineArg::Vllm => EngineKind::Vllm,
            EngineArg::Sglang => EngineKind::Sglang,
            EngineArg::Trtllm => EngineKind::Trtllm,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum PrecisionArg {
    Bf16,
    Fp16,
    Fp8,
    Int8,
    Int4,
}

impl From<PrecisionArg> for KvPrecision {
    fn from(v: PrecisionArg) -> Self {
        match v {
            PrecisionArg::Bf16 => KvPrecision::Bf16,
            PrecisionArg::Fp16 => KvPrecision::Fp16,
            PrecisionArg::Fp8 => KvPrecision::Fp8,
            PrecisionArg::Int8 => KvPrecision::Int8,
            PrecisionArg::Int4 => KvPrecision::Int4,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum RoutingArg {
    RoundRobin,
    SessionSticky,
    PrefixAware,
}

impl From<RoutingArg> for RoutingPolicy {
    fn from(v: RoutingArg) -> Self {
        match v {
            RoutingArg::RoundRobin => RoutingPolicy::RoundRobin,
            RoutingArg::SessionSticky => RoutingPolicy::SessionSticky,
            RoutingArg::PrefixAware => RoutingPolicy::PrefixAware,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum TokenizerArg {
    Subword,
    Lexical,
}

impl From<TokenizerArg> for TokenizerMode {
    fn from(v: TokenizerArg) -> Self {
        match v {
            TokenizerArg::Subword => TokenizerMode::DeterministicSubword,
            TokenizerArg::Lexical => TokenizerMode::Lexical,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum RiskArg {
    Low,
    Medium,
    High,
}

impl From<RiskArg> for RiskLevel {
    fn from(v: RiskArg) -> Self {
        match v {
            RiskArg::Low => RiskLevel::Low,
            RiskArg::Medium => RiskLevel::Medium,
            RiskArg::High => RiskLevel::High,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum OutputFormat {
    Json,
    Md,
    Sarif,
    Text,
}

#[derive(Copy, Clone, ValueEnum)]
enum PatchFormat {
    Diff,
    Json,
    Md,
}

#[derive(Copy, Clone, ValueEnum)]
enum CalFormat {
    Text,
    Json,
    Md,
}

#[derive(Parser)]
struct ScanArgs {
    /// Input JSONL/log file path (omit or pass '-' with --stdin to read from stdin)
    #[arg(value_name = "INPUT")]
    input: Option<PathBuf>,

    /// Read input trace stream from stdin
    #[arg(long)]
    stdin: bool,

    #[arg(long, value_enum, default_value_t = EngineArg::Vllm)]
    engine: EngineArg,

    #[arg(long)]
    block_size: Option<usize>,

    #[arg(long, default_value = "llama-3.1-70b")]
    model: String,

    #[arg(long, value_enum, default_value_t = PrecisionArg::Bf16)]
    precision: PrecisionArg,

    #[arg(long, default_value_t = 64.0)]
    kv_budget_gb: f64,

    #[arg(long, default_value_t = 4)]
    replicas: usize,

    #[arg(long, value_enum, default_value_t = RoutingArg::PrefixAware)]
    routing: RoutingArg,

    #[arg(long, default_value = "h100-sxm-80gb")]
    hardware: String,

    #[arg(long, default_value = "self-hosted-default")]
    pricing: String,

    #[arg(long, value_enum, default_value_t = TokenizerArg::Subword)]
    tokenizer: TokenizerArg,

    #[arg(long)]
    monthly_requests: Option<f64>,

    /// Strip raw prompts and HMAC-hash tokens for privacy-safe sharing
    #[arg(long)]
    redact: bool,

    #[arg(long)]
    redact_salt: Option<String>,

    /// Comma-separated patch IDs to preview applied in the report
    #[arg(long, value_delimiter = ',')]
    apply_refactors: Vec<String>,

    /// Run golden block-hash & BPE boundary parity verification and fail (exit 1) on golden mismatch
    #[arg(long)]
    verify_parity: bool,

    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,

    /// Write single-file self-contained HTML visualizer report
    #[arg(long)]
    html: Option<PathBuf>,

    /// Write shareable redacted bundle (.prefixlens.json)
    #[arg(long)]
    export: Option<PathBuf>,

    /// Optional CI gate threshold: fail (exit 1) if infinite hit rate is below this percent (0-100)
    #[arg(long)]
    min_hit_rate: Option<f64>,
}

impl ScanArgs {
    fn to_config(&self) -> AnalysisConfig {
        AnalysisConfig {
            engine: self.engine.into(),
            block_size: self.block_size,
            model_id: self.model.clone(),
            precision: self.precision.into(),
            kv_budget_gb: self.kv_budget_gb,
            replicas: self.replicas,
            routing: self.routing.into(),
            hardware_id: self.hardware.clone(),
            pricing_id: self.pricing.clone(),
            tokenizer: self.tokenizer.into(),
            monthly_requests: self.monthly_requests,
            redact: self.redact,
            redact_salt: self.redact_salt.clone(),
            apply_patch_ids: self.apply_refactors.clone(),
            max_tree_nodes: Some(140),
            verify_parity: self.verify_parity,
        }
    }
}

#[derive(Parser)]
struct DiffArgs {
    baseline: PathBuf,
    candidate: PathBuf,
    #[arg(long, value_enum, default_value_t = EngineArg::Vllm)]
    engine: EngineArg,
    #[arg(long)]
    block_size: Option<usize>,
    #[arg(long, default_value = "llama-3.1-70b")]
    model: String,
    #[arg(long, value_enum, default_value_t = PrecisionArg::Bf16)]
    precision: PrecisionArg,
    #[arg(long, default_value_t = 64.0)]
    kv_budget_gb: f64,
    #[arg(long, default_value = "h100-sxm-80gb")]
    hardware: String,
    #[arg(long, default_value = "self-hosted-default")]
    pricing: String,
    #[arg(long)]
    monthly_requests: Option<f64>,
    /// Minimum allowed hit-rate delta in percentage points (e.g. -2.0)
    #[arg(long, allow_hyphen_values = true)]
    min_hit_rate_delta: Option<f64>,
    /// Maximum allowed hit-rate drop in percentage points (positive number, e.g. 2.0)
    #[arg(long)]
    max_hit_rate_drop: Option<f64>,
    /// Maximum allowed projected monthly cost increase in USD
    #[arg(long)]
    max_monthly_cost_delta: Option<f64>,
    /// Fail (exit 1) if candidate breaker blast radius exceeds this monthly USD budget
    #[arg(long)]
    fail_on_blast_radius_usd: Option<f64>,
    /// Verify golden block-hash parity vectors as part of diff/ci-check
    #[arg(long)]
    verify_parity: bool,
    #[arg(long, value_enum, default_value_t = OutputFormat::Md)]
    format: OutputFormat,
}

#[derive(Parser)]
struct CalibrateArgs {
    #[arg(long)]
    trace: PathBuf,
    #[arg(long)]
    metrics: PathBuf,
    #[arg(long, value_enum, default_value_t = EngineArg::Vllm)]
    engine: EngineArg,
    #[arg(long)]
    block_size: Option<usize>,
    #[arg(long, default_value = "llama-3.1-70b")]
    model: String,
    #[arg(long, value_enum, default_value_t = PrecisionArg::Bf16)]
    precision: PrecisionArg,
    #[arg(long, default_value_t = 64.0)]
    kv_budget_gb: f64,
    #[arg(long, default_value_t = 0.05)]
    max_mae: f64,
    #[arg(long, value_enum, default_value_t = CalFormat::Text)]
    format: CalFormat,
}

#[derive(Parser)]
struct PatchArgs {
    input: PathBuf,
    #[arg(long, default_value_t = 3)]
    top: usize,
    #[arg(long, value_enum, default_value_t = RiskArg::Medium)]
    max_risk: RiskArg,
    #[arg(long, value_enum, default_value_t = EngineArg::Vllm)]
    engine: EngineArg,
    #[arg(long)]
    block_size: Option<usize>,
    #[arg(long, default_value = "llama-3.1-70b")]
    model: String,
    #[arg(long, value_enum, default_value_t = PrecisionArg::Bf16)]
    precision: PrecisionArg,
    #[arg(long, default_value_t = 64.0)]
    kv_budget_gb: f64,
    #[arg(long)]
    monthly_requests: Option<f64>,
    #[arg(long)]
    redact: bool,
    #[arg(long, value_enum, default_value_t = PatchFormat::Diff)]
    format: PatchFormat,
}

#[derive(Subcommand)]
enum Commands {
    /// Analyze prompt logs / agent trajectories and optionally generate HTML or redacted bundle
    Scan(ScanArgs),
    /// Compare baseline vs candidate traces for CI/PR regressions
    Diff(DiffArgs),
    /// Strict CI gate alias for diff (exits 1 on regression or blast-radius breach)
    CiCheck(DiffArgs),
    /// Compare simulated hit rate & TTFT against live Prometheus text or JSON metrics
    Calibrate(CalibrateArgs),
    /// Emit deterministic Top-K lowest-risk, highest-savings unified diffs (zero LLM calls)
    Patch(PatchArgs),
    /// Static pre-log linter for prompt templates (.jinja/.txt/.md) and tool schemas (.json)
    Lint {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[arg(long, value_enum, default_value_t = OutputFormat::Md)]
        format: OutputFormat,
    },
    /// Sweep KV-cache budgets, precisions, and routing policies
    Simulate(ScanArgs),
    /// Generate deterministic synthetic disaster traces for testing and demos
    GenSample {
        #[arg(long, default_value = "mcp_unsorted_tools")]
        scenario: String,
        #[arg(long, default_value_t = 120)]
        requests: usize,
        #[arg(long, default_value_t = 42)]
        seed: u64,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// List embedded verified model, hardware, and pricing presets
    Presets,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("prefixlens error: {e}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Scan(args) => {
            let cfg = args.to_config();
            let (report, uri) = analyze_from_input(args.input.as_ref(), args.stdin, &cfg)?;

            if let Some(html_path) = &args.html {
                let html = inject_report_into_html(HTML_TEMPLATE, &report)?;
                fs::write(html_path, html)?;
                eprintln!("Wrote single-file HTML report: {}", html_path.display());
            }
            if let Some(export_path) = &args.export {
                let mut red_cfg = cfg.clone();
                red_cfg.redact = true;
                let (red_report, _) = analyze_from_input(args.input.as_ref(), args.stdin, &red_cfg)?;
                let bundle = build_redacted_bundle(&red_report);
                fs::write(export_path, serde_json::to_string_pretty(&bundle)?)?;
                eprintln!("Wrote redacted bundle: {}", export_path.display());
            }

            match args.format {
                OutputFormat::Json => println!("{}", serde_json::to_string_pretty(&report)?),
                OutputFormat::Md => print!("{}", format_report_markdown(&report)),
                OutputFormat::Sarif => println!("{}", format_report_sarif(&report, &uri)),
                OutputFormat::Text => print!("{}", format_report_text(&report, args.verify_parity)),
            }

            if args.verify_parity
                && report
                    .parity_report
                    .as_ref()
                    .is_some_and(|p| !p.golden_parity_passed)
            {
                eprintln!("Parity verification failed.");
                return Ok(ExitCode::from(1));
            }

            if let Some(min_pct) = args.min_hit_rate {
                let actual_pct = report.metrics.infinite_hit_rate * 100.0;
                if actual_pct < min_pct {
                    eprintln!(
                        "CI gate failed: hit rate {actual_pct:.2}% is below threshold {min_pct:.2}%"
                    );
                    return Ok(ExitCode::from(1));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Simulate(args) => {
            let cfg = args.to_config();
            let (report, _) = analyze_from_input(args.input.as_ref(), args.stdin, &cfg)?;
            match args.format {
                OutputFormat::Json => println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "kv_bytes_per_token": report.metrics.kv_bytes_per_token,
                        "miss_ratio_curve": report.miss_ratio_curve,
                        "routing_comparison": report.routing_comparison,
                        "turn_decay": report.turn_decay,
                        "trajectory_cliffs": report.trajectory_cliffs,
                        "reuse_distance_histogram": report.reuse_distance_histogram,
                    }))?
                ),
                _ => {
                    println!(
                        "PrefixLens Simulation — {} ({})",
                        report.model.display_name,
                        report.config.precision.label()
                    );
                    println!("KV bytes/token [EXACT]: {:.0} B", report.metrics.kv_bytes_per_token);
                    println!("\nMiss Ratio Curve [SIMULATED]:");
                    for p in &report.miss_ratio_curve {
                        println!(
                            "  {:>7.2} GB ({:>7} blks) -> hit {:>6.2}% | eviction miss {:>5.2}% | structural miss {:>5.2}%",
                            p.kv_budget_gb,
                            p.capacity_blocks,
                            p.hit_rate * 100.0,
                            p.eviction_miss_rate * 100.0,
                            p.structural_miss_rate * 100.0
                        );
                    }
                    println!(
                        "\nMulti-Replica Routing ({} replicas) [SIMULATED]:",
                        report.routing_comparison.replicas
                    );
                    for r in &report.routing_comparison.results {
                        println!(
                            "  {:?}: hit {:>6.2}% (eviction miss {} toks)",
                            r.policy,
                            r.hit_rate * 100.0,
                            r.eviction_miss_tokens
                        );
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Diff(args) | Commands::CiCheck(args) => {
            let cfg = AnalysisConfig {
                engine: args.engine.into(),
                block_size: args.block_size,
                model_id: args.model,
                precision: args.precision.into(),
                kv_budget_gb: args.kv_budget_gb,
                hardware_id: args.hardware,
                pricing_id: args.pricing,
                monthly_requests: args.monthly_requests,
                verify_parity: args.verify_parity,
                ..Default::default()
            };
            let (base_rep, _) = analyze_from_input(Some(&args.baseline), false, &cfg)?;
            let (cand_rep, cand_uri) = analyze_from_input(Some(&args.candidate), false, &cfg)?;
            let mut diff = diff_reports_with_gates(
                &base_rep,
                &cand_rep,
                args.min_hit_rate_delta,
                args.max_monthly_cost_delta,
                args.max_hit_rate_drop,
                args.fail_on_blast_radius_usd,
            );
            if args.verify_parity
                && cand_rep
                    .parity_report
                    .as_ref()
                    .is_some_and(|p| !p.golden_parity_passed)
            {
                diff.passed = false;
                diff.gate_reasons
                    .push("Golden parity verification failed".to_string());
            }
            match args.format {
                OutputFormat::Json => println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "diff": diff,
                        "parity_report": if args.verify_parity { cand_rep.parity_report } else { None },
                    }))?
                ),
                OutputFormat::Sarif => println!("{}", format_diff_sarif(&diff, &cand_uri)),
                OutputFormat::Md | OutputFormat::Text => print!("{}", format_diff_markdown(&diff)),
            }
            if diff.passed {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(1))
            }
        }
        Commands::Calibrate(args) => {
            let cfg = AnalysisConfig {
                engine: args.engine.into(),
                block_size: args.block_size,
                model_id: args.model,
                precision: args.precision.into(),
                kv_budget_gb: args.kv_budget_gb,
                verify_parity: true,
                ..Default::default()
            };
            let (rep, _) = analyze_from_input(Some(&args.trace), false, &cfg)?;
            let metrics_text = fs::read_to_string(&args.metrics)?;
            let cal = calibrate_report(
                &rep,
                &metrics_text,
                args.engine.into(),
                args.max_mae,
                &args.metrics.display().to_string(),
            )?;
            match args.format {
                CalFormat::Json => println!("{}", serde_json::to_string_pretty(&cal)?),
                CalFormat::Md => print!("{}", format_calibration_markdown(&cal)),
                CalFormat::Text => print!("{}", format_calibration_text(&cal)),
            }
            match cal.calibration_status {
                CalibrationStatus::Fail => Ok(ExitCode::from(1)),
                _ => Ok(ExitCode::SUCCESS),
            }
        }
        Commands::Patch(args) => {
            let cfg = AnalysisConfig {
                engine: args.engine.into(),
                block_size: args.block_size,
                model_id: args.model,
                precision: args.precision.into(),
                kv_budget_gb: args.kv_budget_gb,
                monthly_requests: args.monthly_requests,
                redact: args.redact,
                ..Default::default()
            };
            let file = File::open(&args.input)?;
            let reader = BufReader::with_capacity(64 * 1024, file);
            let parsed = parse_reader(reader);
            let patch_rep =
                build_patch_report(&parsed.events, &cfg, args.top, args.max_risk.into())?;
            match args.format {
                PatchFormat::Json => println!("{}", serde_json::to_string_pretty(&patch_rep)?),
                PatchFormat::Md => print!("{}", format_patch_markdown(&patch_rep)),
                PatchFormat::Diff => print!("{}", format_patch_diff(&patch_rep)),
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Lint { paths, format } => {
            let mut findings = Vec::new();
            for p in paths {
                let content = fs::read_to_string(&p)?;
                findings.extend(lint_text(&p.display().to_string(), &content));
            }
            match format {
                OutputFormat::Json => println!("{}", serde_json::to_string_pretty(&findings)?),
                OutputFormat::Sarif => println!("{}", format_lint_sarif(&findings)),
                OutputFormat::Md | OutputFormat::Text => print!("{}", format_lint_markdown(&findings)),
            }
            if findings.is_empty() {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(1))
            }
        }
        Commands::GenSample {
            scenario,
            requests,
            seed,
            output,
        } => {
            let scen = DemoScenario::from_id(&scenario).ok_or_else(|| {
                format!("unknown scenario '{scenario}' (use: mcp_unsorted_tools, rag_timestamp_header, coding_agent_compaction)")
            })?;
            let jsonl = generate_sample_jsonl(scen, requests, seed);
            if let Some(path) = output {
                fs::write(&path, jsonl)?;
                eprintln!(
                    "Wrote {requests} sample requests ({}) to {}",
                    scen.id(),
                    path.display()
                );
            } else {
                print!("{jsonl}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Presets => {
            let catalog = load_catalog()?;
            println!("{}", serde_json::to_string_pretty(&catalog)?);
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn analyze_from_input(
    path: Option<&PathBuf>,
    use_stdin: bool,
    cfg: &AnalysisConfig,
) -> Result<(prefixlens_core::ir::AnalysisReport, String), Box<dyn std::error::Error>> {
    if use_stdin || path.is_some_and(|p| p.as_os_str() == "-") {
        let mut buf = String::new();
        io::stdin().read_to_string(&mut buf)?;
        let parsed = parse_reader(buf.as_bytes());
        Ok((
            analyze_events(&parsed.events, parsed.stats, cfg)?,
            "stdin".to_string(),
        ))
    } else if let Some(p) = path {
        let file = File::open(p)?;
        let reader = BufReader::with_capacity(64 * 1024, file);
        let parsed = parse_reader(reader);
        Ok((
            analyze_events(&parsed.events, parsed.stats, cfg)?,
            p.display().to_string(),
        ))
    } else {
        Err("missing input path (provide a file path or pass --stdin)".into())
    }
}

fn format_report_text(r: &prefixlens_core::ir::AnalysisReport, show_parity: bool) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "PrefixLens v{} — {} | {} (block={}) | {} ({})\n",
        r.report_schema_version,
        r.model.display_name,
        r.config.engine.display_name(),
        r.config.effective_block_size(),
        r.config.precision.label(),
        r.metrics.tokenizer_label
    ));
    s.push_str(&format!(
        "Requests: {} | Tokens: {} | Unique KV: {:.3} GB | KV/tok [EXACT]: {:.0} B\n",
        r.metrics.total_requests,
        r.metrics.total_prompt_tokens,
        r.metrics.total_unique_kv_gb,
        r.metrics.kv_bytes_per_token
    ));
    s.push_str(&format!(
        "Hit rate (infinite)  [EXACT]:     {:>6.2}%  (cached {} / total {})\n",
        r.metrics.infinite_hit_rate * 100.0,
        r.metrics.infinite_cached_tokens,
        r.metrics.total_prompt_tokens
    ));
    s.push_str(&format!(
        "Hit rate ({:>5.1} GB)  [SIMULATED]: {:>6.2}%  (structural miss: {}, eviction miss: {})\n",
        r.config.kv_budget_gb,
        r.metrics.simulated_hit_rate * 100.0,
        r.metrics.structural_miss_tokens,
        r.metrics.eviction_miss_tokens
    ));
    s.push_str(&format!(
        "Prefill TTFT avg/p95 [ESTIMATED]: {:.2} ms / {:.2} ms  (no-cache: {:.2} ms)\n",
        r.cost.avg_prefill_ms_current, r.cost.p95_prefill_ms_current, r.cost.avg_prefill_ms_no_cache
    ));
    s.push_str(&format!(
        "Monthly cost         [ESTIMATED]: ${:.2}  (no-cache: ${:.2}, waste vs theoretical: ${:.2})\n",
        r.cost.monthly_cost_current_usd,
        r.cost.monthly_cost_no_cache_usd,
        r.cost.monthly_waste_vs_theoretical_usd
    ));
    s.push_str(&format!(
        "Refactor projection:              {:>6.2}% -> {:>6.2}% ({:+.2}pp), est. savings ${:.2}/mo\n",
        r.refactor_comparison.baseline_hit_rate * 100.0,
        r.refactor_comparison.refactored_hit_rate * 100.0,
        r.refactor_comparison.hit_rate_delta_pp,
        r.refactor_comparison.monthly_savings_usd
    ));
    if show_parity {
        if let Some(p) = &r.parity_report {
            s.push_str(&format!(
                "\nParity Verification: mode={} | golden={} ({}/{}) | bpe_splits={} | block_align_misses={}\n",
                p.tokenizer_mode.as_str(),
                if p.golden_parity_passed { "PASS" } else { "FAIL" },
                p.golden_checks_passed,
                p.golden_checks_run,
                p.bpe_boundary_merge_splits_count,
                p.block_alignment_misses_count
            ));
        }
    }
    if !r.trajectory_cliffs.is_empty() {
        s.push_str(&format!(
            "\nTrajectory Cliffs ({} detected):\n",
            r.trajectory_cliffs.len()
        ));
        for c in r.trajectory_cliffs.iter().take(6) {
            s.push_str(&format!(
                "  [T{} | {} | {}] {:.1}% -> {:.1}% ({} toks lost/turn)\n",
                c.turn_idx,
                c.cliff_type.label(),
                c.rule_code,
                c.hit_rate_before * 100.0,
                c.hit_rate_after * 100.0,
                c.tokens_lost_per_turn
            ));
        }
    }
    if !r.breakers.is_empty() {
        s.push_str("\nTop Cache Breakers:\n");
        for b in &r.breakers {
            s.push_str(&format!(
                "  [{} | {:?}] {} — {} reqs, blast {} toks, est. ${:.2}/mo\n",
                b.rule_code,
                b.severity,
                b.category.label(),
                b.affected_requests,
                b.blast_radius_tokens,
                b.estimated_monthly_waste_usd
            ));
        }
    }
    s
}
