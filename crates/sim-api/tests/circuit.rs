//! The included map is drivable: every vehicle completes the loop in both
//! directions and takes every turn of the junction, staying on the road.

mod common;

use common::ok;
use serde_json::json;
use sim_api::VehicleSpec;
use sim_map::{LaneGraph, LaneId, LaneSample};

const SPEED: f64 = 12.0;

fn graph() -> LaneGraph {
    let included = sim_assets::included(&sim_assets::PackageLimits::default()).unwrap();
    included.into_iter().next().unwrap().into_graph()
}

/// Centerline points along `roads`, as `(road, lane)` joined by the lane graph.
fn route(graph: &LaneGraph, lanes: &[(&str, i32)]) -> Vec<LaneSample> {
    let ids: Vec<LaneId> = lanes
        .iter()
        .map(|&(road, lane)| LaneId::new(road, 0, lane))
        .collect();
    for pair in ids.windows(2) {
        let next = graph.successors(&pair[0]).unwrap();
        assert!(next.contains(&pair[1]), "{} -> {}", pair[0], pair[1]);
    }
    ids.iter()
        .flat_map(|id| graph.centerline(id, 0.25).unwrap())
        .collect()
}

struct Drive {
    worst_height: f64,
    worst_lateral: f64,
    highest: f64,
}

/// Follows `points` with a pure pursuit driver that uses only the public
/// operations, from half a car inside the start to 8 m short of the end.
fn drive(vehicle: &str, spec: VehicleSpec, points: &[LaneSample]) -> Drive {
    let mut api = common::api();
    let session = ok(
        &mut api,
        json!({"op": "create_world", "seed": 1, "vehicle": vehicle,
               "map": {"package": "carsym-circuit"}}),
    )["session_id"]
        .clone();
    let first = (spec.chassis_half_extents[0] / 0.25).ceil() as usize + 1;
    let start = points[first].pose;
    let actor = ok(
        &mut api,
        json!({"op": "spawn_actor", "session_id": session,
               "at": {"pose": {"x": start.x, "y": start.y, "z": start.z + spec.rest_height(),
                               "yaw": start.yaw}}}),
    )["actor_id"]
        .clone();
    let mut nearest = first;
    let mut result = Drive {
        worst_height: 0.0,
        worst_lateral: 0.0,
        highest: 0.0,
    };
    for _ in 0..60 * 200 {
        let snapshot = ok(
            &mut api,
            json!({"op": "get_world_snapshot", "session_id": session}),
        );
        let car = &snapshot["snapshot"]["entities"][0];
        let number = |value: &serde_json::Value| value.as_f64().unwrap();
        let (x, y, z) = (
            number(&car["pose"]["x"]),
            number(&car["pose"]["y"]),
            number(&car["pose"]["z"]),
        );
        let yaw = number(&car["pose"]["yaw"]);
        let distance = |i: usize| (points[i].pose.x - x).hypot(points[i].pose.y - y);
        nearest = (nearest..points.len().min(nearest + 20))
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
            .unwrap();
        if nearest + 32 >= points.len() {
            return result;
        }
        let at = points[nearest].pose;
        let across = (y - at.y) * at.yaw.cos() - (x - at.x) * at.yaw.sin();
        result.worst_lateral = result.worst_lateral.max(across.abs());
        result.worst_height = result
            .worst_height
            .max((z - at.z - spec.rest_height()).abs());
        result.highest = result.highest.max(at.z);
        let velocity = &car["velocity"]["linear"];
        let now = number(&velocity[0]).hypot(number(&velocity[1]));
        // Slower where the next ten metres turn.
        let ahead = points[(nearest + 40).min(points.len() - 1)].pose;
        let turn = (ahead.yaw - at.yaw).sin().atan2((ahead.yaw - at.yaw).cos());
        let wanted = SPEED.min(4.0 / turn.abs().max(0.1));
        let reach = 3.0 + 0.2 * now;
        let target = points[(nearest + (reach / 0.25) as usize).min(points.len() - 1)].pose;
        let bearing = (target.y - y).atan2(target.x - x) - yaw;
        let reach = (target.x - x).hypot(target.y - y).max(1.0);
        let angle = (2.0 * spec.wheelbase * bearing.sin() / reach).atan();
        ok(
            &mut api,
            json!({"op": "control_vehicle", "session_id": session, "actor_id": actor,
                   "throttle": (0.5 * (wanted - now)).clamp(0.0, 1.0),
                   "brake": (0.2 * (now - wanted - 0.5)).clamp(0.0, 1.0),
                   "steer": (angle / spec.max_steer_angle).clamp(-1.0, 1.0)}),
        );
        let advanced = ok(
            &mut api,
            json!({"op": "advance_simulation", "session_id": session, "ticks": 1}),
        );
        let events = advanced["events"].to_string();
        assert!(
            !events.contains("collision"),
            "at ({x:.1}, {y:.1}): {events}"
        );
    }
    panic!("{vehicle} stopped at point {nearest} of {}", points.len());
}

fn vehicles() -> Vec<(&'static str, VehicleSpec)> {
    ["sedan", "compact", "van"]
        .map(|id| (id, sim_api::vehicle(id).unwrap()))
        .to_vec()
}

fn on_the_road(name: &str, drive: &Drive) {
    // The narrowest lane is 4 m wide and the widest vehicle 2 m.
    assert!(drive.worst_lateral < 1.0, "{name}: {}", drive.worst_lateral);
    assert!(drive.worst_height < 0.08, "{name}: {}", drive.worst_height);
}

