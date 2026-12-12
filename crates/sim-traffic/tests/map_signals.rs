//! Signals from the map: the lanes and phases that a map's controllers give,
//! with everything else left synthetic and labelled so.

mod common;

use common::crossing;
use sim_map::{
    Facing, LaneGraph, MapObjects, MapSignal, OBJECTS_FORMAT, ObjectLimits, SignalController,
    SignalKind, SignalReference,
};
use sim_traffic::{PlanSource, SignalConfig, SignalHead, SignalState, Traffic, TrafficConfig};

const DT: f64 = 1.0 / 60.0;

fn signal(n: u32, road: &str, facing: Facing) -> MapSignal {
    MapSignal {
        id: format!("sg{n}"),
        source_id: None,
        road: road.into(),
        s: 5.0,
        t: 2.0,
        z_offset: 2.0,
        heading: 0.0,
        facing,
        dynamic: true,
        kind: SignalKind::TrafficLight,
        signal_type: "1000001".into(),
        subtype: "-1".into(),
        country: "OpenDRIVE".into(),
        value: None,
    }
}

fn controller(n: u32, sequence: u32, signals: &[u32]) -> SignalController {
    SignalController {
        id: format!("ct{n}"),
        source_id: None,
        sequence,
        signals: signals.iter().map(|s| format!("sg{s}")).collect(),
    }
}

fn reference(signal: u32, road: &str) -> SignalReference {
    SignalReference {
        signal: format!("sg{signal}"),
        road: road.into(),
        s: 3.0,
        t: 0.0,
        facing: Facing::Forward,
        turn: None,
    }
}

fn mapped(objects: MapObjects) -> LaneGraph {
    crossing()
        .with_objects(objects, &ObjectLimits::default())
        .unwrap()
}

fn objects(
    signals: Vec<MapSignal>,
    references: Vec<SignalReference>,
    controllers: Vec<SignalController>,
) -> MapObjects {
    MapObjects {
        format: OBJECTS_FORMAT,
        signals,
        signal_references: references,
        controllers,
        objects: Vec::new(),
    }
}

fn heads(graph: &LaneGraph, config: &SignalConfig, ticks: u64) -> Vec<SignalHead> {
    let mut traffic = Traffic::empty(graph, 1, DT).unwrap();
    traffic.enable_signals(config).unwrap();
    for _ in 0..ticks {
        traffic.step(&[]);
    }
    traffic.signal_heads()
}

fn head<'a>(heads: &'a [SignalHead], road: &str) -> &'a SignalHead {
    heads.iter().find(|h| h.lane.road == road).unwrap()
}

/// Controllers 0, 1, 2 on the connecting roads of incoming roads 1, 3 and 2
/// (connecting roads 9, 11, 10); road 4 has none.
fn three_controllers() -> MapObjects {
    objects(
        vec![
            signal(0, "9", Facing::Forward),
            signal(1, "11", Facing::Forward),
            signal(2, "10", Facing::Forward),
        ],
        vec![],
        vec![
            controller(0, 0, &[0]),
            controller(1, 1, &[1]),
            controller(2, 2, &[2]),
        ],
    )
}

#[test]
fn controllers_give_the_lanes_and_the_phase_order() {
    let graph = mapped(three_controllers());
    let found = heads(&graph, &SignalConfig::new(4), 0);
    assert_eq!(found.len(), 4);
    for (road, phase) in [("1", 0), ("3", 1), ("2", 2)] {
        let h = head(&found, road);
        assert_eq!(
            (h.phase, h.plan_source),
            (phase, PlanSource::Map),
            "road {road}"
        );
    }
    // Road 4 has no controller: synthetic, and it runs in the phase of road 3,
    // which it is parallel (opposed) to.
    let uncovered = head(&found, "4");
    assert_eq!(uncovered.plan_source, PlanSource::Synthetic);
    assert_eq!(uncovered.phase, head(&found, "3").phase);
}

