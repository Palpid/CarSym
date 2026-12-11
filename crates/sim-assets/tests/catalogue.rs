//! The vehicle catalogue is validated like any other untrusted file, and the one
//! that ships carries no maker name.

use serde_json::{Value, json};
use sim_assets::{AssetError, CatalogueLimits, VehicleCatalogue};

fn included() -> Value {
    serde_json::from_str(include_str!("../../../assets/vehicles/carla-vehicles.json")).unwrap()
}

fn parse(value: &Value) -> Result<VehicleCatalogue, AssetError> {
    VehicleCatalogue::parse(&value.to_string(), &CatalogueLimits::default())
}

/// The included catalogue with `change` applied to its first vehicle.
fn with_first(change: impl FnOnce(&mut Value)) -> Result<VehicleCatalogue, AssetError> {
    let mut value = included();
    change(&mut value["vehicles"][0]);
    parse(&value)
}

#[test]
fn the_included_catalogue_is_valid_and_ordered() {
    let catalogue = VehicleCatalogue::included().unwrap();
    assert_eq!(catalogue.id, "carla-vehicles");
    assert_eq!(catalogue.vehicles.len(), 39);
    let ids: Vec<_> = catalogue.vehicles.iter().map(|v| &v.id).collect();
    assert!(ids.is_sorted(), "ordered by id");
    assert_eq!(
        catalogue.find("electric-sedan").unwrap().provenance,
        "vehicle.tesla.model3"
    );
}

#[test]
fn reading_it_twice_gives_the_same_catalogue() {
    assert_eq!(
        VehicleCatalogue::included().unwrap(),
        VehicleCatalogue::included().unwrap()
    );
}

#[test]
fn bad_numbers_are_rejected() {
    // Each makes the first vehicle ("ambulance", a van of 6.37 x 2.35 x 2.43 m).
    let cases = [
        ("length_m", json!(0.0)),
        ("length_m", json!(-4.0)),
        ("width_m", json!(100.0)),
        ("height_m", json!(0.1)),
        ("mass_kg", json!(0.0)),
        ("mass_kg", json!(-1500.0)),
        ("mass_kg", json!(1.0e9)),
        ("wheelbase_m", json!(0.0)),
        ("wheelbase_m", json!(6.37)),
        ("wheelbase_m", json!(10.0)),
    ];
    for (field, value) in cases {
        let result = with_first(|v| v[field] = value.clone());
        assert!(
            matches!(result, Err(AssetError::Catalogue(_))),
            "{field} = {value}: {result:?}"
        );
    }
}

#[test]
fn a_number_that_is_not_a_number_is_rejected() {
    for text in ["\"4\"", "null", "[4]"] {
        let source = serde_json::to_string_pretty(&included()).unwrap().replacen(
            "\"length_m\": 6.37",
            &format!("\"length_m\": {text}"),
            1,
        );
        assert!(
            VehicleCatalogue::parse(&source, &CatalogueLimits::default()).is_err(),
            "{text}"
        );
    }
}

#[test]
fn wheels_must_agree_with_the_class() {
    assert!(with_first(|v| v["wheels"] = json!(2)).is_err());
    assert!(with_first(|v| v["class"] = json!("bicycle")).is_err());
    assert!(with_first(|v| v["class"] = json!("hovercraft")).is_err());
}

#[test]
fn unknown_and_missing_fields_are_rejected() {
    assert!(with_first(|v| v["logo"] = json!("x.png")).is_err());
    assert!(with_first(|v| drop(v.as_object_mut().unwrap().remove("provenance"))).is_err());
}

