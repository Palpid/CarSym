//! `carla-art extract|verify|export-mesh|probe|probe-mesh`; see
//! `docs/ART_PACKAGE.md`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use carla_art::pass::{Limits, Options};
use carla_art::{ExtractJob, extract};

const USAGE: &str = "\
usage:
  carla-art extract <content.tar.gz> --out <map.carsymart> --mapping <mapping.json>
                    [--cache <dir>] [--map Town05] [--max-texture-mib 4096] [--all-meshes]
                    [--levels streaming|full|all]
  carla-art extract-vehicles <content.tar.gz> --i-accept-local-only --out <data/raw/.../vehicles.carsymart>
                    --mapping <data/raw/.../vehicles-mapping.json> [--cache <data/raw/.../dir>]
                    [--catalogue assets/vehicles/carla-vehicles.json]
  carla-art export-vehicle <vehicles.carsymart> --out-dir <dir> [--id <catalogue id>]...
  carla-art verify <map-or-vehicles.carsymart>
  carla-art export-mesh <map.carsymart> --out-dir <dir> [--id g0001]... [--first N]
  carla-art probe <package.uasset>
  carla-art probe-mesh <mesh.uasset> [--obj <out.obj>]
  carla-art probe-level <package> [--class C] [--name N] [--index I] [--limit N] [--tail]
  carla-art probe-placements <dir>
extract-vehicles is the one exception to the deny-list: it extracts the CARLA vehicles COMPLETE
(emblems and manufacturer designs included) for the owner's PERSONAL LOCAL USE ONLY. It needs
--i-accept-local-only, writes only below a data/raw/ directory (git-ignored) to a file named
vehicles*.carsymart, and the package says in its manifest and its LICENSES that it is restricted,
holds third-party trademarks that the CARLA permission does not cover, and must never be committed,
bundled, exported or distributed (ci/check-assets-manifest.py fails if one could be).
extract streams the tarball once and writes the art package (textures, materials, static
meshes and the placements of the map; --all-meshes reads the geometry of every non-denied mesh, needed only if a
level could come after the meshes it places) and a local mapping of generated ids to original paths, which must never be
committed. verify checks a package, including the sanity gate of every mesh. export-mesh
reads meshes BACK from a package and writes Wavefront OBJ files (dev helper for a visual
check; use a directory outside the repository, for example target/tmp). probe prints what is read from one package.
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
        Some("extract-vehicles") => run_extract_vehicles(args.collect()),
        Some("export-vehicle") => run_export_vehicle(args.collect()),
        Some("verify") => run_verify(args.collect()),
        Some("export-mesh") => run_export_mesh(args.collect()),
        Some("probe") => run_probe(args.collect()),
        Some("probe-mesh") => run_probe_mesh(args.collect()),
        Some("probe-skeletal") => run_probe_skeletal(args.collect()),
        Some("probe-level") => run_probe_level(args.collect()),
        Some("probe-placements") => run_probe_placements(args.collect()),
        _ => fail("a subcommand is required"),
    }
}