#[test]
fn the_phases_of_a_map_junction_take_turns() {
    let graph = mapped(three_controllers());
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    traffic.enable_signals(&SignalConfig::new(4)).unwrap();
    let mut greens = [0u32; 3];
    // Three phases of 25 s each: one full cycle is 75 s.
    for _ in 0..60 * 160 {
        let found = traffic.signal_heads();
        let green: Vec<u8> = found
            .iter()
            .filter(|h| h.state == SignalState::Green)
            .map(|h| h.phase)
            .collect();
        assert!(
            green.windows(2).all(|pair| pair[0] == pair[1]),
            "two phases are green together: {found:?}"
        );
        for phase in green.iter().take(1) {
            greens[usize::from(*phase)] += 1;
        }
        // Heads of one phase always agree.
        for a in &found {
            for b in &found {
                if a.phase == b.phase {
                    assert_eq!(a.state, b.state);
                }
            }
        }
        traffic.step(&[]);
    }
    assert!(greens.iter().all(|&n| n > 60 * 30), "{greens:?}");
}

#[test]
fn a_reference_puts_a_road_in_the_phase_of_its_signal() {
    // One controller whose signal stands on road 9; road 10 refers to it.
    let graph = mapped(objects(
        vec![signal(0, "9", Facing::Forward)],
        vec![reference(0, "10")],
        vec![controller(0, 7, &[0])],
    ));
    let found = heads(&graph, &SignalConfig::new(1), 0);
    for road in ["1", "2"] {
        assert_eq!(
            head(&found, road).plan_source,
            PlanSource::Map,
            "road {road}"
        );
        assert_eq!(head(&found, road).phase, 0);
    }
    for road in ["3", "4"] {
        assert_eq!(head(&found, road).plan_source, PlanSource::Synthetic);
        assert_eq!(head(&found, road).phase, 1, "across the mapped group");
    }
}

#[test]
fn a_signal_on_an_approach_road_governs_the_lanes_that_face_it() {
    let on = |facing| {
        mapped(objects(
            vec![signal(0, "1", facing)],
            vec![],
            vec![controller(0, 0, &[0])],
        ))
    };
    // Road 1 drives towards increasing s, so a signal that faces `+` governs it.
    let found = heads(&on(Facing::Forward), &SignalConfig::new(1), 0);
    assert_eq!(head(&found, "1").plan_source, PlanSource::Map);
    // Facing the other way, it does not govern the lane that enters the junction.
    let found = heads(&on(Facing::Backward), &SignalConfig::new(1), 0);
    assert!(found.iter().all(|h| h.plan_source == PlanSource::Synthetic));
}

#[test]
fn a_map_without_controllers_or_with_the_switch_off_is_the_synthetic_plan() {
    let plain = heads(&crossing(), &SignalConfig::new(4), 600);
    // Signals that no controller names change nothing.
    let unnamed = mapped(objects(
        vec![signal(0, "9", Facing::Forward)],
        vec![],
        vec![],
    ));
    assert_eq!(heads(&unnamed, &SignalConfig::new(4), 600), plain);
    // The switch turns the map off.
    let mut config = SignalConfig::new(4);
    config.map_signals = false;
    let graph = mapped(three_controllers());
    assert_eq!(heads(&graph, &config, 600), plain);
    assert!(plain.iter().all(|h| h.plan_source == PlanSource::Synthetic));
}

#[test]
fn the_same_map_and_seed_give_the_same_state() {
    let run = |seed: u64| {
        let graph = mapped(three_controllers());
        let mut traffic = Traffic::new(&graph, TrafficConfig::new(seed, 6)).unwrap();
        traffic.enable_signals(&SignalConfig::new(seed)).unwrap();
        for _ in 0..3_000 {
            traffic.step(&[]);
        }
        traffic.state_hash()
    };
    assert_eq!(run(3), run(3));
    assert_ne!(run(3), run(4));
}
