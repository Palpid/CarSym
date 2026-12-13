//! The whole pipeline on synthetic tarballs, and the real data when present.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use carla_art::build::{BuildError, select, write_package};
use carla_art::pass::{self, Options};
use carla_art::verify::{VerifyError, check_package};
use carla_art::{ExtractJob, extract};
use carla_inventory::TarReader;
use common::mesh_source::{quad_contour_only, tetra, tetra_polygons};
use common::*;

const MAP_MESH: &str = "Static/Building/Town05_Block/SM_house.uasset";
const SHARED_MESH: &str = "Static/Props/SM_bench.uasset";
const SHARED_MESH_PKG: &str = "/Game/Carla/Static/Props/SM_bench";
const OTHER_MESH: &str = "Static/Props/SM_far_away.uasset";

fn pkg(path: &str) -> String {
    pass::package_path(path)
}

/// A small content tree: Town05 meshes and a level, shared materials and
/// textures, a vehicle, a branded texture, and things of another map.
fn content(brand: &str) -> Vec<(String, Vec<u8>)> {
    let wall_d = "Static/Wall/T_wall_d.uasset";
    let wall_n = "Static/Wall/T_wall_n.uasset";
    let wall_orm = "Static/Wall/T_wall_ORME.uasset";
    let wood_d = "Static/Props/T_wood_d.uasset";
    let far_d = "Static/Props/T_far_d.uasset";
    let car_d = "Static/Car/Sedan/T_body_d.uasset";
    let branded = format!("Static/Wall/T_{brand}_d.uasset");
    let mi_wall = "Static/Wall/MI_wall.uasset";
    let mi_wood = "Static/Props/MI_wood.uasset";
    let mi_branded = "Static/Wall/MI_signs.uasset";
    let mi_far = "Static/Props/MI_far.uasset";
    let master = "Static/GenericMaterials/M_master.uasset";
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (
            "LICENSE".into(),
            b"Creative Commons Attribution 4.0 notice.\n".to_vec(),
        ),
        (
            "Maps/Sublevels/Town05_Opt/T05_Props.umap".into(),
            level_package(&[SHARED_MESH_PKG]),
        ),
        (
            "Maps/Sublevels/Town01_Opt/T01_Props.umap".into(),
            level_package(&[&pkg(OTHER_MESH)]),
        ),
        (
            MAP_MESH.into(),
            mesh_package_with_source(
                &[
                    &pkg(mi_wall),
                    &pkg(mi_branded),
                    "/Engine/EngineMaterials/Default",
                ],
                &[("slot_a", Some(0)), ("slot_b", Some(1))],
                &[tetra()],
            ),
        ),
        (
            SHARED_MESH.into(),
            // Two levels of detail; slot_b has the engine's default material.
            mesh_package_with_source(
                &[&pkg(mi_wood), "/Engine/EngineMaterials/Default"],
                &[("slot_a", Some(0)), ("slot_b", Some(1))],
                &[tetra(), tetra()],
            ),
        ),
        (OTHER_MESH.into(), mesh_package(&[&pkg(mi_far)])),
        (
            master.into(),
            master_package(
                &[("BaseColor", &pkg(wood_d))],
                &[("Roughness", 0.8)],
                &[("Color", [0.9, 0.9, 0.9, 1.0])],
            ),
        ),
        (
            mi_wall.into(),
            instance_package(
                Some(&pkg(master)),
                &[
                    ("BaseColor", &pkg(wall_d)),
                    ("Normal", &pkg(wall_n)),
                    ("AO / Roughness / Metallic / Emissive", &pkg(wall_orm)),
                ],
                &[],
                &[],
            ),
        ),
        (
            mi_wood.into(),
            instance_package(Some(&pkg(master)), &[], &[], &[]),
        ),
        (
            mi_branded.into(),
            instance_package(None, &[("BaseColor", &pkg(&branded))], &[], &[]),
        ),
        (
            mi_far.into(),
            instance_package(None, &[("BaseColor", &pkg(far_d))], &[], &[]),
        ),
        (
            wall_d.into(),
            texture_package(8, 8, &png(8, 8, 1), false, true),
        ),
        (
            wall_n.into(),
            texture_package(8, 8, &png(8, 8, 2), true, true),
        ),
        // The same image as `wall_d`: stored once.
        (
            wall_orm.into(),
            texture_package(8, 8, &png(8, 8, 1), false, true),
        ),
        (
            wood_d.into(),
            texture_package(4, 4, &png(4, 4, 5), false, true),
        ),
        (
            far_d.into(),
            texture_package(4, 4, &png(4, 4, 6), false, true),
        ),
        (
            car_d.into(),
            texture_package(4, 4, &png(4, 4, 7), false, true),
        ),
        (
            branded.clone(),
            texture_package(4, 4, &png(4, 4, 8), false, true),
        ),
    ];
    files.push(("Static/Car/Sedan/SM_body.uasset".into(), mesh_package(&[])));
    files
}

