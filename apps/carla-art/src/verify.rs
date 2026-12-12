//! Checks a `.carsymart` file: container structure, manifest, per-file sizes
//! and SHA-256, the PNG structure of every texture and the deny-list over
//! every name and text.

use std::collections::BTreeMap;

use carla_inventory::sha256_hex;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::container::{self, ContainerError, MANIFEST, ReadLimits};
use crate::deny::denied_word;
use crate::png;

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("cannot read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Container(#[from] ContainerError),
    #[error("bad manifest: {0}")]
    Manifest(String),
    #[error("`{path}`: {problem}")]
    File { path: String, problem: &'static str },
    #[error("`{0}` is not a valid PNG")]
    Png(String),
    #[error("the denied word `{word}` appears in {what}")]
    Denied { word: &'static str, what: String },
}

#[derive(Debug, Deserialize)]
struct FileEntry {
    path: String,
    bytes: u64,
    sha256: String,
}

#[derive(Debug, Deserialize)]
struct Source {
    tarball_sha256: String,
    tarball_size: u64,
}

#[derive(Debug, Deserialize)]
struct Counts {
    materials: usize,
    textures: usize,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    schema_version: u32,
    format: String,
    source: Source,
    ships_in_distribution: bool,
    counts: Counts,
    files: Vec<FileEntry>,
}

/// What a valid package says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    pub materials: usize,
    pub textures: usize,
    pub files: usize,
    pub tarball_sha256: String,
    pub tarball_size: u64,
}

pub fn check_package(bytes: &[u8]) -> Result<Verified, VerifyError> {
    let entries = container::read(bytes, &ReadLimits::default())?;
    let mut contents: BTreeMap<&str, &[u8]> = BTreeMap::new();
    for (name, data) in &entries {
        contents.insert(name, data);
        if let Some(word) = denied_word(name) {
            return Err(VerifyError::Denied {
                word,
                what: format!("the file name `{name}`"),
            });
        }
    }
    let manifest_bytes = contents
        .get(MANIFEST)
        .ok_or_else(|| VerifyError::Manifest("missing".into()))?;
    let manifest: Manifest = serde_json::from_slice(manifest_bytes)
        .map_err(|error| VerifyError::Manifest(error.to_string()))?;
    if manifest.schema_version != crate::build::SCHEMA_VERSION || manifest.format != "carsymart" {
        return Err(VerifyError::Manifest(
            "unknown format or schema version".into(),
        ));
    }
    if manifest.ships_in_distribution {
        return Err(VerifyError::Manifest(
            "an unreviewed package must not claim to ship".into(),
        ));
    }
    if manifest.source.tarball_sha256.len() != 64 {
        return Err(VerifyError::Manifest(
            "the source SHA-256 is malformed".into(),
        ));
    }
    let listed: Vec<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    let present: Vec<&str> = contents
        .keys()
        .copied()
        .filter(|name| *name != MANIFEST)
        .collect();
    let mut sorted_listed = listed.clone();
    sorted_listed.sort_unstable();
    let mut sorted_present = present;
    sorted_present.sort_unstable();
    if sorted_listed != sorted_present {
        return Err(VerifyError::Manifest(
            "the files listed differ from the files present".into(),
        ));
    }
    for file in &manifest.files {
        let data = contents[file.path.as_str()];
        if data.len() as u64 != file.bytes {
            return Err(VerifyError::File {
                path: file.path.clone(),
                problem: "size differs from the manifest",
            });
        }
        if sha256_hex(Sha256::digest(data)) != file.sha256 {
            return Err(VerifyError::File {
                path: file.path.clone(),
                problem: "SHA-256 differs from the manifest",
            });
        }
        if file.path.ends_with(".png") {
            if png::check(data).is_none_or(|info| info.length != data.len()) {
                return Err(VerifyError::Png(file.path.clone()));
            }
        } else if let Some(word) = std::str::from_utf8(data).ok().and_then(denied_word) {
            return Err(VerifyError::Denied {
                word,
                what: format!("`{}`", file.path),
            });
        }
    }
    if let Some(word) = std::str::from_utf8(manifest_bytes)
        .ok()
        .and_then(denied_word)
    {
        return Err(VerifyError::Denied {
            word,
            what: format!("`{MANIFEST}`"),
        });
    }
    let textures = listed.iter().filter(|p| p.ends_with(".png")).count();
    if textures != manifest.counts.textures {
        return Err(VerifyError::Manifest("texture count differs".into()));
    }
    Ok(Verified {
        materials: manifest.counts.materials,
        textures,
        files: listed.len(),
        tarball_sha256: manifest.source.tarball_sha256,
        tarball_size: manifest.source.tarball_size,
    })
}
