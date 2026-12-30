use crate::ir::{
    EngineKind, MissRatioPoint, ProvenanceTag, ReuseDistanceBucket, RoutingComparison,
    RoutingPolicy, RoutingResult, TurnDecayPoint,
};
use ahash::{AHashMap, AHashSet};
use blake3::Hasher;
use std::collections::BTreeMap;

/// Input request prepared for engine simulation.
#[derive(Debug, Clone)]
pub struct SimRequest {
    pub request_id: String,
    pub timestamp_ms: u64,
    pub session_key: String,
    pub turn_index: usize,
    pub tokens: Vec<u32>,
}

/// Chained prefix block hashes matching vLLM APC / TensorRT-LLM / SGLang block rules.
/// Returns `(full_block_hashes, partial_tail_tokens)`.
pub fn hash_blocks(tokens: &[u32], block_size: usize) -> (Vec<u64>, usize) {
    let b = block_size.max(1);
    let full_blocks = tokens.len() / b;
    let tail = tokens.len() % b;
    let mut hashes = Vec::with_capacity(full_blocks);
    let mut prev = 0u64;

    for i in 0..full_blocks {
        let slice = &tokens[i * b..(i + 1) * b];
        let mut h = Hasher::new();
        h.update(&prev.to_le_bytes());
        for &tok in slice {
            h.update(&tok.to_le_bytes());
        }
        let digest = h.finalize();
        let bytes = digest.as_bytes();
        let val = u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]);
        hashes.push(val);
        prev = val;
    }

    (hashes, tail)
}

/// O(1) safe doubly-linked LRU pool backed by a Vec arena (zero unsafe code).
struct LruNode {
    key: u64,
    prev: Option<usize>,
    next: Option<usize>,
}

pub struct LruPool {
    capacity: usize,
    map: AHashMap<u64, usize>,
    nodes: Vec<LruNode>,
    free: Vec<usize>,
    head: Option<usize>, // Most recently used
    tail: Option<usize>, // Least recently used
}

impl LruPool {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            map: AHashMap::with_capacity(capacity.min(65_536)),
            nodes: Vec::with_capacity(capacity.min(65_536)),
            free: Vec::new(),
            head: None,
            tail: None,
        }
    }

    /// Returns true if `key` was present (hit) and moves it to MRU.
    pub fn access(&mut self, key: u64) -> bool {
        if self.capacity == 0 {
            return false;
        }
        if let Some(&idx) = self.map.get(&key) {
            self.move_to_front(idx);
            true
        } else {
            self.insert(key);
            false
        }
    }

    fn detach(&mut self, idx: usize) {
        let prev = self.nodes[idx].prev;
        let next = self.nodes[idx].next;
        match prev {
            Some(p) => self.nodes[p].next = next,
            None => self.head = next,
        }
        match next {
            Some(n) => self.nodes[n].prev = prev,
            None => self.tail = prev,
        }
        self.nodes[idx].prev = None;
        self.nodes[idx].next = None;
    }

    fn push_front(&mut self, idx: usize) {
        self.nodes[idx].prev = None;
        self.nodes[idx].next = self.head;
        match self.head {
            Some(h) => self.nodes[h].prev = Some(idx),
            None => self.tail = Some(idx),
        }
        self.head = Some(idx);
    }

    fn move_to_front(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        self.detach(idx);
        self.push_front(idx);
    }

    fn insert(&mut self, key: u64) {
        if self.map.len() >= self.capacity {
            if let Some(evict_idx) = self.tail {
                let old_key = self.nodes[evict_idx].key;
                self.detach(evict_idx);
                self.map.remove(&old_key);
                self.free.push(evict_idx);
            }
        }
        let idx = if let Some(reused) = self.free.pop() {
            self.nodes[reused] = LruNode {
                key,
                prev: None,
                next: None,
            };
            reused
        } else {
            let new_idx = self.nodes.len();
            self.nodes.push(LruNode {
                key,
                prev: None,
                next: None,
            });
            new_idx
        };
        self.push_front(idx);
        self.map.insert(key, idx);
    }
}