fn run_pass(files: &[(String, Vec<u8>)], cache: &Path) -> carla_art::PassData {
    let borrowed: Vec<(&str, Vec<u8>)> =
        files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let tar = tar(&borrowed);
    let options = Options {
        map: "Town05".into(),
        cache_dir: cache.to_path_buf(),
        limits: carla_art::Limits::default(),
        all_meshes: false,
        level_set: Default::default(),
    };
    let mut data = pass::run(&mut TarReader::new(&tar[..]), &options).unwrap();
    data.tarball_sha256 = "ab".repeat(32);
    data.tarball_size = tar.len() as u64;
    data
}

#[test]
fn the_closure_of_the_map_keeps_its_materials_and_textures_only() {
    let dir = temp_dir("closure");
    let data = run_pass(&content("stone"), &dir.join("cache"));
    let selection = select(&data);
    let materials: Vec<&String> = selection.materials.keys().collect();
    assert_eq!(
        materials,
        [
            &pkg("Static/Props/MI_wood.uasset"),
            &pkg("Static/Wall/MI_signs.uasset"),
            &pkg("Static/Wall/MI_wall.uasset")
        ]
    );
    // MI_wall binds three textures, MI_wood inherits the master's default.
    let wall = &selection.materials[&pkg("Static/Wall/MI_wall.uasset")];
    assert_eq!(wall.textures.len(), 3);
    assert_eq!(wall.roughness, Some(0.800_000_011_920_929));
    let wood = &selection.materials[&pkg("Static/Props/MI_wood.uasset")];
    assert_eq!(wood.textures.len(), 1);
    assert_eq!(
        wood.base_color,
        Some(
            [f64::from(0.9f32); 3]
                .into_iter()
                .chain([1.0])
                .collect::<Vec<_>>()
                .try_into()
                .unwrap()
        )
    );
    assert_eq!(selection.textures.len(), 5);
    assert!(
        !selection
            .textures
            .contains(&pkg("Static/Props/T_far_d.uasset"))
    );
    let stats = &selection.stats;
    assert_eq!(stats.seed_meshes, 2);
    assert_eq!(stats.parents_folded, 1);
    assert_eq!(
        stats.materials_referenced, 3,
        "engine materials are not content"
    );
    assert_eq!(stats.materials_missing, 0);
    assert_eq!(data.counts.denied.get("vehicle"), Some(&2));
}

#[test]
fn a_brand_in_a_referenced_texture_keeps_it_out_and_is_counted() {
    let dir = temp_dir("brand");
    let data = run_pass(&content("ford"), &dir.join("cache"));
    assert_eq!(
        data.counts.denied.get("ford").copied().unwrap_or(0)
            + data.counts.denied.get("vehicle").copied().unwrap_or(0),
        3
    );
    let selection = select(&data);
    assert_eq!(selection.stats.textures_denied, 1);
    assert_eq!(selection.materials.len(), 3);
    assert_eq!(selection.textures.len(), 4);
}

fn build(files: &[(String, Vec<u8>)], label: &str) -> (Vec<u8>, String, PathBuf) {
    let dir = temp_dir(label);
    let data = run_pass(files, &dir.join("cache"));
    let selection = select(&data);
    let out = dir.join("town05.carsymart");
    let mapping = dir.join("mapping.json");
    let summary = write_package(&data, &selection, "town05", 1 << 30, &out, &mapping).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    (bytes, summary.package_sha256, mapping)
}

