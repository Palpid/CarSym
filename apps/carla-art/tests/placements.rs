//! Placements: where the meshes stand. Hand-built levels, Blueprint packages and
//! tarballs only; nothing here comes from the CARLA content.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use carla_art::build::{select, write_package};
use carla_art::container::{self, ReadLimits};
use carla_art::pass::{self, Options};
use carla_art::verify::{VerifyError, check_package, read_meshes};
use carla_art::xform::Xf;
use carla_inventory::TarReader;
use common::mesh_source::tetra;
use common::*;

const LEVEL: &str = "Maps/Sublevels/Town05_Opt/T05_Test.umap";
const BP: &str = "Static/Prop/BP_Lamp.uasset";
const ASYM: &str = "/Game/Carla/Static/Prop/SM_asym";
const LAMP: &str = "/Game/Carla/Static/Prop/SM_lamp";
const MISSING: &str = "/Game/Carla/Static/Prop/SM_nowhere";
const VEHICLE: &str = "/Game/Carla/Static/Car/Sedan/SM_body";
const RED: &str = "/Game/Carla/Static/Prop/MI_red";

/// Sets `BlueprintCreatedComponents`-free, hand-built exports of a level.
struct LevelFixture {
    b: PackageBuilder,
}

fn matrix(translation: [f32; 3], scale: f32) -> [f32; 16] {
    [
        scale,
        0.0,
        0.0,
        0.0,
        0.0,
        scale,
        0.0,
        0.0,
        0.0,
        0.0,
        scale,
        0.0,
        translation[0],
        translation[1],
        translation[2],
        1.0,
    ]
}

/// The tagged properties of an instanced component followed by the bytes its
/// bulk data has in the real packages: 12 bytes, the element size, the count,
/// the matrices and 8 trailing bytes.
fn with_instances(mut props: Vec<u8>, element: i32, count: i32, matrices: &[[f32; 16]]) -> Vec<u8> {
    props.extend_from_slice(&[0u8; 12]);
    props.extend_from_slice(&element.to_le_bytes());
    props.extend_from_slice(&count.to_le_bytes());
    for m in matrices {
        for f in m {
            props.extend_from_slice(&f.to_le_bytes());
        }
    }
    props.extend_from_slice(&[4, 0, 0, 0, 0, 0, 0, 0]);
    props
}

