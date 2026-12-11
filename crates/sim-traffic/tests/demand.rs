//! Demand by time of day: the curve, the clock and the controller that keeps
//! the vehicle count at what the hour asks for.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{crossing, straight_roads};
use sim_traffic::{
    BodyContact, DemandConfig, DemandProfile, ESTIMATE_SOURCE, ExternalActor, HOURS, LodConfig,
    MANAGED_CLEAR, Traffic, TrafficConfig, TrafficError, VehicleStatus,
};

const DT: f64 = 1.0 / 60.0;

fn estimate() -> DemandProfile {
    DemandProfile::estimate()
}

fn config(start_hour: f64, time_scale: f64) -> DemandConfig {
    DemandConfig {
        profile: estimate(),
        start_hour,
        time_scale,
    }
}

fn traffic(graph: &sim_map::LaneGraph, seed: u64, cap: usize, demand: DemandConfig) -> Traffic {
    Traffic::with_demand(graph, TrafficConfig::new(seed, cap), demand).unwrap()
}

fn managed(x: f64, y: f64) -> ExternalActor {
    ExternalActor {
        x,
        y,
        yaw: 0.0,
        speed: 0.0,
        length: 4.4,
        width: 1.8,
    }
}

// ---- the curve -------------------------------------------------------------

#[test]
fn the_estimate_is_labelled_and_has_two_peaks_and_a_night_valley() {
    let p = estimate();
    assert_eq!(p.source(), ESTIMATE_SOURCE);
    assert_eq!(p.attribution(), None);
    assert_eq!(p.segment_weights_source(), ESTIMATE_SOURCE);
    let curve = p.hourly();
    assert_eq!(curve.len(), HOURS);
    assert!(curve.iter().all(|f| (0.0..=1.0).contains(f)));
    let peak = curve.iter().copied().fold(0.0, f64::max);
    assert_eq!(peak, 1.0);
    assert_eq!(curve[8], peak, "morning peak at 8 h");
    assert_eq!(curve[18], peak, "evening peak at 18 h");
    let valley = (0..HOURS)
        .min_by(|&a, &b| curve[a].total_cmp(&curve[b]))
        .unwrap();
    assert!((2..=4).contains(&valley), "valley at night, got {valley} h");
    // The middle of the day sits between the valley and the peaks.
    for (h, f) in curve.iter().enumerate().take(16).skip(10) {
        assert!((0.5..0.9).contains(f), "midday plateau at {h} h: {f}");
    }
}

#[test]
fn the_curve_rises_to_the_peak_and_falls_from_the_evening_one_monotonically() {
    let p = estimate();
    let samples = |from: f64, to: f64| -> Vec<f64> {
        let n = ((to - from) * 60.0).round() as usize;
        (0..=n)
            .map(|i| p.factor_at(from + i as f64 / 60.0))
            .collect()
    };
    let rising = samples(3.0, 8.0);
    assert!(
        rising.windows(2).all(|w| w[1] >= w[0] - 1e-12),
        "3 h to 8 h"
    );
    // From the evening peak across midnight to the valley, wrapped.
    let falling: Vec<f64> = (0..=9 * 60)
        .map(|i| p.factor_at(18.0 + i as f64 / 60.0))
        .collect();
    assert!(
        falling.windows(2).all(|w| w[1] <= w[0] + 1e-12),
        "18 h to 3 h, through midnight"
    );
    assert_eq!(rising[0], p.factor_at(3.0));
    assert_eq!(*rising.last().unwrap(), 1.0);
}

#[test]
fn the_curve_wraps_at_24_hours_and_is_continuous_across_midnight() {
    let p = estimate();
    for h in [0.0, 0.25, 7.5, 13.0, 23.75] {
        assert!(
            (p.factor_at(h + 24.0) - p.factor_at(h)).abs() < 1e-12,
            "{h}"
        );
        assert!(
            (p.factor_at(h - 48.0) - p.factor_at(h)).abs() < 1e-12,
            "{h}"
        );
    }
    assert_eq!(p.factor_at(-1.0), p.factor_at(23.0));
    // Half way between 23 h and 0 h is the mean of the two.
    let mid = (p.hourly()[23] + p.hourly()[0]) / 2.0;
    assert!((p.factor_at(23.5) - mid).abs() < 1e-12);
    assert!((p.factor_at(23.999_999) - p.factor_at(24.0)).abs() < 1e-5);
}

