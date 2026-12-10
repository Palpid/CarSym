//! Whole-lane validation. [`crate::LaneGraph::sample`] refuses a negative width
//! and a point beyond the centre of curvature; this finds every place where it
//! would, exactly rather than by sampling: between two records both quantities
//! are polynomials in `s`.

use crate::MapError;
use crate::geometry::{Cubic, Shape, active, within};
use crate::graph::WIDTH_SLACK;
use crate::parse::{ParsedMap, RoadData, Section};

/// Most (interval, lane) pairs examined in one map.
const MAX_STEPS: usize = 1_000_000;

pub(crate) fn lanes(map: &ParsedMap) -> Result<(), MapError> {
    if map.roads.is_empty() {
        return Err(MapError::Invalid {
            context: "document".to_string(),
            reason: "there are no roads".to_string(),
        });
    }
    let mut budget = MAX_STEPS;
    for road in map.roads.values() {
        let ends = road.sections.iter().skip(1).map(|s| s.s);
        let ends = ends.chain([road.road.length]);
        for (section, end) in road.sections.iter().zip(ends) {
            for side in [-1, 1] {
                check_side(road, section, end, side, &mut budget)?;
            }
        }
    }
    Ok(())
}

fn charge(budget: &mut usize, cost: usize) -> Result<(), MapError> {
    *budget = budget.checked_sub(cost).ok_or(MapError::TooLarge {
        what: "lane validation step",
        limit: MAX_STEPS,
    })?;
    Ok(())
}

/// The lanes on one side of one section, from the centre outwards.
fn check_side(
    road: &RoadData,
    section: &Section,
    end: f64,
    side: i32,
    budget: &mut usize,
) -> Result<(), MapError> {
    // Lanes outside the outermost drivable one never matter.
    let outermost = section
        .lanes
        .iter()
        .filter(|(id, lane)| id.signum() == side && lane.drivable.is_some())
        .map(|(id, _)| id.abs())
        .max();
    let Some(count) = outermost else {
        return Ok(());
    };
    let widths: Vec<_> = (1..=count).map(|n| &section.lanes[&(side * n)]).collect();

    let mut breaks = vec![section.s, end];
    let (start, last) = (section.s, end);
    breaks.extend(
        within(&road.geometry, |g| g.s, start, last)
            .iter()
            .map(|g| g.s),
    );
    breaks.extend(
        within(&road.lane_offset, |r| r.s, start, last)
            .iter()
            .map(|r| r.s),
    );
    for lane in &widths {
        breaks.extend(lane.width.iter().map(|r| section.s + r.s));
    }
    // Gathering and sorting them is charged before it is done.
    charge(budget, breaks.len())?;
    breaks.retain(|&s| s >= section.s && s <= end);
    breaks.sort_by(f64::total_cmp);
    breaks.dedup();

    let steps = breaks.len().saturating_sub(1).saturating_mul(widths.len());
    charge(budget, steps)?;

    for pair in breaks.windows(2) {
        let (from, length) = (pair[0], pair[1] - pair[0]);
        let middle = from + 0.5 * length;
        let invalid = |lane: i32, reason: &str| MapError::Invalid {
            context: format!("road {} lane {lane} near s = {from}", road.road.id),
            reason: reason.to_string(),
        };
        // `curvature(u) = k[0] + k[1] u` for `u` metres into the interval.
        let k = match active(&road.geometry, |g| g.s, middle, false) {
            Some(piece) => match piece.shape {
                Shape::Line => [0.0, 0.0],
                Shape::Arc { curvature } => [curvature, 0.0],
                Shape::Spiral { start, end } => {
                    let rate = (end - start) / piece.length;
                    [start + rate * (from - piece.s), rate]
                }
            },
            None => [0.0, 0.0],
        };
        // Lateral position of the inner border of the next lane.
        let mut border = shifted(&road.lane_offset, middle, from);
        for (n, lane) in (1..).zip(&widths) {
            let id = side * n;
            let width = shifted(&lane.width, middle - section.s, from - section.s);
            if minimum(&width, length) < -WIDTH_SLACK {
                return Err(invalid(id, "negative lane width"));
            }
            if lane.drivable.is_some() {
                let t: [f64; 4] =
                    std::array::from_fn(|i| border[i] + f64::from(side) * 0.5 * width[i]);
                // `1 - t(u) * curvature(u)`, a quartic.
                let along: [f64; 5] = std::array::from_fn(|i| {
                    let flat = if i < 4 { k[0] * t[i] } else { 0.0 };
                    let slope = if i > 0 { k[1] * t[i - 1] } else { 0.0 };
                    f64::from(u8::from(i == 0)) - flat - slope
                });
                if minimum(&along, length) <= 0.0 {
                    return Err(invalid(id, "lane lies beyond the centre of curvature"));
                }
            }
            for i in 0..4 {
                border[i] += f64::from(side) * width[i];
            }
        }
    }
    Ok(())
}

/// The coefficients, in `u = s - from`, of the record in force at `middle`.
fn shifted(records: &[Cubic], middle: f64, from: f64) -> [f64; 4] {
    active(records, |r| r.s, middle, false).map_or([0.0; 4], |r| {
        let h = from - r.s;
        [
            r.a + h * (r.b + h * (r.c + h * r.d)),
            r.b + h * (2.0 * r.c + h * 3.0 * r.d),
            r.c + 3.0 * r.d * h,
            r.d,
        ]
    })
}

/// Lowest value on `[0, length]` of the polynomial `p[0] + p[1] u + ..`.
fn minimum(p: &[f64], length: f64) -> f64 {
    roots(&derivative(p), length)
        .into_iter()
        .chain([0.0, length])
        .map(|u| value(p, u))
        .fold(f64::INFINITY, f64::min)
}

fn value(p: &[f64], u: f64) -> f64 {
    p.iter().rev().fold(0.0, |sum, &c| sum * u + c)
}

fn derivative(p: &[f64]) -> Vec<f64> {
    (1..)
        .zip(p.iter().skip(1))
        .map(|(n, &c)| f64::from(n) * c)
        .collect()
}

/// Where the polynomial changes sign on `[0, length]`. Between two roots of its
/// derivative it is monotonic, so bisection finds each one.
fn roots(p: &[f64], length: f64) -> Vec<f64> {
    if p.iter().skip(1).all(|&c| c == 0.0) {
        return Vec::new();
    }
    let mut edges = vec![0.0];
    edges.extend(roots(&derivative(p), length));
    edges.push(length);
    let mut found = Vec::new();
    for pair in edges.windows(2) {
        let (mut low, mut high) = (pair[0], pair[1]);
        let rising = value(p, high) > value(p, low);
        if (value(p, low) > 0.0) == (value(p, high) > 0.0) {
            continue;
        }
        for _ in 0..60 {
            let middle = 0.5 * (low + high);
            if (value(p, middle) > 0.0) == rising {
                high = middle;
            } else {
                low = middle;
            }
        }
        found.push(0.5 * (low + high));
    }
    found
}