pub struct SimulationOutput {
    pub total_prompt_tokens: u64,
    pub infinite_cached_tokens: u64,
    pub infinite_uncached_tokens: u64,
    pub partial_tail_uncached_tokens: u64,
    pub simulated_cached_tokens: u64,
    pub simulated_uncached_tokens: u64,
    pub structural_miss_tokens: u64,
    pub eviction_miss_tokens: u64,
    pub unique_blocks: usize,
    pub per_req_simulated: Vec<(u64, u64)>, // (cached, uncached) in original order
    pub turn_decay: Vec<TurnDecayPoint>,
    pub reuse_distance_histogram: Vec<ReuseDistanceBucket>,
}

/// Computes exact infinite-cache prefix hit rate + capacity-bounded LRU eviction hit rate.
/// Guarantees invariants:
/// - `infinite_cached + infinite_uncached == total_prompt_tokens`
/// - `simulated_cached + simulated_uncached == total_prompt_tokens`
/// - `simulated_cached <= infinite_cached`
/// - `structural_miss + eviction_miss == simulated_uncached`
pub fn simulate_workload(
    requests: &[SimRequest],
    block_size: usize,
    capacity_blocks: usize,
    _engine: EngineKind,
) -> SimulationOutput {
    let b = block_size.max(1);
    let mut order: Vec<usize> = (0..requests.len()).collect();
    order.sort_by_key(|&i| (requests[i].timestamp_ms, i));

    let mut seen_forever: AHashSet<u64> = AHashSet::new();
    let mut last_seen_step: AHashMap<u64, usize> = AHashMap::new();
    let mut pool = LruPool::new(capacity_blocks);

    let mut total_prompt_tokens = 0u64;
    let mut infinite_cached_tokens = 0u64;
    let mut partial_tail_uncached_tokens = 0u64;
    let mut simulated_cached_tokens = 0u64;
    let mut per_req_simulated = vec![(0u64, 0u64); requests.len()];

    // Turn decay accumulators: (reqs, total_tokens, sim_cached, evicted)
    let mut turn_acc: BTreeMap<usize, (usize, u64, u64, u64)> = BTreeMap::new();
    // Reuse distance buckets: 0-64, 65-256, 257-1K, 1K-4K, 4K-16K, >16K blocks
    let mut rd_counts = [0usize; 6];
    let mut step_counter = 0usize;

    for idx in order {
        let req = &requests[idx];
        let (hashes, tail) = hash_blocks(&req.tokens, b);
        let req_total = req.tokens.len() as u64;
        total_prompt_tokens += req_total;
        partial_tail_uncached_tokens += tail as u64;

        let mut inf_prefix_hit_blocks = 0usize;
        let mut inf_prefix_open = true;
        let mut sim_prefix_hit_blocks = 0usize;
        let mut sim_prefix_open = true;

        for &bh in &hashes {
            step_counter += 1;
            let inf_hit = seen_forever.contains(&bh);
            if let Some(&prev_step) = last_seen_step.get(&bh) {
                let dist = step_counter - prev_step;
                let bucket = if dist <= 64 {
                    0
                } else if dist <= 256 {
                    1
                } else if dist <= 1024 {
                    2
                } else if dist <= 4096 {
                    3
                } else if dist <= 16384 {
                    4
                } else {
                    5
                };
                rd_counts[bucket] += 1;
            }
            last_seen_step.insert(bh, step_counter);
            seen_forever.insert(bh);

            let sim_hit = pool.access(bh);

            if inf_prefix_open && inf_hit {
                inf_prefix_hit_blocks += 1;
            } else {
                inf_prefix_open = false;
            }

            if sim_prefix_open && sim_hit {
                sim_prefix_hit_blocks += 1;
            } else {
                sim_prefix_open = false;
            }
        }

        // Strict monotonicity guarantee for prefix hit blocks
        sim_prefix_hit_blocks = sim_prefix_hit_blocks.min(inf_prefix_hit_blocks);

        let inf_cached = (inf_prefix_hit_blocks * b) as u64;
        let sim_cached = (sim_prefix_hit_blocks * b) as u64;
        let sim_uncached = req_total - sim_cached;
        let evicted = inf_cached - sim_cached;

        infinite_cached_tokens += inf_cached;
        simulated_cached_tokens += sim_cached;
        per_req_simulated[idx] = (sim_cached, sim_uncached);

        let entry = turn_acc.entry(req.turn_index).or_insert((0, 0, 0, 0));
        entry.0 += 1;
        entry.1 += req_total;
        entry.2 += sim_cached;
        entry.3 += evicted;
    }

    let infinite_uncached_tokens = total_prompt_tokens - infinite_cached_tokens;
    let simulated_uncached_tokens = total_prompt_tokens - simulated_cached_tokens;
    let structural_miss_tokens = infinite_uncached_tokens;
    let eviction_miss_tokens = infinite_cached_tokens - simulated_cached_tokens;

    let turn_decay = turn_acc
        .into_iter()
        .take(24)
        .map(|(turn_index, (reqs, toks, cached, evicted))| TurnDecayPoint {
            turn_index,
            requests: reqs,
            avg_prompt_tokens: if reqs > 0 {
                (toks as f64 / reqs as f64 * 10.0).round() / 10.0
            } else {
                0.0
            },
            hit_rate: ratio(cached, toks),
            evicted_rate: ratio(evicted, toks),
        })
        .collect();

    let labels = ["≤64", "65–256", "257–1K", "1K–4K", "4K–16K", ">16K"];
    let reuse_distance_histogram = labels
        .iter()
        .zip(rd_counts.iter())
        .map(|(l, &c)| ReuseDistanceBucket {
            label: format!("{l} blocks"),
            count: c,
        })
        .collect();

    SimulationOutput {
        total_prompt_tokens,
        infinite_cached_tokens,
        infinite_uncached_tokens,
        partial_tail_uncached_tokens,
        simulated_cached_tokens,
        simulated_uncached_tokens,
        structural_miss_tokens,
        eviction_miss_tokens,
        unique_blocks: seen_forever.len(),
        per_req_simulated,
        turn_decay,
        reuse_distance_histogram,
    }
}