#[test]
fn the_package_is_deterministic_verifiable_and_free_of_original_names() {
    let files = content("stone");
    let (a, sha_a, mapping) = build(&files, "det-a");
    let (b, sha_b, _) = build(&files, "det-b");
    assert_eq!(a, b);
    assert_eq!(sha_a, sha_b);
    let verified = check_package(&a).unwrap();
    assert_eq!(
        (verified.materials, verified.textures),
        (3, 4),
        "identical images are stored once"
    );
    assert_eq!(
        (verified.meshes, verified.triangles, verified.vertices),
        (2, 8, 24)
    );
    assert_eq!(verified.tarball_sha256, "ab".repeat(32));
    // Neither names nor authoring paths of the source are inside the package.
    let text = String::from_utf8_lossy(&a);
    for original in [
        "wall", "wood", "stone", "Town05", "Static", "SM_", "MI_", "master", "slot_a", "slot_b",
        "house", "bench",
    ] {
        assert!(
            !text.contains(original),
            "`{original}` leaked into the package"
        );
    }
    // The mapping that keeps them stays outside.
    let mapping = std::fs::read_to_string(mapping).unwrap();
    assert!(mapping.contains("T_wall_d"));
}

#[test]
fn a_tampered_or_denied_package_is_refused() {
    let (good, _, _) = build(&content("stone"), "verify");
    let mut flipped = good.clone();
    let at = good
        .windows(8)
        .position(|w| w == b"\x89PNG\r\n\x1a\n")
        .unwrap()
        + 30;
    flipped[at] ^= 0xff;
    assert!(check_package(&flipped).is_err());
    assert!(check_package(&good[..good.len() / 2]).is_err());
    assert!(matches!(
        check_package(b"not an archive"),
        Err(VerifyError::Container(_))
    ));
}

#[test]
fn a_denied_word_in_a_generated_text_fails_the_build() {
    let dir = temp_dir("denied-build");
    let data = run_pass(&content("stone"), &dir.join("cache"));
    let mut poisoned = data;
    poisoned.licence_text = Some("kindly supplied by Toyota".to_string());
    let selection = select(&poisoned);
    let error = write_package(
        &poisoned,
        &selection,
        "town05",
        1 << 30,
        &dir.join("a.carsymart"),
        &dir.join("m.json"),
    )
    .unwrap_err();
    assert!(
        matches!(error, BuildError::Denied { word: "toyota", .. }),
        "{error}"
    );
    assert!(!dir.join("a.carsymart").exists());
}

#[test]
fn the_texture_budget_is_enforced() {
    let dir = temp_dir("budget");
    let data = run_pass(&content("stone"), &dir.join("cache"));
    let selection = select(&data);
    let error = write_package(
        &data,
        &selection,
        "town05",
        100,
        &dir.join("a.carsymart"),
        &dir.join("m.json"),
    )
    .unwrap_err();
    assert!(matches!(error, BuildError::TooBig(_, 100)));
}

#[test]
fn damaged_packages_in_the_stream_are_counted_not_fatal() {
    let dir = temp_dir("damaged");
    let mut files = content("stone");
    let truncated = files[3].1[..40].to_vec();
    files.push(("Static/Wall/SM_broken.uasset".into(), truncated));
    files.push((
        "Static/Wall/T_broken_d.uasset".into(),
        vec![0xc1, 0x83, 0x2a, 0x9e, 9, 9],
    ));
    files.push(("Static/Wall/SM_zero.uasset".into(), Vec::new()));
    let data = run_pass(&files, &dir.join("cache"));
    assert_eq!(data.counts.unparsed, 3);
    assert_eq!(select(&data).materials.len(), 3);
}

#[test]
fn a_corrupt_tar_is_an_error_not_a_panic() {
    let dir = temp_dir("badtar");
    let options = Options {
        map: "Town05".into(),
        cache_dir: dir.join("cache"),
        limits: carla_art::Limits::default(),
        all_meshes: false,
        level_set: Default::default(),
    };
    let tar = tar(&[("Static/a.uasset", vec![1; 1000])]);
    for cut in [10usize, 300, 600, 1300] {
        assert!(pass::run(&mut TarReader::new(&tar[..cut]), &options).is_err());
    }
    let mut bad = tar.clone();
    bad[148] = b'9';
    assert!(pass::run(&mut TarReader::new(&bad[..]), &options).is_err());
}

fn gzip(bytes: &[u8], path: &Path) -> bool {
    use std::io::Write;
    let Ok(mut child) = Command::new("gzip")
        .arg("-c")
        .stdin(std::process::Stdio::piped())
        .stdout(std::fs::File::create(path).unwrap())
        .spawn()
    else {
        return false;
    };
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    child.wait().unwrap().success()
}

