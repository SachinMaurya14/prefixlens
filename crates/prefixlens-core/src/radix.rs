use crate::ir::{BreakerCategory, RadixNodeSummary};
use crate::redact::safe_preview;
use ahash::AHashMap;

#[derive(Debug, Clone)]
pub struct RadixNode {
    pub id: usize,
    pub parent_id: Option<usize>,
    pub edge_tokens: Vec<u32>,
    pub depth_tokens: usize,
    pub visit_count: usize,
    pub leaf_count: usize,
    pub downstream_tokens_sum: u64,
    pub children: AHashMap<u32, usize>,
    pub sample_text: String,
    pub breaker_hint: Option<BreakerCategory>,
}

#[derive(Debug, Clone)]
pub struct RadixTree {
    pub nodes: Vec<RadixNode>,
}

impl Default for RadixTree {
    fn default() -> Self {
        Self::new()
    }
}

impl RadixTree {
    pub fn new() -> Self {
        Self {
            nodes: vec![RadixNode {
                id: 0,
                parent_id: None,
                edge_tokens: Vec::new(),
                depth_tokens: 0,
                visit_count: 0,
                leaf_count: 0,
                downstream_tokens_sum: 0,
                children: AHashMap::new(),
                sample_text: "<root>".to_string(),
                breaker_hint: None,
            }],
        }
    }

    /// Inserts a token sequence with an optional text preview used for split-node diagnostics.
    pub fn insert(&mut self, tokens: &[u32], preview_at_offset: &dyn Fn(usize, usize) -> String) {
        let mut node_id = 0usize;
        let mut pos = 0usize;
        let total_len = tokens.len();

        self.nodes[0].visit_count += 1;
        self.nodes[0].downstream_tokens_sum += total_len as u64;

        while pos < total_len {
            let first = tokens[pos];
            let child_opt = self.nodes[node_id].children.get(&first).copied();

            match child_opt {
                None => {
                    let edge = tokens[pos..].to_vec();
                    let new_id = self.nodes.len();
                    let sample = preview_at_offset(pos, edge.len());
                    self.nodes.push(RadixNode {
                        id: new_id,
                        parent_id: Some(node_id),
                        edge_tokens: edge,
                        depth_tokens: total_len,
                        visit_count: 1,
                        leaf_count: 1,
                        downstream_tokens_sum: 0,
                        children: AHashMap::new(),
                        sample_text: sample,
                        breaker_hint: None,
                    });
                    self.nodes[node_id].children.insert(first, new_id);
                    return;
                }
                Some(child_id) => {
                    let edge_len = self.nodes[child_id].edge_tokens.len();
                    let mut common = 0usize;
                    while common < edge_len
                        && pos + common < total_len
                        && self.nodes[child_id].edge_tokens[common] == tokens[pos + common]
                    {
                        common += 1;
                    }

                    if common < edge_len {
                        // Split existing child edge at `common`.
                        let split_id = self.nodes.len();
                        let prefix = self.nodes[child_id].edge_tokens[..common].to_vec();
                        let suffix = self.nodes[child_id].edge_tokens[common..].to_vec();
                        let split_first_suffix = suffix[0];
                        let parent_depth = self.nodes[node_id].depth_tokens;
                        let old_visit = self.nodes[child_id].visit_count;
                        let old_leaf = self.nodes[child_id].leaf_count;
                        let old_down = self.nodes[child_id].downstream_tokens_sum;
                        let old_sample = self.nodes[child_id].sample_text.clone();
                        let split_down = old_down + (old_visit as u64) * (suffix.len() as u64);

                        let mut split_children = AHashMap::new();
                        split_children.insert(split_first_suffix, child_id);

                        // Update moved suffix node
                        self.nodes[child_id].parent_id = Some(split_id);
                        self.nodes[child_id].edge_tokens = suffix;
                        self.nodes[child_id].sample_text =
                            preview_at_offset(pos + common, self.nodes[child_id].edge_tokens.len());
                        // Keep original sample if it was shorter/meaningful fallback
                        if self.nodes[child_id].sample_text.is_empty() {
                            self.nodes[child_id].sample_text = old_sample.clone();
                        }

                        let split_node = RadixNode {
                            id: split_id,
                            parent_id: Some(node_id),
                            edge_tokens: prefix,
                            depth_tokens: parent_depth + common,
                            visit_count: old_visit,
                            leaf_count: old_leaf,
                            downstream_tokens_sum: split_down,
                            children: split_children,
                            sample_text: old_sample,
                            breaker_hint: None,
                        };
                        self.nodes.push(split_node);
                        self.nodes[node_id].children.insert(first, split_id);

                        node_id = split_id;
                        pos += common;
                        self.nodes[node_id].visit_count += 1;
                        self.nodes[node_id].downstream_tokens_sum += (total_len - pos) as u64;
                    } else {
                        node_id = child_id;
                        pos += common;
                        self.nodes[node_id].visit_count += 1;
                        self.nodes[node_id].downstream_tokens_sum += (total_len - pos) as u64;
                    }
                }
            }
        }

        // Exact match ended on an internal node.
        self.nodes[node_id].leaf_count += 1;
    }

    pub fn annotate_breaker(&mut self, node_id: usize, category: BreakerCategory) {
        if let Some(n) = self.nodes.get_mut(node_id) {
            n.breaker_hint = Some(category);
        }
    }

