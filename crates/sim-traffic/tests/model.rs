//! The behaviour of the traffic model: car following, junctions, determinism
//! and the bounds on its inputs.

mod common;

use std::collections::BTreeMap;

use common::{circuit, straight_roads};
use sim_map::LaneId;
use sim_traffic::{
    ExternalActor, IdmParams, MAX_VEHICLES, Traffic, TrafficConfig, TrafficError, TrafficVehicle,
};

const DT: f64 = 1.0 / 60.0;

fn right_lane(road: &str) -> LaneId {
    LaneId::new(road, 0, -1)
}

/// Bumper gap between two vehicles of one straight lane.
fn gap(follower: &TrafficVehicle, leader: &TrafficVehicle) -> f64 {
    leader.distance - follower.distance - (follower.length + leader.length) / 2.0
}

fn by_id(vehicles: &[TrafficVehicle], id: u64) -> &TrafficVehicle {
    vehicles.iter().find(|v| v.id == id).unwrap()
}

#[test]
fn a_vehicle_on_a_free_road_converges_to_its_desired_speed() {
    let graph = straight_roads(1, 2_000.0);
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    let params = IdmParams {
        desired_speed: 12.0,
        ..IdmParams::default()
    };
    let id = traffic
        .spawn_at(&right_lane("1"), 5.0, 0.0, params, &[])
        .unwrap();
    let mut previous = 0.0;
    for tick in 0..60 * 60 {
        traffic.step(&[]);
        let speed = by_id(&traffic.vehicles(), id).speed;
        assert!(speed <= 12.0 + 1e-9, "tick {tick}: {speed}");
        if tick < 60 * 5 {
            assert!(speed >= previous, "speeds up monotonically at first");
        }
        previous = speed;
    }
    assert!((previous - 12.0).abs() < 0.05, "{previous}");
}

#[test]
fn a_follower_keeps_its_minimum_gap_behind_a_slower_leader() {
    let graph = straight_roads(1, 2_000.0);
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    let slow = IdmParams {
        desired_speed: 5.0,
        ..IdmParams::default()
    };
    let fast = IdmParams {
        desired_speed: 14.0,
        ..IdmParams::default()
    };
    let leader = traffic
        .spawn_at(&right_lane("1"), 80.0, 5.0, slow, &[])
        .unwrap();
    let follower = traffic
        .spawn_at(&right_lane("1"), 5.0, 14.0, fast, &[])
        .unwrap();
    let mut closest = f64::INFINITY;
    for tick in 0..60 * 120 {
        traffic.step(&[]);
        let vehicles = traffic.vehicles();
        let g = gap(by_id(&vehicles, follower), by_id(&vehicles, leader));
        assert!(g > 0.0, "tick {tick}: the vehicles touch");
        if tick > 60 * 40 {
            closest = closest.min(g);
        }
    }
    assert!(closest >= fast.min_gap, "settled gap {closest}");
    let vehicles = traffic.vehicles();
    let speed = by_id(&vehicles, follower).speed;
    assert!(
        (speed - 5.0).abs() < 0.1,
        "follows at the leader's speed: {speed}"
    );
}

#[test]
fn a_vehicle_stops_behind_a_stopped_actor_without_touching_it() {
    let graph = straight_roads(1, 2_000.0);
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    let params = IdmParams {
        desired_speed: 14.0,
        ..IdmParams::default()
    };
    let id = traffic
        .spawn_at(&right_lane("1"), 5.0, 14.0, params, &[])
        .unwrap();
    // The right lane of road 1 is centred 1.75 m right of the reference line.
    let actor = ExternalActor {
        x: 400.0,
        y: -1.75,
        yaw: 0.0,
        speed: 0.0,
        length: 4.5,
        width: 1.8,
    };
    for tick in 0..60 * 90 {
        traffic.step(&[actor]);
        let car = by_id(&traffic.vehicles(), id).clone();
        let clearance = actor.x - actor.length / 2.0 - (car.pose.x + car.length / 2.0);
        assert!(
            clearance > 0.0,
            "tick {tick}: collided, clearance {clearance}"
        );
    }
    let car = by_id(&traffic.vehicles(), id).clone();
    let clearance = actor.x - actor.length / 2.0 - (car.pose.x + car.length / 2.0);
    assert!(car.speed < 1e-3, "{}", car.speed);
    assert!(
        clearance >= params.min_gap - 0.3,
        "stopped {clearance} m behind"
    );
    assert!(
        clearance < params.min_gap + 1.0,
        "stopped {clearance} m behind"
    );
}