#[test]
fn extract_streams_a_gzipped_tarball_twice_to_the_same_bytes() {
    let dir = temp_dir("gz");
    let files = content("stone");
    let borrowed: Vec<(&str, Vec<u8>)> =
        files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let tarball = dir.join("content.tar.gz");
    if !gzip(&tar(&borrowed), &tarball) {
        eprintln!("SKIPPED: the system gzip is not available");
        return;
    }
    let mut hashes = Vec::new();
    for run in 0..2 {
        let job = ExtractJob {
            tarball: tarball.clone(),
            out: dir.join(format!("out{run}.carsymart")),
            mapping: dir.join(format!("map{run}.json")),
            options: Options {
                map: "Town05".into(),
                cache_dir: dir.join("cache"),
                limits: carla_art::Limits::default(),
                all_meshes: false,
                level_set: Default::default(),
            },
            max_texture_bytes: 1 << 30,
        };
        let report = extract(&job).unwrap();
        assert_eq!(report.summary.textures, 4);
        assert_eq!(report.summary.meshes, 2);
        assert!(
            dir.join("cache").read_dir().unwrap().next().is_none(),
            "the cache is emptied"
        );
        hashes.push(std::fs::read(&job.out).unwrap());
    }
    assert_eq!(hashes[0], hashes[1]);
    let verified = check_package(&hashes[0]).unwrap();
    assert_eq!(
        verified.tarball_size,
        std::fs::metadata(&tarball).unwrap().len()
    );
    // A tarball that is not gzip fails with a typed error.
    let plain = dir.join("plain.tar.gz");
    std::fs::write(&plain, tar(&[("a", vec![1])])).unwrap();
    let job = ExtractJob {
        tarball: plain,
        out: dir.join("x.carsymart"),
        mapping: dir.join("x.json"),
        options: Options {
            map: "Town05".into(),
            cache_dir: dir.join("cache"),
            limits: carla_art::Limits::default(),
            all_meshes: false,
            level_set: Default::default(),
        },
        max_texture_bytes: 1 << 30,
    };
    assert!(extract(&job).is_err());
}

/// The art package made from the real tarball, when someone has made it: it
/// must verify and must name the pinned tarball. Prints SKIPPED otherwise.
#[test]
fn the_real_town05_package_verifies_when_present() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/raw/carla-content");
    let package = root.join("art/town05.carsymart");
    if !package.is_file() {
        eprintln!(
            "SKIPPED: {} is absent (run `carla-art extract`, docs/ART_PACKAGE.md)",
            package.display()
        );
        return;
    }
    let verified = match carla_art::verify_file(&package) {
        Err(VerifyError::OldVersion(version)) => {
            eprintln!("SKIPPED: the package on disk is format version {version}; extract again");
            return;
        }
        other => other.unwrap(),
    };
    assert_eq!(
        verified.tarball_sha256,
        "9287d628547d4e925d25de72b97b61dc0f9173725286bf018449edb3eeecba8b"
    );
    assert!(verified.textures > 0 && verified.materials > 0);
    assert!(verified.meshes > 0 && verified.triangles > 0);
    eprintln!("real package: {verified:?}");
}

/// Replaces entries of a package and refreshes their size and hash in the
/// manifest, as a tool that rewrites a package would.
fn repack(
    package: &[u8],
    change: impl FnOnce(&mut std::collections::BTreeMap<String, Vec<u8>>),
    manifest_edit: impl FnOnce(&mut serde_json::Value),
) -> Vec<u8> {
    use carla_art::container::{self, ReadLimits};
    use sha2::{Digest, Sha256};
    let mut files: std::collections::BTreeMap<String, Vec<u8>> =
        container::read(package, &ReadLimits::default())
            .unwrap()
            .into_iter()
            .collect();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&files.remove(container::MANIFEST).unwrap()).unwrap();
    change(&mut files);
    for entry in manifest["files"].as_array_mut().unwrap() {
        let data = &files[entry["path"].as_str().unwrap()];
        entry["bytes"] = data.len().into();
        entry["sha256"] = carla_inventory::sha256_hex(Sha256::digest(data)).into();
    }
    manifest_edit(&mut manifest);
    container::write(&files, &serde_json::to_vec_pretty(&manifest).unwrap()).unwrap()
}