impl LevelFixture {
    /// A level with every case of the module documentation; `instances` is the
    /// bulk data of the instanced component.
    fn build(instances: impl FnOnce(Vec<u8>) -> Vec<u8>) -> Vec<u8> {
        let mut fixture = LevelFixture {
            b: PackageBuilder::new(),
        };
        let b = &mut fixture.b;
        let class =
            |b: &mut PackageBuilder, name: &str| b.import("/Script/CoreUObject", "Class", 0, name);
        let c_level = class(b, "Level");
        let c_actor = class(b, "StaticMeshActor");
        let c_mesh = class(b, "StaticMeshComponent");
        let c_scene = class(b, "SceneComponent");
        let c_ism = class(b, "InstancedStaticMeshComponent");
        let bp_pkg = b.import(
            "/Script/CoreUObject",
            "Package",
            0,
            "/Game/Carla/Static/Prop/BP_Lamp",
        );
        let c_lamp = b.import(
            "/Script/Engine",
            "BlueprintGeneratedClass",
            bp_pkg,
            "BP_Lamp_C",
        );
        let gone_pkg = b.import(
            "/Script/CoreUObject",
            "Package",
            0,
            "/Game/Carla/Static/Prop/BP_Gone",
        );
        let c_gone = b.import(
            "/Script/Engine",
            "BlueprintGeneratedClass",
            gone_pkg,
            "BP_Gone_C",
        );
        let asym = b.import_object("StaticMesh", ASYM, "SM_asym");
        let vehicle = b.import_object("StaticMesh", VEHICLE, "SM_body");
        let missing = b.import_object("StaticMesh", MISSING, "SM_nowhere");
        let red = b.import_object("MaterialInstanceConstant", RED, "MI_red");

        let none = |b: &mut PackageBuilder| terminated(b, |p| p);
        // 1
        let data = none(b);
        assert_eq!(b.export(c_level, "PersistentLevel", data), 1);
        let actor = |b: &mut PackageBuilder, class: i32, name: &str, root: i32| {
            let data = terminated(b, |p| p.object("RootComponent", root));
            b.export_with(class, 1, 0, name, data)
        };
        // 2, 3: a mesh actor, rotated by 90 degrees of yaw and scaled by 2.
        assert_eq!(actor(b, c_actor, "Actor_A", 3), 2);
        let data = terminated(b, |p| {
            p.object("StaticMesh", asym)
                .vector("RelativeLocation", [1000.0, 200.0, 50.0])
                .rotator("RelativeRotation", [0.0, 90.0, 0.0])
                .vector("RelativeScale3D", [2.0, 2.0, 2.0])
                .object_array("OverrideMaterials", &[red, 0])
        });
        assert_eq!(b.export_with(c_mesh, 2, 0, "StaticMeshComponent0", data), 3);
        // 4, 5: mirrored on X.
        assert_eq!(actor(b, c_actor, "Actor_Mirror", 5), 4);
        let data = terminated(b, |p| {
            p.object("StaticMesh", asym)
                .vector("RelativeLocation", [300.0, 0.0, 0.0])
                .vector("RelativeScale3D", [-1.0, 1.0, 1.0])
        });
        assert_eq!(b.export_with(c_mesh, 4, 0, "StaticMeshComponent0", data), 5);
        // 6, 7, 8: a component attached to a rotated root.
        assert_eq!(actor(b, c_actor, "Actor_Chain", 7), 6);
        let data = terminated(b, |p| {
            p.vector("RelativeLocation", [0.0, 1000.0, 0.0])
                .rotator("RelativeRotation", [0.0, 90.0, 0.0])
        });
        assert_eq!(b.export_with(c_scene, 6, 0, "Root", data), 7);
        let data = terminated(b, |p| {
            p.object("StaticMesh", asym)
                .object("AttachParent", 7)
                .vector("RelativeLocation", [100.0, 0.0, 0.0])
        });
        assert_eq!(b.export_with(c_mesh, 6, 0, "Child", data), 8);
        // 9, 10: an instanced component with two instances.
        assert_eq!(actor(b, c_actor, "Actor_Ism", 10), 9);
        let data = terminated(b, |p| {
            p.object("StaticMesh", asym)
                .vector("RelativeLocation", [0.0, 0.0, 100.0])
        });
        let data = instances(data);
        assert_eq!(b.export_with(c_ism, 9, 0, "Instanced", data), 10);
        // 11, 12, 13: a Blueprint actor whose pole takes its mesh and offset
        // from the template in the Blueprint package.
        assert_eq!(actor(b, c_lamp, "BP_Lamp1", 12), 11);
        let data = terminated(b, |p| {
            p.vector("RelativeLocation", [5000.0, 0.0, 0.0])
                .rotator("RelativeRotation", [0.0, 180.0, 0.0])
        });
        assert_eq!(b.export_with(c_scene, 11, 0, "DefaultSceneRoot", data), 12);
        let data = terminated(b, |p| p.object("AttachParent", 12));
        assert_eq!(b.export_with(c_mesh, 11, 0, "Pole", data), 13);
        // 14, 15: a vehicle (denied).
        assert_eq!(actor(b, c_actor, "Actor_Car", 15), 14);
        let data = terminated(b, |p| p.object("StaticMesh", vehicle));
        assert_eq!(
            b.export_with(c_mesh, 14, 0, "StaticMeshComponent0", data),
            15
        );
        // 16, 17: a mesh that is not in the tarball.
        assert_eq!(actor(b, c_actor, "Actor_Missing", 17), 16);
        let data = terminated(b, |p| p.object("StaticMesh", missing));
        assert_eq!(
            b.export_with(c_mesh, 16, 0, "StaticMeshComponent0", data),
            17
        );
        // 18, 19, 20: a Blueprint whose package is not in the tarball.
        assert_eq!(actor(b, c_gone, "BP_Gone1", 19), 18);
        let data = none(b);
        assert_eq!(b.export_with(c_scene, 18, 0, "DefaultSceneRoot", data), 19);
        let data = terminated(b, |p| p.object("AttachParent", 19));
        assert_eq!(b.export_with(c_mesh, 18, 0, "Mesh", data), 20);
        // 21, 22: a component without a mesh.
        assert_eq!(actor(b, c_actor, "Actor_NoMesh", 22), 21);
        let data = none(b);
        assert_eq!(
            b.export_with(c_mesh, 21, 0, "StaticMeshComponent0", data),
            22
        );
        // 23, 24, 25: two components attached to each other.
        assert_eq!(actor(b, c_actor, "Actor_Cycle", 24), 23);
        let data = terminated(b, |p| {
            p.object("StaticMesh", asym).object("AttachParent", 25)
        });
        assert_eq!(b.export_with(c_mesh, 23, 0, "A", data), 24);
        let data = terminated(b, |p| {
            p.object("StaticMesh", asym).object("AttachParent", 24)
        });
        assert_eq!(b.export_with(c_mesh, 23, 0, "B", data), 25);
        fixture.b.build()
    }
}