#[test]
fn an_actor_in_another_lane_or_coming_the_other_way_is_not_a_leader() {
    let graph = straight_roads(1, 600.0);
    for (y, yaw) in [(1.75, 0.0), (-1.75, std::f64::consts::PI)] {
        let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
        let id = traffic
            .spawn_at(&right_lane("1"), 5.0, 10.0, IdmParams::default(), &[])
            .unwrap();
        let actor = ExternalActor {
            x: 200.0,
            y,
            yaw,
            speed: 0.0,
            length: 4.5,
            width: 1.8,
        };
        for _ in 0..60 * 15 {
            traffic.step(&[actor]);
        }
        assert!(by_id(&traffic.vehicles(), id).speed > 5.0);
    }
}

#[test]
fn the_same_seed_gives_the_same_state_and_another_seed_a_different_one() {
    let graph = circuit();
    let run = |seed: u64| {
        let mut traffic = Traffic::new(&graph, TrafficConfig::new(seed, 30)).unwrap();
        let mut hashes = Vec::new();
        for tick in 0..60 * 120 {
            traffic.step(&[]);
            if tick % 600 == 0 {
                hashes.push(traffic.state_hash());
            }
        }
        (hashes, traffic.vehicles())
    };
    let (first, first_vehicles) = run(7);
    let (second, second_vehicles) = run(7);
    assert_eq!(first, second);
    assert_eq!(first_vehicles, second_vehicles);
    assert_ne!(first, run(8).0);
}

/// Movements that run together do not touch: two vehicles inside one junction
/// are never closer than a vehicle is wide.
#[test]
fn two_vehicles_inside_a_junction_never_touch() {
    let graph = circuit();
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(3, 60)).unwrap();
    let mut crossings = 0u32;
    let mut moved = 0.0;
    for tick in 0..60 * 300 {
        traffic.step(&[]);
        let vehicles = traffic.vehicles();
        let mut inside: BTreeMap<&str, Vec<&TrafficVehicle>> = BTreeMap::new();
        for car in &vehicles {
            moved += car.speed * DT;
            if let Some(junction) = &car.junction {
                inside.entry(junction).or_default().push(car);
            }
        }
        for (junction, cars) in &inside {
            crossings += 1;
            for (k, a) in cars.iter().enumerate() {
                for b in &cars[k + 1..] {
                    let apart = (a.pose.x - b.pose.x).hypot(a.pose.y - b.pose.y);
                    assert!(
                        apart >= 2.0,
                        "tick {tick}: vehicles {} and {} are {apart:.1} m apart in junction {junction}",
                        a.id,
                        b.id
                    );
                }
            }
        }
    }
    assert!(
        crossings > 100,
        "vehicles do cross the junction: {crossings}"
    );
    assert!(moved > 60.0 * 300.0, "traffic flows: {moved} m driven");
}

#[test]
fn vehicles_of_one_lane_never_overlap_on_the_circuit() {
    let graph = circuit();
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(11, 80)).unwrap();
    for tick in 0..60 * 300 {
        traffic.step(&[]);
        let mut lanes: BTreeMap<LaneId, Vec<TrafficVehicle>> = BTreeMap::new();
        for car in traffic.vehicles() {
            lanes.entry(car.lane.clone()).or_default().push(car);
        }
        for cars in lanes.values_mut() {
            cars.sort_by(|a, b| a.distance.total_cmp(&b.distance));
            for pair in cars.windows(2) {
                let g = gap(&pair[0], &pair[1]);
                assert!(
                    g > 0.0,
                    "tick {tick}: {} and {} overlap by {}",
                    pair[0].id,
                    pair[1].id,
                    -g
                );
            }
        }
    }
}