#[test]
fn every_vehicle_completes_the_loop_in_both_directions() {
    let graph = graph();
    // The last road is repeated so that the whole start line is crossed.
    let anticlockwise = route(
        &graph,
        &[
            ("1", -1),
            ("10", -1),
            ("2", -1),
            ("4", -1),
            ("5", -1),
            ("6", -1),
            ("1", -1),
        ],
    );
    let clockwise = route(
        &graph,
        &[
            ("2", 1),
            ("10", 1),
            ("1", 1),
            ("6", 1),
            ("5", 1),
            ("4", 1),
            ("2", 1),
        ],
    );
    for (id, spec) in vehicles() {
        for (way, points) in [("anticlockwise", &anticlockwise), ("clockwise", &clockwise)] {
            let result = drive(id, spec, points);
            on_the_road(&format!("{id} {way}"), &result);
            assert!((result.highest - 8.0).abs() < 0.01, "{}", result.highest);
        }
    }
}

#[test]
fn every_turn_of_the_junction_is_driveable() {
    let graph = graph();
    let turns: [&[(&str, i32)]; 4] = [
        &[("1", -1), ("11", -1), ("3", -1)],
        &[("2", 1), ("12", -1), ("3", -1)],
        &[("3", 1), ("11", 1), ("1", 1)],
        &[("3", 1), ("12", 1), ("2", -1)],
    ];
    for turn in turns {
        let points = route(&graph, turn);
        for (id, spec) in vehicles() {
            on_the_road(&format!("{id} {turn:?}"), &drive(id, spec, &points));
        }
    }
}

/// Full throttle up the climbing straight and no steering: the car leaves the
/// corner at the top at speed, where the road is 7 to 8 m above the ground.
#[test]
fn a_car_leaving_the_high_corner_at_speed_is_stopped_by_the_barrier() {
    let graph = graph();
    // The corner that ends road 4 turns left about this point, with a radius of
    // 30 m; the barrier on its outside is 6.2 m further out.
    let (centre, radius, rail) = ((160.0_f64, 90.0_f64), 30.0, 36.2);
    for (id, spec) in vehicles() {
        let mut api = common::api();
        let session = ok(
            &mut api,
            json!({"op": "create_world", "seed": 1, "vehicle": id,
                   "map": {"package": "carsym-circuit"}}),
        )["session_id"]
            .clone();
        let listed = ok(
            &mut api,
            json!({"op": "get_obstacles", "session_id": session}),
        );
        let obstacles = listed["obstacles"].as_array().unwrap().clone();
        ok(
            &mut api,
            json!({"op": "spawn_actor", "session_id": session,
                   "at": {"lane": {"road": "4", "section": 0, "lane": -1, "s": 50.0}}}),
        );
        ok(
            &mut api,
            json!({"op": "control_vehicle", "session_id": session, "actor_id": 1,
                   "throttle": 1.0}),
        );
        let (mut hit, mut speed_before, mut fastest) = (None, 0.0_f64, 0.0_f64);
        for tick in 0..60 * 10 {
            let advanced = ok(
                &mut api,
                json!({"op": "advance_simulation", "session_id": session, "ticks": 1}),
            );
            let state = ok(
                &mut api,
                json!({"op": "get_world_snapshot", "session_id": session}),
            );
            let car = &state["snapshot"]["entities"][0];
            let number = |value: &serde_json::Value| value.as_f64().unwrap();
            let (x, y, z) = (
                number(&car["pose"]["x"]),
                number(&car["pose"]["y"]),
                number(&car["pose"]["z"]),
            );
            let velocity = &car["velocity"]["linear"];
            let speed = number(&velocity[0]).hypot(number(&velocity[1]));
            fastest = fastest.max(speed);
            for event in advanced["events"].as_array().unwrap() {
                if event["type"] == "collision" && hit.is_none() {
                    assert_eq!(event["other"]["kind"], "obstacle", "{id}: {event}");
                    let index = event["other"]["index"].as_u64().unwrap() as usize;
                    assert_eq!(obstacles[index]["kind"], "barrier", "{id}: {event}");
                    hit = Some((tick, speed_before));
                }
            }
            speed_before = speed;
            if y < centre.1 {
                continue;
            }
            // Distance along road 4 for the corner, and the road there.
            let angle = (y - centre.1).atan2(x - centre.0);
            let s = (107.123_889_803_847 + radius * angle).min(154.24);
            let road = graph.road_point("4", s.max(0.0), 0.0).unwrap().z;
            let from_centre = (x - centre.0).hypot(y - centre.1);
            if x > centre.0 {
                // Never through the barrier, over it or under the road.
                assert!(from_centre < rail, "{id} at tick {tick}: {from_centre}");
                let height = z - road - spec.rest_height();
                assert!(height.abs() < 0.6, "{id} at tick {tick}: {height}");
                let q = &car["orientation"];
                let up = 1.0 - 2.0 * (number(&q["x"]).powi(2) + number(&q["y"]).powi(2));
                assert!(up > 0.8, "{id} at tick {tick}: tipped, {up}");
            }
        }
        let (_, speed) = hit.unwrap_or_else(|| panic!("{id}: no collision, {fastest} m/s"));
        assert!(speed > 15.0, "{id}: only {speed} m/s");
    }
}
