use crate::ir::{
    BlockAlignmentMiss, BpeMergeSplit, ParityReport, ParityTokenizerMode, TraceEvent,
};
use crate::redact::safe_preview;
use crate::simulator::{hash_blocks, SimRequest};
use crate::tokenizer::DeterministicTokenizer;
use serde::Deserialize;

const GOLDEN_PARITY_JSON: &str = include_str!("../../../fixtures/golden/parity_vectors.json");

#[derive(Deserialize)]
struct GoldenFile {
    block_alignment_vectors: Vec<BlockVector>,
    bpe_boundary_vectors: Vec<BoundaryVector>,
}

#[derive(Deserialize)]
struct BlockVector {
    id: String,
    block_size: usize,
    prefix_tokens: Vec<u32>,
    suffix_a: Vec<u32>,
    suffix_b: Vec<u32>,
    expected_cached_tokens: usize,
    expected_partial_tail_tokens: usize,
    expected_first_misaligned_block: Option<usize>,
}

#[derive(Deserialize)]
struct BoundaryVector {
    id: String,
    left: String,
    right: String,
    expect_merge_or_shift: bool,
}

/// Runs embedded golden vectors (block sizes 16, 32, 64 + BPE boundary-merge checks).
/// Returns `(all_passed, checks_run, checks_passed, failure_messages)`.
pub fn verify_golden_vectors() -> (bool, usize, usize, Vec<String>) {
    let parsed: GoldenFile = match serde_json::from_str(GOLDEN_PARITY_JSON) {
        Ok(g) => g,
        Err(e) => {
            return (
                false,
                1,
                0,
                vec![format!("failed to parse golden parity_vectors.json: {e}")],
            );
        }
    };

    let mut run = 0usize;
    let mut passed = 0usize;
    let mut failures = Vec::new();

    for v in &parsed.block_alignment_vectors {
        run += 1;
        let mut a = v.prefix_tokens.clone();
        a.extend_from_slice(&v.suffix_a);
        let mut b = v.prefix_tokens.clone();
        b.extend_from_slice(&v.suffix_b);

        let (ha, tail_a) = hash_blocks(&a, v.block_size);
        let (hb, _) = hash_blocks(&b, v.block_size);

        let mut hit_blocks = 0usize;
        let mut first_misaligned: Option<usize> = None;
        let min_blocks = ha.len().min(hb.len());
        for i in 0..min_blocks {
            if ha[i] == hb[i] {
                hit_blocks += 1;
            } else {
                first_misaligned = Some(i);
                break;
            }
        }
        let cached = hit_blocks * v.block_size;

        if cached == v.expected_cached_tokens
            && tail_a == v.expected_partial_tail_tokens
            && first_misaligned == v.expected_first_misaligned_block
        {
            passed += 1;
        } else {
            failures.push(format!(
                "vector '{}': got cached={cached} tail={tail_a} first_misaligned={first_misaligned:?}, expected cached={} tail={} first_misaligned={:?}",
                v.id, v.expected_cached_tokens, v.expected_partial_tail_tokens, v.expected_first_misaligned_block
            ));
        }
    }

    let tok = DeterministicTokenizer::new(crate::ir::TokenizerMode::DeterministicSubword);
    for bv in &parsed.bpe_boundary_vectors {
        run += 1;
        let detected = crate::tokenizer::detect_boundary_merge(&tok, &bv.left, &bv.right).is_some();
        if detected == bv.expect_merge_or_shift {
            passed += 1;
        } else {
            failures.push(format!(
                "boundary vector '{}': got merge_or_shift={detected}, expected {}",
                bv.id, bv.expect_merge_or_shift
            ));
        }
    }

    (failures.is_empty(), run, passed, failures)
}