    /// Finds high-fanout split nodes sorted by downstream blast radius (tokens wasted across diverging branches).
    pub fn hot_split_nodes(&self, min_visits: usize) -> Vec<(usize, u64)> {
        let mut out = Vec::new();
        for node in &self.nodes {
            if node.children.len() >= 2 && node.visit_count >= min_visits {
                let mut child_visits: Vec<usize> = node
                    .children
                    .values()
                    .map(|cid| self.nodes[*cid].visit_count)
                    .collect();
                child_visits.sort_unstable_by(|a, b| b.cmp(a));
                // Blast radius = downstream tokens across requests that diverge into branches
                let avg_suffix = if node.visit_count > 0 {
                    node.downstream_tokens_sum / (node.visit_count as u64)
                } else {
                    0
                };
                let non_dominant: usize = child_visits.iter().skip(1).sum();
                let blast = if non_dominant > 0 {
                    (non_dominant as u64) * avg_suffix.max(1)
                } else {
                    0
                };
                // Also reward near-root high-entropy splits where every branch has visit==1
                let effective_blast = if child_visits[0] == 1 && node.children.len() >= 2 {
                    node.downstream_tokens_sum
                } else {
                    blast
                };
                out.push((node.id, effective_blast));
            }
        }
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    pub fn to_summary(&self, max_nodes: usize, redact: bool, salt: &str) -> RadixNodeSummary {
        let hot_map: AHashMap<usize, u64> = self.hot_split_nodes(2).into_iter().collect();
        let mut remaining = max_nodes.max(10);
        self.build_summary_node(0, &hot_map, &mut remaining, redact, salt)
    }

    fn build_summary_node(
        &self,
        id: usize,
        hot_map: &AHashMap<usize, u64>,
        remaining: &mut usize,
        redact: bool,
        salt: &str,
    ) -> RadixNodeSummary {
        let node = &self.nodes[id];
        let mut child_ids: Vec<usize> = node.children.values().copied().collect();
        // Prioritize heavy shared branches and high-blast nodes
        child_ids.sort_by(|a, b| {
            let na = &self.nodes[*a];
            let nb = &self.nodes[*b];
            nb.visit_count
                .cmp(&na.visit_count)
                .then_with(|| nb.downstream_tokens_sum.cmp(&na.downstream_tokens_sum))
                .then_with(|| a.cmp(b))
        });

        let mut children_out = Vec::new();
        let max_children_here = if id == 0 { 12 } else { 8 };
        let mut omitted = 0usize;
        let mut omitted_visits = 0usize;

        for (i, cid) in child_ids.iter().enumerate() {
            if *remaining == 0 || i >= max_children_here {
                omitted += 1;
                omitted_visits += self.nodes[*cid].visit_count;
                continue;
            }
            *remaining -= 1;
            children_out.push(self.build_summary_node(*cid, hot_map, remaining, redact, salt));
        }

        if omitted > 0 {
            children_out.push(RadixNodeSummary {
                id: usize::MAX - id,
                parent_id: Some(id),
                depth_tokens: node.depth_tokens + 1,
                edge_tokens: 0,
                visit_count: omitted_visits,
                branch_count: omitted,
                is_split_hot: omitted >= 2,
                blast_radius_tokens: 0,
                hit_status: "collapsed".to_string(),
                breaker_category: node.breaker_hint,
                label: format!("+{omitted} diverging branches ({omitted_visits} reqs)"),
                children: Vec::new(),
            });
        }

        let blast = hot_map.get(&id).copied().unwrap_or(0);
        let is_split_hot = node.children.len() >= 2 && (blast > 0 || node.children.len() >= 3);
        let hit_status = if id == 0 {
            "root"
        } else if node.visit_count >= 2 && !is_split_hot {
            "hit"
        } else if is_split_hot {
            "breaker"
        } else {
            "miss"
        };

        let label = if id == 0 {
            format!("ROOT ({} requests)", node.visit_count)
        } else if redact {
            safe_preview(&format!("node:{id}:len:{}", node.edge_tokens.len()), 40, true, salt)
        } else {
            safe_preview(&node.sample_text, 44, false, salt)
        };

        RadixNodeSummary {
            id: node.id,
            parent_id: node.parent_id,
            depth_tokens: node.depth_tokens,
            edge_tokens: node.edge_tokens.len(),
            visit_count: node.visit_count,
            branch_count: node.children.len(),
            is_split_hot,
            blast_radius_tokens: blast,
            hit_status: hit_status.to_string(),
            breaker_category: node.breaker_hint,
            label,
            children: children_out,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radix_tree_splits_and_tracks_counts_accurately() {
        let mut tree = RadixTree::new();
        tree.insert(&[1, 2, 3, 4, 5], &|o, l| format!("{o}:{l}"));
        tree.insert(&[1, 2, 3, 9, 10], &|o, l| format!("{o}:{l}"));
        tree.insert(&[1, 2, 3, 4, 8], &|o, l| format!("{o}:{l}"));

        assert_eq!(tree.nodes[0].visit_count, 3);
        let hot = tree.hot_split_nodes(2);
        assert!(!hot.is_empty());
        let root_child = *tree.nodes[0].children.get(&1).unwrap();
        assert_eq!(tree.nodes[root_child].edge_tokens, vec![1, 2, 3]);
        assert_eq!(tree.nodes[root_child].visit_count, 3);
        assert_eq!(tree.nodes[root_child].children.len(), 2);
    }
}