#[test]
fn a_dead_end_removes_the_vehicle_and_the_count_is_kept() {
    let graph = straight_roads(2, 100.0);
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(5, 6)).unwrap();
    for _ in 0..60 * 120 {
        traffic.step(&[]);
        assert!(traffic.vehicle_count() <= 6);
    }
    assert!(traffic.despawned() > 0);
    assert!(traffic.vehicle_count() >= 5, "{}", traffic.vehicle_count());
}

#[test]
fn a_road_plan_chooses_the_turn() {
    let graph = circuit();
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    let plan = ["3".to_string()];
    traffic
        .spawn_at(&right_lane("1"), 30.0, 8.0, IdmParams::default(), &plan)
        .unwrap();
    let mut roads = Vec::new();
    for _ in 0..60 * 30 {
        traffic.step(&[]);
        if let Some(car) = traffic.vehicles().first()
            && roads.last() != Some(&car.lane.road)
        {
            roads.push(car.lane.road.clone());
        }
    }
    assert_eq!(roads, ["1", "11", "3"]);
}

#[test]
fn inputs_are_validated_and_bounded() {
    let graph = circuit();
    assert!(matches!(
        Traffic::new(&graph, TrafficConfig::new(1, MAX_VEHICLES + 1)),
        Err(TrafficError::TooMany { .. })
    ));
    assert!(matches!(
        Traffic::new(&graph, TrafficConfig::new(1, 900)),
        Err(TrafficError::NoRoom { requested: 900, .. })
    ));
    for dt in [0.0, -1.0, 0.5, f64::NAN] {
        let config = TrafficConfig {
            timestep_seconds: dt,
            ..TrafficConfig::new(1, 1)
        };
        assert!(matches!(
            Traffic::new(&graph, config),
            Err(TrafficError::InvalidTimestep)
        ));
    }
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    let lane = right_lane("1");
    let params = IdmParams::default();
    traffic.spawn_at(&lane, 10.0, 0.0, params, &[]).unwrap();
    for (lane, distance, speed) in [
        (lane.clone(), 11.0, 0.0),
        (lane.clone(), -1.0, 0.0),
        (lane.clone(), 1e9, 0.0),
        (lane.clone(), 40.0, -1.0),
        (lane.clone(), f64::NAN, 0.0),
        (right_lane("nowhere"), 5.0, 0.0),
    ] {
        assert!(
            traffic
                .spawn_at(&lane, distance, speed, params, &[])
                .is_err(),
            "{lane} {distance} {speed}"
        );
    }
    let broken = IdmParams {
        time_headway: 0.0,
        ..params
    };
    assert!(matches!(
        traffic.spawn_at(&lane, 50.0, 0.0, broken, &[]),
        Err(TrafficError::InvalidParameter("time_headway"))
    ));
    assert_eq!(traffic.vehicle_count(), 1);
}

/// Found with the OSM import of the Eixample (H2-4): only the vehicle at the
/// head of a lane may reserve the junction. Behind it, a vehicle bound for the
/// connecting lane that is already in use used to be granted the reservation
/// too, and kept the head (bound for another one) from ever getting its own.
#[test]
fn a_follower_cannot_hold_the_junction_against_the_head_of_its_queue() {
    let graph = sim_map::LaneGraph::from_xodr(include_str!(
        "../../../tests/fixtures/opendrive/junction.xodr"
    ))
    .unwrap();
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    // The first crawls through the junction, so that it holds the connecting
    // lane for long. The head stops close to the line; the last one asks from
    // farther back, because its window grows with its own minimum gap.
    let vehicle = |desired_speed, min_gap| IdmParams {
        desired_speed,
        min_gap,
        length: 4.0,
        ..IdmParams::default()
    };
    // Straight on (road 2), turn (road 3), straight on again: one queue.
    let queue = [
        ("2", 36.0, 2.0, 2.5),
        ("3", 29.0, 12.0, 1.5),
        ("2", 24.5, 12.0, 3.5),
    ];
    let ids: Vec<u64> = queue
        .iter()
        .map(|&(road, u, speed, gap)| {
            let params = vehicle(speed, gap);
            traffic
                .spawn_at(&right_lane("1"), u, 0.0, params, &[road.to_string()])
                .unwrap()
        })
        .collect();
    for _ in 0..60 * 120 {
        traffic.step(&[]);
    }
    let vehicles = traffic.vehicles();
    for id in ids {
        let waiting = vehicles
            .iter()
            .any(|v| v.id == id && v.lane == right_lane("1") && v.speed < 0.1);
        assert!(!waiting, "vehicle {id} is stuck at the junction");
    }
}

