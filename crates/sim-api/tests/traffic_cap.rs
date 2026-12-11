//! The most traffic vehicles a world accepts (H2-6): the default cap, that it
//! is enforced both ways, and that a caller-chosen limit is too. No timing
//! here: how fast that many vehicles run is measured by the `traffic_physics`
//! example, not asserted in the suite.

mod common;

use common::{call, ok};
use serde_json::json;
use sim_api::{Api, FileAccess, Limits};

/// Twelve unconnected 1 km roads with one lane per side: room for about 3 000
/// vehicles at rest, more than the default cap.
fn roads() -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\"?><OpenDRIVE><header revMajor=\"1\" revMinor=\"6\" name=\"t\"/>",
    );
    for n in 1..=12 {
        let y = 30.0 * f64::from(n);
        xml.push_str(&format!(
            "<road id=\"{n}\" length=\"1000\" junction=\"-1\"><planView>\
             <geometry s=\"0\" x=\"0\" y=\"{y}\" hdg=\"0\" length=\"1000\"><line/></geometry>\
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

fn world(api: &mut Api) -> String {
    let created = ok(
        api,
        json!({"op": "create_world", "seed": 1, "map": {"xodr": roads()}}),
    );
    created["session_id"].as_str().unwrap().to_string()
}

fn enable(api: &mut Api, session: &str, vehicles: u32) -> Result<serde_json::Value, String> {
    call(
        api,
        json!({"op": "enable_traffic", "session_id": session, "seed": 1, "vehicles": vehicles}),
    )
}

#[test]
fn the_default_cap_is_2048_and_the_core_can_hold_it() {
    let cap = Limits::default().max_traffic_vehicles;
    assert_eq!(cap, 2_048);
    assert!(cap <= sim_traffic::MAX_VEHICLES);
}

#[test]
fn the_cap_is_accepted_and_one_more_is_refused() {
    let mut api = Api::new(Limits::default(), FileAccess::Disabled);
    let session = world(&mut api);
    let cap = u32::try_from(Limits::default().max_traffic_vehicles).unwrap();
    assert_eq!(
        enable(&mut api, &session, cap + 1),
        Err("limit_exceeded".into())
    );
    // The refusal left no traffic behind.
    assert_eq!(
        call(
            &mut api,
            json!({"op": "get_traffic", "session_id": session})
        )
        .unwrap_err(),
        "invalid_argument"
    );
    let enabled = enable(&mut api, &session, cap).unwrap();
    assert_eq!(enabled["vehicles"], cap);
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 30}),
    );
    let state = ok(
        &mut api,
        json!({"op": "get_traffic", "session_id": session}),
    );
    assert_eq!(state["vehicles"].as_array().unwrap().len(), cap as usize);
}

#[test]
fn a_limit_chosen_by_the_caller_is_the_one_enforced() {
    let limits = Limits {
        max_traffic_vehicles: 10,
        ..Limits::default()
    };
    let mut api = Api::new(limits, FileAccess::Disabled);
    let session = world(&mut api);
    assert_eq!(enable(&mut api, &session, 11), Err("limit_exceeded".into()));
    assert!(enable(&mut api, &session, 10).is_ok());
}

#[test]
fn a_limit_above_what_the_core_holds_is_refused_not_a_panic() {
    let limits = Limits {
        max_traffic_vehicles: 1_000_000,
        ..Limits::default()
    };
    let mut api = Api::new(limits, FileAccess::Disabled);
    let session = world(&mut api);
    let beyond = u32::try_from(sim_traffic::MAX_VEHICLES).unwrap() + 1;
    assert_eq!(
        enable(&mut api, &session, beyond),
        Err("limit_exceeded".into())
    );
}
