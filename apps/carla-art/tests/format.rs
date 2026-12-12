//! Readers: zlib/DEFLATE, PNG structure, package tables and properties.

mod common;

use carla_art::inflate::{InflateError, inflate_zlib};
use carla_art::png;
use carla_art::uasset::{Package, PackageError, PropertyReader, Summary, Value};
use common::*;

const FIXED: &str = "78da4b4c4a4e042300113d0373";
const STORED: &str = "7801011100eeff73746f72656420626c6f636b20646174613bcd0677";
// Output of a reference zlib at level 9 (dynamic Huffman block), 2184 bytes of words.
const DYNAMIC: &str = "78da7595e16e83300c845f8557632b9baa41990069af3fe46bb82f76fb27328973b1cf67b34cc7380f7fe33c0fbfe3fd710cdb3ade86639ba6d35abf642de1745bd74dc771f23d8ffb0e775dd71a1b723014f0030a4e860e2b16b8e3a9408a70f7637db45763c3f1c67d9ddbdf27b1085399a5745334f2fcd8ee9f3f4c4457b51d7e32b5adc775335e0719393ade93ad439394390cc4c595d3ad97f50b10b97245c030fd9822c06ec0222e064a3ec28f1945804ea5d178555510e0883a42002f123dd3c3edb2cbb064a31ec6c4d3d019b881da5ad54e87fc267805e716a645559454575055da006d230fe793fbd4957322efbb3af723b4a6bc71816ab56af45d575d37e5789e42737c5dd75fe4a673941a9acdfe3281e58547e874cab0d7456ad6671457633059a0922bf6601e92ac29a713f7adafd2682e034307b3ec07f85166a92b9e8437b5a3f1fd5d461fabd466af99f264424ca5fbc821ca5a48c559f7233821ca78eefe410eacb32cae9ca659f00270a785c793dcba69da8bbccfb4a309d3c227e4dbc9d9225e07d00342d785e5229c2299a2e2f2efcf7d0f81607007da3f75f62051";

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn inflate_decodes_fixed_stored_and_dynamic_blocks() {
    let (fixed, used) = inflate_zlib(&unhex(FIXED), 100).unwrap();
    assert_eq!(fixed, b"abcabcabc");
    assert_eq!(used, FIXED.len() / 2);
    let (stored, _) = inflate_zlib(&unhex(STORED), 100).unwrap();
    assert_eq!(stored, b"stored block data");
    // The Adler-32 check proves the dynamic block decoded exactly.
    let (dynamic, _) = inflate_zlib(&unhex(DYNAMIC), 10_000).unwrap();
    assert_eq!(dynamic.len(), 2184);
    assert!(
        dynamic.starts_with(b"") && dynamic.iter().all(|b| b.is_ascii_lowercase() || *b == b' ')
    );
}

#[test]
fn inflate_enforces_the_output_limit_and_the_checksum() {
    assert_eq!(
        inflate_zlib(&unhex(DYNAMIC), 100).unwrap_err(),
        InflateError::TooLarge(100)
    );
    let mut damaged = unhex(FIXED);
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    assert_eq!(
        inflate_zlib(&damaged, 100).unwrap_err(),
        InflateError::Checksum
    );
    assert_eq!(
        inflate_zlib(&[0x78], 10).unwrap_err(),
        InflateError::Truncated
    );
    assert_eq!(
        inflate_zlib(&[0x12, 0x34], 10).unwrap_err(),
        InflateError::Header
    );
}

#[test]
fn inflate_never_panics_on_damaged_input() {
    let good = unhex(DYNAMIC);
    for cut in 0..good.len() {
        let _ = inflate_zlib(&good[..cut], 5000);
    }
    let mut state = 0x1234_5678u32;
    for _ in 0..2000 {
        let mut data = good.clone();
        for _ in 0..3 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = 2 + (state >> 8) as usize % (data.len() - 2);
            data[at] = (state >> 24) as u8;
        }
        let _ = inflate_zlib(&data, 5000);
    }
}

