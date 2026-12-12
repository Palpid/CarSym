//! Materials, texture sources, the deny-list and the container.

mod common;

use std::collections::BTreeMap;

use carla_art::container::{self, ContainerError, ReadLimits};
use carla_art::deny::{BRANDS, denied_word, deny_reason};
use carla_art::material::{MaterialClass, Slot, read_material, slot_of};
use carla_art::texture::{TextureError, source_png};
use carla_art::uasset::Package;
use common::*;

#[test]
fn parameter_and_texture_names_map_to_fixed_slots() {
    assert_eq!(slot_of("BaseColor"), Slot::BaseColor);
    assert_eq!(slot_of("T_wall_d"), Slot::BaseColor);
    assert_eq!(slot_of("Normal"), Slot::Normal);
    assert_eq!(slot_of("T_wall_n"), Slot::Normal);
    assert_eq!(slot_of("AO / Roughness / Metallic / Emissive"), Slot::Orm);
    assert_eq!(slot_of("T_wall_ORME"), Slot::Orm);
    assert_eq!(slot_of("Emissive"), Slot::Emissive);
    assert_eq!(slot_of("Opacity Mask"), Slot::Opacity);
    assert_eq!(slot_of("Whatever"), Slot::Other);
}

#[test]
fn an_instance_gives_its_parent_texture_bindings_and_factors() {
    let bytes = instance_package(
        Some("/Game/Carla/Static/GenericMaterials/Master"),
        &[
            ("BaseColor", "/Game/Carla/Static/Walls/T_a_d"),
            ("Normal", "/Game/Carla/Static/Walls/T_a_n"),
            ("Mystery", "/Game/Carla/Static/Walls/T_a_x"),
        ],
        &[("Roughness", 0.75), ("Hue", 3.0)],
        &[
            ("Color", [0.5, 0.25, 0.125, 1.0]),
            ("EmissiveColor", [1.0, 1.0, 1.0, 1.0]),
        ],
    );
    let package = Package::parse(&bytes).unwrap();
    let record = read_material(&package, &bytes, MaterialClass::Instance).unwrap();
    assert!(record.is_instance);
    assert_eq!(
        record.parent.as_deref(),
        Some("/Game/Carla/Static/GenericMaterials/Master")
    );
    assert_eq!(
        record.textures,
        vec![
            (
                Slot::BaseColor,
                "/Game/Carla/Static/Walls/T_a_d".to_string()
            ),
            (Slot::Normal, "/Game/Carla/Static/Walls/T_a_n".to_string()),
            (Slot::Other, "/Game/Carla/Static/Walls/T_a_x".to_string()),
        ]
    );
    assert_eq!(record.roughness, Some(0.75));
    assert_eq!(record.base_color, Some([0.5, 0.25, 0.125, 1.0]));
    // `Hue` and `EmissiveColor` are not factors of the neutral material.
    assert_eq!(record.ignored_parameters, 2);
}

#[test]
fn a_master_material_gives_defaults_flags_and_blend_mode() {
    let bytes = master_package(
        &[("BaseColor", "/Game/Carla/Static/GenericMaterials/T_flat_d")],
        &[("Roughness", 0.9), ("RoughnessCorrection", 0.2)],
        &[("Color", [1.0, 0.0, 0.0, 1.0])],
    );
    let package = Package::parse(&bytes).unwrap();
    let record = read_material(&package, &bytes, MaterialClass::Material).unwrap();
    assert!(!record.is_instance);
    assert_eq!(record.two_sided, Some(true));
    assert_eq!(record.blend_mode.as_deref(), Some("BLEND_Masked"));
    assert!((record.roughness.unwrap() - 0.9).abs() < 1e-6);
    assert_eq!(record.base_color, Some([1.0, 0.0, 0.0, 1.0]));
    assert_eq!(record.textures.len(), 1);
}

#[test]
fn material_reading_survives_damage() {
    let bytes = instance_package(
        None,
        &[("BaseColor", "/Game/Carla/Static/T_d")],
        &[("Roughness", 1.0)],
        &[],
    );
    for cut in 0..bytes.len() {
        if let Ok(package) = Package::parse(&bytes[..cut]) {
            let _ = read_material(&package, &bytes[..cut], MaterialClass::Instance);
        }
    }
    let mut state = 5u32;
    for _ in 0..3000 {
        let mut copy = bytes.clone();
        for _ in 0..4 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = (state >> 8) as usize % copy.len();
            copy[at] = (state >> 24) as u8;
        }
        if let Ok(package) = Package::parse(&copy) {
            let _ = read_material(&package, &copy, MaterialClass::Instance);
            let _ = read_material(&package, &copy, MaterialClass::Material);
        }
    }
}

#[test]
fn a_texture_source_png_is_found_raw_or_in_the_chunk_container() {
    let image = png(6, 4, 3);
    for chunked in [false, true] {
        let bytes = texture_package(6, 4, &image, chunked, true);
        let package = Package::parse(&bytes).unwrap();
        let source = source_png(&package, &bytes, 1 << 20).unwrap();
        assert_eq!(source.png, image, "chunked: {chunked}");
        assert_eq!((source.info.width, source.info.height), (6, 4));
    }
}