/// A stream of vehicles for one connecting lane must not keep the junction from
/// a vehicle bound for another one: the waiting vehicle goes after the one that
/// holds the junction, not after the whole stream.
#[test]
fn a_waiting_vehicle_is_not_starved_by_a_stream_for_another_connection() {
    let graph = sim_map::LaneGraph::from_xodr(include_str!(
        "../../../tests/fixtures/opendrive/junction.xodr"
    ))
    .unwrap();
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    let params = IdmParams {
        length: 4.0,
        ..IdmParams::default()
    };
    // Five vehicles on road 1, all going straight on.
    for u in [36.0, 29.0, 22.0, 15.0, 8.0] {
        traffic
            .spawn_at(&right_lane("1"), u, 0.0, params, &["2".to_string()])
            .unwrap();
    }
    // One on road 2, at the line, bound for road 1's far side.
    let rival = traffic
        .spawn_at(&LaneId::new("2", 0, 1), 36.0, 0.0, params, &[])
        .unwrap();
    let mut crossed_at = None;
    for _ in 0..60 * 60 {
        traffic.step(&[]);
        let vehicles = traffic.vehicles();
        let on_road_1 = vehicles
            .iter()
            .filter(|v| v.lane == right_lane("1"))
            .count();
        let me = vehicles.iter().find(|v| v.id == rival).unwrap();
        if me.junction.is_some() {
            crossed_at = Some(on_road_1);
            break;
        }
    }
    let waiting_behind = crossed_at.expect("the vehicle never entered the junction");
    assert!(
        waiting_behind >= 2,
        "{waiting_behind} of the stream were still queued when it went; it was made to wait for all"
    );
}

/// Movements that do not share road space use the junction together, and ones
/// that cross never do. In the four-way crossing, road 9 (west to east) and 10
/// (east to west) run side by side, and both cross 11 and 12 (south-north and
/// north-south).
#[test]
fn movements_that_do_not_cross_share_the_junction_and_crossing_ones_never_do() {
    let graph = common::crossing();
    let inside_together = |a: &str, b: &str| {
        let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
        for road in [a, b] {
            traffic
                .spawn_at(&right_lane(road), 80.0, 8.0, IdmParams::default(), &[])
                .unwrap();
        }
        let mut together = false;
        for _ in 0..60 * 10 {
            traffic.step(&[]);
            let inside = traffic
                .vehicles()
                .iter()
                .filter(|v| v.junction.is_some())
                .count();
            together |= inside == 2;
        }
        together
    };
    assert!(inside_together("1", "2"), "west and east did not share it");
    assert!(
        inside_together("3", "4"),
        "south and north did not share it"
    );
    assert!(
        !inside_together("1", "3"),
        "west and south crossed inside it"
    );

    // And with traffic coming from everywhere, the two axes are never inside at once.
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(5, 40)).unwrap();
    let mut inside = 0u32;
    for tick in 0..60 * 600 {
        traffic.step(&[]);
        let roads: Vec<String> = traffic
            .vehicles()
            .iter()
            .filter(|v| v.junction.is_some())
            .map(|v| v.lane.road.clone())
            .collect();
        let has = |ids: [&str; 2]| roads.iter().any(|r| ids.contains(&r.as_str()));
        assert!(
            !(has(["9", "10"]) && has(["11", "12"])),
            "tick {tick}: crossing movements are inside together: {roads:?}"
        );
        inside += u32::from(!roads.is_empty());
    }
    assert!(inside > 100, "vehicles do cross the junction: {inside}");
}