fn level_default() -> Vec<u8> {
    LevelFixture::build(|props| {
        with_instances(
            props,
            64,
            2,
            &[
                matrix([100.0, 0.0, 0.0], 1.0),
                matrix([0.0, 200.0, 0.0], 2.0),
            ],
        )
    })
}

/// The Blueprint package of `BP_Lamp_C`: a root and a pole with a template mesh,
/// an offset of 3 m and an override material.
fn blueprint_package() -> Vec<u8> {
    let mut b = PackageBuilder::new();
    let c_class = b.import("/Script/CoreUObject", "Class", 0, "BlueprintGeneratedClass");
    let c_actor = b.import("/Script/CoreUObject", "Class", 0, "Actor");
    let c_scene = b.import("/Script/CoreUObject", "Class", 0, "SceneComponent");
    let c_mesh = b.import("/Script/CoreUObject", "Class", 0, "StaticMeshComponent");
    let lamp = b.import_object("StaticMesh", LAMP, "SM_lamp");
    let red = b.import_object("MaterialInstanceConstant", RED, "MI_red");
    let data = terminated(&mut b, |p| p);
    assert_eq!(b.class_export(c_class, c_actor, "BP_Lamp_C", data), 1);
    let data = terminated(&mut b, |p| p);
    b.export_with(c_scene, 1, 0, "DefaultSceneRoot_GEN_VARIABLE", data);
    let data = terminated(&mut b, |p| {
        p.object("StaticMesh", lamp)
            .vector("RelativeLocation", [0.0, 0.0, 300.0])
            .object_array("OverrideMaterials", &[red])
    });
    b.export_with(c_mesh, 1, 0, "Pole_GEN_VARIABLE", data);
    b.build()
}

fn mesh() -> Vec<u8> {
    mesh_package_with_source(&[], &[("slot_a", None), ("slot_b", None)], &[tetra()])
}

fn content(level: Vec<u8>) -> Vec<(String, Vec<u8>)> {
    vec![
        (LEVEL.into(), level),
        (BP.into(), blueprint_package()),
        (
            "Static/Prop/MI_red.uasset".into(),
            instance_package(None, &[], &[], &[]),
        ),
        ("Static/Prop/SM_asym.uasset".into(), mesh()),
        ("Static/Prop/SM_lamp.uasset".into(), mesh()),
        ("Static/Car/Sedan/SM_body.uasset".into(), mesh()),
    ]
}

fn run_pass(files: &[(String, Vec<u8>)], label: &str) -> carla_art::PassData {
    let borrowed: Vec<(&str, Vec<u8>)> =
        files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let tar = tar(&borrowed);
    let options = Options {
        map: "Town05".into(),
        cache_dir: temp_dir(label).join("cache"),
        limits: carla_art::Limits::default(),
        all_meshes: false,
        level_set: Default::default(),
    };
    let mut data = pass::run(&mut TarReader::new(&tar[..]), &options).unwrap();
    data.tarball_sha256 = "cd".repeat(32);
    data.tarball_size = tar.len() as u64;
    data
}

fn run_pass_lenient(files: &[(String, Vec<u8>)], label: &str) -> carla_art::PassData {
    let borrowed: Vec<(&str, Vec<u8>)> =
        files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let options = Options {
        map: "Town05".into(),
        cache_dir: temp_dir(label).join("cache"),
        limits: carla_art::Limits::default(),
        all_meshes: false,
        level_set: Default::default(),
    };
    pass::run_lenient(&mut TarReader::new(&tar(&borrowed)[..]), &options).unwrap()
}

