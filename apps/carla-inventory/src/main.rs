//! `carla-inventory <content.tar.gz> --out inventory.json [--summary summary.md]`

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::process::ExitCode;

use carla_inventory::{inventory, summary_markdown};

const USAGE: &str = "\
usage: carla-inventory <content.tar.gz> --out <inventory.json> [--summary <summary.md>]
  Streams the tarball once (it is never extracted) and writes a deterministic inventory.
  The tool reads one file and never uses the network.";

fn fail(message: &str) -> ExitCode {
    eprintln!("carla-inventory: {message}\n{USAGE}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut input, mut out, mut summary) = (None, None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = args.next(),
            "--summary" => summary = args.next(),
            "-h" | "--help" => return fail(""),
            other if other.starts_with('-') => return fail(&format!("unknown option {other}")),
            other => {
                if input.replace(other.to_string()).is_some() {
                    return fail("only one input file");
                }
            }
        }
    }
    let (Some(input), Some(out)) = (input, out) else {
        return fail("an input file and --out are required");
    };
    let file = match File::open(&input) {
        Ok(file) => file,
        Err(error) => {
            eprintln!("carla-inventory: cannot open {input}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let result = match inventory(BufReader::with_capacity(1 << 20, file)) {
        Ok(result) => result,
        Err(error) => {
            eprintln!("carla-inventory: {error}");
            return ExitCode::FAILURE;
        }
    };
    let write = || -> Result<(), Box<dyn std::error::Error>> {
        let mut writer = BufWriter::new(File::create(&out)?);
        result.write_json(&mut writer)?;
        writer.flush()?;
        if let Some(path) = &summary {
            std::fs::write(path, summary_markdown(&result))?;
        }
        Ok(())
    };
    if let Err(error) = write() {
        eprintln!("carla-inventory: {error}");
        return ExitCode::FAILURE;
    }
    println!(
        "{} files, {} bytes compressed, tarball SHA-256 {}",
        result.files.len(),
        result.tarball_size,
        result.tarball_sha256
    );
    ExitCode::SUCCESS
}
