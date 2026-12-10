//! `osm2xodr <input.osm> --out map.xodr [--pack map.carsymmap --id ID ...]`

use std::process::ExitCode;

use osm2xodr::pack::{PackOptions, osm_licenses};
use osm2xodr::{ImportOptions, convert};

const USAGE: &str = "\
usage: osm2xodr <input.osm> [options]
  --out <file.xodr>        write the OpenDRIVE map
  --pack <file.carsymmap>  write a package (needs --id)
  --id <id>                package id (lowercase letters, digits, hyphens)
  --version <x.y.z>        package version (default 1.0.0)
  --bbox <S,W,N,E>         keep only what lies inside (degrees); also recorded in LICENSES
  --extracted <YYYY-MM-DD> date of the extract, recorded in LICENSES
  --origin <LAT,LON>       projection origin (default: centre of the roads)
  --license <SPDX>         package licence (default ODbL-1.0)
  --spawns <n>             spawn points in the package (default 8)
The tool reads files only; it never uses the network.";

fn fail(message: &str) -> ExitCode {
    eprintln!("osm2xodr: {message}\n{USAGE}");
    ExitCode::from(2)
}

fn pair<const N: usize>(text: &str) -> Option<[f64; N]> {
    let values: Vec<f64> = text
        .split(',')
        .map(|v| v.trim().parse().ok())
        .collect::<Option<_>>()?;
    let array: [f64; N] = values.try_into().ok()?;
    array.iter().all(|v| v.is_finite()).then_some(array)
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut input = None;
    let (mut out, mut pack, mut id) = (None, None, None);
    let (mut version, mut extracted, mut bbox) = ("1.0.0".to_string(), "unknown".to_string(), None);
    let mut license = "ODbL-1.0".to_string();
    let mut spawns = 8usize;
    let mut options = ImportOptions::default();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        let result: Result<(), String> = (|| {
            match arg.as_str() {
                "--out" => out = Some(value("--out")?),
                "--pack" => pack = Some(value("--pack")?),
                "--id" => id = Some(value("--id")?),
                "--version" => version = value("--version")?,
                "--extracted" => extracted = value("--extracted")?,
                "--license" => license = value("--license")?,
                "--spawns" => spawns = value("--spawns")?.parse().map_err(|_| "bad --spawns")?,
                "--bbox" => {
                    let text = value("--bbox")?;
                    options.clip = Some(pair::<4>(&text).ok_or("--bbox needs S,W,N,E")?);
                    bbox = Some(text);
                }
                "--origin" => {
                    let text = value("--origin")?;
                    let [lat, lon] = pair::<2>(&text).ok_or("--origin needs LAT,LON")?;
                    options.origin = Some((lat, lon));
                }
                "-h" | "--help" => return Err(String::new()),
                other if other.starts_with('-') => return Err(format!("unknown option {other}")),
                other => {
                    if input.replace(other.to_string()).is_some() {
                        return Err("only one input file".into());
                    }
                }
            }
            Ok(())
        })();
        if let Err(message) = result {
            return fail(&message);
        }
    }
    let Some(input) = input else {
        return fail("no input file");
    };
    let text = match std::fs::read_to_string(&input) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("osm2xodr: cannot read {input}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let source = format!(
        "OpenStreetMap extract, (c) OpenStreetMap contributors, ODbL 1.0, extracted {extracted}"
    );
    let converted = match convert(&text, "osm2xodr", &source, &options) {
        Ok(converted) => converted,
        Err(error) => {
            eprintln!("osm2xodr: {error}");
            return ExitCode::FAILURE;
        }
    };
    let stats = &converted.network.stats;
    eprintln!(
        "ways {} used / {} skipped; streets {}; junctions {}; connecting roads {}; lane km {:.2}; dropped segments {}; skipped movements {}",
        stats.ways_used,
        stats.ways_skipped,
        stats.streets,
        stats.junctions,
        stats.connectors,
        stats.lane_km,
        stats.segments_dropped,
        stats.movements_skipped
    );
    if let Some(path) = &out
        && let Err(error) = std::fs::write(path, &converted.xodr)
    {
        eprintln!("osm2xodr: cannot write {path}: {error}");
        return ExitCode::FAILURE;
    }
    if let Some(path) = &pack {
        let Some(id) = id else {
            return fail("--pack needs --id");
        };
        let options = PackOptions {
            id,
            version,
            license,
            attribution: "(c) OpenStreetMap contributors".to_string(),
            source: format!("OpenStreetMap extract of {extracted}"),
            licenses: osm_licenses(bbox.as_deref().unwrap_or("not recorded"), &extracted),
            spawn_points: spawns,
        };
        match osm2xodr::pack::pack(&converted.network, converted.xodr, &options) {
            Ok(bytes) => {
                if let Err(error) = std::fs::write(path, bytes) {
                    eprintln!("osm2xodr: cannot write {path}: {error}");
                    return ExitCode::FAILURE;
                }
            }
            Err(error) => {
                eprintln!("osm2xodr: {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
