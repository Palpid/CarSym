use architecture_tests::{DepGraph, Violation, core_crates, violations};

/// Builds a graph where each package id equals its name.
fn graph(members: &[&str], edges: &[(&str, &str)]) -> DepGraph {
    let mut graph = DepGraph {
        members: members.iter().map(|m| m.to_string()).collect(),
        ..DepGraph::default()
    };
    for member in members {
        graph.names.insert(member.to_string(), member.to_string());
    }
    for &(from, to) in edges {
        graph.names.insert(from.to_string(), from.to_string());
        graph.names.insert(to.to_string(), to.to_string());
        let deps = graph.deps.entry(from.to_string()).or_default();
        deps.push(to.to_string());
    }
    graph
}

fn path(names: &[&str]) -> Violation {
    Violation {
        path: names.iter().map(|n| n.to_string()).collect(),
    }
}

#[test]
fn rejects_a_direct_forbidden_dependency() {
    let graph = graph(&["sim-core"], &[("sim-core", "godot")]);
    assert_eq!(violations(&graph), [path(&["sim-core", "godot"])]);
}

#[test]
fn rejects_a_transitive_forbidden_dependency() {
    let graph = graph(
        &["sim-map"],
        &[("sim-map", "helper"), ("helper", "bevy_ecs")],
    );
    assert_eq!(
        violations(&graph),
        [path(&["sim-map", "helper", "bevy_ecs"])]
    );
}

#[test]
fn rejects_every_forbidden_family() {
    for forbidden in [
        "godot",
        "godot-core",
        "godot-ffi",
        "gdext",
        "gdnative",
        "bevy",
        "bevy_app",
        "pyo3",
        "pyo3-ffi",
        "winit",
        "wgpu",
        "wgpu-core",
        "egui",
        "eframe",
        "openxr",
        "sdl2",
        "godot-bridge",
    ] {
        let graph = graph(&["sim-core"], &[("sim-core", forbidden)]);
        assert_eq!(violations(&graph).len(), 1, "{forbidden}");
    }
}

#[test]
fn accepts_unrelated_dependencies_and_cycles() {
    let graph = graph(
        &["sim-core"],
        &[
            ("sim-core", "serde"),
            ("serde", "helper"),
            ("helper", "serde"),
            ("sim-core", "godotenv"),
        ],
    );
    assert_eq!(violations(&graph), []);
}

#[test]
fn only_allowlisted_members_are_exempt() {
    let graph = graph(
        &["godot-bridge", "future-crate"],
        &[("godot-bridge", "godot"), ("future-crate", "godot")],
    );
    assert_eq!(core_crates(&graph), ["future-crate"]);
    assert_eq!(violations(&graph), [path(&["future-crate", "godot"])]);
}

#[test]
fn the_real_workspace_core_has_no_forbidden_dependencies() {
    let graph = architecture_tests::workspace_graph().expect("cargo metadata");
    assert!(
        core_crates(&graph).contains(&"sim-core"),
        "the firewall is not looking at the core"
    );
    assert!(
        graph.deps.values().any(|deps| !deps.is_empty()),
        "the firewall sees no dependency edges"
    );
    let found: Vec<String> = violations(&graph)
        .iter()
        .map(|v| v.path.join(" -> "))
        .collect();
    assert!(found.is_empty(), "forbidden dependencies: {found:#?}");
}
