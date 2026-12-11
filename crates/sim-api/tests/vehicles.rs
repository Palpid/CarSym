//! The vehicle catalogue through the API: it lists what the file says, and a
//! world built from a row has the size, wheelbase and mass of that row.

mod common;

use common::{call, ok};
use serde_json::{Value, json};
use sim_api::VehicleSpec;

fn rows(api: &mut sim_api::Api) -> Vec<Value> {
    let catalogue = ok(api, json!({"op": "list_vehicle_catalogue"}));
    catalogue["vehicles"].as_array().unwrap().clone()
}

fn num(row: &Value, field: &str) -> f64 {
    row[field]
        .as_f64()
        .unwrap_or_else(|| panic!("{field} of {row}"))
}

#[test]
fn the_catalogue_is_listed_with_its_sources_and_estimates() {
    let mut api = common::api();
    let catalogue = ok(&mut api, json!({"op": "list_vehicle_catalogue"}));
    assert_eq!(catalogue["id"], "carla-vehicles");
    assert_eq!(
        catalogue["attribution"],
        "CARLA Simulator, CVC/UAB, https://carla.org"
    );
    assert!(catalogue["source"].as_str().unwrap().contains("0.9.16"));
    for field in ["wheelbase", "mass"] {
        assert!(catalogue["estimate_methods"][field].is_string(), "{field}");
    }
    let rows = rows(&mut api);
    assert_eq!(rows.len(), 39);
    let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert!(ids.is_sorted(), "ordered by id");
    let sedan = rows.iter().find(|r| r["id"] == "electric-sedan").unwrap();
    assert_eq!(sedan["provenance"], "vehicle.tesla.model3");
    assert_eq!(sedan["class"], "car");
    assert_eq!(
        (num(sedan, "length_m"), num(sedan, "mass_kg")),
        (4.79, 1850.0)
    );
    assert_eq!(sedan["drivable"], true);
    // Seven of them have two wheels, which the physics does not drive.
    let two_wheeled: Vec<&str> = rows
        .iter()
        .filter(|r| r["drivable"] == false)
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(two_wheeled.len(), 7, "{two_wheeled:?}");
    assert!(two_wheeled.iter().all(|id| {
        let row = rows.iter().find(|r| r["id"] == *id).unwrap();
        row["wheels"] == 2
    }));
    // The same request twice gives the same answer.
    assert_eq!(
        ok(&mut api, json!({"op": "list_vehicle_catalogue"})),
        catalogue
    );
}

#[test]
fn list_vehicles_adds_the_drivable_rows_after_the_hand_picked_ones() {
    let mut api = common::api();
    let list = ok(&mut api, json!({"op": "list_vehicles"}));
    let vehicles = list["vehicles"].as_array().unwrap();
    let rows = rows(&mut api);
    let drivable: Vec<&Value> = rows.iter().filter(|r| r["drivable"] == true).collect();
    assert_eq!(vehicles.len(), 3 + drivable.len());
    assert_eq!(vehicles[0]["id"], "sedan");
    assert!(vehicles[..3].iter().all(|v| v.get("catalogue").is_none()));
    for (vehicle, row) in vehicles[3..].iter().zip(&drivable) {
        assert_eq!(vehicle["id"], row["id"]);
        assert_eq!(vehicle["catalogue"]["provenance"], row["provenance"]);
    }
}

#[test]
fn a_catalogue_vehicle_has_the_dimensions_of_its_row() {
    let mut api = common::api();
    for row in rows(&mut api).iter().filter(|r| r["drivable"] == true) {
        let id = row["id"].as_str().unwrap();
        let spec = sim_api::vehicle(id).unwrap();
        let [x, y, z] = spec.chassis_half_extents;
        assert_eq!(
            (2.0 * x, 2.0 * y, 2.0 * z, spec.wheelbase, spec.mass_kg),
            (
                num(row, "length_m"),
                num(row, "width_m"),
                num(row, "height_m"),
                num(row, "wheelbase_m"),
                num(row, "mass_kg"),
            ),
            "{id}"
        );
        assert_eq!(spec.validate(), Ok(()), "{id}");
    }
}

#[test]
fn a_world_spawns_a_catalogue_vehicle_at_rest_on_the_ground() {
    let mut api = common::api();
    for row in rows(&mut api).iter().filter(|r| r["drivable"] == true) {
        let id = row["id"].as_str().unwrap();
        let created = ok(
            &mut api,
            json!({"op": "create_world", "seed": 1, "vehicle": id}),
        );
        assert_eq!(created["vehicle"], id);
        let session = created["session_id"].clone();
        let at = json!({"pose": {"x": 0, "y": 0, "yaw": 0}});
        let spawned = ok(
            &mut api,
            json!({"op": "spawn_actor", "session_id": session, "at": at}),
        );
        let spec: VehicleSpec = sim_api::vehicle(id).unwrap();
        assert_eq!(
            spawned["pose"]["z"].as_f64().unwrap(),
            spec.rest_height(),
            "{id}"
        );
        let advanced = ok(
            &mut api,
            json!({"op": "advance_simulation", "session_id": session, "ticks": 300}),
        );
        assert!(
            !advanced["events"].to_string().contains("collision"),
            "{id}: {advanced}"
        );
        let snapshot = ok(
            &mut api,
            json!({"op": "get_world_snapshot", "session_id": session}),
        );
        let z = snapshot["snapshot"]["entities"][0]["pose"]["z"]
            .as_f64()
            .unwrap();
        assert!((z - spec.rest_height()).abs() < 0.1, "{id} settled at {z}");
        ok(
            &mut api,
            json!({"op": "destroy_world", "session_id": session}),
        );
    }
}

#[test]
fn a_two_wheeled_or_unknown_vehicle_is_refused_with_a_hint() {
    let mut api = common::api();
    for id in ["scooter", "road-bicycle", "no-such-vehicle"] {
        let request = json!({"op": "create_world", "seed": 1, "vehicle": id});
        assert_eq!(
            call(&mut api, request),
            Err("invalid_argument".into()),
            "{id}"
        );
    }
    let reply =
        serde_json::to_value(api.handle_line(
            &json!({"op": "create_world", "seed": 1, "vehicle": "scooter"}).to_string(),
        ))
        .unwrap();
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("cannot be driven"), "{message}");
}
