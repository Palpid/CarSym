//! `carla-art extract|verify|probe|probe-mesh`; see `docs/ART_PACKAGE.md`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use carla_art::pass::{Limits, Options};
use carla_art::{ExtractJob, extract, verify_file};

const USAGE: &str = "\
usage:
  carla-art extract <content.tar.gz> --out <map.carsymart> --mapping <mapping.json>
                    [--cache <dir>] [--map Town05] [--max-texture-mib 4096]
  carla-art verify <map.carsymart>
  carla-art probe <package.uasset>
  carla-art probe-mesh <mesh.uasset> [--obj <out.obj>]
extract streams the tarball once and writes the art package (textures and materials of
the map) and a local mapping of generated ids to original paths, which must never be
committed. verify checks a package. probe prints what is read from one package.
probe-mesh recovers the geometry of one static mesh package (spike, stage 2) and prints
its numbers; --obj writes a Wavefront OBJ of the first level of detail (metres, Z up,
right-handed) for a quick look, to a path outside the repository (for example target/tmp).";

fn fail(message: &str) -> ExitCode {
    eprintln!("carla-art: {message}\n{USAGE}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("extract") => run_extract(args.collect()),
        Some("verify") => run_verify(args.collect()),
        Some("probe") => run_probe(args.collect()),
        Some("probe-mesh") => run_probe_mesh(args.collect()),
        _ => fail("a subcommand is required"),
    }
}

fn run_extract(args: Vec<String>) -> ExitCode {
    let mut it = args.into_iter();
    let (mut tarball, mut out, mut mapping, mut cache) = (None, None, None, None);
    let mut map = "Town05".to_string();
    let mut max_mib = 4096u64;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out" => out = it.next(),
            "--mapping" => mapping = it.next(),
            "--cache" => cache = it.next(),
            "--map" => map = it.next().unwrap_or_default(),
            "--max-texture-mib" => {
                max_mib = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            }
            other if other.starts_with('-') => return fail(&format!("unknown option {other}")),
            other => {
                if tarball.replace(other.to_string()).is_some() {
                    return fail("only one input file");
                }
            }
        }
    }
    let (Some(tarball), Some(out), Some(mapping)) = (tarball, out, mapping) else {
        return fail("an input file, --out and --mapping are required");
    };
    if map.is_empty() || max_mib == 0 {
        return fail("--map and --max-texture-mib need a value");
    }
    let out = PathBuf::from(out);
    let cache = cache.map_or_else(|| out.with_extension("cache"), PathBuf::from);
    let job = ExtractJob {
        tarball: tarball.into(),
        out,
        mapping: mapping.into(),
        options: Options {
            map,
            cache_dir: cache,
            limits: Limits::default(),
        },
        max_texture_bytes: max_mib << 20,
    };
    match extract(&job) {
        Ok(report) => {
            let (c, s, p) = (
                &report.data.counts,
                &report.selection.stats,
                &report.summary,
            );
            println!("tarball SHA-256 {}", report.data.tarball_sha256);
            println!(
                "entries {} packages {} unparsed {} meshes {} levels {} materials {} instances {} textures {}",
                c.entries,
                c.packages,
                c.unparsed,
                c.meshes,
                c.levels_of_map,
                c.materials,
                c.instances,
                c.textures
            );
            println!("denied by reason: {:?}", c.denied);
            println!("textures without a PNG: {:?}", c.textures_without_png);
            println!("selection: {s:?}");
            println!(
                "package: {} materials, {} textures, {} texture bytes, {} bytes, SHA-256 {}",
                p.materials, p.textures, p.texture_bytes, p.package_bytes, p.package_sha256
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("carla-art: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_verify(args: Vec<String>) -> ExitCode {
    let [path] = args.as_slice() else {
        return fail("verify takes one file");
    };
    match verify_file(path.as_ref()) {
        Ok(v) => {
            println!(
                "ok: {} files, {} textures, {} materials, source SHA-256 {}",
                v.files, v.textures, v.materials, v.tarball_sha256
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("carla-art: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_probe(args: Vec<String>) -> ExitCode {
    let [path] = args.as_slice() else {
        return fail("probe takes one file");
    };
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    let package = match carla_art::uasset::Package::parse(&data) {
        Ok(package) => package,
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    for export in &package.exports {
        *classes
            .entry(package.export_class(export).unwrap_or("?").to_string())
            .or_default() += 1;
    }
    println!(
        "version {} exports {classes:?}",
        package.summary.file_version
    );
    for (class, kind) in [
        ("Material", carla_art::material::MaterialClass::Material),
        (
            "MaterialInstanceConstant",
            carla_art::material::MaterialClass::Instance,
        ),
    ] {
        if classes.contains_key(class) {
            println!(
                "{:#?}",
                carla_art::material::read_material(&package, &data, kind)
            );
        }
    }
    if classes.contains_key("Texture2D") {
        match carla_art::texture::source_png(&package, &data, 256 << 20) {
            Ok(image) => println!(
                "png {}x{} {} bytes",
                image.info.width,
                image.info.height,
                image.png.len()
            ),
            Err(error) => {
                println!("no png: {error}");
                let end = package.exports_end();
                println!("exports end {end} of {}", data.len());
                println!(
                    "region starts {:02x?}",
                    &data[end.min(data.len())..(end + 48).min(data.len())]
                );
                for (offset, info) in carla_art::png::find_all(&data) {
                    println!("png at {offset}: {info:?}");
                }
            }
        }
    }
    ExitCode::SUCCESS
}

fn run_probe_mesh(args: Vec<String>) -> ExitCode {
    let mut it = args.into_iter();
    let (mut path, mut obj) = (None, None);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--obj" => obj = it.next(),
            other if other.starts_with('-') => return fail(&format!("unknown option {other}")),
            other => {
                if path.replace(other.to_string()).is_some() {
                    return fail("only one input file");
                }
            }
        }
    }
    let Some(path) = path else {
        return fail("probe-mesh takes one file");
    };
    let name = std::path::Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().replace("__", "/"))
        .unwrap_or_default();
    if let Some(reason) = carla_art::deny::deny_reason(&name) {
        eprintln!("carla-art: refused, the deny-list names this file ({reason})");
        return ExitCode::FAILURE;
    }
    let result = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|data| {
            let package = carla_art::uasset::Package::parse(&data).map_err(|e| e.to_string())?;
            let slots =
                carla_art::mesh::material_slots(&package, &data).map_err(|e| e.to_string())?;
            let lods =
                carla_art::mesh::source_models(&package, &data).map_err(|e| e.to_string())?;
            Ok((slots, lods))
        });
    let (slots, lods) = match result {
        Ok(found) => found,
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    for (index, slot) in slots.iter().enumerate() {
        println!("slot {index}: {slot:?}");
    }
    for (index, lod) in lods.iter().enumerate() {
        println!("lod {index}: groups {:?}", lod.group_names);
        println!("{:#?}", lod.stats());
    }
    if let (Some(out), Some(lod)) = (obj, lods.first()) {
        if let Err(error) = std::fs::write(&out, lod.to_obj()) {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
        println!("wrote {out}");
    }
    ExitCode::SUCCESS
}