#[test]
fn a_supplied_profile_needs_its_source_and_attribution_and_sane_numbers() {
    let flat = [0.5; HOURS];
    let none = BTreeMap::new();
    let ok = DemandProfile::new(
        "count",
        Some("Some Dataset, CC BY 4.0"),
        &flat,
        none.clone(),
    )
    .unwrap();
    assert_eq!(ok.source(), "count");
    assert_eq!(ok.attribution(), Some("Some Dataset, CC BY 4.0"));
    // A source other than `estimate` without a name behind it is refused.
    assert!(matches!(
        DemandProfile::new("count", None, &flat, none.clone()),
        Err(TrafficError::InvalidDemand(_))
    ));
    assert!(matches!(
        DemandProfile::new("count", Some("  "), &flat, none.clone()),
        Err(TrafficError::InvalidDemand(_))
    ));
    assert!(DemandProfile::new(ESTIMATE_SOURCE, None, &flat, none.clone()).is_ok());
    assert!(DemandProfile::new("", Some("a"), &flat, none.clone()).is_err());
    assert!(DemandProfile::new("x", Some("a"), &flat[..23], none.clone()).is_err());
    let mut bad = flat;
    bad[5] = 1.5;
    assert!(DemandProfile::new("x", Some("a"), &bad, none.clone()).is_err());
    bad[5] = f64::NAN;
    assert!(DemandProfile::new("x", Some("a"), &bad, none.clone()).is_err());
    bad[5] = -0.1;
    assert!(DemandProfile::new("x", Some("a"), &bad, none.clone()).is_err());
    let negative = BTreeMap::from([("1".to_owned(), -1.0)]);
    assert!(DemandProfile::new("x", Some("a"), &flat, negative).is_err());
    // Weights carry the profile's own source.
    let weights = BTreeMap::from([("1".to_owned(), 2.0)]);
    let p = DemandProfile::new("count", Some("a"), &flat, weights).unwrap();
    assert_eq!(p.segment_weights_source(), "count");
}

// ---- the clock -------------------------------------------------------------

#[test]
fn the_clock_is_a_function_of_the_step_count_and_wraps() {
    let c = config(8.0, 1.0);
    assert_eq!(c.hour_at(0, DT), 8.0);
    assert!((c.hour_at(3_600 * 60, DT) - 9.0).abs() < 1e-9);
    // Sixty times faster: an hour per simulated minute.
    let fast = config(23.5, 60.0);
    assert!(
        (fast.hour_at(30 * 60, DT) - 0.0).abs() < 1e-9,
        "23:30 + 30 min"
    );
    assert!((fast.hour_at(60 * 60, DT) - 0.5).abs() < 1e-9);
    // A stopped clock never moves.
    assert_eq!(config(3.25, 0.0).hour_at(1_000_000, DT), 3.25);
}

#[test]
fn the_clock_and_profile_are_validated() {
    let graph = straight_roads(2, 400.0);
    for bad in [config(24.0, 1.0), config(-1.0, 1.0), config(f64::NAN, 1.0)] {
        assert!(matches!(
            Traffic::with_demand(&graph, TrafficConfig::new(1, 10), bad),
            Err(TrafficError::InvalidDemand(_))
        ));
    }
    for bad in [
        config(8.0, -1.0),
        config(8.0, 3_601.0),
        config(8.0, f64::NAN),
    ] {
        assert!(Traffic::with_demand(&graph, TrafficConfig::new(1, 10), bad).is_err());
    }
    // Weights that leave no lane to add vehicles on.
    let weights: BTreeMap<String, f64> = [("1", 0.0), ("2", 0.0)]
        .map(|(k, v)| (k.to_owned(), v))
        .into();
    let profile = DemandProfile::new("x", Some("a"), &[1.0; HOURS], weights).unwrap();
    assert!(matches!(
        Traffic::with_demand(
            &graph,
            TrafficConfig::new(1, 10),
            DemandConfig::new(profile)
        ),
        Err(TrafficError::InvalidDemand(_))
    ));
}

// ---- the controller --------------------------------------------------------

#[test]
fn the_count_starts_at_the_demand_of_the_start_hour() {
    let graph = straight_roads(4, 600.0);
    let night = traffic(&graph, 1, 40, config(3.0, 1.0));
    let peak = traffic(&graph, 1, 40, config(8.0, 1.0));
    assert_eq!(night.vehicle_count(), 4, "round(40 * 0.09)");
    assert_eq!(peak.vehicle_count(), 40);
    let status = night.demand_status().unwrap();
    assert_eq!(status.target_vehicles, 4);
    assert_eq!(status.cap, 40);
    assert_eq!(status.hour, 3.0);
    assert_eq!(status.profile_source, "estimate");
    // Traffic without a profile reports no demand.
    let plain = Traffic::new(&graph, TrafficConfig::new(1, 10)).unwrap();
    assert!(plain.demand_status().is_none());
}

