use std::io::Write;
use std::process::{Command, Stdio};

use carla_inventory::{category_of, hints_of, inventory, inventory_tar, kind_of, summary_markdown};
use sha2::{Digest, Sha256};

const ABC_SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

/// One ustar entry (header + data + padding), built by hand so the test does not
/// rely on the reader's own code path.
fn entry(name: &str, flag: u8, data: &[u8]) -> Vec<u8> {
    let mut header = [0u8; 512];
    let (prefix, base) = if name.len() > 100 {
        let split = name[..name.len() - 1].rfind('/').expect("splittable name");
        (&name[..split], &name[split + 1..])
    } else {
        ("", name)
    };
    header[..base.len()].copy_from_slice(base.as_bytes());
    header[100..107].copy_from_slice(b"0000644");
    header[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
    header[156] = flag;
    header[257..263].copy_from_slice(b"ustar\0");
    header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    header[148..156].fill(b' ');
    let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
    header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    let mut out = header.to_vec();
    out.extend_from_slice(data);
    out.resize(out.len() + (512 - data.len() % 512) % 512, 0);
    out
}

fn tar_bytes() -> Vec<u8> {
    let mut tar = Vec::new();
    // Deliberately out of path order.
    tar.extend(entry("Static/Vegetation/Trees/SM_Oak.uasset", b'0', b"abc"));
    tar.extend(entry("Maps/OpenDrive/Town05.xodr", b'0', b"<OpenDRIVE/>"));
    tar.extend(entry(
        "Static/Car/4Wheeled/AudiTT/T_Body_d.uasset",
        b'0',
        b"",
    ));
    tar.extend(entry("Static/Other/Fonts/Roboto.TTF", b'0', b"font"));
    tar.extend(entry("README", b'0', b"x"));
    tar.extend(entry("Static/", b'5', b""));
    tar.resize(tar.len() + 1024, 0);
    tar
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut child = Command::new("gzip")
        .arg("-c")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = data.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&data).unwrap());
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    output.stdout
}

fn tarball() -> Vec<u8> {
    gzip(&tar_bytes())
}

#[test]
fn inventories_regular_files_sorted_with_hashes() {
    let bytes = tarball();
    let inv = inventory(&bytes[..]).unwrap();
    let paths: Vec<_> = inv.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "Maps/OpenDrive/Town05.xodr",
            "README",
            "Static/Car/4Wheeled/AudiTT/T_Body_d.uasset",
            "Static/Other/Fonts/Roboto.TTF",
            "Static/Vegetation/Trees/SM_Oak.uasset",
        ]
    );
    assert_eq!(inv.other_entries, 1, "the directory is counted, not listed");
    let oak = &inv.files[4];
    assert_eq!((oak.size, oak.sha256.as_str()), (3, ABC_SHA));
    assert_eq!(
        (oak.category, oak.kind, oak.extension.as_str()),
        ("vegetation", "static_mesh", "uasset")
    );
    assert_eq!(inv.files[3].extension, "ttf");
    assert_eq!(inv.files[1].extension, "");
    assert_eq!(inv.tarball_size, bytes.len() as u64);
    assert_eq!(
        inv.tarball_sha256,
        Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
}

#[test]
fn json_is_deterministic_and_parses() {
    let bytes = tarball();
    let write = || {
        let mut out = Vec::new();
        inventory(&bytes[..]).unwrap().write_json(&mut out).unwrap();
        out
    };
    let (a, b) = (write(), write());
    assert_eq!(a, b);
    let value: serde_json::Value = serde_json::from_slice(&a).unwrap();
    assert_eq!(value["files"].as_array().unwrap().len(), 5);
    assert_eq!(value["files"][4]["sha256"], ABC_SHA);
}

