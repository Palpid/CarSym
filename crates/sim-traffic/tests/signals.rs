//! Fixed-time signals: the plan, how vehicles obey it, determinism and the
//! bounds on its inputs.

mod common;

use std::collections::BTreeMap;

use common::{circuit, crossing, straight_roads};
use sim_map::LaneId;
use sim_traffic::{
    IdmParams, PlanSource, SignalConfig, SignalHead, SignalState, Traffic, TrafficConfig,
    TrafficError, TrafficVehicle,
};

const DT: f64 = 1.0 / 60.0;

fn lane(road: &str) -> LaneId {
    LaneId::new(road, 0, -1)
}

fn head<'a>(heads: &'a [SignalHead], road: &str) -> &'a SignalHead {
    heads.iter().find(|h| h.lane.road == road).unwrap()
}

/// Steps until `road` shows `wanted` for the first time after showing something else.
fn step_until(traffic: &mut Traffic, road: &str, wanted: SignalState) {
    for _ in 0..60 * 600 {
        traffic.step(&[]);
        if traffic.signal_state(&lane(road)) == Some(wanted) {
            return;
        }
    }
    panic!("{road} never showed {wanted:?}");
}

/// Counts the vehicles that crossed a stop line in the last step and asserts
/// none did on red. `before` maps vehicle ids to the lane they were on.
fn check_crossings(
    traffic: &Traffic,
    before: &mut BTreeMap<u64, LaneId>,
    vehicles: &[TrafficVehicle],
) -> u32 {
    let mut crossed = 0;
    for car in vehicles {
        if let Some(previous) = before.get(&car.id)
            && *previous != car.lane
            && car.junction.is_some()
            && let Some(state) = traffic.signal_state(previous)
        {
            crossed += 1;
            assert_ne!(
                state,
                SignalState::Red,
                "tick {}: vehicle {} crossed the line of {previous:?} on red",
                traffic.tick(),
                car.id
            );
        }
        before.insert(car.id, car.lane.clone());
    }
    crossed
}

fn run_checked(graph: &sim_map::LaneGraph, seed: u64, vehicles: usize, minutes: u32) -> u32 {
    let mut traffic = Traffic::new(graph, TrafficConfig::new(seed, vehicles)).unwrap();
    traffic.enable_signals(&SignalConfig::new(seed)).unwrap();
    assert!(!traffic.signal_heads().is_empty());
    let mut before = BTreeMap::new();
    let mut crossed = 0;
    for _ in 0..60 * 60 * minutes {
        traffic.step(&[]);
        let cars = traffic.vehicles();
        crossed += check_crossings(&traffic, &mut before, &cars);
    }
    crossed
}

#[test]
fn the_plan_cycles_and_the_two_groups_are_never_green_together() {
    let graph = crossing();
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    traffic.enable_signals(&SignalConfig::new(4)).unwrap();
    let settings = traffic.signal_settings().unwrap();
    assert_eq!(settings.plan_source, PlanSource::Synthetic);
    assert!((settings.cycle_seconds - 50.0).abs() < 1e-9, "{settings:?}");
    let mut seen = BTreeMap::<&str, u32>::new();
    let mut previous: Option<(SignalState, f64)> = None;
    for _ in 0..60 * 100 {
        let heads = traffic.signal_heads();
        assert_eq!(heads.len(), 4);
        assert!(heads.iter().all(|h| h.plan_source == PlanSource::Synthetic));
        // Roads 1 and 2 face each other, 3 and 4 face each other.
        assert_eq!(head(&heads, "1").phase, head(&heads, "2").phase);
        assert_eq!(head(&heads, "3").phase, head(&heads, "4").phase);
        assert_ne!(head(&heads, "1").phase, head(&heads, "3").phase);
        assert_eq!(head(&heads, "1").state, head(&heads, "2").state);
        let a = head(&heads, "1");
        let b = head(&heads, "3");
        assert!(
            !(a.state == SignalState::Green && b.state != SignalState::Red),
            "a green must not share the junction with anything but red: {a:?} {b:?}"
        );
        assert!(a.seconds_to_change > 0.0 && a.seconds_to_change <= 27.0 + 1e-9);
        // The time to the next change counts down to the actual change.
        if let Some((state, left)) = previous
            && state == a.state
        {
            assert!((left - DT - a.seconds_to_change).abs() < 1e-9);
        }
        *seen.entry(a.state.as_str()).or_default() += 1;
        previous = Some((a.state, a.seconds_to_change));
        traffic.step(&[]);
    }
    // Per 50 s cycle: 20 s green, 3 s amber, 27 s red.
    let ratio = f64::from(seen["green"]) / f64::from(seen["red"]);
    assert!((ratio - 20.0 / 27.0).abs() < 0.03, "{seen:?}");
    assert!(seen["amber"] > 0);
}

