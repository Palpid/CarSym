//! Ticks per second of a world with traffic when managed vehicles drive among
//! it, so that the traffic near them has physical bodies. Run it in release mode:
//! `cargo run --release -p sim-api --example traffic_physics`.
//!
//! It goes through the JSON interface like any client, so the numbers include
//! the cost of the requests (one `advance_simulation` per second of simulated
//! time and one control per vehicle).

use std::time::Instant;

use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits};

const ROADS: usize = 8;
const LENGTH: f64 = 1_000.0;
const TICKS: u32 = 3_000;

/// `ROADS` roads of 1 km along +X, 30 m apart, one driving lane per side.
fn roads() -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\"?><OpenDRIVE><header revMajor=\"1\" revMinor=\"6\" name=\"t\"/>",
    );
    for n in 1..=ROADS {
        let y = 30.0 * (n - 1) as f64;
        xml.push_str(&format!(
            "<road id=\"{n}\" length=\"{LENGTH}\" junction=\"-1\"><planView>\
             <geometry s=\"0\" x=\"0\" y=\"{y}\" hdg=\"0\" length=\"{LENGTH}\"><line/></geometry>\
             </planView><lanes><laneSection s=\"0\">\
             <left><lane id=\"1\" type=\"driving\"><width sOffset=\"0\" a=\"3.5\" b=\"0\" c=\"0\" d=\"0\"/></lane></left>\
             <center><lane id=\"0\" type=\"none\"/></center>\
             <right><lane id=\"-1\" type=\"driving\"><width sOffset=\"0\" a=\"3.5\" b=\"0\" c=\"0\" d=\"0\"/></lane></right>\
             </laneSection></lanes></road>"
        ));
    }
    xml.push_str("</OpenDRIVE>");
    xml
}

fn ask(api: &mut Api, request: Value) -> Value {
    let reply = serde_json::to_value(api.handle_line(&request.to_string())).unwrap();
    assert_eq!(reply["ok"], true, "{request}: {reply}");
    reply["result"].clone()
}

struct Run {
    ticks_per_second: f64,
    bodies_max: u64,
    collisions: u64,
}

fn run(vehicles: u32, managed: usize) -> Run {
    let mut api = Api::new(Limits::default(), FileAccess::Disabled);
    let created = ask(
        &mut api,
        json!({"op": "create_world", "seed": 1, "map": {"xodr": roads()}}),
    );
    let session = created["session_id"].as_str().unwrap().to_string();
    let mut actors = Vec::new();
    for k in 0..managed {
        // Spread over the middle roads, 100 m apart along them.
        let road = 2 + (k * 2) % (ROADS - 3);
        let y = 30.0 * road as f64 - 1.75;
        let x = 150.0 + 100.0 * k as f64;
        let spawned = ask(
            &mut api,
            json!({"op": "spawn_actor", "session_id": session,
                   "at": {"pose": {"x": x, "y": y, "yaw": 0.0}}}),
        );
        actors.push(spawned["actor_id"].as_u64().unwrap());
    }
    ask(
        &mut api,
        json!({"op": "enable_traffic", "session_id": session, "seed": 1, "vehicles": vehicles}),
    );
    let started = Instant::now();
    let mut bodies_max = 0;
    for _ in 0..TICKS / 60 {
        for &actor in &actors {
            let state = ask(
                &mut api,
                json!({"op": "inspect_actor", "session_id": session, "actor_id": actor}),
            );
            let speed = state["actor"]["velocity"]["linear"][0].as_f64().unwrap();
            let throttle = if speed < 10.0 { 0.5 } else { 0.0 };
            ask(
                &mut api,
                json!({"op": "control_vehicle", "session_id": session, "actor_id": actor,
                       "throttle": throttle, "brake": 0.0, "steer": 0.0, "gear": 1}),
            );
        }
        ask(
            &mut api,
            json!({"op": "advance_simulation", "session_id": session, "ticks": 60}),
        );
        let state = ask(
            &mut api,
            json!({"op": "get_traffic", "session_id": session}),
        );
        bodies_max = bodies_max.max(state["bodies"].as_u64().unwrap());
    }
    let seconds = started.elapsed().as_secs_f64();
    let state = ask(
        &mut api,
        json!({"op": "get_traffic", "session_id": session}),
    );
    Run {
        ticks_per_second: f64::from(TICKS) / seconds,
        bodies_max,
        collisions: state["collisions_total"].as_u64().unwrap(),
    }
}

fn main() {
    for (vehicles, managed) in [(200, 0), (200, 1), (200, 4), (256, 4)] {
        let mut runs: Vec<Run> = (0..5).map(|_| run(vehicles, managed)).collect();
        runs.sort_by(|a, b| a.ticks_per_second.total_cmp(&b.ticks_per_second));
        let median = &runs[runs.len() / 2];
        println!(
            "{vehicles:>3} traffic vehicles, {managed} managed: {:>9.0} ticks/s \
             (at most {} bodies, {} hits)",
            median.ticks_per_second, median.bodies_max, median.collisions
        );
    }
}