#[test]
fn categories_kinds_and_hints() {
    assert_eq!(category_of("Maps/Town05.umap"), "maps");
    assert_eq!(category_of("road_xodr/a.xodr"), "maps");
    assert_eq!(category_of("Blueprints/Vehicles/X/BP_X.uasset"), "vehicles");
    assert_eq!(category_of("Static/Building/M_W.uasset"), "buildings");
    assert_eq!(
        category_of("Static/Pole/StreetLights/SM_L.uasset"),
        "street_furniture"
    );
    assert_eq!(category_of("Odd/thing.bin"), "other");
    assert_eq!(
        kind_of("Static/GenericMaterials/MI_Water.uasset"),
        "material_instance"
    );
    assert_eq!(kind_of("Static/X/Textures/Plain.uasset"), "texture");
    assert_eq!(kind_of("Maps/Town01.umap"), "level");
    assert_eq!(
        hints_of("Static/Car/4Wheeled/BmwGranTourer/SM_Body.uasset"),
        ["vehicle_brand"]
    );
    assert_eq!(
        hints_of("Static/Prop/Quixel_Megascans/SM_Rock.uasset"),
        ["megascans", "quixel"]
    );
    assert_eq!(
        hints_of("Marketplace/Synty/UE-Only/SM_A.uasset"),
        ["marketplace", "synty", "ue_only"]
    );
    assert_eq!(hints_of("Static/Other/Fonts/Roboto.ttf"), ["font"]);
    assert!(hints_of("Static/Static/SM_TrashCan05.uasset").is_empty());
    // The brand hint is for vehicle folders only: a street named after a maker is not flagged.
    assert!(hints_of("Static/Road/Ford_Street/SM_Road.uasset").is_empty());
}

#[test]
fn summary_has_counts_not_paths() {
    let inv = inventory(&tarball()[..]).unwrap();
    let text = summary_markdown(&inv);
    assert!(text.contains(&inv.tarball_sha256));
    assert!(text.contains("| Regular files | 5 |"));
    assert!(text.contains("| `vegetation` | 1 | 3 |"));
    assert!(text.contains("| `uasset` | 2 | 3 |"));
    assert!(
        !text.contains("SM_Oak"),
        "no per-file path in the committed summary"
    );
    assert!(
        !text.contains("AudiTT") && !text.contains("4Wheeled"),
        "no brand names"
    );
    assert_eq!(text, summary_markdown(&inv));
}

#[test]
fn rejects_non_gzip_input() {
    assert!(inventory(&b"not a tarball"[..]).is_err());
}

#[test]
fn reads_long_names_and_pax_headers() {
    let long = format!("Static/{}/SM_Long.uasset", "d".repeat(120));
    let mut tar = entry(&long, b'0', b"abc");
    // GNU long name: the data of an `L` entry is the next entry's path.
    let gnu_name = format!("Static/{}/SM_Gnu.uasset", "g".repeat(150));
    tar.extend(entry(
        "././@LongLink",
        b'L',
        format!("{gnu_name}\0").as_bytes(),
    ));
    tar.extend(entry("truncated", b'0', b"abc"));
    // pax: path override.
    let body = "path=Static/Pax/SM_Pax.uasset\n";
    let record = format!("{} {body}", body.len() + 3);
    assert_eq!(record.len(), body.len() + 3);
    tar.extend(entry("PaxHeader", b'x', record.as_bytes()));
    tar.extend(entry("short", b'0', b"abc"));
    tar.resize(tar.len() + 1024, 0);
    let (files, other) = inventory_tar(&tar[..]).unwrap();
    let paths: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(other, 0);
    let mut expected = [long.as_str(), gnu_name.as_str(), "Static/Pax/SM_Pax.uasset"];
    expected.sort_unstable();
    assert_eq!(paths, expected);
    assert!(files.iter().all(|f| f.sha256 == ABC_SHA));
}

#[test]
fn rejects_a_corrupt_header() {
    let mut tar = tar_bytes();
    tar[10] ^= 0xff;
    assert!(inventory_tar(&tar[..]).is_err());
    let truncated = &tar_bytes()[..600];
    assert!(inventory_tar(truncated).is_err());
}
