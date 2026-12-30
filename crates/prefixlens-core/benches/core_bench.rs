use criterion::{black_box, criterion_group, criterion_main, Criterion};
use prefixlens_core::ir::{AnalysisConfig, EngineKind};
use prefixlens_core::samples::{generate_sample_events, DemoScenario};
use prefixlens_core::simulator::{simulate_workload, SimRequest};
use prefixlens_core::tokenizer::DeterministicTokenizer;

fn bench_simulate_10k(c: &mut Criterion) {
    let events = generate_sample_events(DemoScenario::McpUnsortedTools, 1_000, 42);
    let tok = DeterministicTokenizer::new(Default::default());
    let reqs: Vec<SimRequest> = events
        .iter()
        .enumerate()
        .map(|(i, ev)| {
            let joined = ev
                .segments
                .iter()
                .map(|s| s.content.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            SimRequest {
                request_id: ev.request_id.clone(),
                timestamp_ms: ev.timestamp_ms.unwrap_or(i as u64),
                session_key: ev.session_id.clone().unwrap_or_default(),
                turn_index: ev.turn_index.unwrap_or(0),
                tokens: tok.tokenize(&joined),
            }
        })
        .collect();

    c.bench_function("simulate_1k_mcp_vllm_b16", |b| {
        b.iter(|| simulate_workload(black_box(&reqs), 16, 4096, EngineKind::Vllm))
    });

    let _ = AnalysisConfig::default();
}

criterion_group!(benches, bench_simulate_10k);
criterion_main!(benches);