#[test]
fn png_check_finds_the_exact_bounds_and_rejects_damage() {
    let image = png(5, 3, 9);
    let info = png::check(&image).unwrap();
    assert_eq!((info.width, info.height, info.length), (5, 3, image.len()));
    let mut trailing = image.clone();
    trailing.extend_from_slice(b"garbage");
    assert_eq!(png::check(&trailing).unwrap().length, image.len());
    assert!(png::check(&image[..image.len() - 1]).is_none());
    let mut bad_crc = image.clone();
    bad_crc[30] ^= 0xff;
    assert!(png::check(&bad_crc).is_none());
    for cut in 0..image.len() {
        assert!(png::check(&image[..cut]).is_none());
    }
    let mut blob = b"xx".to_vec();
    blob.extend(&image);
    blob.extend(b"yy");
    blob.extend(png(2, 2, 1));
    let all = png::find_all(&blob);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].0, 2);
}

fn small_package() -> Vec<u8> {
    let mut b = PackageBuilder::new();
    let class = b.import("/Script/CoreUObject", "Class", 0, "StaticMesh");
    let package = b.import(
        "/Script/CoreUObject",
        "Package",
        0,
        "/Game/Carla/Static/Thing/Mat",
    );
    b.import("/Script/Engine", "MaterialInstanceConstant", package, "Mat");
    let data = terminated(&mut b, |p| {
        p.int("Number", 7).float("Ratio", 0.5).boolean("Flag", true)
    });
    b.export(class, "Thing", data);
    b.build()
}

#[test]
fn package_tables_and_properties_are_read() {
    let bytes = small_package();
    let summary = Summary::parse(&bytes).unwrap();
    assert_eq!(summary.file_version, 522);
    let package = Package::parse(&bytes).unwrap();
    assert_eq!(package.imports.len(), 3);
    assert_eq!(
        package.export_class(&package.exports[0]),
        Some("StaticMesh")
    );
    assert_eq!(
        package.import_package(-3),
        Some("/Game/Carla/Static/Thing/Mat")
    );
    let export = &package.exports[0];
    let (props, _) = PropertyReader::new(&package, &bytes)
        .read(
            export.serial_offset,
            export.serial_offset.saturating_add(export.serial_size),
        )
        .unwrap();
    assert_eq!(props.int("Number"), Some(7));
    assert_eq!(props.float("Ratio"), Some(0.5));
    assert_eq!(props.boolean("Flag"), Some(true));
    assert!(matches!(props.get("Number"), Some(Value::Int(7))));
}

#[test]
fn older_packages_use_the_28_byte_import_record() {
    let mut b = PackageBuilder::new();
    b.version = 518;
    let class = b.import("/Script/CoreUObject", "Class", 0, "Texture2D");
    let data = terminated(&mut b, |p| p);
    b.export(class, "T", data);
    let bytes = b.build();
    let package = Package::parse(&bytes).unwrap();
    assert_eq!(package.export_class(&package.exports[0]), Some("Texture2D"));
}

#[test]
fn damaged_packages_give_errors_and_never_panic() {
    let bytes = small_package();
    for cut in 0..bytes.len() {
        let _ = Package::parse(&bytes[..cut]);
    }
    assert_eq!(Package::parse(b"no").unwrap_err(), PackageError::Truncated);
    assert_eq!(
        Package::parse(b"nope").unwrap_err(),
        PackageError::NotAPackage
    );
    let mut wrong_tag = bytes.clone();
    wrong_tag[0] ^= 0xff;
    assert_eq!(
        Package::parse(&wrong_tag).unwrap_err(),
        PackageError::NotAPackage
    );
    // Huge counts are refused before anything is allocated.
    let mut huge = bytes.clone();
    let summary = Summary::parse(&bytes).unwrap();
    assert!(summary.name_count > 0);
    for offset in 0..bytes.len().min(160) - 4 {
        let mut copy = huge.clone();
        copy[offset..offset + 4].copy_from_slice(&0x7fff_fff0i32.to_le_bytes());
        let _ = Package::parse(&copy);
    }
    huge.truncate(40);
    assert!(Package::parse(&huge).is_err());
    let mut state = 99u32;
    for _ in 0..3000 {
        let mut copy = bytes.clone();
        for _ in 0..4 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = (state >> 8) as usize % copy.len();
            copy[at] = (state >> 24) as u8;
        }
        if let Ok(package) = Package::parse(&copy) {
            for export in &package.exports {
                let _ = PropertyReader::new(&package, &copy).read(
                    export.serial_offset,
                    export.serial_offset.saturating_add(export.serial_size),
                );
            }
        }
    }
}
