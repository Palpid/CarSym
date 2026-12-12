//! `carla2carsymmap <map.xodr> --pack map.carsymmap --id ID [options]`

use std::process::ExitCode;

use carla2carsymmap::{ConvertOptions, convert};
use sha2::{Digest, Sha256};

const USAGE: &str = "\
usage: carla2carsymmap <map.xodr> --pack <file.carsymmap> --id <id> [options]
  --pack <file.carsymmap>  write the package (required)
  --id <id>                package id (lowercase letters, digits, hyphens)
  --version <x.y.z>        package version (default 1.0.0)
  --out <file.xodr>        also write the minified OpenDRIVE
  --digits <n|none>        significant digits kept in numeric attributes (default 10)
  --spawns <n>             spawn points in the package (default 16, at most 64)
  --no-objects             leave the signals and objects of the map out of the package
The tool reads files only; it never uses the network.";

fn fail(message: &str) -> ExitCode {
    eprintln!("carla2carsymmap: {message}\n{USAGE}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut input, mut pack, mut out, mut id) = (None, None, None, None);
    let mut version = "1.0.0".to_string();
    let mut digits = Some(10);
    let mut spawns = 16usize;
    let mut objects = true;
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        let result: Result<(), String> = (|| {
            match arg.as_str() {
                "--pack" => pack = Some(value("--pack")?),
                "--out" => out = Some(value("--out")?),
                "--id" => id = Some(value("--id")?),
                "--version" => version = value("--version")?,
                "--digits" => {
                    let text = value("--digits")?;
                    digits = match text.as_str() {
                        "none" => None,
                        n => Some(n.parse().map_err(|_| "bad --digits")?),
                    };
                }
                "--no-objects" => objects = false,
                "--spawns" => spawns = value("--spawns")?.parse().map_err(|_| "bad --spawns")?,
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
    let (Some(input), Some(pack), Some(id)) = (input, pack, id) else {
        return fail("an input file, --pack and --id are required");
    };
    let bytes = match std::fs::read(&input) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("carla2carsymmap: cannot read {input}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let Ok(text) = String::from_utf8(bytes.clone()) else {
        eprintln!("carla2carsymmap: {input} is not UTF-8 text");
        return ExitCode::FAILURE;
    };
    let sha: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut options = ConvertOptions::new(&id, &version, &sha);
    options.digits = digits;
    options.spawn_points = spawns;
    options.objects = objects;
    let converted = match convert(&text, &options) {
        Ok(converted) => converted,
        Err(error) => {
            eprintln!("carla2carsymmap: {error}");
            return ExitCode::FAILURE;
        }
    };
    eprintln!(
        "input {} bytes (sha256 {sha}); minified map {} bytes; package {} bytes",
        bytes.len(),
        converted.xodr.len(),
        converted.package.len()
    );
    for (path, data) in [
        out.as_deref().map(|p| (p, converted.xodr.as_bytes())),
        Some((pack.as_str(), converted.package.as_slice())),
    ]
    .into_iter()
    .flatten()
    {
        if let Err(error) = std::fs::write(path, data) {
            eprintln!("carla2carsymmap: cannot write {path}: {error}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