fn package(files: &[(String, Vec<u8>)], label: &str) -> (Vec<u8>, carla_art::Summary) {
    let data = run_pass(files, label);
    let selection = select(&data);
    let dir = temp_dir(&format!("{label}-out"));
    let out = dir.join("town05.carsymart");
    let summary = write_package(
        &data,
        &selection,
        "town05",
        1 << 30,
        &out,
        &dir.join("m.json"),
    )
    .unwrap();
    (std::fs::read(&out).unwrap(), summary)
}

fn entry(package: &[u8], name: &str) -> Vec<u8> {
    container::read(package, &ReadLimits::default())
        .unwrap()
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("{name} is missing"))
        .1
}

/// `position + R(rotation) * (scale * p)` for the placement `p` of a JSON file.
fn place(placement: &serde_json::Value, point: [f64; 3]) -> [f64; 3] {
    let get = |key: &str, n: usize| -> Vec<f64> {
        (0..n)
            .map(|i| placement[key][i].as_f64().unwrap())
            .collect()
    };
    let (t, q, s) = (get("position", 3), get("rotation", 4), get("scale", 3));
    let v = [point[0] * s[0], point[1] * s[1], point[2] * s[2]];
    let u = [q[0], q[1], q[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let c1 = cross(u, v);
    let c2 = cross(u, c1);
    [
        v[0] + 2.0 * (q[3] * c1[0] + c2[0]) + t[0],
        v[1] + 2.0 * (q[3] * c1[1] + c2[1]) + t[1],
        v[2] + 2.0 * (q[3] * c1[2] + c2[2]) + t[2],
    ]
}

fn close(a: [f64; 3], b: [f64; 3]) {
    assert!(
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 2e-3),
        "{a:?} != {b:?}"
    );
}

#[test]
fn an_asymmetric_mesh_lands_where_the_editor_rotation_says() {
    let (bytes, summary) = package(&content(level_default()), "place");
    let json: serde_json::Value =
        serde_json::from_slice(&entry(&bytes, "placements.json")).unwrap();
    let placements = json["placements"].as_array().unwrap();
    // Actor_A, Actor_Mirror, Child, the two instances, the pole.
    assert_eq!(placements.len(), 6, "{summary:#?}");
    let kinds: Vec<&str> = placements
        .iter()
        .map(|p| p["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "static_actor",
            "static_actor",
            "static_actor",
            "instanced",
            "instanced",
            "blueprint"
        ]
    );
    // The mesh has its corners at (0,0,0), (1,0,0), (0,-1,0) and (0,0,1) m. In
    // the editor the first axis is cm 100 and the second +100, so +Y of the
    // editor is -Y of the project.
    // Actor_A: yaw 90 turns the editor's X into its Y, scale 2, at (10, -2, 0.5) m.
    let a = &placements[0];
    close(place(a, [1.0, 0.0, 0.0]), [10.0, -4.0, 0.5]);
    close(place(a, [0.0, -1.0, 0.0]), [8.0, -2.0, 0.5]);
    close(place(a, [0.0, 0.0, 1.0]), [10.0, -2.0, 2.5]);
    assert_eq!(a["scale"], serde_json::json!([2.0, 2.0, 2.0]));
    // The yaw sign: +90 in the editor is -90 about Z in a right-handed frame.
    let q = &a["rotation"];
    let half = std::f64::consts::FRAC_1_SQRT_2;
    assert!(q[0].as_f64().unwrap().abs() < 1e-6 && q[1].as_f64().unwrap().abs() < 1e-6);
    assert!((q[2].as_f64().unwrap() + half).abs() < 1e-5, "{q}");
    assert!((q[3].as_f64().unwrap() - half).abs() < 1e-5, "{q}");
    // The mirrored actor keeps the mirror as a negative scale, the corners flip.
    let m = &placements[1];
    assert_eq!(m["scale"], serde_json::json!([-1.0, 1.0, 1.0]));
    close(place(m, [1.0, 0.0, 0.0]), [2.0, 0.0, 0.0]);
    // The child hangs 1 m from its root along the root's rotated X: (0, 1100, 0) cm.
    let child = &placements[2];
    close(place(child, [0.0, 0.0, 0.0]), [0.0, -11.0, 0.0]);
    close(place(child, [1.0, 0.0, 0.0]), [0.0, -12.0, 0.0]);
    // The instances are composed with their component (0, 0, 100 cm up).
    close(place(&placements[3], [0.0, 0.0, 0.0]), [1.0, 0.0, 1.0]);
    close(place(&placements[4], [1.0, 0.0, 0.0]), [2.0, -2.0, 1.0]);
    assert_eq!(placements[4]["scale"], serde_json::json!([2.0, 2.0, 2.0]));
    // The pole: its mesh and the 3 m come from the Blueprint template, the root
    // turned it by 180 degrees.
    let pole = &placements[5];
    close(place(pole, [0.0, 0.0, 0.0]), [50.0, 0.0, 3.0]);
    close(place(pole, [1.0, 0.0, 0.0]), [49.0, 0.0, 3.0]);
    // The override material of the level component, resolved to an id; the
    // second slot has none.
    let red = &placements[0]["materials"];
    assert!(red[0].as_str().unwrap().starts_with('m'), "{red}");
    assert!(red[1].is_null());
    assert_eq!(summary.placements.by_kind["instanced"], 2);
    // The mesh ids are the ones of the package, and the sanity gate passes.
    let verified = check_package(&bytes).unwrap();
    assert_eq!(verified.placements, 6);
    let ids: Vec<String> = read_meshes(&bytes, &[])
        .unwrap()
        .iter()
        .map(|m| m.info.id.clone())
        .collect();
    assert!(
        placements
            .iter()
            .all(|p| ids.contains(&p["mesh"].as_str().unwrap().to_string()))
    );
}

#[test]
fn what_cannot_be_placed_is_counted_by_reason() {
    let (bytes, summary) = package(&content(level_default()), "reasons");
    let s = &summary.placements;
    assert_eq!(s.placements, 6);
    assert_eq!(s.dropped["mesh_denied"], 1);
    assert_eq!(s.dropped["mesh_not_in_tarball"], 1);
    assert_eq!(s.skips["blueprint_not_found"], 1);
    assert_eq!(s.skips["no_mesh"], 1);
    assert_eq!(s.skips["attach_cycle"], 2);
    assert_eq!(s.missing_blueprint_classes, 1);
    assert_eq!(s.sheared, 0);
    assert_eq!(s.defaulted_to_root, 0);
    assert_eq!(s.meshes_used, 2, "the asymmetric mesh and the lamp");
    // No original name leaks out of the package.
    let text = String::from_utf8_lossy(&bytes);
    for original in [
        "Actor_A", "BP_Lamp", "SM_asym", "T05_Test", "Pole", "MI_red", "Town05",
    ] {
        assert!(!text.contains(original), "`{original}` leaked");
    }
    // The blueprint mesh was read although only the Blueprint package names it.
    let (lo, hi) = s.bbox.unwrap();
    assert!(lo[0] <= 0.0 && hi[0] > 40.0);
}

#[test]
fn two_extractions_are_byte_identical() {
    let (a, _) = package(&content(level_default()), "det-a");
    let (b, _) = package(&content(level_default()), "det-b");
    assert_eq!(a, b);
}

fn gzip(bytes: &[u8], path: &Path) -> bool {
    use std::io::Write;
    let Ok(mut child) = std::process::Command::new("gzip")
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

fn extract_gz(files: &[(String, Vec<u8>)], label: &str) -> Option<(Vec<u8>, carla_art::Report)> {
    let dir = temp_dir(label);
    let borrowed: Vec<(&str, Vec<u8>)> =
        files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let tarball = dir.join("content.tar.gz");
    if !gzip(&tar(&borrowed), &tarball) {
        eprintln!("SKIPPED: the system gzip is not available");
        return None;
    }
    let job = carla_art::ExtractJob {
        tarball,
        out: dir.join("out.carsymart"),
        mapping: dir.join("map.json"),
        options: Options {
            map: "Town05".into(),
            cache_dir: dir.join("cache"),
            limits: carla_art::Limits::default(),
            all_meshes: false,
            level_set: Default::default(),
        },
        max_texture_bytes: 1 << 30,
    };
    let report = carla_art::extract(&job).unwrap();
    Some((std::fs::read(&job.out).unwrap(), report))
}

#[test]
fn a_mesh_needed_by_a_blueprint_that_comes_later_is_read_by_a_second_stream() {
    // The Blueprint package, which is the only one that names the lamp mesh,
    // comes after the mesh in the tarball: one stream cannot know it is needed.
    let mut late = content(level_default());
    let bp = late.remove(1);
    late.push(bp);
    let data = run_pass_lenient(&late, "late-one-stream");
    assert_eq!(
        data.late_meshes.len(),
        1,
        "the lamp mesh was seen too early"
    );
    let error = pass::run(
        &mut TarReader::new(
            &tar(&late
                .iter()
                .map(|(n, d)| (n.as_str(), d.clone()))
                .collect::<Vec<_>>())[..],
        ),
        &Options {
            map: "Town05".into(),
            cache_dir: temp_dir("late-strict").join("cache"),
            limits: carla_art::Limits::default(),
            all_meshes: false,
            level_set: Default::default(),
        },
    )
    .unwrap_err();
    assert!(
        matches!(error, pass::PassError::LevelAfterMesh(1)),
        "{error}"
    );
    let (early_bytes, _) = package(&content(level_default()), "late-reference");
    let Some((late_bytes, report)) = extract_gz(&late, "late-two-streams") else {
        return;
    };
    assert_eq!(report.data.counts.meshes_read_late, 1);
    assert!(report.data.late_meshes.is_empty());
    assert_eq!(report.summary.placements.placements, 6);
    // The order of the tarball does not change the package (the tarball hash
    // and size differ, so compare the placements and the meshes).
    for name in [
        "placements.json",
        "meshes.json",
        "meshes/g0001.msh",
        "meshes/g0002.msh",
    ] {
        assert_eq!(
            entry(&late_bytes, name),
            entry(&early_bytes, name),
            "{name}"
        );
    }
}

#[test]
fn unusual_instance_data_is_a_typed_skip_not_a_panic() {
    let matrices = [matrix([0.0; 3], 1.0)];
    // An element size other than 64.
    let layout = LevelFixture::build(|p| with_instances(p, 80, 1, &matrices));
    // A count that does not fit in the export.
    let truncated = LevelFixture::build(|p| with_instances(p, 64, 5, &matrices));
    // A count above the limit.
    let huge = LevelFixture::build(|p| with_instances(p, 64, i32::MAX, &matrices));
    // A negative count.
    let negative = LevelFixture::build(|p| with_instances(p, 64, -1, &matrices));
    // A matrix with a projective last column.
    let mut bad = matrix([0.0; 3], 1.0);
    bad[3] = 0.5;
    let projective = LevelFixture::build(|p| with_instances(p, 64, 1, &[bad]));
    // A matrix with NaN.
    let mut nan = matrix([0.0; 3], 1.0);
    nan[12] = f32::NAN;
    let not_finite = LevelFixture::build(|p| with_instances(p, 64, 1, &[nan]));
    // No instances at all.
    let empty = LevelFixture::build(|p| with_instances(p, 64, 0, &[]));
    let cases = [
        (layout, "instance_layout"),
        (truncated, "instance_truncated"),
        (huge, "instance_limit"),
        (negative, "instance_layout"),
        (projective, "instance_matrix"),
        (not_finite, "instance_matrix"),
        (empty, "instanced_without_instances"),
    ];
    for (i, (level, reason)) in cases.into_iter().enumerate() {
        let (_, summary) = package(&content(level), &format!("instances-{i}"));
        assert_eq!(summary.placements.placements, 4, "{reason}");
        assert_eq!(summary.placements.skips[reason], 1, "{reason}");
    }
}

#[test]
fn a_damaged_level_never_panics() {
    let level = level_default();
    let mut ok = 0usize;
    for at in (0..level.len()).step_by(3) {
        for flip in [0xffu8, 0x01] {
            let mut damaged = level.clone();
            damaged[at] ^= flip;
            if let Ok(package) = carla_art::uasset::Package::parse(&damaged) {
                ok += usize::from(carla_art::level::read_level(&package, &damaged).is_ok());
            }
        }
    }
    assert!(ok > 0);
    // Every prefix too.
    for end in (0..level.len()).step_by(11) {
        if let Ok(package) = carla_art::uasset::Package::parse(&level[..end]) {
            let _ = carla_art::level::read_level(&package, &level[..end]);
        }
    }
    let blueprint = blueprint_package();
    for at in (0..blueprint.len()).step_by(3) {
        let mut damaged = blueprint.clone();
        damaged[at] ^= 0xff;
        if let Ok(package) = carla_art::uasset::Package::parse(&damaged) {
            let _ = carla_art::blueprint::read_blueprint(&package, &damaged);
        }
    }
}

fn repack(
    package: &[u8],
    change: impl FnOnce(&mut BTreeMap<String, Vec<u8>>),
    manifest_edit: impl FnOnce(&mut serde_json::Value),
) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let mut files: BTreeMap<String, Vec<u8>> = container::read(package, &ReadLimits::default())
        .unwrap()
        .into_iter()
        .collect();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&files.remove(container::MANIFEST).unwrap()).unwrap();
    change(&mut files);
    manifest["files"]
        .as_array_mut()
        .unwrap()
        .retain(|e| files.contains_key(e["path"].as_str().unwrap()));
    for e in manifest["files"].as_array_mut().unwrap() {
        let data = &files[e["path"].as_str().unwrap()];
        e["bytes"] = data.len().into();
        e["sha256"] = carla_inventory::sha256_hex(Sha256::digest(data)).into();
    }
    manifest_edit(&mut manifest);
    container::write(&files, &serde_json::to_vec_pretty(&manifest).unwrap()).unwrap()
}

