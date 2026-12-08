//! Dependency firewall (directive D12, gauntlet G09).
//!
//! Every workspace member is core unless listed in [`PRESENTATION_CRATES`], so a
//! new crate is protected without anyone remembering to register it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use cargo_metadata::{CargoOpt, MetadataCommand};

/// Every external package the core may reach, directly or through others, on any
/// platform. Adding a dependency means adding its whole closure here, which makes
/// it a reviewed change: a presentation toolkit or a foreign runtime cannot slip
/// in under a name nobody thought of forbidding.
#[rustfmt::skip]
pub const ALLOWED_EXTERNAL: &[&str] = &[
    "allocator-api2", "anstream", "anstyle", "anstyle-parse", "anstyle-query",
    "anstyle-wincon", "approx", "arrayvec", "autocfg", "bitflags", "block-buffer", "bumpalo",
    "bytemuck", "byteorder", "bytes", "camino", "cargo-platform", "cargo_metadata", "cfg-if",
    "clap", "clap_builder", "clap_derive", "clap_lex", "colorchoice", "const-oid",
    "cpufeatures", "crypto-common", "digest", "downcast-rs", "dyn-clone", "either", "ena",
    "equivalent", "foldhash", "futures", "futures-channel", "futures-core", "futures-executor",
    "futures-io", "futures-macro", "futures-sink", "futures-task", "futures-util", "getrandom",
    "glam", "glamx", "hash32", "hashbrown", "heapless", "heck", "hybrid-array", "indexmap",
    "is_terminal_polyfill", "itoa", "jiff", "jiff-core", "jiff-static", "js-sys", "libc",
    "libm", "log", "matrixmultiply", "memchr", "nalgebra", "nalgebra-macros", "num-bigint",
    "num-complex", "num-derive", "num-integer", "num-rational", "num-traits", "once_cell",
    "once_cell_polyfill", "ordered-float", "parry3d-f64", "pastey", "percent-encoding",
    "pin-project-lite", "portable-atomic", "portable-atomic-util", "proc-macro2", "profiling",
    "profiling-procmacros", "quote", "r-efi", "rapier3d-f64", "rawpointer", "ref-cast",
    "ref-cast-impl", "rmcp", "robust", "roxmltree", "rstar", "rustversion", "safe_arch",
    "schemars", "schemars_derive", "semver", "serde", "serde_core", "serde_derive",
    "serde_derive_internals", "serde_json", "sha2", "simba", "slab", "smallvec", "spade",
    "stable_deref_trait", "static_assertions", "strsim", "syn", "thiserror", "thiserror-impl",
    "tinyvec", "tokio", "tokio-macros", "tokio-util", "tracing", "tracing-attributes",
    "tracing-core", "typenum", "unicode-general-category", "unicode-ident",
    "unicode-normalization", "utf8parse", "uuid", "wasm-bindgen", "wasm-bindgen-macro",
    "wasm-bindgen-macro-support", "wasm-bindgen-shared", "wide", "windows-link", "windows-sys",
    "zmij",
];

/// The only source an external package may come from, as `cargo metadata`
/// writes it.
pub const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// Workspace members allowed to depend on presentation technology.
pub const PRESENTATION_CRATES: &[&str] = &["godot-bridge"];

/// A resolved dependency graph, keyed by package id.
#[derive(Debug, Default)]
pub struct DepGraph {
    pub members: Vec<String>,
    pub names: BTreeMap<String, String>,
    pub deps: BTreeMap<String, Vec<String>>,
    /// Where each package comes from; a path package has no entry.
    pub sources: BTreeMap<String, String>,
}

/// A core crate reaching a package it may not; `path` lists package names from
/// the core crate to that dependency.
#[derive(Debug, PartialEq, Eq)]
pub struct Violation {
    pub path: Vec<String>,
}

/// Names of the workspace members the firewall protects.
pub fn core_crates(graph: &DepGraph) -> Vec<&str> {
    core_members(graph).map(|(_, name)| name).collect()
}

/// The packages each core crate runs into but may not, each with a shortest path.
///
/// The search stops at such a package: what is reachable only through it is not
/// reported separately, because removing it removes the path.
pub fn violations(graph: &DepGraph) -> Vec<Violation> {
    let mut found = Vec::new();
    for (root, root_name) in core_members(graph) {
        let mut seen = BTreeSet::from([root]);
        let mut queue = VecDeque::from([(root, vec![root_name.to_string()])]);
        while let Some((id, path)) = queue.pop_front() {
            for dep in graph.deps.get(id).into_iter().flatten() {
                if !seen.insert(dep.as_str()) {
                    continue;
                }
                let name = &graph.names[dep];
                let mut next = path.clone();
                next.push(name.clone());
                if !is_allowed(graph, dep, name) {
                    found.push(Violation { path: next });
                } else {
                    queue.push_back((dep, next));
                }
            }
        }
    }
    found
}

/// The graph of this workspace, covering all features, all target platforms and
/// normal, build and dev dependencies alike.
pub fn workspace_graph() -> Result<DepGraph, cargo_metadata::Error> {
    let metadata = MetadataCommand::new()
        .manifest_path(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .features(CargoOpt::AllFeatures)
        .exec()?;
    let resolve = metadata
        .resolve
        .expect("cargo metadata resolves dependencies unless --no-deps");
    Ok(DepGraph {
        sources: metadata
            .packages
            .iter()
            .filter_map(|p| Some((p.id.repr.clone(), p.source.as_ref()?.repr.clone())))
            .collect(),
        members: metadata
            .workspace_members
            .into_iter()
            .map(|id| id.repr)
            .collect(),
        names: metadata
            .packages
            .into_iter()
            .map(|package| (package.id.repr, package.name.to_string()))
            .collect(),
        deps: resolve
            .nodes
            .into_iter()
            .map(|node| {
                let deps = node.deps.into_iter().map(|dep| dep.pkg.repr).collect();
                (node.id.repr, deps)
            })
            .collect(),
    })
}

fn core_members(graph: &DepGraph) -> impl Iterator<Item = (&str, &str)> {
    graph
        .members
        .iter()
        .map(|id| (id.as_str(), graph.names[id].as_str()))
        .filter(|(_, name)| !PRESENTATION_CRATES.contains(name))
}

/// A workspace member that is not presentation, or an allowed external package
/// taken from crates.io and not from a substitute of the same name.
fn is_allowed(graph: &DepGraph, id: &str, name: &str) -> bool {
    if graph.members.iter().any(|member| member == id) {
        !PRESENTATION_CRATES.contains(&name)
    } else {
        ALLOWED_EXTERNAL.contains(&name)
            && graph
                .sources
                .get(id)
                .is_some_and(|source| source == CRATES_IO)
    }
}