#[test]
fn the_same_seed_gives_the_same_state_including_the_signals() {
    let run = |seed: u64, signals: bool| {
        let graph = circuit();
        let mut traffic = Traffic::new(&graph, TrafficConfig::new(seed, 40)).unwrap();
        if signals {
            traffic.enable_signals(&SignalConfig::new(seed)).unwrap();
        }
        for _ in 0..60 * 120 {
            traffic.step(&[]);
        }
        (
            traffic.state_hash(),
            traffic.vehicles(),
            traffic.signal_heads(),
        )
    };
    let first = run(7, true);
    assert_eq!(first, run(7, true));
    assert_ne!(first.0, run(8, true).0);
    assert_ne!(first.0, run(7, false).0, "signals are part of the state");
}

#[test]
fn nobody_crosses_a_stop_line_on_red_on_the_circuit() {
    let crossed = run_checked(&circuit(), 3, 60, 10);
    assert!(crossed > 20, "the vehicles do cross: {crossed}");
}

#[test]
fn nobody_crosses_a_stop_line_on_red_at_a_crossing() {
    let graph = crossing();
    for seed in [1, 2, 3] {
        let crossed = run_checked(&graph, seed, 40, 10);
        assert!(crossed > 20, "seed {seed}: {crossed}");
    }
}

#[test]
fn green_does_not_bypass_the_junction_exclusion() {
    let graph = crossing();
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(5, 40)).unwrap();
    traffic.enable_signals(&SignalConfig::new(5)).unwrap();
    let mut inside = 0u32;
    for tick in 0..60 * 60 * 10 {
        traffic.step(&[]);
        let roads: Vec<String> = traffic
            .vehicles()
            .into_iter()
            .filter(|v| v.junction.is_some())
            .map(|v| v.lane.road)
            .collect();
        inside += u32::from(!roads.is_empty());
        // West-east and east-west (roads 9, 10) run side by side; neither may
        // be inside with south-north or north-south (11, 12), which cross them.
        let has = |ids: [&str; 2]| roads.iter().any(|r| ids.contains(&r.as_str()));
        assert!(
            !(has(["9", "10"]) && has(["11", "12"])),
            "tick {tick}: {roads:?}"
        );
    }
    assert!(inside > 100, "{inside}");
}

#[test]
fn vehicles_queue_at_red_and_resume_on_green() {
    let graph = crossing();
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    traffic.enable_signals(&SignalConfig::new(9)).unwrap();
    step_until(&mut traffic, "1", SignalState::Red);
    let ids: Vec<u64> = [30.0, 55.0, 80.0]
        .into_iter()
        .rev()
        .map(|u| {
            traffic
                .spawn_at(&lane("1"), u, 8.0, IdmParams::default(), &[])
                .unwrap()
        })
        .collect();
    // 20 s of the 27 s of red, then everybody is standing in a queue.
    for _ in 0..60 * 20 {
        traffic.step(&[]);
        assert_eq!(traffic.signal_state(&lane("1")), Some(SignalState::Red));
    }
    let mut cars = traffic.vehicles();
    cars.sort_by(|a, b| b.distance.total_cmp(&a.distance));
    assert!(cars.iter().all(|c| c.lane == lane("1") && c.speed < 0.01));
    assert!(
        cars[0].distance + cars[0].length / 2.0 < 100.0,
        "stopped before the line"
    );
    assert!(
        cars[0].distance + cars[0].length / 2.0 > 90.0,
        "close to it"
    );
    for pair in cars.windows(2) {
        let gap = pair[0].distance - pair[1].distance - (pair[0].length + pair[1].length) / 2.0;
        assert!(gap > 0.5 && gap < 6.0, "queued with a small gap: {gap}");
    }
    // Green returns and they all go through.
    step_until(&mut traffic, "1", SignalState::Green);
    for _ in 0..60 * 15 {
        traffic.step(&[]);
    }
    let after = traffic.vehicles();
    // Those that reached the end of an outgoing road have left the map.
    assert_eq!(after.len() as u64 + traffic.despawned(), ids.len() as u64);
    assert!(
        after.iter().all(|c| c.lane.road != "1"),
        "the queue discharged: {after:?}"
    );
}

