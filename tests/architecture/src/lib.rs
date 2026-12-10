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

/// Workspace members that may use the network. They are outside the core: no
/// core crate may reach them, and the external packages they pull in (for
/// example `iroh`) are not in [`ALLOWED_EXTERNAL`]. What they must satisfy
/// instead is [`network_violations`]: everything external comes from crates.io.
pub const NETWORK_CRATES: &[&str] = &["sim-net", "p2p-demo"];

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

/// What the network crates reach that is not an external package from
/// crates.io, or is a presentation crate: a path, git or substitute registry
/// package could put anything under a familiar name. `path` goes from the
/// network crate to the offender.
pub fn network_violations(graph: &DepGraph) -> Vec<Violation> {
    let mut found = Vec::new();
    for (root, root_name) in graph
        .members
        .iter()
        .map(|id| (id.as_str(), graph.names[id].as_str()))
        .filter(|(_, name)| NETWORK_CRATES.contains(name))
    {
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
                let member = graph.members.iter().any(|m| m == dep);
                let acceptable = if member {
                    !PRESENTATION_CRATES.contains(&name.as_str())
                } else {
                    graph.sources.get(dep).is_some_and(|s| s == CRATES_IO)
                };
                if acceptable {
                    queue.push_back((dep, next));
                } else {
                    found.push(Violation { path: next });
                }
            }
        }
    }
    found
}

/// The dependencies of one workspace member as Cargo would build it alone, with
/// all of its features, all target platforms and normal, build and dev
/// dependencies.
///
/// This is deliberately not [`workspace_graph`]: the metadata of a workspace
/// unifies the features that every member asks for, so a network crate that
/// enables `tokio/net` or `digest/rand_core` would show those packages under
/// crates that never asked for them. `cargo tree -p` resolves one member at a
/// time, which is what a core crate really links.
pub fn member_graph(member: &str) -> Result<DepGraph, String> {
    let workspace = workspace_graph().map_err(|e| e.to_string())?;
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let output =
        std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .args(["tree", "--manifest-path", manifest, "-p", member])
            .args([
                "--all-features",
                "-e",
                "normal,build,dev",
                "--target",
                "all",
            ])
            .args(["--prefix", "depth", "--format", "{p}"])
            .output()
            .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let member_names: BTreeSet<&str> = workspace
        .members
        .iter()
        .map(|id| workspace.names[id].as_str())
        .collect();
    Ok(parse_tree(
        &String::from_utf8_lossy(&output.stdout),
        &member_names,
    ))
}

/// Parses `cargo tree --prefix depth --format {p}`. A package is identified by
/// its whole line, so two versions of a crate stay apart. Its source is crates.io
/// when Cargo prints nothing after the version, and what Cargo prints
/// otherwise (a path, a git URL or another registry).
pub fn parse_tree(text: &str, member_names: &BTreeSet<&str>) -> DepGraph {
    let mut graph = DepGraph::default();
    let mut stack: Vec<String> = Vec::new();
    for line in text.lines() {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        let Ok(depth) = line[..digits].parse::<usize>() else {
            continue;
        };
        let mut rest = line[digits..].trim_end();
        for marker in [" (*)", " (proc-macro)", " (*)"] {
            rest = rest.strip_suffix(marker).unwrap_or(rest);
        }
        let Some((name, after)) = rest.split_once(' ') else {
            continue;
        };
        let source = after
            .split_once(' ')
            .map(|(_, source)| source.trim().to_string());
        let id = rest.to_string();
        let is_member =
            member_names.contains(name) && source.as_deref().is_some_and(|s| s.starts_with("(/"));
        graph.names.insert(id.clone(), name.to_string());
        match source {
            Some(source) => graph.sources.insert(id.clone(), source),
            None => graph.sources.insert(id.clone(), CRATES_IO.to_string()),
        };
        if is_member && !graph.members.contains(&id) {
            graph.members.push(id.clone());
        }
        stack.truncate(depth);
        if let Some(parent) = stack.last() {
            let deps = graph.deps.entry(parent.clone()).or_default();
            if !deps.contains(&id) {
                deps.push(id.clone());
            }
        }
        stack.push(id);
    }
    // Members are not external: they have no source in the sense of the firewall.
    for member in &graph.members {
        graph.sources.remove(member);
    }
    graph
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
        .filter(|(_, name)| !PRESENTATION_CRATES.contains(name) && !NETWORK_CRATES.contains(name))
}

/// A workspace member that is not presentation, or an allowed external package
/// taken from crates.io and not from a substitute of the same name.
fn is_allowed(graph: &DepGraph, id: &str, name: &str) -> bool {
    if graph.members.iter().any(|member| member == id) {
        !PRESENTATION_CRATES.contains(&name) && !NETWORK_CRATES.contains(&name)
    } else {
        ALLOWED_EXTERNAL.contains(&name)
            && graph
                .sources
                .get(id)
                .is_some_and(|source| source == CRATES_IO)
    }
}