#[test]
fn the_count_follows_the_target_through_a_whole_fast_day() {
    let graph = straight_roads(4, 600.0);
    // One hour per 6 simulated seconds: the day takes 144 s.
    let mut t = traffic(&graph, 7, 40, config(3.0, 600.0));
    let mut seen = BTreeSet::new();
    let (mut worst, mut max, mut min) = (0usize, 0usize, usize::MAX);
    for step in 0..(144 * 60) {
        t.step(&[]);
        if step > 120 {
            let status = t.demand_status().unwrap();
            let count = t.vehicle_count();
            worst = worst.max(count.abs_diff(status.target_vehicles));
            max = max.max(count);
            min = min.min(count);
            seen.insert(status.target_vehicles);
        }
    }
    assert!(
        worst <= 4,
        "count stays within 4 of the target, got {worst}"
    );
    assert!(max >= 36, "reaches the peaks: {max}");
    assert!(min <= 8, "falls to the night valley: {min}");
    assert!(seen.len() > 10, "the target actually moves");
    assert!(t.demand_status().unwrap().removed > 0);
}

#[test]
fn vehicles_come_and_go_gradually() {
    let graph = straight_roads(4, 600.0);
    let mut t = traffic(&graph, 3, 40, config(8.0, 3_600.0));
    // The target collapses within seconds, the count follows at a fixed rate.
    let mut previous = t.vehicle_count();
    let mut biggest_drop = 0;
    for _ in 0..60 * 20 {
        t.step(&[]);
        let now = t.vehicle_count();
        biggest_drop = biggest_drop.max(previous.saturating_sub(now));
        previous = now;
    }
    assert!(
        biggest_drop <= 1,
        "at most one removal per step: {biggest_drop}"
    );
}

#[test]
fn nothing_appears_or_disappears_near_a_managed_vehicle() {
    let graph = straight_roads(4, 600.0);
    // The managed vehicle sits beside road 2 for a whole fast day.
    let actors = [managed(300.0, 30.0)];
    let mut t = traffic(&graph, 11, 40, config(3.0, 600.0));
    let mut before = t.vehicles();
    for step in 0..(144 * 60) {
        t.step(&actors);
        let after = t.vehicles();
        let ids = |v: &[sim_traffic::TrafficVehicle]| -> BTreeSet<u64> {
            v.iter().map(|v| v.id).collect()
        };
        let (b, a) = (ids(&before), ids(&after));
        for new in a.difference(&b) {
            let v = after.iter().find(|v| v.id == *new).unwrap();
            let d = (v.pose.x - actors[0].x).hypot(v.pose.y - actors[0].y);
            assert!(
                d >= MANAGED_CLEAR - 1e-6,
                "step {step}: appeared {d} m away"
            );
        }
        for gone in b.difference(&a) {
            // Either it was removed by the demand (far) or it left at a dead end.
            let v = before.iter().find(|v| v.id == *gone).unwrap();
            let d = (v.pose.x - actors[0].x).hypot(v.pose.y - actors[0].y);
            let at_end = v.distance > 590.0;
            assert!(
                d >= MANAGED_CLEAR - 1e-6 || at_end,
                "step {step}: removed {d} m away"
            );
        }
        before = after;
    }
}

#[test]
fn a_vehicle_in_a_junction_is_never_removed() {
    let graph = crossing();
    let mut removals = 0;
    // Several seeds and many up-and-down days, so that removals do meet
    // vehicles that are crossing.
    for seed in 1..=6 {
        let mut t = traffic(&graph, seed, 14, config(8.0, 3_600.0));
        let mut before = t.vehicles();
        let mut crossing_seen = 0;
        for step in 0..(60 * 180) {
            let removed_before = t.demand_status().unwrap().removed;
            let despawned_before = t.despawned();
            t.step(&[]);
            let after = t.vehicles();
            crossing_seen += before.iter().filter(|v| v.junction.is_some()).count();
            if t.demand_status().unwrap().removed > removed_before
                && t.despawned() == despawned_before
            {
                removals += 1;
                let kept: BTreeSet<u64> = after.iter().map(|v| v.id).collect();
                for v in before.iter().filter(|v| !kept.contains(&v.id)) {
                    assert!(
                        v.junction.is_none(),
                        "seed {seed} step {step}: removed from junction {:?}",
                        v.junction
                    );
                }
            }
            before = after;
        }
        assert!(crossing_seen > 100, "vehicles do cross: {crossing_seen}");
    }
    assert!(removals > 50, "the demand did remove vehicles: {removals}");
}