#[test]
fn the_meshes_of_the_closure_are_packed_with_slots_pointing_to_materials() {
    let dir = temp_dir("meshes");
    let data = run_pass(&content("stone"), &dir.join("cache"));
    assert_eq!(
        data.mesh_blobs.keys().cloned().collect::<Vec<_>>(),
        [pkg(MAP_MESH), SHARED_MESH_PKG.to_string()]
    );
    // The mesh of another map is not read, the vehicle's is denied.
    assert_eq!(
        data.mesh_deferred.iter().cloned().collect::<Vec<_>>(),
        [pkg(OTHER_MESH)]
    );
    assert_eq!(data.counts.meshes_deferred, 1);
    assert!(data.mesh_skipped.is_empty());
    let selection = select(&data);
    assert_eq!(selection.stats.meshes_packed, 2);
    assert_eq!(selection.stats.meshes_multi_lod, 1);
    assert_eq!(selection.stats.meshes_with_ngons, 0);
    assert_eq!(selection.meshes.len(), 2);
    let out = dir.join("town05.carsymart");
    let summary = write_package(
        &data,
        &selection,
        "town05",
        1 << 30,
        &out,
        &dir.join("map.json"),
    )
    .unwrap();
    assert_eq!(
        (summary.meshes, summary.triangles, summary.vertices),
        (2, 8, 24)
    );
    assert_eq!((summary.slots, summary.slots_unresolved), (4, 1));
    assert!(summary.meshes_rejected.is_empty());
    let bytes = std::fs::read(&out).unwrap();
    let meshes = carla_art::read_meshes(&bytes, &[]).unwrap();
    assert_eq!(meshes.len(), 2);
    // Materials are numbered in package order: wood, signs, wall.
    assert_eq!(meshes[0].info.id, "g0001");
    assert_eq!(
        meshes[0].info.slots,
        [Some("m0003".to_string()), Some("m0002".to_string())]
    );
    assert_eq!(meshes[1].info.slots, [Some("m0001".to_string()), None]);
    let only = carla_art::read_meshes(&bytes, &["g0002".to_string()]).unwrap();
    assert_eq!(only.len(), 1);
    let mesh = &meshes[0].mesh;
    assert_eq!(mesh.sanity(2), Ok(()));
    assert_eq!(mesh.bbox_max, [1.0, 0.0, 1.0]);
    let obj = mesh.to_obj(&meshes[0].info.slots);
    assert!(obj.contains("usemtl m0003") && obj.contains("usemtl m0002"));
    let mapping = std::fs::read_to_string(dir.join("map.json")).unwrap();
    assert!(mapping.contains("SM_house") && mapping.contains("g0001"));
}

fn odd_attribute_type() -> Vec<u8> {
    let mut bytes = tetra();
    let at = bytes.windows(9).position(|w| w == b"Position\x20").unwrap();
    bytes[at + 10..at + 14].copy_from_slice(&9i32.to_le_bytes());
    bytes
}

#[test]
fn meshes_that_cannot_be_read_are_counted_by_reason_never_silently() {
    let dir = temp_dir("skips");
    let slots: &[(&str, Option<usize>)] = &[("slot_a", None), ("slot_b", None)];
    let with = |desc: Vec<u8>| mesh_package_with_source(&[], slots, &[desc]);
    let mut cut = with(tetra());
    cut.truncate(cut.len() - 12);
    let place = |name: &str| format!("Static/Building/Town05_Block/{name}.uasset");
    let files: Vec<(String, Vec<u8>)> = vec![
        (place("SM_ok"), with(tetra())),
        (place("SM_nosource"), mesh_package(&[])),
        (place("SM_cut"), cut),
        (place("SM_odd"), with(odd_attribute_type())),
        (place("SM_quads"), with(tetra_polygons(2))),
        (place("SM_one_polygon"), with(tetra_polygons(4))),
        (
            place("SM_contour_only"),
            mesh_package_with_source(&[], &[("slot_a", None)], &[quad_contour_only()]),
        ),
    ];
    let data = run_pass(&files, &dir.join("cache"));
    assert_eq!(data.counts.meshes_packed, 4);
    assert_eq!(
        data.counts.mesh_skips,
        [
            ("bad_bulk_data", 1),
            ("no_source", 1),
            ("unsupported_layout", 1)
        ]
        .into_iter()
        .collect()
    );
    let selection = select(&data);
    assert_eq!(selection.stats.meshes_packed, 4);
    assert_eq!(selection.stats.meshes_with_ngons, 3);
    assert_eq!(selection.stats.mesh_skips.values().sum::<usize>(), 3);
    let out = dir.join("a.carsymart");
    let summary = write_package(
        &data,
        &selection,
        "town05",
        1 << 30,
        &out,
        &dir.join("m.json"),
    )
    .unwrap();
    assert_eq!(summary.meshes, 4);
    assert_eq!(
        check_package(&std::fs::read(&out).unwrap()).unwrap().meshes,
        4
    );
}