pub fn sweep_miss_ratio_curve(
    requests: &[SimRequest],
    block_size: usize,
    kv_bytes_per_token: f64,
    current_budget_gb: f64,
    unique_blocks: usize,
    engine: EngineKind,
) -> Vec<MissRatioPoint> {
    let bytes_per_block = (block_size.max(1) as f64) * kv_bytes_per_token.max(1.0);
    let working_set_gb = (unique_blocks as f64 * bytes_per_block) / 1e9;
    let mut budgets: Vec<f64> = vec![
        (working_set_gb * 0.05).max(0.05),
        (working_set_gb * 0.15).max(0.1),
        (working_set_gb * 0.30).max(0.25),
        (working_set_gb * 0.50).max(0.5),
        (working_set_gb * 0.75).max(1.0),
        (working_set_gb * 1.05).max(2.0),
        current_budget_gb.max(0.05),
    ];
    budgets.sort_by(|a, b| a.total_cmp(b));
    budgets.dedup_by(|a, b| ((*a - *b) / b.max(0.01)).abs() < 0.08);

    budgets
        .into_iter()
        .take(8)
        .map(|gb| {
            let cap_blocks = ((gb * 1e9) / bytes_per_block).floor() as usize;
            let sim = simulate_workload(requests, block_size, cap_blocks, engine);
            MissRatioPoint {
                kv_budget_gb: (gb * 100.0).round() / 100.0,
                capacity_blocks: cap_blocks,
                hit_rate: ratio(sim.simulated_cached_tokens, sim.total_prompt_tokens),
                eviction_miss_rate: ratio(sim.eviction_miss_tokens, sim.total_prompt_tokens),
                structural_miss_rate: ratio(sim.structural_miss_tokens, sim.total_prompt_tokens),
            }
        })
        .collect()
}