/// A hit as the session would report it.
fn hit(id: u64) -> BodyContact {
    BodyContact {
        body_id: id,
        actor_id: 1,
        impulse: 5_000.0,
    }
}

#[test]
fn wrecks_are_never_removed_by_the_demand() {
    let graph = straight_roads(1, 800.0);
    let mut t = traffic(&graph, 5, 6, config(8.0, 3_600.0));
    t.enable_lod(LodConfig {
        wreck_seconds: 60.0,
        ..LodConfig::default()
    })
    .unwrap();
    for _ in 0..60 * 3 {
        t.step(&[]);
    }
    let victim = t.vehicles()[0].clone();
    let actors = [managed(victim.pose.x - 10.0, victim.pose.y)];
    t.body_targets(&actors);
    t.apply_bodies(&[hit(victim.id)], &[]);
    assert_eq!(t.wreck_count(), 1);
    // The demand collapses while the wreck lies there: it stays its full time.
    for _ in 0..60 * 50 {
        t.body_targets(&actors);
        t.apply_bodies(&[], &[]);
        t.step(&actors);
        assert_eq!(t.wreck_count(), 1);
        let v = t
            .vehicles()
            .into_iter()
            .find(|v| v.id == victim.id)
            .unwrap();
        assert_eq!(v.status, VehicleStatus::Wrecked);
    }
}

#[test]
fn the_same_seed_gives_the_same_state_and_other_seeds_do_not() {
    let graph = straight_roads(4, 600.0);
    let run = |seed: u64| -> (u64, usize) {
        let mut t = traffic(&graph, seed, 40, config(3.0, 600.0));
        for _ in 0..60 * 60 {
            t.step(&[]);
        }
        (t.state_hash(), t.vehicle_count())
    };
    assert_eq!(run(9), run(9));
    assert_ne!(run(9).0, run(10).0);
    // The profile and the clock are part of the state.
    let hash = |c: DemandConfig| traffic(&graph, 9, 40, c).state_hash();
    assert_ne!(hash(config(8.0, 1.0)), hash(config(8.0, 2.0)));
}

#[test]
fn per_road_weights_steer_where_new_vehicles_appear() {
    let graph = straight_roads(4, 600.0);
    // Real-looking input: night start, then demand grows; road 1 is never chosen.
    let mut weights = BTreeMap::new();
    weights.insert("1".to_owned(), 0.0);
    weights.insert("4".to_owned(), 5.0);
    let profile = DemandProfile::new(
        "test",
        Some("synthetic test data"),
        &estimate_curve(),
        weights,
    )
    .unwrap();
    let mut t = Traffic::with_demand(
        &graph,
        TrafficConfig::new(2, 40),
        DemandConfig {
            profile,
            start_hour: 3.0,
            time_scale: 600.0,
        },
    )
    .unwrap();
    assert_eq!(t.demand_status().unwrap().segment_weights_source, "test");
    let mut known: BTreeSet<u64> = t.vehicles().iter().map(|v| v.id).collect();
    let mut per_road: BTreeMap<String, u32> = BTreeMap::new();
    for _ in 0..(144 * 60) {
        t.step(&[]);
        for v in t.vehicles() {
            if known.insert(v.id) {
                *per_road.entry(v.lane.road.clone()).or_default() += 1;
            }
        }
    }
    assert_eq!(per_road.get("1"), None, "weight 0 never receives a vehicle");
    assert!(per_road["4"] > per_road["2"], "{per_road:?}");
}

fn estimate_curve() -> [f64; HOURS] {
    *DemandProfile::estimate().hourly()
}

#[test]
fn vehicles_that_leave_at_a_dead_end_are_replaced_as_fast_as_in_plain_traffic() {
    // Short roads: a vehicle reaches the end every few seconds. The demand is
    // constant (stopped clock at the peak), so only replacements move the count,
    // and it must keep up with what plain traffic keeps up with.
    let graph = straight_roads(4, 60.0);
    let mean = |mut t: Traffic| -> f64 {
        let mut sum = 0usize;
        for _ in 0..60 * 120 {
            t.step(&[]);
            sum += t.vehicle_count();
        }
        assert!(
            t.despawned() > 200,
            "many reached an end: {}",
            t.despawned()
        );
        sum as f64 / (60.0 * 120.0)
    };
    let plain = mean(Traffic::new(&graph, TrafficConfig::new(3, 36)).unwrap());
    let demand = mean(traffic(&graph, 3, 36, config(8.0, 0.0)));
    assert!(
        demand >= plain - 1.0,
        "demand traffic averages {demand}, plain traffic {plain}"
    );
}
