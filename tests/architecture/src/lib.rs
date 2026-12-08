//! Dependency firewall (directive D12, gauntlet G09).
//!
//! Every workspace member is core unless listed in [`PRESENTATION_CRATES`], so a
//! new crate is protected without anyone remembering to register it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use cargo_metadata::{CargoOpt, MetadataCommand};

/// Presentation or foreign-runtime crate families the core must never reach.
/// A family covers the crate itself and any `<family>-*` / `<family>_*` crate.
const FORBIDDEN_FAMILIES: &[&str] = &[
    "godot", "gdext", "gdnative", "bevy", "pyo3", "winit", "wgpu", "egui", "eframe", "openxr",
    "sdl2",
];

/// Workspace members allowed to depend on presentation technology.
pub const PRESENTATION_CRATES: &[&str] = &["godot-bridge"];

/// A resolved dependency graph, keyed by package id.
#[derive(Debug, Default)]
pub struct DepGraph {
    pub members: Vec<String>,
    pub names: BTreeMap<String, String>,
    pub deps: BTreeMap<String, Vec<String>>,
}

/// A core crate reaching a forbidden one; `path` lists package names from the
/// core crate to the forbidden dependency.
#[derive(Debug, PartialEq, Eq)]
pub struct Violation {
    pub path: Vec<String>,
}

/// Names of the workspace members the firewall protects.
pub fn core_crates(graph: &DepGraph) -> Vec<&str> {
    core_members(graph).map(|(_, name)| name).collect()
}

/// The forbidden packages each core crate runs into, each with a shortest path.
///
/// The search stops at a forbidden package: one that is reachable only through
/// another forbidden package is not reported separately, because removing the
/// first removes the path.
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
                if is_forbidden(name) {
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

fn is_forbidden(name: &str) -> bool {
    PRESENTATION_CRATES.contains(&name)
        || FORBIDDEN_FAMILIES.iter().any(|family| {
            name.strip_prefix(family)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '_']))
        })
}