fn edit_placements(
    good: &[u8],
    edit: impl FnOnce(&mut serde_json::Value),
) -> Result<carla_art::verify::Verified, VerifyError> {
    check_package(&repack(
        good,
        |files| {
            let mut json: serde_json::Value =
                serde_json::from_slice(&files["placements.json"]).unwrap();
            edit(&mut json);
            files.insert("placements.json".into(), serde_json::to_vec(&json).unwrap());
        },
        |_| {},
    ))
}

#[test]
fn verify_refuses_bad_placements_and_old_versions() {
    let (good, _) = package(&content(level_default()), "verify");
    assert!(check_package(&good).is_ok());
    type Edit = Box<dyn Fn(&mut serde_json::Value)>;
    let cases: [(&str, Edit); 7] = [
        (
            "unknown_mesh",
            Box::new(|j| j["placements"][0]["mesh"] = "g9999".into()),
        ),
        (
            "scale_out_of_range",
            Box::new(|j| j["placements"][1]["scale"] = [0.0, 1.0, 1.0].into()),
        ),
        (
            "scale_out_of_range",
            Box::new(|j| j["placements"][1]["scale"] = [5000.0, 1.0, 1.0].into()),
        ),
        (
            "position_out_of_range",
            Box::new(|j| j["placements"][2]["position"] = [1e7, 0.0, 0.0].into()),
        ),
        (
            "rotation_not_unit",
            Box::new(|j| j["placements"][2]["rotation"] = [0.0, 0.0, 0.0, 2.0].into()),
        ),
        (
            "unknown_material",
            Box::new(|j| j["placements"][0]["materials"] = serde_json::json!(["m9999", null])),
        ),
        (
            "unknown_kind",
            Box::new(|j| j["placements"][0]["kind"] = "tree".into()),
        ),
    ];
    for (reason, edit) in cases {
        match edit_placements(&good, edit) {
            Err(VerifyError::Placements {
                failed, summary, ..
            }) => {
                assert_eq!(failed, 1, "{reason}");
                assert_eq!(summary[reason], 1, "{reason}");
            }
            other => panic!("{reason}: {other:?}"),
        }
    }
    // A count that lies, a level count that lies.
    assert!(matches!(
        check_package(&repack(
            &good,
            |_| {},
            |m| m["counts"]["placements"] = 99.into()
        )),
        Err(VerifyError::Manifest(_))
    ));
    assert!(matches!(
        edit_placements(&good, |j| j["levels"][0]["placements"] = 99.into()),
        Err(VerifyError::Manifest(_))
    ));
    // Version 2 (meshes, no placements) is refused with a typed, readable error.
    for version in [1, 2] {
        let old = repack(&good, |_| {}, |m| m["schema_version"] = version.into());
        let error = check_package(&old).unwrap_err();
        assert!(
            matches!(error, VerifyError::OldVersion(v) if v == version),
            "{error}"
        );
        assert!(error.to_string().contains("reads version 3"));
    }
    // The file must be there.
    let without = repack(
        &good,
        |files| {
            files.remove("placements.json");
        },
        |m| {
            let files = m["files"].as_array_mut().unwrap();
            files.retain(|f| f["path"] != "placements.json");
        },
    );
    assert!(check_package(&without).is_err());
}