#[test]
fn a_texture_without_a_png_source_is_a_typed_error() {
    let image = png(6, 4, 3);
    let raw = texture_package(6, 4, &image, false, false);
    let package = Package::parse(&raw).unwrap();
    assert_eq!(
        source_png(&package, &raw, 1 << 20).unwrap_err(),
        TextureError::SourceNotPng
    );
    // Declared size and PNG size disagree.
    let wrong = texture_package(8, 8, &image, false, true);
    let package = Package::parse(&wrong).unwrap();
    assert_eq!(
        source_png(&package, &wrong, 1 << 20).unwrap_err(),
        TextureError::NoPng
    );
    // Limit.
    let big = texture_package(6, 4, &image, true, true);
    let package = Package::parse(&big).unwrap();
    assert!(matches!(
        source_png(&package, &big, 10),
        Err(TextureError::TooLarge(_))
    ));
    // Cuts and flips never panic.
    for cut in 0..big.len() {
        if let Ok(package) = Package::parse(&big[..cut]) {
            let _ = source_png(&package, &big[..cut], 1 << 20);
        }
    }
    let mut state = 11u32;
    for _ in 0..2000 {
        let mut copy = big.clone();
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let at = (state >> 8) as usize % copy.len();
        copy[at] ^= (state >> 24) as u8 | 1;
        if let Ok(package) = Package::parse(&copy) {
            let _ = source_png(&package, &copy, 1 << 20);
        }
    }
}

/// The word list is the one of the vehicle catalogue test (same file the
/// assets manifest checker reads).
#[test]
fn the_brand_list_equals_the_catalogue_test_list() {
    let source = include_str!("../../../crates/sim-assets/tests/catalogue.rs");
    let block = source
        .split("const BRANDS: &[&str] = &[")
        .nth(1)
        .and_then(|rest| rest.split("];").next())
        .expect("the catalogue test has a BRANDS list");
    let words: Vec<&str> = block
        .split('"')
        .enumerate()
        .filter(|(i, _)| i % 2 == 1)
        .map(|(_, w)| w)
        .collect();
    assert_eq!(words, BRANDS);
}

#[test]
fn the_deny_list_names_vehicles_brands_logos_and_plates() {
    assert_eq!(
        deny_reason("Static/Car/4Wheeled/Sedan/SM_body.uasset"),
        Some("vehicle")
    );
    assert_eq!(deny_reason("Static/Truck/SM_cab.uasset"), Some("vehicle"));
    assert_eq!(
        deny_reason("Blueprints/Vehicles/BP_x.uasset"),
        Some("vehicle")
    );
    assert!(deny_reason("Static/Walls/SM_wall_ford.uasset").is_some());
    assert!(deny_reason("Static/Walls/FordLogo.uasset").is_some());
    assert!(deny_reason("Static/Walls/T_mercedesStar.uasset").is_some());
    assert!(deny_reason("Static/Signs/T_numberplate.uasset").is_some());
    assert!(deny_reason("Static/Signs/T_LicencePlate_d.uasset").is_some());
    assert_eq!(
        deny_reason("Static/Building/Town05/SM_wall_01.uasset"),
        None
    );
    assert_eq!(deny_reason("Static/Vegetation/Bush/T_leaf_d.uasset"), None);
    assert_eq!(denied_word("seating"), None);
    assert_eq!(denied_word("Seat_01"), Some("seat"));
    assert_eq!(denied_word("textures/t0001.png"), None);
    assert_eq!(denied_word("LICENSES"), None);
}

fn entries() -> Files {
    let mut files = BTreeMap::new();
    files.insert("LICENSES".to_string(), b"text".to_vec());
    files.insert("textures/t0001.png".to_string(), vec![7u8; 700]);
    files
}

#[test]
fn the_container_round_trips_and_is_deterministic() {
    let files = entries();
    let a = container::write(&files, b"{}").unwrap();
    let b = container::write(&files, b"{}").unwrap();
    assert_eq!(a, b);
    assert_eq!(a.len() % 512, 0);
    let read = container::read(&a, &ReadLimits::default()).unwrap();
    let names: Vec<&str> = read.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["LICENSES", "textures/t0001.png", "MANIFEST.json"]);
    assert_eq!(read[1].1, vec![7u8; 700]);
}

#[test]
fn only_the_two_known_prefixes_are_valid_names() {
    for good in [
        "meshes/g0001.msh",
        "textures/t0001.png",
        "meshes.json",
        "LICENSES",
    ] {
        assert!(container::valid_name(good), "{good}");
    }
    for bad in [
        "meshes/meshes/g.msh",
        "meshes/textures/t.png",
        "other/x",
        "meshes/",
        "meshes/.hidden",
        "meshes/../x",
        "/meshes/x",
    ] {
        assert!(!container::valid_name(bad), "{bad}");
    }
}

#[test]
fn the_container_refuses_bad_names_damage_and_limits() {
    let mut bad = entries();
    bad.insert("../escape".to_string(), vec![1]);
    assert!(container::write(&bad, b"{}").is_err());
    let mut hidden = entries();
    hidden.insert(".hidden".to_string(), vec![1]);
    assert!(container::write(&hidden, b"{}").is_err());
    let good = container::write(&entries(), b"{}").unwrap();
    for cut in (0..good.len()).step_by(97) {
        assert!(container::read(&good[..cut], &ReadLimits::default()).is_err());
    }
    let mut checksum = good.clone();
    checksum[10] ^= 1;
    assert!(matches!(
        container::read(&checksum, &ReadLimits::default()),
        Err(ContainerError::Damaged(_) | ContainerError::Entry(..))
    ));
    let mut trailing = good.clone();
    trailing.extend_from_slice(b"x");
    assert!(container::read(&trailing, &ReadLimits::default()).is_err());
    let tight = ReadLimits {
        max_entry_bytes: 100,
        ..ReadLimits::default()
    };
    assert!(matches!(
        container::read(&good, &tight),
        Err(ContainerError::Limit(_))
    ));
    // MANIFEST.json must be last: an archive without it is refused.
    let mut without = good[..good.len() - 2 * 1024 - 512].to_vec();
    without.resize(without.len() + 1024, 0);
    assert!(container::read(&without, &ReadLimits::default()).is_err());
}
