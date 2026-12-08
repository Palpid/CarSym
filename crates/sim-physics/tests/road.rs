//! Driving on the road surface generated from OpenDRIVE: spawning at the height
//! of any lane, standing still on a slope and following lanes across seams,
//! crests and junctions without bumps, launches or falls.

use std::sync::Arc;

use sim_core::{
    Command, CommandOutcome, EntityId, EntitySnapshot, Event, InputCommand, Pose, SimError,
    WorldConfig,
};
use sim_map::{DrivingDirection, LaneGraph, LaneId, SurfaceLimits};
use sim_physics::{Scene, Simulation, VehicleSpec};

const SECOND: u32 = 60;

fn graph(name: &str) -> LaneGraph {
    let path = format!(
        "{}/../../tests/fixtures/opendrive/{name}.xodr",
        env!("CARGO_MANIFEST_DIR")
    );
    LaneGraph::from_xodr(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn simulation(graph: &LaneGraph) -> Simulation {
    let surface = graph.surface(SurfaceLimits::default()).unwrap();
    let scene = Scene {
        surface: Some(Arc::new(surface.mesh)),
        ..Scene::default()
    };
    Simulation::new(WorldConfig::new(1), VehicleSpec::default(), &scene).unwrap()
}

fn spawn(sim: &mut Simulation, pose: Pose) -> Result<EntityId, SimError> {
    sim.apply(Command::Spawn { pose })
        .map(|outcome| match outcome {
            CommandOutcome::Spawned { actor_id } => actor_id,
            other => panic!("{other:?}"),
        })
}

/// Spawns standing on `lane` at road coordinate `s`, heading with traffic.
fn spawn_on(sim: &mut Simulation, graph: &LaneGraph, lane: &LaneId, s: f64) -> EntityId {
    let at = graph.sample(lane, s).unwrap().pose;
    let pose = sim.resting_pose(at.x, at.y, at.yaw, Some(at.z));
    spawn(sim, pose).unwrap_or_else(|error| panic!("{lane} s={s}: {error}"))
}

fn control(sim: &mut Simulation, actor_id: EntityId, throttle: f64, brake: f64, steer: f64) {
    let input = InputCommand {
        tick: sim.tick(),
        actor_id,
        throttle,
        brake,
        steer,
        gear: 1,
    };
    sim.apply(Command::Input(input)).unwrap();
}

fn entity(sim: &Simulation, id: EntityId) -> EntitySnapshot {
    let entities = sim.snapshot().entities;
    entities.into_iter().find(|e| e.id == id).unwrap()
}

fn collisions(events: &[Event]) -> Vec<Event> {
    events
        .iter()
        .filter(|e| matches!(e, Event::Collision { .. }))
        .copied()
        .collect()
}

/// Height of the chassis centre when standing on a road at `z` with `grade`.
fn standing(z: f64, grade: f64) -> f64 {
    z + VehicleSpec::default().rest_height() * (1.0 + grade * grade).sqrt()
}

/// Pitch about the body's left axis, positive nose down.
fn pitch(car: &EntitySnapshot) -> f64 {
    let q = car.orientation;
    (2.0 * (q.w * q.y - q.z * q.x)).clamp(-1.0, 1.0).asin()
}

#[test]
fn a_spawn_on_a_slope_stands_at_the_height_and_pitch_of_the_road() {
    let graph = graph("hill");
    let mut sim = simulation(&graph);
    // Climbing at 8 % along +X, z = 0.8 + 0.08 (s - 40).
    let id = spawn_on(&mut sim, &graph, &LaneId::new("1", 0, -1), 60.0);
    let car = entity(&sim, id);
    assert!((car.pose.z - standing(2.4, 0.08)).abs() < 0.005, "{car:?}");
    assert!((pitch(&car) + 0.08_f64.atan()).abs() < 0.002, "{car:?}");
    assert!(car.pose.yaw.abs() < 1e-9);
}

#[test]
fn braked_vehicles_do_not_creep_on_a_slope() {
    // Nose up, nose down, and across the slope.
    for yaw in [0.0, std::f64::consts::PI, std::f64::consts::FRAC_PI_2] {
        let graph = graph("hill");
        let mut sim = simulation(&graph);
        let pose = sim.resting_pose(60.0, 0.0, yaw, Some(2.4));
        let id = spawn(&mut sim, pose).unwrap();
        control(&mut sim, id, 0.0, 1.0, 0.0);
        for _ in 0..5 * SECOND {
            sim.step();
        }
        let settled = entity(&sim, id).pose;
        for _ in 0..60 * SECOND {
            sim.step();
        }
        let later = entity(&sim, id).pose;
        let moved = (later.x - settled.x).hypot(later.y - settled.y);
        assert!(moved < 0.01, "yaw {yaw}: moved {moved} m in a minute");
    }
}

#[test]
fn a_vehicle_left_in_neutral_rolls_downhill() {
    let graph = graph("hill");
    let mut sim = simulation(&graph);
    let id = spawn_on(&mut sim, &graph, &LaneId::new("1", 0, -1), 60.0);
    for _ in 0..3 * SECOND {
        sim.step();
    }
    assert!(entity(&sim, id).pose.x < 59.0);
}

#[test]
fn every_driving_lane_can_be_spawned_on() {
    for name in [
        "straight",
        "flat",
        "link",
        "junction",
        "hill",
        "hill-junction",
        "curve",
    ] {
        let graph = graph(name);
        for lane in graph.lanes() {
            let length = lane.s_end - lane.s_start;
            for fraction in [0.2, 0.5, 0.8] {
                let s = lane.s_start + fraction * length;
                let mut sim = simulation(&graph);
                let id = spawn_on(&mut sim, &graph, &lane.id, s);
                control(&mut sim, id, 0.0, 1.0, 0.0);
                let start = entity(&sim, id).pose;
                let events: Vec<Event> = (0..2 * SECOND).flat_map(|_| sim.step()).collect();
                let car = entity(&sim, id).pose;
                assert_eq!(collisions(&events), [], "{name} {} s={s}", lane.id);
                assert!(
                    (car.z - start.z).abs() < 0.02
                        && (car.x - start.x).hypot(car.y - start.y) < 0.05,
                    "{name} {} s={s}: {start:?} -> {car:?}",
                    lane.id
                );
            }
        }
    }
}

#[test]
fn spawns_off_the_surface_or_inside_it_are_refused() {
    let graph = graph("hill");
    let mut sim = simulation(&graph);
    let at = |z| Pose {
        x: 60.0,
        y: -1.75,
        z,
        yaw: 0.0,
    };
    for z in [standing(2.4, 0.08) + 3.0, 500.0] {
        assert!(
            matches!(
                spawn(&mut sim, at(z)),
                Err(SimError::SpawnUnsupported { .. })
            ),
            "{z}"
        );
    }
    for z in [2.4, 2.9] {
        assert!(
            matches!(
                spawn(&mut sim, at(z)),
                Err(SimError::SpawnBelowGround { .. })
            ),
            "{z}"
        );
    }
    assert!(sim.snapshot().entities.is_empty());
}

/// The centreline of a chain of lanes, in driving order.
fn route(graph: &LaneGraph, lanes: &[(&str, i32)]) -> Vec<Pose> {
    let mut route = Vec::new();
    let mut previous: Option<LaneId> = None;
    for &(road, lane) in lanes {
        let id = LaneId::new(road, 0, lane);
        if let Some(from) = &previous {
            assert!(graph.successors(from).unwrap().contains(&id), "{from} {id}");
        }
        route.extend(
            graph
                .centerline(&id, 0.25)
                .unwrap()
                .into_iter()
                .map(|s| s.pose),
        );
        previous = Some(id);
    }
    route
}

#[derive(Default)]
struct Drive {
    /// Largest distance of the chassis above or below where it would stand.
    height_error: f64,
    /// Largest distance sideways from the centreline.
    lateral_error: f64,
    collisions: Vec<Event>,
    finished: bool,
    ticks: u32,
}

/// Follows `route` with a pure pursuit steering, holding `speed`.
fn follow(sim: &mut Simulation, id: EntityId, route: &[Pose], speed: f64) -> Drive {
    let spec = VehicleSpec::default();
    let mut drive = Drive::default();
    let mut nearest = 0;
    let distance = |a: &Pose, b: &Pose| (a.x - b.x).hypot(a.y - b.y);
    while drive.ticks < 120 * SECOND {
        let car = entity(sim, id);
        // The closest of the next few points: where two lanes meet, the points
        // may step back by a fraction of a millimetre.
        nearest = (nearest..route.len().min(nearest + 20))
            .min_by(|&a, &b| {
                distance(&route[a], &car.pose).total_cmp(&distance(&route[b], &car.pose))
            })
            .unwrap_or(nearest);
        // Stop short of the end, where the road itself ends.
        if nearest + 40 >= route.len() {
            drive.finished = true;
            break;
        }
        let at = route[nearest];
        let along = (car.pose.x - at.x) * at.yaw.cos() + (car.pose.y - at.y) * at.yaw.sin();
        let across = (car.pose.y - at.y) * at.yaw.cos() - (car.pose.x - at.x) * at.yaw.sin();
        let next = route[nearest + 1];
        let grade = (next.z - at.z) / distance(&next, &at).max(1e-9);
        let expected = standing(at.z + grade * along, grade);
        drive.height_error = drive.height_error.max((car.pose.z - expected).abs());
        drive.lateral_error = drive.lateral_error.max(across.abs());

        let velocity = car.velocity.linear;
        let now = velocity[0].hypot(velocity[1]);
        let ahead = 3.0 + 0.3 * now;
        let target = route[(nearest + (ahead / 0.25) as usize).min(route.len() - 1)];
        let bearing = (target.y - car.pose.y).atan2(target.x - car.pose.x) - car.pose.yaw;
        let reach = distance(&target, &car.pose).max(1.0);
        let angle = (2.0 * spec.wheelbase * bearing.sin() / reach).atan();
        let steer = (angle / spec.max_steer_angle).clamp(-1.0, 1.0);
        let throttle = (0.5 * (speed - now)).clamp(0.0, 1.0);
        let brake = (0.2 * (now - speed - 0.5)).clamp(0.0, 1.0);
        control(sim, id, throttle, brake, steer);
        drive.collisions.extend(collisions(&sim.step()));
        drive.ticks += 1;
    }
    drive
}

fn drive_route(map: &str, lanes: &[(&str, i32)], speed: f64) -> Drive {
    let graph = graph(map);
    let mut sim = simulation(&graph);
    let route = route(&graph, lanes);
    let first = graph.lane(&LaneId::new(lanes[0].0, 0, lanes[0].1)).unwrap();
    let s = match first.direction {
        DrivingDirection::Forward => first.s_start + 3.0,
        DrivingDirection::Backward => first.s_end - 3.0,
    };
    let id = spawn_on(&mut sim, &graph, &first.id, s);
    follow(&mut sim, id, &route, speed)
}

fn assert_clean(drive: &Drive, name: &str, height: f64, lateral: f64) {
    println!(
        "{name}: height error {:.3} m, lateral {:.3} m, {} ticks",
        drive.height_error, drive.lateral_error, drive.ticks
    );
    assert!(drive.finished, "{name}: did not arrive");
    assert_eq!(drive.collisions, [], "{name}");
    assert!(
        drive.height_error < height,
        "{name}: {}",
        drive.height_error
    );
    assert!(
        drive.lateral_error < lateral,
        "{name}: {}",
        drive.lateral_error
    );
}

#[test]
fn drives_over_the_hill_across_a_seam_and_round_the_curve() {
    for speed in [8.0, 15.0] {
        let drive = drive_route("hill", &[("1", -1), ("2", -1)], speed);
        assert_clean(&drive, &format!("hill at {speed}"), 0.05, 0.6);
        let back = drive_route("hill", &[("2", 1), ("1", 1)], speed);
        assert_clean(&back, &format!("hill back at {speed}"), 0.05, 0.6);
    }
}

#[test]
fn drives_through_the_junction_straight_and_turning() {
    for map in ["junction", "hill-junction"] {
        for lanes in [
            [("1", -1), ("4", -1), ("2", -1)],
            [("1", -1), ("5", -1), ("3", -1)],
            [("2", 1), ("6", 1), ("1", 1)],
        ] {
            let drive = drive_route(map, &lanes, 6.0);
            assert_clean(&drive, &format!("{map} {lanes:?}"), 0.05, 0.9);
        }
    }
}

#[test]
fn drives_a_climbing_curve_with_clothoids() {
    for lanes in [[("1", -1)], [("1", 1)]] {
        let drive = drive_route("curve", &lanes, 9.0);
        assert_clean(&drive, &format!("curve {lanes:?}"), 0.05, 0.8);
    }
}

#[test]
fn a_run_on_a_map_repeats_exactly() {
    let run = || {
        let graph = graph("hill-junction");
        let mut sim = simulation(&graph);
        let id = spawn_on(&mut sim, &graph, &LaneId::new("1", 0, -1), 3.0);
        control(&mut sim, id, 0.8, 0.0, 0.05);
        (0..5 * SECOND)
            .map(|_| {
                sim.step();
                serde_json::to_string(&sim.snapshot()).unwrap()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}
