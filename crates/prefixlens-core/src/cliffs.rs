use crate::breakers::extract_tool_name;
use crate::ir::{BreakerCategory, CliffType, SegmentKind, SegmentRole, TraceEvent, TrajectoryCliff};
use crate::simulator::SimRequest;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Deterministically detects turn-by-turn prefix cliffs across multi-turn agent/MCP sessions:
/// 1. `TOOL_SCHEMA_MUTATION` (PL003) — tool add/remove or key/order mutation mid-loop
/// 2. `CONTEXT_COMPACTION_RESET` (PL007) — history shrinkage or prefix head rewrite/reset
/// 3. `SYSTEM_REMINDER_INJECTION` (PL005) — ephemeral reminder inserted mid-loop
pub fn detect_trajectory_cliffs(
    events: &[TraceEvent],
    sim_reqs: &[SimRequest],
    per_req_simulated: &[(u64, u64)],
) -> Vec<TrajectoryCliff> {
    // Group request indices by session_id
    let mut sessions: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, ev) in events.iter().enumerate() {
        if let Some(sid) = &ev.session_id {
            sessions.entry(sid.clone()).or_default().push(idx);
        }
    }

    let mut cliffs = Vec::new();
    for (sid, mut idxs) in sessions {
        if idxs.len() < 2 {
            continue;
        }
        idxs.sort_by_key(|&i| (sim_reqs[i].turn_index, sim_reqs[i].timestamp_ms, i));

        for pair in idxs.windows(2) {
            let prev_i = pair[0];
            let cur_i = pair[1];
            let prev_ev = &events[prev_i];
            let cur_ev = &events[cur_i];
            let prev_req = &sim_reqs[prev_i];
            let cur_req = &sim_reqs[cur_i];

            let (prev_cached, prev_uncached) = per_req_simulated[prev_i];
            let (cur_cached, cur_uncached) = per_req_simulated[cur_i];
            let prev_total = (prev_cached + prev_uncached).max(1);
            let cur_total = (cur_cached + cur_uncached).max(1);
            let hr_before = round4(prev_cached as f64 / prev_total as f64);
            let hr_after = round4(cur_cached as f64 / cur_total as f64);

            // Compute token loss relative to expected prefix retention of prior turn tokens
            let retained_lcp = prev_req
                .tokens
                .iter()
                .zip(cur_req.tokens.iter())
                .take_while(|(a, b)| a == b)
                .count() as u64;
            let tokens_lost_vs_prev = prev_req.tokens.len() as u64 - retained_lcp.min(prev_req.tokens.len() as u64);

            // 1. Tool schema mutation check
            let prev_tools_raw = join_kind(prev_ev, SegmentKind::ToolDefinitions);
            let cur_tools_raw = join_kind(cur_ev, SegmentKind::ToolDefinitions);
            if !prev_tools_raw.is_empty() || !cur_tools_raw.is_empty() {
                if prev_tools_raw != cur_tools_raw {
                    let prev_names = extract_tool_names(&prev_tools_raw);
                    let cur_names = extract_tool_names(&cur_tools_raw);
                    let detail = if prev_names != cur_names {
                        let added = cur_names.difference(&prev_names).count();
                        let removed = prev_names.difference(&cur_names).count();
                        format!("Tool set mutated (+{added}/-{removed} tools) between turn {} and {}.", prev_req.turn_index, cur_req.turn_index)
                    } else {
                        format!("Tool schema key/order churn between turn {} and {} invalidated prefix hash.", prev_req.turn_index, cur_req.turn_index)
                    };
                    cliffs.push(TrajectoryCliff {
                        session_id: sid.clone(),
                        turn_idx: cur_req.turn_index,
                        cliff_type: CliffType::ToolSchemaMutation,
                        hit_rate_before: hr_before,
                        hit_rate_after: hr_after,
                        tokens_lost: tokens_lost_vs_prev,
                        tokens_lost_per_turn: tokens_lost_vs_prev,
                        rule_code: BreakerCategory::UnsortedJsonKeys.code().to_string(),
                        detail,
                    });
                }
            }

            // 2. Context compaction / reset check
            let prev_head = first_prefix_head(prev_ev);
            let cur_head = first_prefix_head(cur_ev);
            let shrank = cur_req.tokens.len() + 8 < prev_req.tokens.len();
            let head_changed = !prev_head.is_empty() && !cur_head.is_empty() && prev_head != cur_head;
            if shrank || head_changed {
                let reason = if head_changed && shrank {
                    "history compacted and session prefix head replaced"
                } else if head_changed {
                    "session prefix head shifted (compaction/window slide)"
                } else {
                    "turn token length dropped sharply (history truncation)"
                };
                cliffs.push(TrajectoryCliff {
                    session_id: sid.clone(),
                    turn_idx: cur_req.turn_index,
                    cliff_type: CliffType::ContextCompactionReset,
                    hit_rate_before: hr_before,
                    hit_rate_after: hr_after,
                    tokens_lost: tokens_lost_vs_prev,
                    tokens_lost_per_turn: tokens_lost_vs_prev,
                    rule_code: BreakerCategory::RollingContextTruncation.code().to_string(),
                    detail: format!("Turn {} reset: {reason}.", cur_req.turn_index),
                });
            }

            // 3. System reminder injection check
            let prev_rem = count_reminders(prev_ev);
            let cur_rem = count_reminders(cur_ev);
            if cur_rem > prev_rem {
                let rem_tokens = cur_ev
                    .segments
                    .iter()
                    .filter(|s| s.kind == SegmentKind::SystemReminder)
                    .map(|s| s.content.split_whitespace().count() as u64)
                    .sum::<u64>()
                    .max(1);
                let lost = tokens_lost_vs_prev.max(rem_tokens);
                cliffs.push(TrajectoryCliff {
                    session_id: sid.clone(),
                    turn_idx: cur_req.turn_index,
                    cliff_type: CliffType::SystemReminderInjection,
                    hit_rate_before: hr_before,
                    hit_rate_after: hr_after,
                    tokens_lost: lost,
                    tokens_lost_per_turn: lost,
                    rule_code: BreakerCategory::SystemReminderInjection.code().to_string(),
                    detail: format!(
                        "Ephemeral <system-reminder> count rose {} -> {} at turn {}.",
                        prev_rem, cur_rem, cur_req.turn_index
                    ),
                });
            }
        }
    }

    // Deduplicate identical (turn_idx, cliff_type) spikes by keeping the highest tokens_lost per turn+type
    // while returning a clean deterministic list capped for UI readability.
    let mut agg: BTreeMap<(usize, CliffType), TrajectoryCliff> = BTreeMap::new();
    for c in cliffs {
        let key = (c.turn_idx, c.cliff_type);
        agg.entry(key)
            .and_modify(|e| {
                e.tokens_lost = e.tokens_lost.saturating_add(c.tokens_lost);
                if c.hit_rate_after < e.hit_rate_after {
                    e.hit_rate_after = c.hit_rate_after;
                }
            })
            .or_insert(c);
    }

    let mut out: Vec<TrajectoryCliff> = agg.into_values().collect();
    // Normalize per-turn waterfall average across occurrences
    let mut occ: BTreeMap<(usize, CliffType), usize> = BTreeMap::new();
    for ev_idxs in events
        .iter()
        .enumerate()
        .fold(BTreeMap::<String, Vec<usize>>::new(), |mut m, (i, ev)| {
            if let Some(s) = &ev.session_id {
                m.entry(s.clone()).or_default().push(i);
            }
            m
        })
        .values()
    {
        if ev_idxs.len() < 2 {
            continue;
        }
        let mut sorted = ev_idxs.clone();
        sorted.sort_by_key(|&i| (sim_reqs[i].turn_index, sim_reqs[i].timestamp_ms, i));
        for pair in sorted.windows(2) {
            let ti = sim_reqs[pair[1]].turn_index;
            for k in agg_keys_matching(&out, ti) {
                *occ.entry(k).or_insert(0) += 1;
            }
        }
    }
    for c in &mut out {
        let denom = occ.get(&(c.turn_idx, c.cliff_type)).copied().unwrap_or(1).max(1) as u64;
        c.tokens_lost_per_turn = c.tokens_lost / denom;
    }
    out.sort_by(|a, b| {
        a.turn_idx
            .cmp(&b.turn_idx)
            .then_with(|| a.cliff_type.cmp(&b.cliff_type))
    });
    out
}

