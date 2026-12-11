//! Spawn points: deterministic, on driving lanes, away from junctions.

use sim_map::{LaneGraph, LaneType};

use crate::ConvertError;

/// A lane shorter than this cannot keep a car clear of both its ends.
const MIN_LANE_LENGTH: f64 = 40.0;

fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

/// `count` (1..=64, fewer if the map has fewer candidates) spawn points in the
/// middle of driving lanes of ordinary roads (not connecting roads inside a
/// junction), at least [`MIN_LANE_LENGTH`] long and with a successor, so that a
/// car there can drive on. They are spread evenly over the lanes in id order,
/// so the same map always gives the same points.
pub fn spawn_points(
    graph: &LaneGraph,
    count: usize,
) -> Result<Vec<serde_json::Value>, ConvertError> {
    let mut candidates: Vec<_> = graph
        .lanes()
        .filter(|lane| lane.lane_type == LaneType::Driving)
        .filter(|lane| lane.s_end - lane.s_start >= MIN_LANE_LENGTH)
        .filter(|lane| {
            graph
                .road(&lane.id.road)
                .is_some_and(|road| road.junction.is_none())
        })
        .filter(|lane| {
            graph
                .successors(&lane.id)
                .is_ok_and(|next| !next.is_empty())
        })
        .collect();
    candidates.sort_by(|a, b| a.id.cmp(&b.id));
    if candidates.is_empty() {
        return Err(ConvertError::NoSpawnPoint);
    }
    let count = count.clamp(1, 64).min(candidates.len());
    Ok((0..count)
        .map(|n| {
            let lane = candidates[n * candidates.len() / count];
            serde_json::json!({
                "name": format!("spawn-{}", n + 1),
                "road": lane.id.road,
                "section": lane.id.section,
                "lane": lane.id.lane,
                "s": r6((lane.s_start + lane.s_end) / 2.0),
            })
        })
        .collect())
}