fn run_extract(args: Vec<String>) -> ExitCode {
    let mut it = args.into_iter();
    let (mut tarball, mut out, mut mapping, mut cache) = (None, None, None, None);
    let mut map = "Town05".to_string();
    let mut max_mib = 4096u64;
    let mut all_meshes = false;
    let mut level_set = carla_art::pass::LevelSet::default();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out" => out = it.next(),
            "--mapping" => mapping = it.next(),
            "--cache" => cache = it.next(),
            "--all-meshes" => all_meshes = true,
            "--levels" => {
                level_set = match it.next().as_deref() {
                    Some("streaming") => carla_art::pass::LevelSet::Streaming,
                    Some("full") => carla_art::pass::LevelSet::Full,
                    Some("all") => carla_art::pass::LevelSet::All,
                    _ => return fail("--levels is streaming, full or all"),
                };
            }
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
            all_meshes,
            level_set,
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
                "meshes: {} packed in the pass, {} deferred (not placed by the map), skipped by reason (all read): {:?}",
                c.meshes_packed, c.meshes_deferred, c.mesh_skips
            );
            println!(
                "closure meshes: {} packed, skipped {:?}, denied {}, missing {}, multi-LOD {} (LOD0 used), with polygons over 3 sides {}",
                s.meshes_packed,
                s.mesh_skips,
                s.meshes_denied,
                s.meshes_missing,
                s.meshes_multi_lod,
                s.meshes_with_ngons
            );
            println!(
                "package: {} materials, {} textures, {} texture bytes, {} bytes, SHA-256 {}",
                p.materials, p.textures, p.texture_bytes, p.package_bytes, p.package_sha256
            );
            println!(
                "mesh section: {} meshes, {} vertices, {} triangles, {} bytes, rejected by the sanity gate {:?}, slots {} (unresolved {})",
                p.meshes,
                p.vertices,
                p.triangles,
                p.mesh_bytes,
                p.meshes_rejected,
                p.slots,
                p.slots_unresolved
            );
            let pl = &p.placements;
            println!(
                "levels read {} (unread {}, left out by --levels {}), blueprints read {} (unread {}); meshes read by the second stream {}; streaming-level transforms ignored {}",
                c.levels_read,
                c.levels_unread,
                c.levels_not_placed,
                c.blueprints,
                c.blueprints_unread,
                c.meshes_read_late,
                pl.level_transforms
            );
            println!(
                "placements: {} written ({} bytes), by kind {:?}, by level {:?}, {} distinct meshes used",
                pl.placements, pl.bytes, pl.by_kind, pl.by_level, pl.meshes_used
            );
            println!(
                "placements dropped (mesh not in the package): {:?}",
                pl.dropped
            );
            println!(
                "components seen by kind {:?}; not placed, by reason {:?}",
                pl.components_seen, pl.skips
            );
            println!(
                "other components {:?}; Blueprint classes not found {}; defaulted to root {}; sheared {}; override slots {} (unresolved {})",
                pl.other_components,
                pl.missing_blueprint_classes,
                pl.defaulted_to_root,
                pl.sheared,
                pl.override_slots,
                pl.override_unresolved
            );
            if let Some((lo, hi)) = pl.bbox {
                println!("placement positions box (m): {lo:?} .. {hi:?}");
            }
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
    match carla_art::verify_any(path.as_ref()) {
        Ok(carla_art::VerifiedPackage::Map(v)) => {
            println!(
                "ok: {} files, {} textures, {} materials, {} meshes ({} vertices, {} triangles, {} bytes), {} placements, source SHA-256 {}",
                v.files,
                v.textures,
                v.materials,
                v.meshes,
                v.vertices,
                v.triangles,
                v.mesh_bytes,
                v.placements,
                v.tarball_sha256
            );
            ExitCode::SUCCESS
        }
        Ok(carla_art::VerifiedPackage::Vehicles(v)) => {
            println!(
                "ok (vehicles, LOCAL USE ONLY): {} vehicles, {} files, {} textures, {} materials, {} meshes ({} vertices, {} triangles, {} bytes), source SHA-256 {}",
                v.vehicles,
                v.files,
                v.textures,
                v.materials,
                v.meshes,
                v.vertices,
                v.triangles,
                v.mesh_bytes,
                v.tarball_sha256
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("carla-art: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_extract_vehicles(args: Vec<String>) -> ExitCode {
    let mut it = args.into_iter();
    let (mut tarball, mut out, mut mapping, mut cache) = (None, None, None, None);
    let mut catalogue = "assets/vehicles/carla-vehicles.json".to_string();
    let mut accepted = false;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out" => out = it.next(),
            "--mapping" => mapping = it.next(),
            "--cache" => cache = it.next(),
            "--catalogue" => catalogue = it.next().unwrap_or_default(),
            "--i-accept-local-only" => accepted = true,
            other if other.starts_with('-') => return fail(&format!("unknown option {other}")),
            other => {
                if tarball.replace(other.to_string()).is_some() {
                    return fail("only one input file");
                }
            }
        }
    }
    if !accepted {
        return fail(
            "extract-vehicles needs --i-accept-local-only: the vehicles are extracted complete \
             (manufacturer emblems and designs included) for personal local use only, and the \
             package must never be committed, bundled, exported or distributed",
        );
    }
    let (Some(tarball), Some(out), Some(mapping)) = (tarball, out, mapping) else {
        return fail("extract-vehicles needs a tarball, --out and --mapping");
    };
    let cache = cache.unwrap_or_else(|| {
        std::path::Path::new(&mapping)
            .with_file_name("vehicles-cache")
            .to_string_lossy()
            .into_owned()
    });
    let job = carla_art::VehicleJob {
        tarball: tarball.into(),
        out: out.into(),
        mapping: mapping.into(),
        cache: cache.into(),
        catalogue: catalogue.into(),
        limits: Limits {
            max_cache: 12 << 30,
            ..Limits::default()
        },
    };
    let report = match carla_art::extract_vehicles(&job) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    let (c, s) = (&report.counts, &report.summary);
    println!("LOCAL USE ONLY: do not commit, bundle, export or distribute this package");
    println!(
        "tarball entries {}, packages in scope {} ({} unparsed, {} too large), blueprints read {}, skeletal meshes {}, materials {} + instances {}, textures {} ({} PNG bytes cached, {} without a PNG source: {:?}, {} out of scope)",
        c.entries,
        c.packages_in_scope,
        c.unparsed,
        c.too_large,
        c.blueprints_read,
        c.skeletal_meshes,
        c.materials,
        c.instances,
        c.textures,
        c.cache_bytes,
        c.textures_without_png.values().sum::<u64>(),
        c.textures_without_png,
        c.textures_out_of_scope
    );
    println!(
        "skeletal meshes unreadable by reason: {:?}",
        c.skeletal_skips
    );
    println!(
        "package: {} vehicles, {} meshes ({} vertices, {} triangles, {} bytes), {} materials, {} textures ({} bytes), {} slots ({} unresolved), {} materials and {} textures missing; {} bytes, SHA-256 {}",
        s.vehicles,
        s.meshes,
        s.vertices,
        s.triangles,
        s.mesh_bytes,
        s.materials,
        s.textures,
        s.texture_bytes,
        s.slots,
        s.slots_unresolved,
        s.materials_missing,
        s.textures_missing,
        s.package_bytes,
        s.package_sha256
    );
    for (id, reason, detail) in &s.skipped {
        println!("skipped {id}: {reason} {detail}");
    }
    println!(
        "mixed triangles (corners on different bones): {}; flipped winding: {:?}; largest wheel pivot to bone distance: {:.1} cm",
        s.mixed_triangles, s.flipped, s.max_wheel_bone_offset_cm
    );
    for (id, size, catalogue, deviation) in &s.deviations {
        let flag = if deviation
            .iter()
            .any(|d| d.abs() > carla_art::vehicles::FLAG_DEVIATION_PCT)
        {
            " FLAG"
        } else {
            ""
        };
        println!(
            "size {id}: {:.2} x {:.2} x {:.2} m (catalogue {:.2} x {:.2} x {:.2}) deviation {:+.1} % {:+.1} % {:+.1} %{flag}",
            size[0],
            size[1],
            size[2],
            catalogue[0],
            catalogue[1],
            catalogue[2],
            deviation[0],
            deviation[1],
            deviation[2]
        );
    }
    ExitCode::SUCCESS
}

fn run_export_vehicle(args: Vec<String>) -> ExitCode {
    let mut it = args.into_iter();
    let (mut path, mut dir) = (None, None);
    let mut ids: Vec<String> = Vec::new();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out-dir" => dir = it.next(),
            "--id" => ids.extend(it.next()),
            other if other.starts_with('-') => return fail(&format!("unknown option {other}")),
            other => {
                if path.replace(other.to_string()).is_some() {
                    return fail("only one input file");
                }
            }
        }
    }
    let (Some(path), Some(dir)) = (path, dir) else {
        return fail("export-vehicle needs a package and --out-dir");
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = std::fs::create_dir_all(&dir) {
        eprintln!("carla-art: {error}");
        return ExitCode::FAILURE;
    }
    for id in &ids {
        // File names are catalogue ids, never taken from the input.
        if !id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return fail("a vehicle id is made of a-z, 0-9 and -");
        }
        match carla_art::vverify::vehicle_obj(&bytes, id) {
            Ok(obj) => {
                let out = std::path::Path::new(&dir).join(format!("{id}.obj"));
                if let Err(error) = std::fs::write(&out, obj) {
                    eprintln!("carla-art: {error}");
                    return ExitCode::FAILURE;
                }
                println!("{id} -> {}", out.display());
            }
            Err(error) => {
                eprintln!("carla-art: {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

fn run_export_mesh(args: Vec<String>) -> ExitCode {
    let mut it = args.into_iter();
    let (mut path, mut dir, mut first) = (None, None, None);
    let mut ids: Vec<String> = Vec::new();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out-dir" => dir = it.next(),
            "--id" => ids.extend(it.next()),
            "--first" => first = it.next().and_then(|v| v.parse::<usize>().ok()),
            other if other.starts_with('-') => return fail(&format!("unknown option {other}")),
            other => {
                if path.replace(other.to_string()).is_some() {
                    return fail("only one input file");
                }
            }
        }
    }
    let (Some(path), Some(dir)) = (path, dir) else {
        return fail("export-mesh needs a package and --out-dir");
    };
    let result = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| {
            carla_art::verify::check_package(&bytes).map_err(|e| e.to_string())?;
            carla_art::read_meshes(&bytes, &ids).map_err(|e| e.to_string())
        });
    let meshes = match result {
        Ok(meshes) => meshes,
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = std::fs::create_dir_all(&dir) {
        eprintln!("carla-art: {error}");
        return ExitCode::FAILURE;
    }
    for read in meshes.iter().take(first.unwrap_or(usize::MAX)) {
        // File names are generated ids, never taken from the input path.
        let out = std::path::Path::new(&dir).join(format!("{}.obj", read.info.id));
        if let Err(error) = std::fs::write(&out, read.mesh.to_obj(&read.info.slots)) {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
        println!(
            "{}: {} vertices, {} triangles, {} slots -> {}",
            read.info.id,
            read.info.vertices,
            read.info.triangles,
            read.info.slots.len(),
            out.display()
        );
    }
    ExitCode::SUCCESS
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

/// Dev helper: lists the exports of a package, and the tagged properties of
/// the ones that match (`--class`, `--name`, `--index`).
fn run_probe_level(args: Vec<String>) -> ExitCode {
    use carla_art::uasset::{Package, PropertyReader};
    let mut it = args.into_iter();
    let (mut path, mut class, mut name, mut index, mut limit) = (None, None, None, None, 10usize);
    let (mut tail, mut full) = (false, false);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--full" => full = true,
            "--class" => class = it.next(),
            "--name" => name = it.next(),
            "--index" => index = it.next().and_then(|v| v.parse::<usize>().ok()),
            "--limit" => limit = it.next().and_then(|v| v.parse().ok()).unwrap_or(10),
            "--tail" => tail = true,
            other if other.starts_with('-') => return fail(&format!("unknown option {other}")),
            other => path = Some(other.to_string()),
        }
    }
    let Some(path) = path else {
        return fail("probe-level takes one file");
    };
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    let package = match Package::parse(&data) {
        Ok(p) => p,
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut shown = 0;
    for (i, export) in package.exports.iter().enumerate() {
        let cls = package.export_class(export).unwrap_or("?");
        let hit = index.map_or_else(
            || {
                class.as_deref().is_some_and(|c| c == cls)
                    || name.as_deref().is_some_and(|n| n == export.name)
            },
            |n| n == i + 1,
        );
        if !hit {
            continue;
        }
        if shown >= limit {
            break;
        }
        shown += 1;
        println!(
            "#{} class {cls} name {} outer {} super {} template {} size {} off {}",
            i + 1,
            export.name,
            export.outer,
            export.super_index,
            export.template,
            export.serial_size,
            export.serial_offset
        );
        let end = export.serial_offset + export.serial_size;
        let mut reader = PropertyReader::new(&package, &data);
        match reader.read(export.serial_offset, end) {
            Ok((props, after)) => {
                for (n, v) in &props.0 {
                    let text = match v {
                        carla_art::uasset::Value::Array(a) if !full => {
                            format!("Array(len {})", a.len())
                        }
                        other => format!("{other:?}"),
                    };
                    let cap = if full { 6000 } else { 160 };
                    println!("  {n} = {}", &text[..text.len().min(cap)]);
                }
                println!(
                    "  after properties: {} of {} bytes remain",
                    end - after,
                    export.serial_size
                );
                if tail {
                    println!("  tail {:02x?}", &data[after..end.min(after + 96)]);
                }
            }
            Err(error) => println!("  properties: {error}"),
        }
    }
    if class.is_none() && name.is_none() && index.is_none() {
        for (i, export) in package.exports.iter().enumerate().take(limit) {
            println!(
                "#{} class {} name {} outer {} template {}",
                i + 1,
                package.export_class(export).unwrap_or("?"),
                export.name,
                export.outer,
                export.template
            );
        }
        for (i, import) in package.imports.iter().enumerate().take(limit) {
            println!(
                "import {} {} {} outer {}",
                -(i as i32) - 1,
                import.class_name,
                import.name,
                import.outer
            );
        }
    }
    ExitCode::SUCCESS
}

/// Dev helper: resolves the placements of the levels and Blueprints found in a
/// directory (files named like the tarball path with `/` replaced by `__`).
fn run_probe_placements(args: Vec<String>) -> ExitCode {
    use carla_art::blueprint::{is_blueprint, read_blueprint};
    use carla_art::level::read_level;
    use carla_art::pass::package_path;
    use carla_art::uasset::Package;
    let [dir] = args.as_slice() else {
        return fail("probe-placements takes one directory");
    };
    let mut files: Vec<_> = match std::fs::read_dir(dir) {
        Ok(read) => read.filter_map(Result::ok).map(|e| e.path()).collect(),
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    files.sort();
    let (mut levels, mut blueprints) = (BTreeMap::new(), BTreeMap::new());
    for path in files {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .replace("__", "/");
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        let Ok(package) = Package::parse(&data) else {
            continue;
        };
        let key = package_path(&name);
        if name.ends_with(".umap") {
            match read_level(&package, &data) {
                Ok(level) => {
                    println!(
                        "level {key}: {} actors, {} components, unreadable {}",
                        level.actors.len(),
                        level.components.len(),
                        level.unreadable
                    );
                    levels.insert(key, level);
                }
                Err(error) => println!("level {key}: {error}"),
            }
        } else if is_blueprint(&package) {
            match read_blueprint(&package, &data) {
                Ok(bp) => {
                    blueprints.insert(key, bp);
                }
                Err(error) => println!("blueprint {key}: {error}"),
            }
        }
    }
    let resolved = carla_art::placement::resolve(&levels, &blueprints, &Default::default());
    let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_level: BTreeMap<usize, usize> = BTreeMap::new();
    let mut meshes = std::collections::BTreeSet::new();
    for p in &resolved.placements {
        *by_kind.entry(p.kind.key()).or_default() += 1;
        *by_level.entry(p.level).or_default() += 1;
        meshes.insert(p.mesh.as_str());
    }
    println!("blueprints loaded {}", blueprints.len());
    if let Ok(path) = std::env::var("CARLA_ART_PLACEMENT_CSV") {
        let mut csv = String::from("level,kind,mesh,x,y,z,qx,qy,qz,qw,sx,sy,sz\n");
        for p in &resolved.placements {
            let t = &p.transform;
            csv += &format!(
                "{},{},{},{:.4},{:.4},{:.4},{:.6},{:.6},{:.6},{:.6},{:.4},{:.4},{:.4}\n",
                resolved.levels[p.level],
                p.kind.key(),
                p.mesh,
                t.position[0],
                t.position[1],
                t.position[2],
                t.rotation[0],
                t.rotation[1],
                t.rotation[2],
                t.rotation[3],
                t.scale[0],
                t.scale[1],
                t.scale[2]
            );
        }
        let _ = std::fs::write(path, csv);
    }
    println!(
        "placements {} by kind {by_kind:?}",
        resolved.placements.len()
    );
    for (l, n) in by_level {
        println!("  {}: {n}", resolved.levels[l]);
    }
    println!("distinct meshes {}", meshes.len());
    println!("components seen {:?}", resolved.components_seen);
    println!("skips {:?}", resolved.skips);
    println!("missing blueprints {:#?}", resolved.missing_blueprints);
    println!("missing parents {:#?}", resolved.missing_parents);
    println!("no mesh by actor class {:#?}", resolved.no_mesh_actors);
    println!("other components {:?}", resolved.other_components);
    println!(
        "defaulted to root {} sheared {} level transforms {}",
        resolved.defaulted_to_root, resolved.sheared, resolved.level_transforms
    );
    ExitCode::SUCCESS
}

/// Dev helper (local-only vehicle study): the bones, sections and bone usage of
/// one skeletal mesh package.
fn run_probe_skeletal(args: Vec<String>) -> ExitCode {
    let Some(path) = args.first() else {
        return fail("probe-skeletal takes one file");
    };
    let result = std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|data| {
            let package = carla_art::uasset::Package::parse(&data).map_err(|e| e.to_string())?;
            carla_art::skeletal::read_skeletal(&package, &data).map_err(|e| e.to_string())
        });
    let lod = match result {
        Ok(lod) => lod,
        Err(error) => {
            eprintln!("carla-art: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("materials {}", lod.materials.len());
    for (i, m) in lod.materials.iter().enumerate() {
        println!("  {i}: {} -> {:?}", m.slot_name, m.material);
    }
    for (i, b) in lod.bones.iter().enumerate() {
        println!(
            "bone {i} {} parent {} t {:?} q {:?}",
            b.name, b.parent, b.translation, b.rotation
        );
    }
    let mut per_bone: BTreeMap<u16, usize> = BTreeMap::new();
    for v in &lod.vertices {
        *per_bone.entry(v.bone).or_default() += 1;
    }
    println!(
        "vertices {} indices {} sections {}",
        lod.vertices.len(),
        lod.indices.len(),
        lod.sections.len()
    );
    println!("vertices per bone {per_bone:?}");
    for bone in per_bone.keys() {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for v in lod.vertices.iter().filter(|v| v.bone == *bone) {
            for k in 0..3 {
                lo[k] = lo[k].min(v.position[k]);
                hi[k] = hi[k].max(v.position[k]);
            }
        }
        println!("bone {bone} box {lo:?} .. {hi:?}");
    }
    let mixed = lod
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| {
            let b = |k: usize| lod.vertices[t[k] as usize].bone;
            !(b(0) == b(1) && b(1) == b(2))
        })
        .count();
    println!(
        "triangles with corners on different bones: {mixed} of {}",
        lod.indices.len() / 3
    );
    for (i, s) in lod.sections.iter().enumerate() {
        println!(
            "section {i}: material {} first_index {} triangles {} base_vertex {} vertices {}",
            s.material_index, s.first_index, s.triangles, s.base_vertex, s.vertex_count
        );
    }
    ExitCode::SUCCESS
}