fn agg_keys_matching(list: &[TrajectoryCliff], turn_idx: usize) -> Vec<(usize, CliffType)> {
    list.iter()
        .filter(|c| c.turn_idx == turn_idx)
        .map(|c| (c.turn_idx, c.cliff_type))
        .collect()
}

fn join_kind(ev: &TraceEvent, kind: SegmentKind) -> String {
    ev.segments
        .iter()
        .filter(|s| s.kind == kind)
        .map(|s| s.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_tool_names(raw: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(raw) {
        for item in arr {
            if let Some(name) = extract_tool_name(&item) {
                set.insert(name);
            }
        }
    }
    set
}

fn first_prefix_head(ev: &TraceEvent) -> String {
    ev.segments
        .iter()
        .find(|s| {
            s.kind != SegmentKind::SystemReminder
                && matches!(
                    s.role,
                    SegmentRole::User | SegmentRole::System | SegmentRole::Assistant
                )
        })
        .map(|s| s.content.chars().take(80).collect())
        .unwrap_or_default()
}

fn count_reminders(ev: &TraceEvent) -> usize {
    ev.segments
        .iter()
        .filter(|s| {
            s.kind == SegmentKind::SystemReminder
                || s.content.to_ascii_lowercase().contains("<system-reminder>")
                || s.content.to_ascii_lowercase().contains("[system notice]")
        })
        .count()
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