#[test]
fn amber_stops_those_who_can_and_lets_through_those_who_cannot() {
    let graph = crossing();
    let amber_start = || {
        let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
        traffic.enable_signals(&SignalConfig::new(2)).unwrap();
        step_until(&mut traffic, "1", SignalState::Amber);
        traffic
    };

    // 50 m from the line at 10 m/s: stopping takes 25 m at 2 m/s^2.
    let mut traffic = amber_start();
    let params = IdmParams::default();
    traffic
        .spawn_at(&lane("1"), 50.0, 10.0, params, &[])
        .unwrap();
    for _ in 0..60 * 24 {
        traffic.step(&[]);
        assert_eq!(
            traffic.vehicles()[0].lane,
            lane("1"),
            "stopped for the amber"
        );
    }
    assert_eq!(traffic.signal_state(&lane("1")), Some(SignalState::Red));
    assert!(traffic.vehicles()[0].speed < 0.01);

    // 8 m from the line at 12 m/s: it cannot stop, and gets through in time.
    let mut traffic = amber_start();
    traffic
        .spawn_at(&lane("1"), 92.0, 12.0, params, &[])
        .unwrap();
    let mut crossed_on = None;
    for _ in 0..60 * 4 {
        traffic.step(&[]);
        let car = &traffic.vehicles()[0];
        if car.lane.road != "1" {
            crossed_on = Some(traffic.signal_state(&lane("1")));
            break;
        }
    }
    assert_eq!(crossed_on, Some(Some(SignalState::Amber)));
}

#[test]
fn a_signal_does_not_hold_the_junction_while_a_car_waits_at_red() {
    // Road 1 is red and has a queue; road 3 has green and must still get through.
    let graph = crossing();
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    traffic.enable_signals(&SignalConfig::new(9)).unwrap();
    step_until(&mut traffic, "1", SignalState::Red);
    traffic
        .spawn_at(&lane("1"), 80.0, 8.0, IdmParams::default(), &[])
        .unwrap();
    let other = traffic
        .spawn_at(&lane("3"), 40.0, 8.0, IdmParams::default(), &[])
        .unwrap();
    // Road 3 shows green or amber while road 1 is red; it gets across within 10 s
    // unless it is the one whose red it meets.
    let mut crossed = false;
    for _ in 0..60 * 25 {
        traffic.step(&[]);
        let cars = traffic.vehicles();
        crossed |= cars.iter().any(|c| c.id == other && c.lane.road != "3");
    }
    assert!(crossed, "the cross traffic was served");
}

#[test]
fn a_long_run_never_deadlocks_and_keeps_serving_every_junction() {
    for (name, graph, vehicles) in [("crossing", crossing(), 40), ("circuit", circuit(), 60)] {
        let mut traffic = Traffic::new(&graph, TrafficConfig::new(21, vehicles)).unwrap();
        traffic.enable_signals(&SignalConfig::new(21)).unwrap();
        let mut before = BTreeMap::<u64, bool>::new();
        // Entries into a junction in each five-minute window of half an hour.
        let mut windows = [0u32; 6];
        for tick in 0..60 * 60 * 30 {
            traffic.step(&[]);
            for car in traffic.vehicles() {
                let inside = car.junction.is_some();
                if inside && before.insert(car.id, true) != Some(true) {
                    windows[tick / (60 * 60 * 5)] += 1;
                }
                if !inside {
                    before.insert(car.id, false);
                }
            }
        }
        assert!(
            windows.iter().all(|&w| w >= 20),
            "{name}: traffic stalls: {windows:?}"
        );
    }
}