pub fn simulate_routing(
    requests: &[SimRequest],
    block_size: usize,
    per_replica_capacity_blocks: usize,
    replicas: usize,
) -> RoutingComparison {
    let r = replicas.clamp(1, 16);
    let policies = [
        RoutingPolicy::RoundRobin,
        RoutingPolicy::SessionSticky,
        RoutingPolicy::PrefixAware,
    ];

    let mut order: Vec<usize> = (0..requests.len()).collect();
    order.sort_by_key(|&i| (requests[i].timestamp_ms, i));

    let results = policies
        .into_iter()
        .map(|policy| {
            let mut pools: Vec<LruPool> = (0..r)
                .map(|_| LruPool::new(per_replica_capacity_blocks))
                .collect();
            let mut seen_global: AHashSet<u64> = AHashSet::new();
            let mut total_tokens = 0u64;
            let mut cached_tokens = 0u64;
            let mut eviction_miss_tokens = 0u64;

            for (rr_idx, &idx) in order.iter().enumerate() {
                let req = &requests[idx];
                let (hashes, _) = hash_blocks(&req.tokens, block_size);
                let target = match policy {
                    RoutingPolicy::RoundRobin => rr_idx % r,
                    RoutingPolicy::SessionSticky => stable_mod(&req.session_key, r),
                    RoutingPolicy::PrefixAware => {
                        if let Some(&first_block) = hashes.first() {
                            let second = hashes.get(1).copied().unwrap_or(0);
                            ((first_block ^ second.rotate_left(17)) % (r as u64)) as usize
                        } else {
                            stable_mod(&req.session_key, r)
                        }
                    }
                };

                let pool = &mut pools[target];
                total_tokens += req.tokens.len() as u64;
                let mut inf_open = true;
                let mut sim_open = true;
                let mut inf_hits = 0usize;
                let mut sim_hits = 0usize;

                for &bh in &hashes {
                    let g_hit = seen_global.contains(&bh);
                    seen_global.insert(bh);
                    let p_hit = pool.access(bh);
                    if inf_open && g_hit {
                        inf_hits += 1;
                    } else {
                        inf_open = false;
                    }
                    if sim_open && p_hit {
                        sim_hits += 1;
                    } else {
                        sim_open = false;
                    }
                }
                sim_hits = sim_hits.min(inf_hits);
                cached_tokens += (sim_hits * block_size.max(1)) as u64;
                eviction_miss_tokens += ((inf_hits - sim_hits) * block_size.max(1)) as u64;
            }

            RoutingResult {
                policy,
                replicas: r,
                hit_rate: ratio(cached_tokens, total_tokens),
                cached_tokens,
                uncached_tokens: total_tokens - cached_tokens,
                eviction_miss_tokens,
            }
        })
        .collect();

    RoutingComparison {
        provenance: ProvenanceTag::Simulated,
        replicas: r,
        results,
    }
}

fn stable_mod(key: &str, m: usize) -> usize {
    let h = blake3::hash(key.as_bytes());
    let b = h.as_bytes();
    let v = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    (v % (m.max(1) as u64)) as usize
}

pub fn ratio(num: u64, den: u64) -> f64 {
    if den == 0 {
        0.0
    } else {
        ((num as f64 / den as f64) * 10000.0).round() / 10000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_hashing_respects_boundaries_and_partial_tails() {
        let a: Vec<u32> = (0..40).collect();
        let mut b = a.clone();
        b[39] = 999; // inside partial tail for block_size=16 (blocks 0 and 1 identical)
        let (ha, ta) = hash_blocks(&a, 16);
        let (hb, tb) = hash_blocks(&b, 16);
        assert_eq!(ta, 8);
        assert_eq!(tb, 8);
        assert_eq!(ha.len(), 2);
        assert_eq!(ha, hb);

        // Changing token 2 invalidates block 0 and chained block 1!
        let mut c = a.clone();
        c[2] = 999;
        let (hc, _) = hash_blocks(&c, 16);
        assert_ne!(ha[0], hc[0]);
        assert_ne!(ha[1], hc[1]);
    }
}