#[test]
fn a_level_after_its_meshes_is_a_typed_error_unless_every_mesh_is_read() {
    let files = [
        (
            "Static/Props/SM_far.uasset".to_string(),
            mesh_package_with_source(&[], &[("slot_a", None), ("slot_b", None)], &[tetra()]),
        ),
        (
            "Maps/Sublevels/Town05_Opt/T05_Late.umap".to_string(),
            level_package(&["/Game/Carla/Static/Props/SM_far"]),
        ),
    ];
    let borrowed: Vec<(&str, Vec<u8>)> =
        files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let tar = tar(&borrowed);
    let dir = temp_dir("late");
    let mut options = Options {
        map: "Town05".into(),
        cache_dir: dir.join("cache"),
        limits: carla_art::Limits::default(),
        all_meshes: false,
        level_set: Default::default(),
    };
    let error = pass::run(&mut TarReader::new(&tar[..]), &options).unwrap_err();
    assert!(
        matches!(error, pass::PassError::LevelAfterMesh(1)),
        "{error}"
    );
    options.all_meshes = true;
    let data = pass::run(&mut TarReader::new(&tar[..]), &options).unwrap();
    assert_eq!(data.mesh_blobs.len(), 1);
    assert_eq!(select(&data).stats.meshes_packed, 1);
}

#[test]
fn the_sanity_gate_drops_a_bad_mesh_while_writing() {
    let dir = temp_dir("gate-build");
    let mut data = run_pass(&content("stone"), &dir.join("cache"));
    // One slot in the table, but the blob uses slot 1.
    data.mesh_blobs.get_mut(&pkg(MAP_MESH)).unwrap().slots = vec![None];
    let selection = select(&data);
    let summary = write_package(
        &data,
        &selection,
        "town05",
        1 << 30,
        &dir.join("a.carsymart"),
        &dir.join("m.json"),
    )
    .unwrap();
    assert_eq!(summary.meshes, 1);
    assert_eq!(
        summary.meshes_rejected,
        [("slot_out_of_range", 1)].into_iter().collect()
    );
    check_package(&std::fs::read(dir.join("a.carsymart")).unwrap()).unwrap();
}

#[test]
fn verify_summarises_every_failing_mesh_and_refuses_old_versions() {
    let (good, _, _) = build(&content("stone"), "gate-verify");
    let bad = repack(
        &good,
        |files| {
            let first = files.get_mut("meshes/g0001.msh").unwrap();
            let ranges = usize::from(u16::from_le_bytes([first[14], first[15]]));
            let at = 40 + ranges * 12;
            first[at..at + 4].copy_from_slice(&f32::NAN.to_le_bytes());
            let second = files.get_mut("meshes/g0002.msh").unwrap();
            let end = second.len();
            second[end - 2..].copy_from_slice(&0xffffu16.to_le_bytes());
        },
        |_| {},
    );
    match check_package(&bad) {
        Err(VerifyError::Meshes {
            failed,
            total,
            summary,
        }) => {
            assert_eq!((failed, total), (2, 2));
            assert_eq!(summary["non_finite"], 1);
            assert_eq!(summary["index_out_of_range"], 1);
        }
        other => panic!("{other:?}"),
    }
    // A stage 1 package (schema 1) is refused with a typed, readable error.
    let old = repack(&good, |_| {}, |m| m["schema_version"] = 1.into());
    let error = check_package(&old).unwrap_err();
    assert!(matches!(error, VerifyError::OldVersion(1)), "{error}");
    assert!(error.to_string().contains("extract the package again"));
    // A mesh that names an unknown material, a manifest that lies about counts.
    let lying = repack(&good, |_| {}, |m| m["counts"]["triangles"] = 99.into());
    assert!(matches!(
        check_package(&lying),
        Err(VerifyError::Manifest(_))
    ));
    // The package itself is fine.
    assert!(check_package(&good).is_ok());
}

#[test]
fn a_flipped_byte_in_a_mesh_blob_fails_the_hash() {
    let (good, _, _) = build(&content("stone"), "flip-mesh");
    let at = good.windows(4).position(|w| w == b"CSM1").unwrap() + 60;
    let mut flipped = good;
    flipped[at] ^= 0x55;
    assert!(matches!(
        check_package(&flipped),
        Err(VerifyError::File { .. })
    ));
}