#[test]
fn signal_inputs_are_validated_and_bounded() {
    let graph = crossing();
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    let with = |change: &dyn Fn(&mut SignalConfig)| {
        let mut config = SignalConfig::new(1);
        change(&mut config);
        config
    };
    let bad: [(&str, SignalConfig); 8] = [
        ("green_seconds", with(&|c| c.green_seconds = 4.9)),
        ("green_seconds", with(&|c| c.green_seconds = 120.1)),
        ("green_seconds", with(&|c| c.green_seconds = f64::NAN)),
        ("amber_seconds", with(&|c| c.amber_seconds = 0.9)),
        ("amber_seconds", with(&|c| c.amber_seconds = f64::INFINITY)),
        ("all_red_seconds", with(&|c| c.all_red_seconds = -0.1)),
        ("all_red_seconds", with(&|c| c.all_red_seconds = 10.1)),
        (
            "junctions",
            with(&|c| c.junctions = Some(vec!["100".into(); 257])),
        ),
    ];
    for (name, config) in bad {
        match traffic.enable_signals(&config) {
            Err(TrafficError::InvalidParameter(got)) => assert_eq!(got, name),
            other => panic!("{name}: {other:?}"),
        }
    }
    let unknown = with(&|c| c.junctions = Some(vec!["7".into()]));
    assert!(matches!(
        traffic.enable_signals(&unknown),
        Err(TrafficError::UnknownJunction(_))
    ));
    assert!(
        traffic.signal_heads().is_empty(),
        "a refusal changes nothing"
    );
    // The limits themselves are accepted.
    let edge = with(&|c| {
        c.green_seconds = 5.0;
        c.amber_seconds = 10.0;
        c.all_red_seconds = 0.0;
        c.junctions = Some(vec!["100".into(), "100".into()]);
    });
    traffic.enable_signals(&edge).unwrap();
    assert_eq!(traffic.signal_heads().len(), 4);
    traffic.disable_signals();
    assert!(traffic.signal_heads().is_empty());
    // A map with no junction has nothing to signal.
    let mut straight = Traffic::empty(&straight_roads(2, 100.0), 1, DT).unwrap();
    assert!(matches!(
        straight.enable_signals(&SignalConfig::new(1)),
        Err(TrafficError::NoJunctions)
    ));
}

/// Found with the OSM import of the Eixample (H2-10): the time a vehicle has
/// waited counts through a red light. When it started over at every green,
/// vehicles that were all waiting at the line at that moment were ordered by
/// how close they had stopped to it, so one that stops short always lost to
/// the same neighbour, and a junction that serves a few vehicles per green
/// kept it waiting for minutes.
#[test]
fn the_vehicle_that_waited_longer_goes_first_after_a_red() {
    let graph = sim_map::LaneGraph::from_xodr(include_str!(
        "../../../tests/fixtures/opendrive/junction.xodr"
    ))
    .unwrap();
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    traffic.enable_signals(&SignalConfig::new(1)).unwrap();
    // Road 2 (west-bound, left lane) and the left turn out of road 1 cross, and
    // the two approaches share a phase.
    let westbound = LaneId::new("2", 0, 1);
    step_until(&mut traffic, "1", SignalState::Red);
    assert_eq!(traffic.signal_state(&westbound), Some(SignalState::Red));
    let patient = IdmParams {
        length: 4.0,
        min_gap: 3.0,
        ..IdmParams::default()
    };
    let eager = IdmParams {
        length: 4.0,
        min_gap: 1.0,
        ..IdmParams::default()
    };
    // The first to arrive stops farther from the line than the second.
    let first = traffic
        .spawn_at(&westbound, 31.0, 0.0, patient, &[])
        .unwrap();
    for _ in 0..120 {
        traffic.step(&[]);
    }
    let second = traffic
        .spawn_at(&lane("1"), 34.0, 0.0, eager, &["3".to_string()])
        .unwrap();
    let mut entered = None;
    for _ in 0..60 * 120 {
        traffic.step(&[]);
        entered = traffic
            .vehicles()
            .iter()
            .find(|v| v.junction.is_some())
            .map(|v| v.id);
        if entered.is_some() {
            break;
        }
    }
    assert_eq!(
        entered,
        Some(first),
        "vehicle {second} went first although {first} had been waiting longer"
    );
}