pub fn build_parity_report(
    events: &[TraceEvent],
    sim_reqs: &[SimRequest],
    tokenizer: &DeterministicTokenizer,
    block_size: usize,
    redact: bool,
    salt: &str,
) -> ParityReport {
    let has_external = events.iter().any(|e| e.external_token_ids.is_some());
    let (tokenizer_mode, tokenizer_detail) = if has_external {
        (
            ParityTokenizerMode::ExternalTokenIds,
            "external_token_ids supplied (e.g., tiktoken / HuggingFace tokenizers bridge)"
                .to_string(),
        )
    } else if cfg!(target_arch = "wasm32") {
        (
            ParityTokenizerMode::ApproximateWasm,
            "approximate pure-Rust subword tokenizer in WASM client; pass external_token_ids or run native CLI/Python for exact model BPE parity".to_string(),
        )
    } else {
        (
            ParityTokenizerMode::NativeExact,
            format!(
                "native deterministic engine tokenizer ({}); pass external_token_ids via Python bridge for HF/tiktoken model-specific IDs",
                tokenizer.label()
            ),
        )
    };

    // Detect BPE boundary-merge splits with exact char & token offsets across adjacent segments.
    let mut merge_splits = Vec::new();
    let mut merge_total = 0usize;
    for ev in events {
        let mut char_cursor = 0usize;
        let mut tok_cursor = 0usize;
        for i in 0..ev.segments.len().saturating_sub(1) {
            let left = &ev.segments[i].content;
            let right = &ev.segments[i + 1].content;
            let l_tok_len = tokenizer.tokenize(left).len();
            char_cursor += left.chars().count();
            tok_cursor += l_tok_len;
            if let Some((sep, merged, delta)) =
                crate::tokenizer::detect_boundary_merge(tokenizer, left, right)
            {
                merge_total += 1;
                if merge_splits.len() < 24 {
                    let l_tail: String = left
                        .chars()
                        .rev()
                        .take(10)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    let r_head: String = right.chars().take(10).collect();
                    merge_splits.push(BpeMergeSplit {
                        request_id: ev.request_id.clone(),
                        segment_index: i,
                        char_offset: char_cursor,
                        token_offset: tok_cursor,
                        separate_tokens: sep,
                        merged_tokens: merged,
                        delta_tokens: delta,
                        preview: safe_preview(&format!("{l_tail}|{r_head}"), 40, redact, salt),
                    });
                }
            }
        }
    }

    // Detect block-alignment misses against prior seen request prefixes (exact block_size aware).
    let b = block_size.max(1);
    let mut align_misses = Vec::new();
    let mut align_miss_total = 0usize;
    let mut seen_seqs: Vec<&[u32]> = Vec::new();

    for req in sim_reqs {
        let (_, tail) = hash_blocks(&req.tokens, b);
        if !seen_seqs.is_empty() && !req.tokens.is_empty() {
            // Find best-matching earlier request token prefix (cap search window to keep O(N*W) fast on huge traces).
            let window_start = seen_seqs.len().saturating_sub(64);
            let mut best_lcp = 0usize;
            for prev in &seen_seqs[window_start..] {
                let lcp = prev
                    .iter()
                    .zip(req.tokens.iter())
                    .take_while(|(x, y)| x == y)
                    .count();
                if lcp > best_lcp {
                    best_lcp = lcp;
                }
            }

            let aligned_cached_tokens = (best_lcp / b) * b;
            let partial_lcp_dropped = best_lcp - aligned_cached_tokens;
            let total_blocks = req.tokens.len().div_ceil(b);
            let first_bad_block = best_lcp / b;

            if partial_lcp_dropped > 0 || (best_lcp > 0 && best_lcp < req.tokens.len()) {
                if partial_lcp_dropped > 0 {
                    align_miss_total += 1;
                    if align_misses.len() < 24 {
                        let end_block = total_blocks.min(first_bad_block + 4);
                        let indices: Vec<usize> = (first_bad_block..end_block).collect();
                        align_misses.push(BlockAlignmentMiss {
                            request_id: req.request_id.clone(),
                            block_size: b,
                            first_divergent_token: best_lcp,
                            misaligned_block_indices: indices,
                            partial_tail_tokens: tail,
                        });
                    }
                }
            }
        }
        seen_seqs.push(&req.tokens);
    }

    let (golden_parity_passed, golden_checks_run, golden_checks_passed, golden_failures) =
        verify_golden_vectors();

    ParityReport {
        tokenizer_mode,
        tokenizer_detail,
        block_size: b,
        bpe_boundary_merge_splits_count: merge_total,
        bpe_boundary_merge_splits: merge_splits,
        block_alignment_misses_count: align_miss_total,
        block_alignment_misses: align_misses,
        golden_parity_passed,
        golden_checks_run,
        golden_checks_passed,
        golden_failures,
    }
}