#[test]
fn the_transform_maths_follow_the_editor_conventions() {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
    // Pitch 90 turns the editor's X axis up; roll 90 turns Z toward Y... in
    // the editor's rotation matrix the rows are the images of the axes.
    let pitch = Xf::from_trs([0.0; 3], [90.0, 0.0, 0.0], [1.0; 3]);
    let up = pitch.apply_point([1.0, 0.0, 0.0]);
    near(up[2], 1.0);
    near(up[0], 0.0);
    let roll = Xf::from_trs([0.0; 3], [0.0, 0.0, 90.0], [1.0; 3]);
    let image = roll.apply_point([0.0, 1.0, 0.0]);
    near(image[2], -1.0);
    // Scale comes first, then the rotation, then the translation.
    let both = Xf::from_trs([10.0, 0.0, 0.0], [0.0, 90.0, 0.0], [2.0, 1.0, 1.0]);
    let p = both.apply_point([1.0, 0.0, 0.0]);
    near(p[0], 10.0);
    near(p[1], 2.0);
    // Composition: the child is applied first.
    let parent = Xf::from_trs([0.0, 100.0, 0.0], [0.0, 90.0, 0.0], [1.0; 3]);
    let child = Xf::from_trs([100.0, 0.0, 0.0], [0.0; 3], [1.0; 3]);
    let world = child.then(&parent);
    near(world.t[0], 0.0);
    near(world.t[1], 200.0);
    // Projection: metres, mirrored Y, mirror kept as a negative scale.
    let mirror = Xf::from_trs([100.0, 200.0, 300.0], [0.0; 3], [-1.0, 1.0, 1.0])
        .project()
        .unwrap();
    assert_eq!(mirror.position, [1.0, -2.0, 3.0]);
    assert_eq!(mirror.scale, [-1.0, 1.0, 1.0]);
    near(mirror.rotation[3], 1.0);
    // A non-uniform scale under a rotation shears; the projection reports it.
    let shear = Xf::from_trs([0.0; 3], [0.0, 30.0, 0.0], [1.0; 3]).then(&Xf::from_trs(
        [0.0; 3],
        [0.0; 3],
        [1.0, 3.0, 1.0],
    ));
    assert!(shear.project().unwrap().shear > 1e-3);
    // A flat axis cannot be placed.
    assert!(
        Xf::from_trs([0.0; 3], [0.0; 3], [0.0, 1.0, 1.0])
            .project()
            .is_err()
    );
    assert!(
        Xf::from_trs([f64::NAN, 0.0, 0.0], [0.0; 3], [1.0; 3])
            .project()
            .is_err()
    );
    // Applying the projected transform to a project-frame point equals the
    // editor transform on the editor's version of the point (Y negated, cm).
    let xf = Xf::from_trs([120.0, -340.0, 56.0], [10.0, 200.0, -30.0], [1.5, 0.5, 2.0]);
    let projected = xf.project().unwrap();
    let point_m = [0.7, -1.3, 2.1];
    let editor_point = [point_m[0] * 100.0, -point_m[1] * 100.0, point_m[2] * 100.0];
    let editor = xf.apply_point(editor_point);
    let ours = projected.apply(point_m);
    near(ours[0], editor[0] / 100.0);
    near(ours[1], -editor[1] / 100.0);
    near(ours[2], editor[2] / 100.0);
}

/// The package made from the real tarball must carry placements: prints SKIPPED
/// when it is not there or is of an older format.
#[test]
fn the_real_town05_package_has_placements_when_present() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/raw/carla-content/art/town05.carsymart");
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!(
            "SKIPPED: {} is absent (run `carla-art extract`)",
            path.display()
        );
        return;
    };
    match check_package(&bytes) {
        Err(VerifyError::OldVersion(v)) => {
            eprintln!("SKIPPED: the package on disk is format version {v}; extract again");
        }
        Err(error) => panic!("{error}"),
        Ok(verified) => {
            assert!(verified.placements > 1000, "{verified:?}");
            eprintln!("real placements: {}", verified.placements);
        }
    }
}