#[test]
fn the_order_and_the_names_are_unique() {
    let mut value = included();
    value["vehicles"].as_array_mut().unwrap().swap(0, 1);
    assert!(matches!(parse(&value), Err(AssetError::Catalogue(_))));

    let mut value = included();
    let first = value["vehicles"][0].clone();
    value["vehicles"].as_array_mut().unwrap().insert(0, first);
    assert!(matches!(parse(&value), Err(AssetError::Catalogue(_))));

    let same_name = with_first(|v| v["name"] = json!("city bicycle"));
    assert!(same_name.is_err(), "another vehicle already has that name");
    assert!(with_first(|v| v["id"] = json!("Bad Id")).is_err());
    assert!(with_first(|v| v["name"] = json!("")).is_err());
}

#[test]
fn an_estimate_needs_its_method() {
    let mut value = included();
    value["estimate_methods"]
        .as_object_mut()
        .unwrap()
        .remove("mass");
    assert!(matches!(parse(&value), Err(AssetError::Catalogue(_))));
    assert!(with_first(|v| v["estimated"] = json!(["mass", "wheelbase"])).is_err());
    assert!(with_first(|v| v["estimated"] = json!(["colour"])).is_err());
    assert!(with_first(|v| v["estimated"] = json!([])).is_ok());
}

#[test]
fn the_version_of_the_format_and_the_size_are_checked() {
    let mut value = included();
    value["schema_version"] = json!(2);
    assert!(matches!(parse(&value), Err(AssetError::Unsupported(_))));
    value.as_object_mut().unwrap().remove("schema_version");
    assert!(matches!(parse(&value), Err(AssetError::Catalogue(_))));

    let text = included().to_string();
    let small = CatalogueLimits {
        max_bytes: text.len() - 1,
        ..CatalogueLimits::default()
    };
    assert!(matches!(
        VehicleCatalogue::parse(&text, &small),
        Err(AssetError::Limit { .. })
    ));
    let few = CatalogueLimits {
        max_vehicles: 38,
        ..CatalogueLimits::default()
    };
    assert!(matches!(
        VehicleCatalogue::parse(&text, &few),
        Err(AssetError::Limit { .. })
    ));
    assert!(VehicleCatalogue::parse("{", &CatalogueLimits::default()).is_err());
}

/// Maker and model names that the catalogue must never show. Words, compared
/// without case; `provenance` is the one field that may name a blueprint.
const BRANDS: &[&str] = &[
    "audi",
    "bmw",
    "bh",
    "carlamotors",
    "carlacola",
    "chevrolet",
    "citroen",
    "diamondback",
    "dodge",
    "ford",
    "gazelle",
    "harley",
    "jeep",
    "kawasaki",
    "lincoln",
    "mercedes",
    "micro",
    "microlino",
    "mini",
    "mitsubishi",
    "nissan",
    "seat",
    "tesla",
    "toyota",
    "vespa",
    "volkswagen",
    "yamaha",
    "a2",
    "tt",
    "etron",
    "crossbike",
    "century",
    "omafiets",
    "charger",
    "crown",
    "impala",
    "mustang",
    "cybertruck",
    "model3",
    "mkz",
    "sprinter",
    "patrol",
    "micra",
    "leon",
    "prius",
    "wrangler",
    "rubicon",
    "ninja",
    "yzf",
    "zx125",
    "c3",
    "t2",
    "cooper",
    "grandtourer",
    "firetruck",
];

#[test]
fn no_user_facing_text_names_a_maker_or_a_model() {
    let catalogue = VehicleCatalogue::included().unwrap();
    let mut texts = vec![
        catalogue.id.clone(),
        catalogue.license.clone(),
        catalogue.attribution.clone(),
    ];
    texts.extend(catalogue.estimate_methods.values().cloned());
    for vehicle in &catalogue.vehicles {
        texts.push(vehicle.id.clone());
        texts.push(vehicle.name.clone());
        texts.push(format!("{:?}", vehicle.class));
    }
    for text in texts {
        for word in text.to_lowercase().split(|c: char| !c.is_alphanumeric()) {
            assert!(!BRANDS.contains(&word), "`{word}` in `{text}`");
        }
    }
}
